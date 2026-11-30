//! HelixSR's settings file (`helixsr.ini`), next to HelixSR's DLL in each game.
//!
//! Only the settings HelixSR's README documents are offered. Editing keeps every other line
//! (comments, sections and settings this tool does not know) exactly as it was. A setting left
//! at "default" has no line at all, so HelixSR uses its own default for it.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::LazyLock;

use fgsa_core::fsx::{self, FsError};
use regex::Regex;
use serde::Serialize;
use thiserror::Error;

/// The file's name.
pub const INI: &str = "helixsr.ini";
/// First line of a file this tool made.
pub const HEADER: &str =
    "; HelixSR settings (edited with Scaler Assistant). HelixSR reads this file next to its DLL.";
/// The form value for "no line, HelixSR's own default".
pub const DEFAULT: &str = "default";

/// What a setting's value looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// One of the listed values.
    Choice,
    /// A number from 0.0 to 1.0, written with two decimals.
    Fraction,
}

/// One setting HelixSR documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Setting {
    /// The ini section.
    pub section: &'static str,
    /// The ini key.
    pub key: &'static str,
    /// What the value looks like.
    pub kind: Kind,
    /// The allowed values of a [`Kind::Choice`] (empty for a fraction).
    pub values: &'static [&'static str],
    /// The form's initial value: no line, HelixSR's own default.
    pub default: &'static str,
    /// The first HelixSR version that reads it, when not all do.
    pub min_version: Option<[u32; 3]>,
}

/// The settings the form offers.
pub const SETTINGS: [Setting; 6] = [
    Setting {
        section: "Sharpening",
        key: "Sharpener",
        kind: Kind::Choice,
        values: &["off", "nvidia", "rcas"],
        default: DEFAULT,
        min_version: None,
    },
    Setting {
        section: "Sharpening",
        key: "Sharpness",
        kind: Kind::Fraction,
        values: &[],
        default: DEFAULT,
        min_version: None,
    },
    Setting {
        section: "Sharpening",
        key: "UseGameSlider",
        kind: Kind::Choice,
        values: &["true", "false"],
        default: DEFAULT,
        min_version: None,
    },
    Setting {
        section: "Upscaling",
        key: "Int8",
        kind: Kind::Choice,
        values: &["auto", "on", "off"],
        default: DEFAULT,
        min_version: Some([1, 9, 0]),
    },
    Setting {
        section: "Upscaling",
        key: "UpscaleFilter",
        kind: Kind::Choice,
        values: &["lanczos", "easu"],
        default: DEFAULT,
        min_version: Some([1, 9, 0]),
    },
    Setting {
        section: "Compatibility",
        key: "WaveSize",
        kind: Kind::Choice,
        values: &["64", "32"],
        default: DEFAULT,
        min_version: None,
    },
];

/// Settings only HelixSR 3.4 and newer document in `helixsr.ini` (the 3.4.1 template lists
/// them). Kept apart from [`SETTINGS`] so the table the form shows for older releases is the
/// same; [`all`] has both and every function of this module handles both.
pub const SETTINGS_34: [Setting; 2] = [
    Setting {
        section: "Upscaling",
        key: "DeepReuse",
        kind: Kind::Choice,
        values: &["exact", "1:2", "1:4"],
        default: DEFAULT,
        min_version: Some([3, 4, 0]),
    },
    Setting {
        section: "Upscaling",
        key: "NetworkResolution",
        kind: Kind::Choice,
        values: &["full", "fast"],
        default: DEFAULT,
        min_version: Some([3, 4, 0]),
    },
];

/// Every setting this module knows: [`SETTINGS`], then [`SETTINGS_34`].
pub fn all() -> impl Iterator<Item = &'static Setting> {
    SETTINGS.iter().chain(SETTINGS_34.iter())
}

/// The settings a release of this version reads (those without a minimum always).
pub fn settings_for(version: &[u32]) -> impl Iterator<Item = &'static Setting> {
    let version = version.to_vec();
    all().filter(move |s| {
        s.min_version
            .is_none_or(|min| version.as_slice() >= min.as_slice())
    })
}

/// Failures while reading or writing the file.
#[derive(Debug, Error)]
pub enum SettingsError {
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file.
        path: String,
        /// The reason.
        source: io::Error,
    },
    /// The file could not be written or removed.
    #[error(transparent)]
    Write(#[from] FsError),
    /// The file could not be removed.
    #[error("cannot remove {path}: {source}")]
    Remove {
        /// The file.
        path: String,
        /// The reason.
        source: io::Error,
    },
}

static SECTION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\s*\[([^\]]+)\]\s*$").ok());
static ENTRY: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\s*([A-Za-z0-9_]+)\s*=\s*(.*?)\s*$").ok());

fn setting_for(key: &str) -> Option<&'static Setting> {
    all().find(|s| s.key.eq_ignore_ascii_case(key))
}

fn section_of(line: &str) -> Option<String> {
    let caps = SECTION.as_ref()?.captures(line)?;
    Some(caps[1].trim().to_owned())
}

/// Every byte becomes the char of the same value, so the file round-trips unchanged.
fn decode(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn encode(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

/// The file's lines and its line ending (CRLF for a new or CRLF file, else LF).
fn read_lines(path: &Path) -> Result<(Vec<String>, &'static str), SettingsError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), "\r\n")),
        Err(source) => {
            return Err(SettingsError::Read {
                path: path.display().to_string(),
                source,
            });
        }
    };
    let text = decode(&bytes);
    let newline = if text.is_empty() || text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => lines.push(std::mem::take(&mut current)),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut current));
            }
            other => current.push(other),
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    Ok((lines, newline))
}

/// `(line index, section, key, value)` of every active `key = value` line.
fn entries(lines: &[String]) -> Vec<(usize, String, String, String)> {
    let mut found = Vec::new();
    let mut section = String::new();
    for (index, line) in lines.iter().enumerate() {
        if let Some(name) = section_of(line) {
            section = name;
            continue;
        }
        if line.trim_start().starts_with([';', '#']) {
            continue;
        }
        if let Some(caps) = ENTRY.as_ref().and_then(|re| re.captures(line)) {
            found.push((
                index,
                section.clone(),
                caps[1].to_owned(),
                caps[2].to_owned(),
            ));
        }
    }
    found
}

/// The known settings that are set in the file: `{key: value}`.
pub fn read(path: &Path) -> Result<BTreeMap<String, String>, SettingsError> {
    let (lines, _) = read_lines(path)?;
    let mut values = BTreeMap::new();
    for (_, section, key, value) in entries(&lines) {
        if let Some(setting) = setting_for(&key)
            && setting.section.eq_ignore_ascii_case(&section)
            && !value.is_empty()
        {
            values.insert(setting.key.to_owned(), value);
        }
    }
    Ok(values)
}

/// A valid value for the setting, or `None` (use HelixSR's default).
pub fn normalize(setting: &Setting, value: &str) -> Option<String> {
    let text = value.trim();
    if text.is_empty() || text.eq_ignore_ascii_case(DEFAULT) {
        return None;
    }
    match setting.kind {
        Kind::Choice => {
            let lowered = text.to_lowercase();
            setting
                .values
                .contains(&lowered.as_str())
                .then_some(lowered)
        }
        Kind::Fraction => {
            let number: f64 = text.parse().ok()?;
            let number = if number.is_nan() {
                0.0
            } else {
                number.clamp(0.0, 1.0)
            };
            Some(format!("{number:.2}"))
        }
    }
}

/// Sets the given settings (key to form value; "default", empty or invalid: back to HelixSR's
/// default, no line); other lines stay. A file this tool made that no longer sets anything is
/// removed, as no file means HelixSR's defaults.
pub fn write(path: &Path, values: &BTreeMap<String, String>) -> Result<(), SettingsError> {
    let (mut lines, newline) = read_lines(path)?;
    if lines.is_empty() {
        lines.push(HEADER.to_owned());
    }
    for setting in all() {
        let Some((_, raw)) = values
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(setting.key))
        else {
            continue;
        };
        let value = normalize(setting, raw);
        let hits: Vec<usize> = entries(&lines)
            .into_iter()
            .filter(|(_, section, key, _)| {
                key.eq_ignore_ascii_case(setting.key)
                    && section.eq_ignore_ascii_case(setting.section)
            })
            .map(|(index, ..)| index)
            .collect();
        for &index in hits.iter().skip(1).rev() {
            lines.remove(index); // a duplicate line would be ambiguous
        }
        if let Some(&first) = hits.first() {
            match value {
                None => {
                    lines.remove(first);
                }
                Some(value) => lines[first] = format!("{} = {value}", setting.key),
            }
            continue;
        }
        let Some(value) = value else {
            continue;
        };
        let header = lines.iter().position(|line| {
            section_of(line).is_some_and(|name| name.eq_ignore_ascii_case(setting.section))
        });
        match header {
            Some(header) => lines.insert(header + 1, format!("{} = {value}", setting.key)),
            None => {
                if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(format!("[{}]", setting.section));
                lines.push(format!("{} = {value}", setting.key));
            }
        }
    }
    if lines.first().is_some_and(|l| l == HEADER) && entries(&lines).is_empty() {
        if path.exists() {
            fs::remove_file(path).map_err(|source| SettingsError::Remove {
                path: path.display().to_string(),
                source,
            })?;
            // The backups only held earlier versions of a file this tool made.
            let _ = fs::remove_file(fsx::backup_path(path));
        }
        return Ok(());
    }
    let mut text = lines.join(newline);
    text.push_str(newline);
    fsx::write_with_backup(path, &encode(&text))?;
    Ok(())
}

/// True for a file this tool made that no longer sets anything.
pub fn is_empty(path: &Path) -> bool {
    match read_lines(path) {
        Ok((lines, _)) => lines.first().is_some_and(|l| l == HEADER) && entries(&lines).is_empty(),
        Err(_) => false,
    }
}
