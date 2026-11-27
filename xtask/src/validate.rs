//! Validation of the bundled `manifest/manifest.json` and `manifest/compat.json`.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use fgsa_updater::manifest::{CompatDb, Manifest, normalize_title};

/// Failure of `validate-manifest`.
#[derive(Debug)]
pub enum ValidateError {
    /// The workspace root could not be located from the xtask crate directory.
    NoWorkspaceRoot,
    /// A manifest file could not be read.
    Read {
        /// File that failed.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The remote version manifest is invalid.
    Manifest {
        /// File that failed.
        path: PathBuf,
        /// Parser or validator message.
        message: String,
    },
    /// The compatibility database is invalid.
    Compat {
        /// File that failed.
        path: PathBuf,
        /// Parser message.
        message: String,
    },
    /// A compatibility entry breaks the key or value rules.
    Entry {
        /// Offending key.
        key: String,
        /// What is wrong with it.
        reason: &'static str,
    },
}

impl fmt::Display for ValidateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWorkspaceRoot => write!(f, "cannot locate the workspace root"),
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Self::Manifest { path, message } => {
                write!(f, "invalid manifest {}: {message}", path.display())
            }
            Self::Compat { path, message } => {
                write!(
                    f,
                    "invalid compatibility database {}: {message}",
                    path.display()
                )
            }
            Self::Entry { key, reason } => write!(f, "compat entry {key:?}: {reason}"),
        }
    }
}

impl std::error::Error for ValidateError {}

/// One printed line of the summary: a component and its asset count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentLine {
    /// Component key.
    pub key: String,
    /// Version string.
    pub version: String,
    /// Number of assets.
    pub asset_count: usize,
}

/// Directory holding the manifest files, `<workspace root>/manifest`.
pub fn manifest_dir() -> Result<PathBuf, ValidateError> {
    let xtask_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = xtask_dir.parent().ok_or(ValidateError::NoWorkspaceRoot)?;
    Ok(root.join("manifest"))
}

fn read(path: &Path) -> Result<String, ValidateError> {
    fs::read_to_string(path).map_err(|source| ValidateError::Read {
        path: path.to_path_buf(),
        source,
    })
}

/// Load and check both files under `dir`, returning one line per component.
pub fn check_dir(dir: &Path) -> Result<Vec<ComponentLine>, ValidateError> {
    let manifest_path = dir.join("manifest.json");
    let manifest_text = read(&manifest_path)?;
    let manifest = Manifest::parse(&manifest_text).map_err(|error| ValidateError::Manifest {
        path: manifest_path.clone(),
        message: error.to_string(),
    })?;

    let compat_path = dir.join("compat.json");
    let compat_text = read(&compat_path)?;
    let compat = CompatDb::parse(&compat_text).map_err(|error| ValidateError::Compat {
        path: compat_path.clone(),
        message: error.to_string(),
    })?;
    check_compat(&compat)?;

    Ok(manifest
        .components
        .iter()
        .map(|(key, entry)| ComponentLine {
            key: key.clone(),
            version: entry.version.clone(),
            asset_count: entry.assets.len(),
        })
        .collect())
}

/// Check the compatibility keys and values that the parser does not check.
pub fn check_compat(db: &CompatDb) -> Result<(), ValidateError> {
    let mut seen = std::collections::BTreeSet::new();
    for (key, game) in &db.games {
        let digits = !key.is_empty() && key.chars().all(|c| c.is_ascii_digit());
        if !digits && normalize_title(key) != *key {
            return Err(ValidateError::Entry {
                key: key.clone(),
                reason: "key is neither a Steam appid nor a normalised title",
            });
        }
        if !seen.insert(normalize_title(key)) {
            return Err(ValidateError::Entry {
                key: key.clone(),
                reason: "two keys normalise to the same title",
            });
        }
        if let Some(name) = &game.optiscaler_name
            && !(name.ends_with(".dll") || name.ends_with(".asi"))
        {
            return Err(ValidateError::Entry {
                key: key.clone(),
                reason: "optiscaler_name must end in .dll or .asi",
            });
        }
    }
    Ok(())
}

/// Run `validate-manifest` against the workspace's `manifest/` directory and print the summary.
pub fn run() -> Result<(), ValidateError> {
    let dir = manifest_dir()?;
    for line in check_dir(&dir)? {
        println!("{} {} {}", line.key, line.version, line.asset_count);
    }
    Ok(())
}
