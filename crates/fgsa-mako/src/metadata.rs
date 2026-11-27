//! `profile-metadata.json`: the sidecar MAKO Decky and this tool share.
//!
//! Format: `{"profiles": {"<name>": {"captured_processes": [...],
//! "display_name": "...", "kind": "game|default|process|manual",
//! "steam_app_id": "292030"}}, "version": 1}`, written with sorted keys and a
//! 2-space indent. Unknown fields (at the top level and per profile) survive a
//! read/write round trip.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fgsa_core::fsx::{self, FsError};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// File name inside the MAKO config directory.
pub const METADATA_FILE: &str = "profile-metadata.json";
/// Supported `version` of the file.
pub const METADATA_VERSION: u64 = 1;

/// Errors reading or writing the metadata file.
#[derive(Debug, thiserror::Error)]
pub enum MetadataError {
    /// Reading the file failed.
    #[error("cannot read {path}: {source}")]
    Read {
        /// File that could not be read.
        path: PathBuf,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The file is not valid metadata JSON.
    #[error("invalid {path}: {source}")]
    Parse {
        /// File that failed to parse.
        path: PathBuf,
        /// Parser error.
        source: serde_json::Error,
    },
    /// The file declares a `version` this tool does not understand.
    #[error("unsupported profile-metadata version {found} in {path}")]
    UnsupportedVersion {
        /// File with the unknown version.
        path: PathBuf,
        /// The version found.
        found: String,
    },
    /// Writing the file failed.
    #[error(transparent)]
    Write(#[from] FsError),
    /// Serialising failed (cannot happen for well-formed data).
    #[error("cannot serialise metadata: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Kind of a profile as recorded in the sidecar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileKind {
    /// A per-game profile created by this tool or Decky.
    Game,
    /// The default profile (`mako`).
    Default,
    /// A profile matched by process name, not tied to a game.
    Process,
    /// A profile without any match.
    Manual,
    /// Any other value, kept verbatim.
    Other(String),
}

impl ProfileKind {
    /// The JSON spelling.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Game => "game",
            Self::Default => "default",
            Self::Process => "process",
            Self::Manual => "manual",
            Self::Other(s) => s,
        }
    }
}

impl Serialize for ProfileKind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ProfileKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Ok(match text.as_str() {
            "game" => Self::Game,
            "default" => Self::Default,
            "process" => Self::Process,
            "manual" => Self::Manual,
            _ => Self::Other(text),
        })
    }
}

/// Accepts a string or an integer (older writers used numbers) as a string.
fn string_or_int<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Option::<Value>::deserialize(d)? {
        Some(Value::String(s)) => Some(s),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    })
}

/// One profile's sidecar entry.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileMeta {
    /// Process names detected automatically; anything else in `active_in` is a user alias.
    #[serde(default)]
    pub captured_processes: Vec<String>,
    /// Name shown in the UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Profile kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ProfileKind>,
    /// Steam app id (as a string); `null` for anything that is not a Steam game.
    #[serde(default, deserialize_with = "string_or_int")]
    pub steam_app_id: Option<String>,
    /// Opaque key of a non-Steam (Heroic/Lutris) game. MAKO's tools ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fgsa_game_key: Option<String>,
    /// Fields this tool does not know; preserved verbatim.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The whole sidecar file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Metadata {
    /// Entries by profile name.
    pub profiles: BTreeMap<String, ProfileMeta>,
    /// Top-level fields other than `version` and `profiles`; preserved verbatim.
    pub extra: Map<String, Value>,
}

#[derive(Deserialize)]
struct RawMetadata {
    #[serde(default)]
    version: Option<Value>,
    #[serde(default)]
    profiles: Option<Value>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// Rebuilds `value` with all object keys sorted (independent of serde_json features).
fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().map(|(k, v)| (k, sorted(v))).collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

impl Metadata {
    /// Parses metadata JSON text. `path` is only used in error values.
    pub fn parse(text: &str, path: &Path) -> Result<Self, MetadataError> {
        let parse_err = |source| MetadataError::Parse {
            path: path.to_path_buf(),
            source,
        };
        let raw: RawMetadata = serde_json::from_str(text).map_err(parse_err)?;
        if let Some(version) = &raw.version
            && version.as_u64() != Some(METADATA_VERSION)
        {
            return Err(MetadataError::UnsupportedVersion {
                path: path.to_path_buf(),
                found: version.to_string(),
            });
        }
        let mut profiles = BTreeMap::new();
        if let Some(Value::Object(map)) = raw.profiles {
            for (name, entry) in map {
                // Entries that are not objects are dropped, like the Python reader did.
                if entry.is_object() {
                    profiles.insert(name, serde_json::from_value(entry).map_err(parse_err)?);
                }
            }
        }
        Ok(Self {
            profiles,
            extra: raw.extra,
        })
    }

    /// Reads the file; a missing file yields empty metadata.
    pub fn read(path: &Path) -> Result<Self, MetadataError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text, path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(MetadataError::Read {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    /// Serialises to the on-disk text: sorted keys, 2-space indent, trailing newline.
    pub fn to_json(&self) -> Result<String, MetadataError> {
        let mut root = self.extra.clone();
        root.insert("version".into(), Value::from(METADATA_VERSION));
        root.insert("profiles".into(), serde_json::to_value(&self.profiles)?);
        let mut text = serde_json::to_string_pretty(&sorted(Value::Object(root)))?;
        text.push('\n');
        Ok(text)
    }

    /// Writes the file through [`fsx`] (backup, then atomic replace).
    pub fn write(&self, path: &Path) -> Result<(), MetadataError> {
        fsx::write_with_backup(path, self.to_json()?.as_bytes())?;
        Ok(())
    }
}
