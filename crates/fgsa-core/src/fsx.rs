//! Safe file operations: atomic writes, backups, verified copies.

use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Suffix of temporary files created next to their target.
pub const TEMP_SUFFIX: &str = ".fgsa.tmp";
/// Suffix of the single backup kept per file.
pub const BACKUP_SUFFIX: &str = ".fgsa.bak";

/// Errors from file operations.
#[derive(Debug, thiserror::Error)]
pub enum FsError {
    /// An I/O operation failed on `path`.
    #[error("i/o error on {path}: {source}")]
    Io {
        /// File the operation was working on.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// A copy's size or SHA-256 differs from the source.
    #[error("copy of {path} does not match its source")]
    CopyMismatch {
        /// Destination file.
        path: PathBuf,
    },
}

/// Error of [`write_validated`]: either a file error or the validator's own error.
#[derive(Debug, thiserror::Error)]
pub enum ValidatedWriteError<E> {
    /// A file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// The validator rejected the written file (previous content was restored).
    #[error("validation failed")]
    Invalid(E),
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> FsError + '_ {
    move |source| FsError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

/// Path of the backup file for `path`.
pub fn backup_path(path: &Path) -> PathBuf {
    sibling(path, BACKUP_SUFFIX)
}

fn ensure_parent(path: &Path) -> Result<(), FsError> {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => fs::create_dir_all(p).map_err(io_err(p)),
        _ => Ok(()),
    }
}

/// Removes the wrapped path on drop unless disarmed.
struct TempGuard<'a> {
    path: &'a Path,
    armed: bool,
}

impl Drop for TempGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(self.path);
        }
    }
}

/// Writes `bytes` to a sibling temp file, fsyncs, and renames it over `path`.
/// Keeps the target's permission bits and creates parent directories.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), FsError> {
    ensure_parent(path)?;
    let tmp = sibling(path, TEMP_SUFFIX);
    let mut guard = TempGuard {
        path: &tmp,
        armed: true,
    };
    let perms = fs::metadata(path).ok().map(|m| m.permissions());
    let mut file = File::create(&tmp).map_err(io_err(&tmp))?;
    file.write_all(bytes).map_err(io_err(&tmp))?;
    if let Some(p) = perms {
        file.set_permissions(p).map_err(io_err(&tmp))?;
    }
    file.sync_all().map_err(io_err(&tmp))?;
    drop(file);
    fs::rename(&tmp, path).map_err(io_err(path))?;
    guard.armed = false;
    Ok(())
}

/// Copies the current file to `<name>.fgsa.bak`, replacing any older backup.
/// Returns `None` when the file does not exist.
pub fn backup(path: &Path) -> Result<Option<PathBuf>, FsError> {
    if !path.is_file() {
        return Ok(None);
    }
    let bak = backup_path(path);
    fs::copy(path, &bak).map_err(io_err(&bak))?;
    Ok(Some(bak))
}

/// Backs up the current file, then writes `bytes` atomically.
pub fn write_with_backup(path: &Path, bytes: &[u8]) -> Result<(), FsError> {
    backup(path)?;
    atomic_write(path, bytes)
}

/// Puts the `.fgsa.bak` content back atomically. Returns `false` if there is no backup.
pub fn restore_backup(path: &Path) -> Result<bool, FsError> {
    let bak = backup_path(path);
    let data = match fs::read(&bak) {
        Ok(d) => d,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_err(&bak)(e)),
    };
    atomic_write(path, &data)?;
    Ok(true)
}

/// Backs up, writes, then runs `validate` on the written file. When validation
/// fails, the previous content is restored (or the file removed if there was
/// none) and the validator's error is returned.
pub fn write_validated<E>(
    path: &Path,
    bytes: &[u8],
    validate: impl FnOnce(&Path) -> Result<(), E>,
) -> Result<(), ValidatedWriteError<E>> {
    let had_backup = backup(path)?.is_some();
    atomic_write(path, bytes)?;
    match validate(path) {
        Ok(()) => Ok(()),
        Err(e) => {
            if had_backup {
                restore_backup(path)?;
            } else {
                match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) => return Err(io_err(path)(err).into()),
                }
            }
            Err(ValidatedWriteError::Invalid(e))
        }
    }
}

/// Streaming SHA-256 of a file, as lowercase hex.
pub fn sha256_file(path: &Path) -> Result<String, FsError> {
    let mut file = File::open(path).map_err(io_err(path))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(io_err(path))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Copies `src` to `dst` through `<dst>.fgsa.tmp`, verifying size and SHA-256
/// before renaming into place. Preserves the execute bit.
pub fn copy_verified(src: &Path, dst: &Path) -> Result<(), FsError> {
    copy_verified_with_hook(src, dst, |_| {})
}

/// Like [`copy_verified`], but runs `after_copy` on the temp file before it is
/// verified. Exists so tests can simulate corruption.
pub fn copy_verified_with_hook(
    src: &Path,
    dst: &Path,
    after_copy: impl FnOnce(&Path),
) -> Result<(), FsError> {
    ensure_parent(dst)?;
    let tmp = sibling(dst, TEMP_SUFFIX);
    let mut guard = TempGuard {
        path: &tmp,
        armed: true,
    };
    fs::copy(src, &tmp).map_err(io_err(&tmp))?;
    File::open(&tmp)
        .and_then(|f| f.sync_all())
        .map_err(io_err(&tmp))?;
    after_copy(&tmp);
    let same_size = fs::metadata(&tmp).map_err(io_err(&tmp))?.len()
        == fs::metadata(src).map_err(io_err(src))?.len();
    if !same_size || sha256_file(&tmp)? != sha256_file(src)? {
        return Err(FsError::CopyMismatch {
            path: dst.to_path_buf(),
        });
    }
    fs::rename(&tmp, dst).map_err(io_err(dst))?;
    guard.armed = false;
    Ok(())
}

/// Moves `path` into `backup_dir` without overwriting anything there (a free
/// name is chosen) and returns the new location.
pub fn move_aside(path: &Path, backup_dir: &Path) -> Result<PathBuf, FsError> {
    fs::create_dir_all(backup_dir).map_err(io_err(backup_dir))?;
    let name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    let mut target = backup_dir.join(&name);
    let mut n = 1u32;
    while fs::symlink_metadata(&target).is_ok() {
        let mut candidate = name.clone();
        candidate.push(format!(".{n}"));
        target = backup_dir.join(candidate);
        n += 1;
    }
    if fs::rename(path, &target).is_err() {
        // Likely a cross-device move: copy then remove.
        fs::copy(path, &target).map_err(io_err(&target))?;
        fs::remove_file(path).map_err(io_err(path))?;
    }
    Ok(target)
}

/// Whether two files have identical content (size check, then streaming compare).
pub fn files_identical(a: &Path, b: &Path) -> Result<bool, FsError> {
    let ma = fs::metadata(a).map_err(io_err(a))?;
    let mb = fs::metadata(b).map_err(io_err(b))?;
    if ma.len() != mb.len() {
        return Ok(false);
    }
    let mut fa = File::open(a).map_err(io_err(a))?;
    let mut fb = File::open(b).map_err(io_err(b))?;
    let mut ba = vec![0u8; 64 * 1024];
    let mut bb = vec![0u8; 64 * 1024];
    loop {
        let na = read_full(&mut fa, &mut ba).map_err(io_err(a))?;
        let nb = read_full(&mut fb, &mut bb).map_err(io_err(b))?;
        if na != nb || ba[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = r.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}
