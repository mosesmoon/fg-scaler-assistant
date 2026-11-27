//! On-disk component store: `<root>/<key>-<version>/` plus a record file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::extract::{ExtractError, extract};
use crate::fetch::{FetchError, Opener, download_with, sha256_file};
use crate::manifest::{ArchiveKind, Asset, ComponentEntry};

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
    /// Two assets of one component would write the same relative path.
    #[error("assets write the same path: {0}")]
    PathCollision(String),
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

/// The record as stored on disk: [`ComponentRecord`] plus the optional asset-name list
/// (absent in old records and in records written by other modules).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    record: ComponentRecord,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    assets: Vec<String>,
}

impl std::ops::Deref for Stored {
    type Target = ComponentRecord;
    fn deref(&self) -> &ComponentRecord {
        &self.record
    }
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

/// Relative paths an asset is known to produce before extraction.
fn known_paths(asset: &Asset) -> Vec<String> {
    if asset.archive == ArchiveKind::None {
        vec![asset.name.clone()]
    } else {
        asset.members.clone()
    }
}

/// Whether the record already covers `asset`.
fn asset_present(record: &Stored, asset: &Asset) -> bool {
    if asset.archive != ArchiveKind::None && asset.members.is_empty() {
        record.assets.contains(&asset.name)
    } else {
        known_paths(asset)
            .iter()
            .all(|p| record.files.contains_key(p))
    }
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

    fn record(&self, key: &str, version: &str) -> Option<Stored> {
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

    /// Whether every asset in `assets` is installed in the folder of `key`-`version`: each
    /// asset's files (the asset name for `none`, the `members` otherwise) are in the record
    /// and on disk; an archive without `members` needs its name in the record's `assets`.
    pub fn ready_assets(&self, key: &str, version: &str, assets: &[&Asset]) -> bool {
        let Some(record) = self.record(key, version) else {
            return false;
        };
        record.key == key
            && record.version == version
            && assets.iter().all(|a| asset_present(&record, a))
            && {
                let base = self.folder(key, version);
                assets
                    .iter()
                    .flat_map(|a| known_paths(a))
                    .all(|n| base.join(n).is_file())
            }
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
        check_names(key, &component.version)?;
        if self.ready(key, &component.version, &asset.members) {
            return Ok(self.folder(key, &component.version));
        }
        self.install_inner(key, component, &[asset], opener, progress, false)
    }

    /// Install several assets of one component into one folder. Every asset is downloaded
    /// and verified; the folder is built in staging and renamed into place atomically. An
    /// existing folder that already covers all assets is returned as is; an incomplete one
    /// keeps its verified files and gains the missing assets. Two assets writing the same
    /// path are rejected before any download.
    pub fn install_all(
        &self,
        key: &str,
        component: &ComponentEntry,
        assets: &[&Asset],
        opener: &dyn Opener,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PathBuf, StoreError> {
        check_names(key, &component.version)?;
        self.install_inner(key, component, assets, opener, progress, true)
    }

    fn install_inner(
        &self,
        key: &str,
        component: &ComponentEntry,
        assets: &[&Asset],
        opener: &dyn Opener,
        progress: &mut dyn FnMut(u64, u64),
        carry: bool,
    ) -> Result<PathBuf, StoreError> {
        let version = component.version.as_str();
        let base = self.folder(key, version);
        let mut seen = BTreeSet::new();
        for asset in assets {
            for path in known_paths(asset) {
                if !seen.insert(path.clone()) {
                    return Err(StoreError::PathCollision(path));
                }
            }
        }
        let old = if carry {
            self.record(key, version)
        } else {
            None
        }
        .filter(|r| r.key == key && r.version == version);
        let missing: Vec<&Asset> = assets
            .iter()
            .copied()
            .filter(|a| {
                let have = old.as_ref().is_some_and(|r| asset_present(r, a));
                !(have && self.ready_assets(key, version, &[a]))
            })
            .collect();
        if carry && missing.is_empty() {
            return Ok(base);
        }
        fs::create_dir_all(&self.root)?;
        let tag = format!(
            "{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let staging = self.root.join(format!(".staging-{tag}"));
        fs::create_dir_all(&staging)?;
        let _cleanup = RemoveOnDrop(staging.clone());
        let files_dir = staging.join("files");
        fs::create_dir_all(&files_dir)?;

        let total: u64 = missing.iter().map(|a| a.size).sum();
        let mut done_before = 0u64;
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        let mut names: Vec<String> = Vec::new();
        for (index, asset) in missing.iter().enumerate() {
            let archive = download_with(
                opener,
                &asset.url,
                &staging,
                asset.size,
                &asset.sha256,
                &mut |done, _| progress(done_before + done, total),
            )?;
            done_before += asset.size;
            let part = staging.join(format!("part-{index}"));
            fs::create_dir_all(&part)?;
            extract(asset.archive, &archive, &part, &asset.members, &asset.name)?;
            let produced = if asset.archive == ArchiveKind::None || !asset.members.is_empty() {
                known_paths(asset)
            } else {
                let mut all = Vec::new();
                walk(&part, &part, &mut all)?;
                all
            };
            for name in produced {
                let from = part.join(&name);
                if !from.is_file() {
                    return Err(ExtractError::MissingMember(name).into());
                }
                let to = files_dir.join(&name);
                if to.exists() {
                    return Err(StoreError::PathCollision(name));
                }
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?;
                }
                files.insert(name.clone(), sha256_file(&from)?);
                fs::rename(from, to)?;
            }
            names.push(asset.name.clone());
        }
        let mut url = missing.first().map(|a| a.url.clone()).unwrap_or_default();
        if let Some(old) = &old {
            // Carry over what the record vouches for and the new assets did not replace.
            for (name, hash) in &old.files {
                if files.contains_key(name) {
                    continue;
                }
                let from = base.join(name);
                if from.is_file() && sha256_file(&from).is_ok_and(|h| h == *hash) {
                    let to = files_dir.join(name);
                    if let Some(parent) = to.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::copy(&from, &to)?;
                    files.insert(name.clone(), hash.clone());
                }
            }
            for name in &old.assets {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
            if url.is_empty() {
                url = old.url.clone();
            }
        }
        names.sort();
        let record = Stored {
            record: ComponentRecord {
                key: key.to_string(),
                version: version.to_string(),
                url,
                files,
            },
            assets: names,
        };
        fs::write(
            files_dir.join(RECORD_FILE),
            serde_json::to_string_pretty(&record)? + "\n",
        )?;
        if base.exists() {
            let aside = self.root.join(format!(".staging-{tag}-old"));
            fs::rename(&base, &aside)?;
            let _old_cleanup = RemoveOnDrop(aside.clone());
            if let Err(e) = fs::rename(&files_dir, &base) {
                let _ = fs::rename(&aside, &base);
                return Err(e.into());
            }
        } else {
            fs::rename(&files_dir, &base)?;
        }
        Ok(base)
    }
}

fn check_names(key: &str, version: &str) -> Result<(), StoreError> {
    if !valid_name(key) {
        return Err(StoreError::InvalidName(key.to_string()));
    }
    if !valid_name(version) {
        return Err(StoreError::InvalidName(version.to_string()));
    }
    Ok(())
}
