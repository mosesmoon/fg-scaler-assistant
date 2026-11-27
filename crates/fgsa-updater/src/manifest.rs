//! Remote version manifest and game compatibility database.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;

/// Highest schema version this build understands.
pub const SUPPORTED_SCHEMA: u32 = 1;

/// Errors from parsing or validating a manifest or compatibility database.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    /// The text is not valid JSON of the expected shape.
    #[error("invalid JSON: {0}")]
    Parse(#[from] serde_json::Error),
    /// The document uses a newer schema than this build supports.
    #[error("unsupported schema {0}")]
    UnsupportedSchema(u32),
    /// An asset checksum is not 64 hex characters.
    #[error("invalid sha256 for {component}/{asset}")]
    InvalidSha256 {
        /// Component key.
        component: String,
        /// Asset name.
        asset: String,
    },
    /// An asset size is zero.
    #[error("invalid size for {component}/{asset}")]
    InvalidSize {
        /// Component key.
        component: String,
        /// Asset name.
        asset: String,
    },
    /// An asset URL is not https.
    #[error("non-https url for {component}/{asset}")]
    InsecureUrl {
        /// Component key.
        component: String,
        /// Asset name.
        asset: String,
    },
    /// Two assets of one component share a name.
    #[error("duplicate asset {asset} in {component}")]
    DuplicateAsset {
        /// Component key.
        component: String,
        /// Asset name.
        asset: String,
    },
}

/// Archive format of an asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
pub enum ArchiveKind {
    /// 7-Zip archive (external tool).
    #[serde(rename = "7z")]
    SevenZ,
    /// Zip archive.
    #[serde(rename = "zip")]
    Zip,
    /// Gzip-compressed tar.
    #[serde(rename = "tar.gz")]
    TarGz,
    /// Xz-compressed tar.
    #[serde(rename = "tar.xz")]
    TarXz,
    /// A plain file, not an archive.
    #[serde(rename = "none")]
    None,
}

/// One downloadable file of a component.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct Asset {
    /// File name.
    pub name: String,
    /// Download URL (https).
    pub url: String,
    /// Hex SHA-256 of the download.
    pub sha256: String,
    /// Size in bytes.
    pub size: u64,
    /// Archive format.
    pub archive: ArchiveKind,
    /// Files to keep; empty means everything.
    #[serde(default)]
    pub members: Vec<String>,
    /// Selection conditions (e.g. `gpu_pack`), when the asset is conditional.
    #[serde(default)]
    pub when: Option<BTreeMap<String, String>>,
}

/// A component entry of the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct ComponentEntry {
    /// Version string.
    pub version: String,
    /// Supported-version note.
    #[serde(default)]
    pub supported: Option<String>,
    /// Free-form notes.
    #[serde(default)]
    pub notes: Option<String>,
    /// Whether the component is experimental.
    #[serde(default)]
    pub experimental: bool,
    /// Downloadable assets.
    pub assets: Vec<Asset>,
}

/// The remote version manifest.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct Manifest {
    /// Schema version.
    pub schema: u32,
    /// Generation date, `YYYY-MM-DD`.
    #[serde(default)]
    pub generated: String,
    /// Components by key.
    pub components: BTreeMap<String, ComponentEntry>,
}

/// Per-game compatibility data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct GameCompat {
    /// Proxy DLL name OptiScaler should use.
    #[serde(default)]
    pub optiscaler_name: Option<String>,
    /// Backend ids to hide for this game.
    #[serde(default)]
    pub hide: Vec<String>,
    /// Translation key of a note.
    #[serde(default)]
    pub notes_key: Option<String>,
}

/// The compatibility database.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct CompatDb {
    /// Schema version.
    pub schema: u32,
    /// Games by Steam appid or normalised title.
    #[serde(default)]
    pub games: BTreeMap<String, GameCompat>,
}

/// Lower-case a title and keep only alphanumerics, for lookup.
pub fn normalize_title(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

impl CompatDb {
    /// Find a game by Steam appid first, then by normalised title.
    pub fn lookup(&self, appid: Option<&str>, title: &str) -> Option<&GameCompat> {
        if let Some(found) = appid.and_then(|a| self.games.get(a)) {
            return Some(found);
        }
        let wanted = normalize_title(title);
        if wanted.is_empty() {
            return None;
        }
        self.games
            .iter()
            .find(|(key, _)| normalize_title(key) == wanted)
            .map(|(_, game)| game)
    }

    /// Parse compatibility JSON.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        check_schema(text)?;
        Ok(serde_json::from_str(text)?)
    }
}

#[derive(Deserialize)]
struct Header {
    schema: u32,
}

fn check_schema(text: &str) -> Result<(), ManifestError> {
    let header: Header = serde_json::from_str(text)?;
    if header.schema > SUPPORTED_SCHEMA {
        return Err(ManifestError::UnsupportedSchema(header.schema));
    }
    Ok(())
}

impl Manifest {
    /// Parse and validate manifest JSON.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        check_schema(text)?;
        let manifest: Manifest = serde_json::from_str(text)?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Check checksums, sizes, URLs and asset-name uniqueness.
    pub fn validate(&self) -> Result<(), ManifestError> {
        for (key, entry) in &self.components {
            let mut seen = BTreeSet::new();
            for asset in &entry.assets {
                let component = key.clone();
                let name = asset.name.clone();
                if asset.sha256.len() != 64 || !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(ManifestError::InvalidSha256 {
                        component,
                        asset: name,
                    });
                }
                if asset.size == 0 {
                    return Err(ManifestError::InvalidSize {
                        component,
                        asset: name,
                    });
                }
                if !asset.url.to_ascii_lowercase().starts_with("https://") {
                    return Err(ManifestError::InsecureUrl {
                        component,
                        asset: name,
                    });
                }
                if !seen.insert(asset.name.as_str()) {
                    return Err(ManifestError::DuplicateAsset {
                        component,
                        asset: name,
                    });
                }
            }
        }
        Ok(())
    }
}

/// A document that can be loaded with [`load_with_fallback`].
pub trait Document: DeserializeOwned + Sized {
    /// Parse and validate the text.
    fn parse_document(text: &str) -> Result<Self, ManifestError>;
}

impl Document for Manifest {
    fn parse_document(text: &str) -> Result<Self, ManifestError> {
        Self::parse(text)
    }
}

impl Document for CompatDb {
    fn parse_document(text: &str) -> Result<Self, ManifestError> {
        Self::parse(text)
    }
}

/// Where a loaded document came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Freshly fetched.
    Remote,
    /// The on-disk cache of an earlier fetch.
    Cache,
    /// The copy bundled into the binary.
    Bundled,
}

/// A loaded document and its origin.
#[derive(Debug)]
pub struct Loaded<T> {
    /// The document.
    pub value: T,
    /// Which source supplied it.
    pub source: Source,
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Load a document: fresh fetch if it validates (and is then cached), else the
/// cache, else the bundled copy. Fails only when the bundled copy is invalid.
pub fn load_with_fallback<T: Document, E: std::fmt::Display>(
    fetch: impl FnOnce() -> Result<String, E>,
    cache_path: &Path,
    bundled: &str,
) -> Result<Loaded<T>, ManifestError> {
    match fetch() {
        Ok(text) => match T::parse_document(&text) {
            Ok(value) => {
                if let Err(error) = write_atomic(cache_path, &text) {
                    log::warn!("cannot cache {}: {error}", cache_path.display());
                }
                return Ok(Loaded {
                    value,
                    source: Source::Remote,
                });
            }
            Err(error) => log::warn!("fetched document rejected: {error}"),
        },
        Err(error) => log::debug!("fetch failed: {error}"),
    }
    if let Ok(text) = fs::read_to_string(cache_path) {
        match T::parse_document(&text) {
            Ok(value) => {
                return Ok(Loaded {
                    value,
                    source: Source::Cache,
                });
            }
            Err(error) => log::warn!("cached document rejected: {error}"),
        }
    }
    Ok(Loaded {
        value: T::parse_document(bundled)?,
        source: Source::Bundled,
    })
}
