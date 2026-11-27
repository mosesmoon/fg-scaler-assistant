//! On-disk component store: `<root>/<key>-<version>/` plus a record file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::extract::{ExtractError, extract};
use crate::fetch::{FetchError, Opener, download_with, sha256_file};
use crate::manifest::{Asset, ComponentEntry};

/// Name of the record file inside a component folder.
pub const RECORD_FILE: &str = ".fgsa-component.json";

/// Errors from store operations.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Local I/O failure.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Download or verification failure.
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// Extraction failure.
    #[error(transparent)]
    Extract(#[from] ExtractError),
    /// The record file could not be encoded.
    #[error("record error: {0}")]
    Record(#[from] serde_json::Error),
    /// A key or version is not usable as a folder name.
    #[error("invalid component name: {0}")]
    InvalidName(String),
}

/// The record stored in each component folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentRecord {
    /// Component key.
    pub key: String,
    /// Installed version.
    pub version: String,
    /// URL it was downloaded from.
    pub url: String,
    /// Relative file path to SHA-256.
    pub files: BTreeMap<String, String>,
}

/// A component store rooted at a directory.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', '\0'])
}

fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(base, &path, out)?;
        } else if kind.is_file()
            && let Ok(rel) = path.strip_prefix(base)
        {
            out.push(
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
            );
        }
    }
    Ok(())
}

impl Store {
    /// A store rooted at `root` (created on first install).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The store root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Folder of a component version.
    pub fn folder(&self, key: &str, version: &str) -> PathBuf {
        self.root.join(format!("{key}-{version}"))
    }

    /// Path of a member inside a component folder.
    pub fn path(&self, key: &str, version: &str, member: &str) -> PathBuf {
        self.folder(key, version).join(member)
    }

    fn record(&self, key: &str, version: &str) -> Option<ComponentRecord> {
        let text = fs::read_to_string(self.folder(key, version).join(RECORD_FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Whether the component is fully installed: the record's file set equals
    /// `members` (any non-empty set when `members` is empty) and all files exist.
    pub fn ready(&self, key: &str, version: &str, members: &[String]) -> bool {
        let Some(record) = self.record(key, version) else {
            return false;
        };
        if record.key != key || record.version != version {
            return false;
        }
        let names: BTreeSet<&str> = record.files.keys().map(String::as_str).collect();
        let wanted: BTreeSet<&str> = members.iter().map(String::as_str).collect();
        let set_ok = if members.is_empty() {
            !names.is_empty()
        } else {
            names == wanted
        };
        let base = self.folder(key, version);
        set_ok && names.iter().all(|n| base.join(n).is_file())
    }

    /// Installed versions of `key`, sorted (read from the record files).
    pub fn installed_versions(&self, key: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut versions: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                let text = fs::read_to_string(e.path().join(RECORD_FILE)).ok()?;
                let record: ComponentRecord = serde_json::from_str(&text).ok()?;
                (record.key == key).then_some(record.version)
            })
            .collect();
        versions.sort();
        versions
    }

    /// Folders of versions not in `keep` (`(key, version)` pairs), sorted.
    pub fn stale_folders(&self, keep: &[(&str, &str)]) -> Vec<PathBuf> {
        let keep: BTreeSet<String> = keep.iter().map(|(k, v)| format!("{k}-{v}")).collect();
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut stale: Vec<PathBuf> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                !name.starts_with('.') && !keep.contains(&name)
            })
            .map(|e| e.path())
            .collect();
        stale.sort();
        stale
    }

    /// Delete a component version folder (no error when absent).
    pub fn remove(&self, key: &str, version: &str) -> std::io::Result<()> {
        let base = self.folder(key, version);
        if base.exists() {
            fs::remove_dir_all(base)?;
        }
        Ok(())
    }

    /// Download, verify, extract and atomically install `asset` of `component`.
    /// Returns the component folder; nothing is left half-done on failure.
    pub fn install(
        &self,
        key: &str,
        component: &ComponentEntry,
        asset: &Asset,
        opener: &dyn Opener,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PathBuf, StoreError> {
        if !valid_name(key) {
            return Err(StoreError::InvalidName(key.to_string()));
        }
        if !valid_name(&component.version) {
            return Err(StoreError::InvalidName(component.version.clone()));
        }
        let base = self.folder(key, &component.version);
        if self.ready(key, &component.version, &asset.members) {
            return Ok(base);
        }
        fs::create_dir_all(&self.root)?;
        let staging = self.root.join(format!(
            ".staging-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&staging)?;
        let _cleanup = RemoveOnDrop(staging.clone());

        let archive = download_with(
            opener,
            &asset.url,
            &staging,
            asset.size,
            &asset.sha256,
            progress,
        )?;
        let files_dir = staging.join("files");
        fs::create_dir_all(&files_dir)?;
        extract(
            asset.archive,
            &archive,
            &files_dir,
            &asset.members,
            &asset.name,
        )?;

        let mut names = if asset.members.is_empty() {
            let mut all = Vec::new();
            walk(&files_dir, &files_dir, &mut all)?;
            all
        } else {
            asset.members.clone()
        };
        names.sort();
        let mut files = BTreeMap::new();
        for name in names {
            let path = files_dir.join(&name);
            if !path.is_file() {
                return Err(ExtractError::MissingMember(name).into());
            }
            files.insert(name, sha256_file(&path)?);
        }
        let record = ComponentRecord {
            key: key.to_string(),
            version: component.version.clone(),
            url: asset.url.clone(),
            files,
        };
        fs::write(
            files_dir.join(RECORD_FILE),
            serde_json::to_string_pretty(&record)? + "\n",
        )?;
        if base.exists() {
            fs::remove_dir_all(&base)?;
        }
        fs::rename(&files_dir, &base)?;
        Ok(base)
    }
}
