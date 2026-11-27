//! Reader for Steam's binary `appcache/appinfo.vdf` (versions 27, 28 and 29).
//!
//! Only requested apps are decoded; all others are skipped by their size prefix.

use std::collections::HashMap;
use std::path::Path;

const MAGIC_V27: u32 = 0x0756_4427;
const MAGIC_V28: u32 = 0x0756_4428;
const MAGIC_V29: u32 = 0x0756_4429;

/// Error reading `appinfo.vdf`.
#[derive(Debug, thiserror::Error)]
pub enum AppInfoError {
    /// I/O failure reading the file.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// The file ended early or an offset/size points outside it.
    #[error("appinfo.vdf is truncated")]
    Truncated,
    /// Unknown file magic.
    #[error("unsupported appinfo.vdf magic {0:#010x}")]
    UnsupportedMagic(u32),
    /// Unknown value type byte.
    #[error("unknown binary VDF type {0:#04x}")]
    UnknownType(u8),
    /// A string-table index was out of range.
    #[error("string table index {0} out of range")]
    BadStringIndex(u32),
    /// Map nesting exceeded the supported depth.
    #[error("binary VDF nested too deeply")]
    TooDeep,
}

/// A decoded binary KeyValues node.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// Ordered children (duplicates preserved).
    Map(Vec<(String, Node)>),
    /// UTF-8 string.
    Str(String),
    /// UTF-16 wide string.
    WStr(String),
    /// 32-bit signed integer (types 2, 4 and 6).
    Int32(i32),
    /// 32-bit float.
    Float(f32),
    /// Unsigned 64-bit integer.
    UInt64(u64),
    /// Signed 64-bit integer.
    Int64(i64),
}

impl Node {
    /// Case-insensitive direct child lookup (first match).
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Map(entries) => entries
                .iter()
                .find(|(k, _)| k == key)
                .or_else(|| entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    /// Case-insensitive lookup along a path of keys.
    pub fn get_path(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |node, key| node.get(key))
    }

    /// The string content of a `Str` or `WStr` node.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Node::Str(s) | Node::WStr(s) => Some(s),
            _ => None,
        }
    }

    /// Integer value of any integer node, if it fits `i64`.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Node::Int32(v) => Some(i64::from(*v)),
            Node::Int64(v) => Some(*v),
            Node::UInt64(v) => i64::try_from(*v).ok(),
            _ => None,
        }
    }

    /// The children of a map node.
    pub fn entries(&self) -> Option<&[(String, Node)]> {
        match self {
            Node::Map(e) => Some(e),
            _ => None,
        }
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], AppInfoError> {
        let end = self.pos.checked_add(n).ok_or(AppInfoError::Truncated)?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or(AppInfoError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], AppInfoError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, AppInfoError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, AppInfoError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn cstring(&mut self) -> Result<String, AppInfoError> {
        let rest = self.data.get(self.pos..).ok_or(AppInfoError::Truncated)?;
        let len = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or(AppInfoError::Truncated)?;
        let s = String::from_utf8_lossy(&rest[..len]).into_owned();
        self.pos += len + 1;
        Ok(s)
    }

    fn wstring(&mut self) -> Result<String, AppInfoError> {
        let mut units = Vec::new();
        loop {
            let unit = u16::from_le_bytes(self.array()?);
            if unit == 0 {
                return Ok(String::from_utf16_lossy(&units));
            }
            units.push(unit);
        }
    }

    fn key(&mut self, strings: Option<&[String]>) -> Result<String, AppInfoError> {
        match strings {
            None => self.cstring(),
            Some(table) => {
                let index = self.u32()?;
                usize::try_from(index)
                    .ok()
                    .and_then(|i| table.get(i))
                    .cloned()
                    .ok_or(AppInfoError::BadStringIndex(index))
            }
        }
    }

    fn map(&mut self, strings: Option<&[String]>, depth: usize) -> Result<Node, AppInfoError> {
        if depth > 128 {
            return Err(AppInfoError::TooDeep);
        }
        let mut entries = Vec::new();
        loop {
            let kind = self.u8()?;
            if kind == 0x08 || kind == 0x0B {
                return Ok(Node::Map(entries));
            }
            let key = self.key(strings)?;
            let node = match kind {
                0x00 => self.map(strings, depth + 1)?,
                0x01 => Node::Str(self.cstring()?),
                0x02 | 0x04 | 0x06 => Node::Int32(i32::from_le_bytes(self.array()?)),
                0x03 => Node::Float(f32::from_le_bytes(self.array()?)),
                0x05 => Node::WStr(self.wstring()?),
                0x07 => Node::UInt64(u64::from_le_bytes(self.array()?)),
                0x0A => Node::Int64(i64::from_le_bytes(self.array()?)),
                other => return Err(AppInfoError::UnknownType(other)),
            };
            entries.push((key, node));
        }
    }
}

fn read_string_table(data: &[u8], offset: i64) -> Result<Vec<String>, AppInfoError> {
    let offset = usize::try_from(offset).map_err(|_| AppInfoError::Truncated)?;
    let mut r = Reader { data, pos: offset };
    let count = r.u32()?;
    let mut table = Vec::new();
    for _ in 0..count {
        table.push(r.cstring()?);
    }
    Ok(table)
}

/// Decode the requested apps from the file at `path`.
///
/// The returned node of each app is the parsed root map (normally containing a
/// single `appinfo` child; use `get_path(&["appinfo", "common", "name"])`).
pub fn read_appinfo(path: &Path, app_ids: &[u32]) -> Result<HashMap<u32, Node>, AppInfoError> {
    let data = std::fs::read(path)?;
    parse_appinfo(&data, app_ids)
}

/// Same as [`read_appinfo`] but over in-memory bytes.
pub fn parse_appinfo(data: &[u8], app_ids: &[u32]) -> Result<HashMap<u32, Node>, AppInfoError> {
    let mut r = Reader { data, pos: 0 };
    let magic = r.u32()?;
    let _universe = r.u32()?;
    let mut table: Option<Vec<String>> = None;
    match magic {
        MAGIC_V29 => {
            let offset = i64::from_le_bytes(r.array()?);
            table = Some(read_string_table(data, offset)?);
        }
        MAGIC_V27 | MAGIC_V28 => {}
        other => return Err(AppInfoError::UnsupportedMagic(other)),
    }
    let header_size = if magic == MAGIC_V27 { 40 } else { 60 };
    let mut result = HashMap::new();
    while app_ids.iter().any(|id| !result.contains_key(id)) {
        let Ok(app_id) = r.u32() else { break };
        if app_id == 0 {
            break;
        }
        let size = usize::try_from(r.u32()?).map_err(|_| AppInfoError::Truncated)?;
        let body = r.take(size)?;
        if app_ids.contains(&app_id) {
            let kv_bytes = body.get(header_size..).ok_or(AppInfoError::Truncated)?;
            let mut kv = Reader {
                data: kv_bytes,
                pos: 0,
            };
            result.insert(app_id, kv.map(table.as_deref(), 0)?);
        }
    }
    Ok(result)
}
