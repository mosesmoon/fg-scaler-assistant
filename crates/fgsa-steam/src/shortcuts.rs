//! Non-Steam shortcuts: Steam's binary `userdata/<id>/config/shortcuts.vdf`.
//!
//! The file is parsed into an ordered generic tree, so fields this crate does not know
//! survive an edit and an unchanged file serialises back byte-identically.

use std::path::Path;

use fgsa_core::fsx::{self, FsError};

/// Largest `shortcuts.vdf` that is read.
const MAX_SIZE: u64 = 8 << 20;
const MAX_DEPTH: usize = 64;

/// Error reading or writing `shortcuts.vdf`.
#[derive(Debug, thiserror::Error)]
pub enum ShortcutError {
    /// I/O failure reading the file.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Failure writing the file.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// The file is larger than the supported size.
    #[error("shortcuts.vdf is too large")]
    TooLarge,
    /// The file ended early.
    #[error("shortcuts.vdf is truncated")]
    Truncated,
    /// Unknown value type byte.
    #[error("unknown binary VDF type {0:#04x}")]
    UnknownType(u8),
    /// Maps nested too deeply.
    #[error("binary VDF nested too deeply")]
    TooDeep,
    /// No shortcut has this app id.
    #[error("no shortcut with app id {0}")]
    NotFound(u32),
}

/// A node of binary KeyValues. Strings and keys stay raw bytes so nothing is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kv {
    /// Type 0x00: ordered children (duplicates preserved).
    Map(Vec<(Vec<u8>, Kv)>),
    /// Type 0x01: NUL-terminated string (without the NUL).
    Str(Vec<u8>),
    /// Type 0x02: little-endian int32.
    Int(i32),
    /// Any other type kept verbatim: `kind` is the type byte, `bytes` the payload
    /// (floats, pointers, colors, 64-bit integers, wide strings including their terminator).
    Raw {
        /// Type byte (0x03 to 0x07, 0x0A).
        kind: u8,
        /// Payload bytes exactly as stored.
        bytes: Vec<u8>,
    },
}

fn find_ci_index(entries: &[(Vec<u8>, Kv)], key: &str) -> Option<usize> {
    let k = key.as_bytes();
    entries.iter().position(|(name, _)| name == k).or_else(|| {
        entries
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case(k))
    })
}

impl Kv {
    /// The children of a map node.
    pub fn entries(&self) -> Option<&[(Vec<u8>, Kv)]> {
        match self {
            Kv::Map(e) => Some(e),
            _ => None,
        }
    }

    /// Case-insensitive child lookup (exact spelling wins).
    pub fn child(&self, key: &str) -> Option<&Kv> {
        let entries = self.entries()?;
        find_ci_index(entries, key).map(|i| &entries[i].1)
    }

    /// The string content (lossy UTF-8) of a string node.
    pub fn text(&self) -> Option<String> {
        match self {
            Kv::Str(s) => Some(String::from_utf8_lossy(s).into_owned()),
            _ => None,
        }
    }

    /// An integer node as unsigned 32-bit (int32 bits kept; 64-bit values are masked).
    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Kv::Int(v) => Some(*v as u32),
            Kv::Raw { kind: 0x07, bytes } => {
                let b: [u8; 8] = bytes.as_slice().try_into().ok()?;
                Some((u64::from_le_bytes(b) & 0xFFFF_FFFF) as u32)
            }
            _ => None,
        }
    }
}

/// A parsed `shortcuts.vdf`: the root entries plus any bytes after the final terminator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutsFile {
    /// Root map entries (normally one `shortcuts` map).
    pub root: Vec<(Vec<u8>, Kv)>,
    /// Bytes after the root's 0x08 terminator, kept for a lossless round trip.
    pub trailer: Vec<u8>,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], ShortcutError> {
        let end = self.pos.checked_add(n).ok_or(ShortcutError::Truncated)?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or(ShortcutError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn cstring(&mut self) -> Result<Vec<u8>, ShortcutError> {
        let rest = self.data.get(self.pos..).ok_or(ShortcutError::Truncated)?;
        let len = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or(ShortcutError::Truncated)?;
        let out = rest[..len].to_vec();
        self.pos += len + 1;
        Ok(out)
    }

    fn wide(&mut self) -> Result<Vec<u8>, ShortcutError> {
        let mut out = Vec::new();
        loop {
            let unit = self.take(2)?.to_vec();
            out.extend_from_slice(&unit);
            if unit == [0, 0] {
                return Ok(out);
            }
        }
    }

    fn map(&mut self, depth: usize) -> Result<Vec<(Vec<u8>, Kv)>, ShortcutError> {
        if depth > MAX_DEPTH {
            return Err(ShortcutError::TooDeep);
        }
        let mut entries = Vec::new();
        loop {
            let kind = self.take(1)?[0];
            if kind == 0x08 {
                return Ok(entries);
            }
            let key = self.cstring()?;
            let value = match kind {
                0x00 => Kv::Map(self.map(depth + 1)?),
                0x01 => Kv::Str(self.cstring()?),
                0x02 => {
                    let mut b = [0u8; 4];
                    b.copy_from_slice(self.take(4)?);
                    Kv::Int(i32::from_le_bytes(b))
                }
                0x03 | 0x04 | 0x06 => Kv::Raw {
                    kind,
                    bytes: self.take(4)?.to_vec(),
                },
                0x07 | 0x0A => Kv::Raw {
                    kind,
                    bytes: self.take(8)?.to_vec(),
                },
                0x05 => Kv::Raw {
                    kind,
                    bytes: self.wide()?,
                },
                other => return Err(ShortcutError::UnknownType(other)),
            };
            entries.push((key, value));
        }
    }
}

fn put_map(out: &mut Vec<u8>, entries: &[(Vec<u8>, Kv)]) {
    for (key, value) in entries {
        match value {
            Kv::Map(children) => {
                out.push(0x00);
                put_key(out, key);
                put_map(out, children);
            }
            Kv::Str(s) => {
                out.push(0x01);
                put_key(out, key);
                out.extend_from_slice(s);
                out.push(0);
            }
            Kv::Int(v) => {
                out.push(0x02);
                put_key(out, key);
                out.extend_from_slice(&v.to_le_bytes());
            }
            Kv::Raw { kind, bytes } => {
                out.push(*kind);
                put_key(out, key);
                out.extend_from_slice(bytes);
            }
        }
    }
    out.push(0x08);
}

fn put_key(out: &mut Vec<u8>, key: &[u8]) {
    out.extend_from_slice(key);
    out.push(0);
}

impl ShortcutsFile {
    /// Parse the binary KeyValues bytes of a `shortcuts.vdf`.
    pub fn parse(data: &[u8]) -> Result<Self, ShortcutError> {
        let mut reader = Reader { data, pos: 0 };
        let root = reader.map(0)?;
        Ok(Self {
            root,
            trailer: data[reader.pos..].to_vec(),
        })
    }

    /// Serialise back to bytes (identical to the parsed input when unchanged).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_map(&mut out, &self.root);
        out.extend_from_slice(&self.trailer);
        out
    }

    fn entries_mut(&mut self) -> Option<&mut Vec<(Vec<u8>, Kv)>> {
        let idx = find_ci_index(&self.root, "shortcuts")?;
        match &mut self.root[idx].1 {
            Kv::Map(entries) => Some(entries),
            _ => None,
        }
    }
}

/// A non-Steam shortcut as Steam stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// The entry key under `shortcuts` (`"0"`, `"1"`, ...).
    pub index: String,
    /// `appid` as unsigned 32-bit (high bit set for shortcuts).
    pub app_id: u32,
    /// `AppName`, trimmed.
    pub name: String,
    /// `Exe` with the surrounding quotes removed.
    pub exe: String,
    /// `StartDir` with the surrounding quotes removed.
    pub start_dir: String,
    /// `LaunchOptions`, raw.
    pub launch_options: String,
    /// `icon`.
    pub icon: String,
    /// `tags` values in order.
    pub tags: Vec<String>,
}

impl Shortcut {
    /// The 64-bit game id used in `steam://rungameid/<id>` for this shortcut.
    pub fn game_id(&self) -> u64 {
        shortcut_game_id(self.app_id)
    }
}

/// The 64-bit game id of a non-Steam shortcut: `(appid << 32) | 0x02000000`.
pub fn shortcut_game_id(app_id: u32) -> u64 {
    (u64::from(app_id) << 32) | 0x0200_0000
}

/// The `steam://rungameid/<id>` URL that starts a shortcut.
pub fn rungameid_url(app_id: u32) -> String {
    format!("steam://rungameid/{}", shortcut_game_id(app_id))
}

fn unquote(value: &str) -> String {
    value.trim().trim_matches('"').trim().to_owned()
}

fn field(entry: &Kv, key: &str) -> String {
    entry.child(key).and_then(Kv::text).unwrap_or_default()
}

/// The shortcuts held in parsed file contents.
pub fn shortcuts_of(file: &ShortcutsFile) -> Vec<Shortcut> {
    let Some(idx) = find_ci_index(&file.root, "shortcuts") else {
        return Vec::new();
    };
    let Some(entries) = file.root[idx].1.entries() else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|(_, v)| matches!(v, Kv::Map(_)))
        .map(|(key, entry)| Shortcut {
            index: String::from_utf8_lossy(key).into_owned(),
            app_id: entry.child("appid").and_then(Kv::as_u32).unwrap_or(0),
            name: field(entry, "AppName").trim().to_owned(),
            exe: unquote(&field(entry, "Exe")),
            start_dir: unquote(&field(entry, "StartDir")),
            launch_options: field(entry, "LaunchOptions"),
            icon: field(entry, "icon"),
            tags: entry
                .child("tags")
                .and_then(Kv::entries)
                .map(|tags| tags.iter().filter_map(|(_, v)| v.text()).collect())
                .unwrap_or_default(),
        })
        .collect()
}

fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, ShortcutError> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if meta.len() > MAX_SIZE {
        return Err(ShortcutError::TooLarge);
    }
    Ok(Some(std::fs::read(path)?))
}

/// Read the shortcuts of a `shortcuts.vdf`. A missing file yields an empty list.
pub fn read_shortcuts(path: &Path) -> Result<Vec<Shortcut>, ShortcutError> {
    match read_bytes(path)? {
        Some(bytes) => Ok(shortcuts_of(&ShortcutsFile::parse(&bytes)?)),
        None => Ok(Vec::new()),
    }
}

/// Set `LaunchOptions` of the shortcut with `app_id`, changing only that field.
///
/// The first shortcut with this id is edited. The file is written through
/// [`fsx::write_with_backup`].
pub fn set_launch_options(
    path: &Path,
    app_id: u32,
    launch_options: &str,
) -> Result<(), ShortcutError> {
    let bytes = read_bytes(path)?.ok_or(ShortcutError::NotFound(app_id))?;
    let mut file = ShortcutsFile::parse(&bytes)?;
    let entries = file.entries_mut().ok_or(ShortcutError::NotFound(app_id))?;
    let entry = entries
        .iter_mut()
        .find_map(|(_, v)| match v {
            Kv::Map(fields) => {
                let idx = find_ci_index(fields, "appid")?;
                (fields[idx].1.as_u32() == Some(app_id)).then_some(fields)
            }
            _ => None,
        })
        .ok_or(ShortcutError::NotFound(app_id))?;
    let value = Kv::Str(launch_options.as_bytes().to_vec());
    match find_ci_index(entry, "LaunchOptions") {
        Some(i) => entry[i].1 = value,
        None => entry.push((b"LaunchOptions".to_vec(), value)),
    }
    fsx::write_with_backup(path, &file.to_bytes())?;
    Ok(())
}
