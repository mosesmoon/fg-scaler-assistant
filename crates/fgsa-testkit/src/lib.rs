//! Shared test fixtures: fake game installations written to disk.
//!
//! Everything here is test support code. Helpers panic with a message naming the path when the
//! file system refuses, because a failing fixture should stop the test at once. No "DLL" or
//! "EXE" contains real code: they are a few bytes carrying the markers the tools look for.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub mod helixsr;
pub mod launchers;
pub mod pe;
pub mod steam;

/// A temporary directory that is removed when dropped.
#[derive(Debug)]
pub struct TestDir {
    inner: tempfile::TempDir,
}

impl TestDir {
    /// Creates a fresh empty temporary directory.
    pub fn new() -> Self {
        Self {
            inner: tempfile::tempdir().unwrap(),
        }
    }

    /// The directory path.
    pub fn path(&self) -> &Path {
        self.inner.path()
    }

    /// `path()` joined with a relative path.
    pub fn join(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.inner.path().join(relative)
    }
}

impl Default for TestDir {
    fn default() -> Self {
        Self::new()
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

/// Writes `contents` to `path`, creating missing parent directories.
pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

/// Creates a directory (and parents).
pub fn mkdir(path: impl AsRef<Path>) {
    fs::create_dir_all(path).unwrap();
}

/// A fake DLL: `MZ` followed by every marker, each preceded by a space
/// (`fake_dll(&["ffxCreateContext", "game"])` is `MZ ffxCreateContext game`).
pub fn fake_dll(markers: &[&str]) -> Vec<u8> {
    let mut bytes = b"MZ".to_vec();
    for marker in markers {
        bytes.push(b' ');
        bytes.extend_from_slice(marker.as_bytes());
    }
    bytes
}

/// Marker stored for a directory by [`snapshot`].
pub const SNAPSHOT_DIR: &str = "<dir>";
/// Prefix of the marker stored for a symlink by [`snapshot`] (followed by the link target).
pub const SNAPSHOT_SYMLINK: &str = "<symlink> ";

/// Relative path -> SHA-256 (hex) of every file under `root`, `"<dir>"` for directories and
/// `"<symlink> <target>"` for symlinks (never followed). Permissions and timestamps are ignored,
/// so two trees with equal content compare equal.
pub fn snapshot(root: impl AsRef<Path>) -> BTreeMap<PathBuf, String> {
    let root = root.as_ref();
    let mut result = BTreeMap::new();
    walk(root, root, &mut result);
    result
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let relative = path.strip_prefix(root).unwrap().to_path_buf();
        let kind = fs::symlink_metadata(&path).unwrap().file_type();
        if kind.is_symlink() {
            let target = fs::read_link(&path).unwrap();
            out.insert(
                relative,
                format!("{SNAPSHOT_SYMLINK}{}", target.to_string_lossy()),
            );
        } else if kind.is_dir() {
            out.insert(relative, SNAPSHOT_DIR.to_string());
            walk(root, &path, out);
        } else {
            out.insert(relative, sha256_file(&path));
        }
    }
}

/// SHA-256 (hex) of a file's content.
pub fn sha256_file(path: impl AsRef<Path>) -> String {
    hex::encode(Sha256::digest(fs::read(path).unwrap()))
}
