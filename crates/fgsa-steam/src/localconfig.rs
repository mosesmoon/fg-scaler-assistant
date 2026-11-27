//! Read and edit `userdata/<id>/config/localconfig.vdf` launch options.
//!
//! Writing is a targeted text edit: only the `LaunchOptions` value (or the missing nodes
//! around it) changes, every other byte of the file stays as Steam wrote it.

use std::ops::Range;

use fgsa_core::fsx::{self, FsError};

use crate::discover::SteamInstallation;
use crate::vdf::{self, Value};

/// Error editing `localconfig.vdf`.
#[derive(Debug, thiserror::Error)]
pub enum LocalConfigError {
    /// I/O failure reading the file.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Failure writing the file.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// No active Steam user has a `localconfig.vdf`.
    #[error("localconfig.vdf not found for any Steam user")]
    NotFound,
    /// The file is not valid VDF text, or a node on the path is not a map.
    #[error("localconfig.vdf is malformed")]
    Malformed,
}

const STORE_PATH: [&str; 5] = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"];

/// Launch options of `app_id` from the first active user's `localconfig.vdf` that has them.
pub fn read_launch_options(steam: &SteamInstallation, app_id: u32) -> Option<String> {
    steam.localconfig_paths().iter().find_map(|path| {
        let bytes = std::fs::read(path).ok()?;
        let data = vdf::parse(&String::from_utf8_lossy(&bytes)).ok()?;
        let apps = STORE_PATH
            .iter()
            .try_fold(&data, |node, key| vdf::child_ci(node, key))?;
        let Value::Map(entries) = apps else {
            return None;
        };
        entries.iter().find_map(|(key, value)| {
            if key.parse::<u32>().ok()? != app_id {
                return None;
            }
            vdf::get_ci(value, "LaunchOptions")?
                .as_str()
                .map(str::to_owned)
        })
    })
}

/// Set `LaunchOptions` of `app_id` in every active user's `localconfig.vdf`.
///
/// Only valid while Steam is closed (Steam rewrites the file on exit). Missing nodes are
/// created; the key is matched case-insensitively. Each file is written through
/// [`fsx::write_with_backup`].
pub fn write_launch_options_offline(
    steam: &SteamInstallation,
    app_id: u32,
    launch_options: &str,
) -> Result<(), LocalConfigError> {
    let paths = steam.localconfig_paths();
    if paths.is_empty() {
        return Err(LocalConfigError::NotFound);
    }
    let mut edits = Vec::new();
    for path in &paths {
        let bytes = std::fs::read(path)?;
        edits.push(set_launch_options_text(&bytes, app_id, launch_options)?);
    }
    for (path, bytes) in paths.iter().zip(&edits) {
        fsx::write_with_backup(path, bytes)?;
    }
    Ok(())
}

enum Kind {
    Leaf(Range<usize>),
    Map { children: Vec<Entry>, close: usize },
}

struct Entry {
    key: Vec<u8>,
    kind: Kind,
}

enum Token {
    Open,
    Close(usize),
    Str { span: Range<usize>, text: Vec<u8> },
}

fn tokenize(data: &[u8]) -> Result<Vec<Token>, LocalConfigError> {
    let mut i = 0;
    let mut out = Vec::new();
    while i < data.len() {
        match data[i] {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            0xEF if data[i..].starts_with(&[0xEF, 0xBB, 0xBF]) => i += 3,
            b'/' if data.get(i + 1) == Some(&b'/') => {
                while i < data.len() && data[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => {
                out.push(Token::Open);
                i += 1;
            }
            b'}' => {
                out.push(Token::Close(i));
                i += 1;
            }
            b'[' => {
                let end = data[i..]
                    .iter()
                    .position(|&b| b == b']')
                    .ok_or(LocalConfigError::Malformed)?;
                i += end + 1;
            }
            b'"' => {
                let start = i;
                i += 1;
                while *data.get(i).ok_or(LocalConfigError::Malformed)? != b'"' {
                    i += if data[i] == b'\\' { 2 } else { 1 };
                }
                out.push(Token::Str {
                    span: start..i + 1,
                    text: data[start + 1..i].to_vec(),
                });
                i += 1;
            }
            _ => {
                let start = i;
                while i < data.len() && !b" \t\r\n{}\"".contains(&data[i]) {
                    i += 1;
                }
                out.push(Token::Str {
                    span: start..i,
                    text: data[start..i].to_vec(),
                });
            }
        }
    }
    Ok(out)
}

/// Parse into the root's entries (with byte spans) and the root's virtual close offset.
fn parse_spans(data: &[u8]) -> Result<Vec<Entry>, LocalConfigError> {
    let mut stack: Vec<(Vec<u8>, Vec<Entry>)> = vec![(Vec::new(), Vec::new())];
    let mut pending: Option<Vec<u8>> = None;
    for token in tokenize(data)? {
        match token {
            Token::Open => {
                let key = pending.take().ok_or(LocalConfigError::Malformed)?;
                stack.push((key, Vec::new()));
            }
            Token::Close(pos) => {
                if stack.len() == 1 || pending.is_some() {
                    return Err(LocalConfigError::Malformed);
                }
                let (key, children) = stack.pop().ok_or(LocalConfigError::Malformed)?;
                let parent = stack.last_mut().ok_or(LocalConfigError::Malformed)?;
                parent.1.push(Entry {
                    key,
                    kind: Kind::Map {
                        children,
                        close: pos,
                    },
                });
            }
            Token::Str { span, text } => match pending.take() {
                None => pending = Some(text),
                Some(key) => {
                    let top = stack.last_mut().ok_or(LocalConfigError::Malformed)?;
                    top.1.push(Entry {
                        key,
                        kind: Kind::Leaf(span),
                    });
                }
            },
        }
    }
    if stack.len() != 1 || pending.is_some() {
        return Err(LocalConfigError::Malformed);
    }
    let (_, root) = stack.pop().ok_or(LocalConfigError::Malformed)?;
    Ok(root)
}

fn find<'a>(children: &'a [Entry], key: &str) -> Option<&'a Entry> {
    let k = key.as_bytes();
    children
        .iter()
        .find(|e| e.key == k)
        .or_else(|| children.iter().find(|e| e.key.eq_ignore_ascii_case(k)))
}

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Text of the new nodes `missing` (maps) ending in the `LaunchOptions` leaf, one line each.
fn block(missing: &[String], value: &str, indent: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = indent.to_owned();
    for key in missing {
        lines.push(format!("{cur}{}", quote(key)));
        lines.push(format!("{cur}{{"));
        cur.push('\t');
    }
    lines.push(format!("{cur}\"LaunchOptions\"\t\t{}", quote(value)));
    for _ in missing {
        cur.pop();
        lines.push(format!("{cur}}}"));
    }
    lines
}

/// Return `data` with `LaunchOptions` of `app_id` set, changing nothing else.
fn set_launch_options_text(
    data: &[u8],
    app_id: u32,
    value: &str,
) -> Result<Vec<u8>, LocalConfigError> {
    let root = parse_spans(data)?;
    let eol = if data.windows(2).any(|w| w == b"\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let app_key = app_id.to_string();
    let map_keys: Vec<&str> = STORE_PATH
        .iter()
        .copied()
        .chain(std::iter::once(app_key.as_str()))
        .collect();

    let mut children: &[Entry] = &root;
    let mut close: Option<usize> = None;
    let mut missing: Vec<String> = Vec::new();
    for (i, key) in map_keys.iter().enumerate() {
        match find(children, key) {
            Some(Entry {
                kind:
                    Kind::Map {
                        children: inner,
                        close: c,
                    },
                ..
            }) => {
                children = inner;
                close = Some(*c);
            }
            Some(_) => return Err(LocalConfigError::Malformed),
            None => {
                missing = map_keys[i..].iter().map(|k| (*k).to_owned()).collect();
                break;
            }
        }
    }
    if missing.is_empty() {
        match find(children, "LaunchOptions") {
            Some(Entry {
                kind: Kind::Leaf(span),
                ..
            }) => {
                let mut out = data[..span.start].to_vec();
                out.extend_from_slice(quote(value).as_bytes());
                out.extend_from_slice(&data[span.end..]);
                return Ok(out);
            }
            Some(_) => return Err(LocalConfigError::Malformed),
            None => {}
        }
    }

    let mut out;
    match close {
        None => {
            out = data.to_vec();
            if !out.is_empty() && out.last() != Some(&b'\n') {
                out.extend_from_slice(eol.as_bytes());
            }
            for line in block(&missing, value, "") {
                out.extend_from_slice(line.as_bytes());
                out.extend_from_slice(eol.as_bytes());
            }
        }
        Some(close) => {
            let line_start = data[..close]
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |p| p + 1);
            let lead: String = String::from_utf8_lossy(&data[line_start..close])
                .chars()
                .take_while(|c| matches!(c, ' ' | '\t'))
                .collect();
            let lines = block(&missing, value, &format!("{lead}\t"));
            if data[line_start..close]
                .iter()
                .all(|b| matches!(b, b' ' | b'\t'))
            {
                out = data[..line_start].to_vec();
                for line in &lines {
                    out.extend_from_slice(line.as_bytes());
                    out.extend_from_slice(eol.as_bytes());
                }
                out.extend_from_slice(&data[line_start..]);
            } else {
                out = data[..close].to_vec();
                out.extend_from_slice(eol.as_bytes());
                out.extend_from_slice(lines.join(eol).as_bytes());
                out.extend_from_slice(eol.as_bytes());
                out.extend_from_slice(lead.as_bytes());
                out.extend_from_slice(&data[close..]);
            }
        }
    }
    Ok(out)
}
