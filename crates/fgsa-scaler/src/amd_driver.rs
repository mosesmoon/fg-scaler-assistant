//! AMD's FSR 4.1.2 Lite library (`amdxcffx64.dll`) taken out of AMD's driver installer.
//!
//! Nothing of AMD's is re-hosted: the user downloads AMD's Adrenalin installer from
//! drivers.amd.com (the caller does that with `fgsa_updater::fetch`, sending
//! [`REFERER`] and [`USER_AGENT`]; using the file means accepting AMD's EULA, [`EULA_URL`]) and
//! [`extract_lite`] cuts the one DLL out of it with the external 7-Zip that
//! `fgsa_updater::extract` wraps, then keeps it in the component store under
//! [`COMPONENT_KEY`]. AMD publishes no hash of its installer, so it is checked by size, and the
//! extracted DLL by size and by the SHA-256 the upstream document records
//! ([`DriverSpec::ADRENALIN_26_10_1`]). When a spec records no hash the result is
//! [`Extracted::Unverified`] with the computed hash: the file stays outside the store until
//! the caller has asked the user and calls [`accept_unverified`]. A component is never marked
//! ready without one of the two.
//!
//! The document's own recipe reads one ~43 MB byte range of the installer (an HTTP Range
//! request) and decodes it as raw LZMA2 with an x86 BCJ filter; this module takes the whole
//! downloaded installer and lets 7-Zip find the member instead. The installer is a 1.7 GB
//! 7-Zip self-extractor; whether 7-Zip opens the real file this way was not tried (see
//! [`crate::variants::Unverified::DriverInstallerExtraction`]).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fgsa_core::fsx::{self, FsError};
use fgsa_updater::extract::{
    ExtractError, SEVEN_ZIP_ENV, SevenZipTool, extract_7z, find_seven_zip,
};
use fgsa_updater::store::{ComponentRecord, RECORD_FILE, Store};
use thiserror::Error;

/// AMD's Adrenalin 26.10.1 WHQL installer.
pub const INSTALLER_URL: &str =
    "https://drivers.amd.com/drivers/whql-amd-software-adrenalin-edition-26.10.1-win11-c.exe";
/// The installer's size in bytes (`Content-Length`, checked 2026-11-27).
pub const INSTALLER_SIZE: u64 = 1_782_243_424;
/// The `Referer` AMD's server wants (sent by `fgsa_updater::fetch::UreqOpener` for this host).
pub const REFERER: &str = fgsa_updater::fetch::AMD_REFERER;
/// The `User-Agent` AMD's server wants (sent by `fgsa_updater::fetch::UreqOpener` for this host).
pub const USER_AGENT: &str = fgsa_updater::fetch::AMD_USER_AGENT;
/// AMD's software EULA, which using the DLL means accepting.
pub const EULA_URL: &str = "https://www.amd.com/en/legal/eula/amd-software-eula.html";
/// The DLL's name inside the installer and in the store.
pub const MEMBER: &str = "amdxcffx64.dll";
/// The DLL's size (FSR 4.1.2, FidelityFX 2.4.0.4370).
pub const DLL_SIZE: u64 = 85_684_104;
/// The DLL's SHA-256, from the upstream document (section 2.3).
pub const DLL_SHA256: &str = "c33a287f3048bf02311cae430b6a977500b94ca7b315cd7bff751e6b03e483e3";
/// Store key of the component.
pub const COMPONENT_KEY: &str = crate::variants::KEY_AMD_LITE;
/// Store version of the component made from [`DriverSpec::ADRENALIN_26_10_1`].
pub const COMPONENT_VERSION: &str = "4.1.2-adrenalin-26.10.1";

/// Where the pieces of one driver release are and what the DLL must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DriverSpec {
    /// Where the installer is downloaded from.
    pub url: &'static str,
    /// The installer's size in bytes.
    pub installer_size: u64,
    /// The DLL's file name inside the installer (found at any path) and in the store.
    pub member: &'static str,
    /// The DLL's size in bytes.
    pub dll_size: u64,
    /// The DLL's SHA-256 when known; `None` gives [`Extracted::Unverified`].
    pub dll_sha256: Option<&'static str>,
    /// The version of the component made from it.
    pub component_version: &'static str,
}

impl DriverSpec {
    /// The release the document records: Adrenalin 26.10.1, FSR 4.1.2.
    pub const ADRENALIN_26_10_1: DriverSpec = DriverSpec {
        url: INSTALLER_URL,
        installer_size: INSTALLER_SIZE,
        member: MEMBER,
        dll_size: DLL_SIZE,
        dll_sha256: Some(DLL_SHA256),
        component_version: COMPONENT_VERSION,
    };
}

/// An extracted DLL whose hash the spec does not record: kept outside the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDll {
    /// The extracted file.
    pub path: PathBuf,
    /// Its SHA-256, for the user to compare with a source they trust.
    pub sha256: String,
    /// Its size in bytes.
    pub size: u64,
}

/// What [`extract_lite`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Extracted {
    /// Size and SHA-256 matched the spec: the component is ready in the store.
    Verified {
        /// The DLL in the store.
        path: PathBuf,
        /// Its SHA-256.
        sha256: String,
    },
    /// The spec records no SHA-256: nothing is in the store yet (see [`accept_unverified`]).
    Unverified(PendingDll),
}

/// Why the DLL could not be taken out of the installer.
#[derive(Debug, Error)]
pub enum DriverError {
    /// The downloaded installer is not the expected size (a partial download, or AMD changed it).
    #[error("installer is {found} bytes, expected {expected}")]
    InstallerSize {
        /// The size in the spec.
        expected: u64,
        /// The file's size.
        found: u64,
    },
    /// No tool that opens 7z archives was found.
    #[error("no 7z-capable tool found")]
    NoSevenZip,
    /// The tool could not open the installer or extract the member.
    #[error(transparent)]
    Extract(#[from] ExtractError),
    /// The installer has no file of that name.
    #[error("{0} is not in the installer")]
    MemberNotFound(String),
    /// None of the files of that name has the expected size.
    #[error("no {member} of {expected} bytes in the installer (sizes found: {found:?})")]
    DllSize {
        /// The member's name.
        member: String,
        /// The size in the spec.
        expected: u64,
        /// The sizes of the files found.
        found: Vec<u64>,
    },
    /// The file of the expected size has another SHA-256.
    #[error("{member} has SHA-256 {found}, expected {expected}")]
    HashMismatch {
        /// The member's name.
        member: String,
        /// The hash in the spec.
        expected: String,
        /// The file's hash.
        found: String,
    },
    /// A file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// An I/O operation failed.
    #[error("i/o error on {path}: {source}")]
    Io {
        /// Path the operation worked on.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> DriverError + '_ {
    move |source| DriverError::Io {
        path: path.to_path_buf(),
        source,
    }
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// True when the store already holds the component made from `spec` with a DLL that has the
/// right size and, when the spec records one, the right SHA-256 (nothing needs extracting).
pub fn is_ready(store: &Store, spec: &DriverSpec) -> bool {
    let key = COMPONENT_KEY;
    let version = spec.component_version;
    let path = store.path(key, version, spec.member);
    if !store.ready(key, version, &[spec.member.to_owned()]) {
        return false;
    }
    let Ok(meta) = fs::metadata(&path) else {
        return false;
    };
    meta.len() == spec.dll_size
        && spec
            .dll_sha256
            .is_none_or(|hash| fsx::sha256_file(&path).is_ok_and(|found| found == hash))
}

fn find_files(dir: &Path, name: &str, found: &mut Vec<PathBuf>) -> Result<(), DriverError> {
    let mut entries: Vec<_> = fs::read_dir(dir).map_err(io_err(dir))?.flatten().collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            find_files(&path, name, found)?;
        } else if kind.is_file()
            && entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(name)
        {
            found.push(path);
        }
    }
    Ok(())
}

/// Puts `dll` into the store as the component's only file, record included, replacing an
/// older folder of the same version.
fn install(
    store: &Store,
    spec: &DriverSpec,
    dll: &Path,
    sha256: &str,
) -> Result<PathBuf, DriverError> {
    let root = store.root();
    fs::create_dir_all(root).map_err(io_err(root))?;
    let staging = root.join(format!(
        ".staging-amd-lite-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&staging).map_err(io_err(&staging))?;
    let _cleanup = RemoveOnDrop(staging.clone());
    let files = staging.join("files");
    fs::create_dir_all(&files).map_err(io_err(&files))?;
    let placed = files.join(spec.member);
    if fs::rename(dll, &placed).is_err() {
        fsx::copy_verified(dll, &placed)?;
    }
    let record = ComponentRecord {
        key: COMPONENT_KEY.to_owned(),
        version: spec.component_version.to_owned(),
        url: spec.url.to_owned(),
        files: [(spec.member.to_owned(), sha256.to_owned())].into(),
    };
    let text =
        serde_json::to_string_pretty(&record).map_err(|e| io_err(&files)(io::Error::other(e)))?;
    let record_path = files.join(RECORD_FILE);
    fs::write(&record_path, text + "\n").map_err(io_err(&record_path))?;
    let base = store.folder(COMPONENT_KEY, spec.component_version);
    if base.exists() {
        fs::remove_dir_all(&base).map_err(io_err(&base))?;
    }
    fs::rename(&files, &base).map_err(io_err(&base))?;
    Ok(base.join(spec.member))
}

/// Takes the DLL out of the downloaded installer and keeps it in the component store.
///
/// The installer must have exactly [`DriverSpec::installer_size`] bytes. The DLL is looked
/// for by name at any path inside the archive (all files of that name are extracted; the one
/// with the expected size is taken). `tool` is the 7-Zip to use; `None` looks for one
/// (`$FGSA_7Z`, then `7zz`, `7zzs`, `7z`, `7za`, `bsdtar` in `$PATH`).
///
/// With a recorded hash the DLL must match it ([`DriverError::HashMismatch`] otherwise) and
/// the component is ready in the store ([`Extracted::Verified`]); without one nothing enters
/// the store and the caller gets [`Extracted::Unverified`].
pub fn extract_lite(
    installer: &Path,
    spec: &DriverSpec,
    store: &Store,
    tool: Option<&SevenZipTool>,
) -> Result<Extracted, DriverError> {
    let size = fs::metadata(installer).map_err(io_err(installer))?.len();
    if size != spec.installer_size {
        return Err(DriverError::InstallerSize {
            expected: spec.installer_size,
            found: size,
        });
    }
    let found_tool;
    let tool = match tool {
        Some(tool) => tool,
        None => {
            found_tool = find_seven_zip(
                std::env::var_os(SEVEN_ZIP_ENV).as_deref(),
                std::env::var_os("PATH").as_deref(),
            )
            .ok_or(DriverError::NoSevenZip)?;
            &found_tool
        }
    };
    let root = store.root();
    fs::create_dir_all(root).map_err(io_err(root))?;
    let work = root.join(format!(
        ".extract-amd-lite-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&work).map_err(io_err(&work))?;
    let _cleanup = RemoveOnDrop(work.clone());

    let members = if tool.bsdtar {
        vec![format!("*{}", spec.member)]
    } else {
        vec!["-r".to_owned(), spec.member.to_owned()]
    };
    extract_7z(tool, installer, &work, &members)?;
    let mut candidates = Vec::new();
    find_files(&work, spec.member, &mut candidates)?;
    if candidates.is_empty() {
        return Err(DriverError::MemberNotFound(spec.member.to_owned()));
    }
    let mut sizes = Vec::new();
    let mut chosen = None;
    for path in candidates {
        let len = fs::metadata(&path).map_err(io_err(&path))?.len();
        sizes.push(len);
        if len == spec.dll_size && chosen.is_none() {
            chosen = Some(path);
        }
    }
    let Some(dll) = chosen else {
        return Err(DriverError::DllSize {
            member: spec.member.to_owned(),
            expected: spec.dll_size,
            found: sizes,
        });
    };
    let sha256 = fsx::sha256_file(&dll)?;
    match spec.dll_sha256 {
        Some(expected) if expected != sha256 => Err(DriverError::HashMismatch {
            member: spec.member.to_owned(),
            expected: expected.to_owned(),
            found: sha256,
        }),
        Some(_) => Ok(Extracted::Verified {
            path: install(store, spec, &dll, &sha256)?,
            sha256,
        }),
        None => {
            let pending_dir = root.join(format!(".pending-{COMPONENT_KEY}"));
            if pending_dir.exists() {
                fs::remove_dir_all(&pending_dir).map_err(io_err(&pending_dir))?;
            }
            fs::create_dir_all(&pending_dir).map_err(io_err(&pending_dir))?;
            let path = pending_dir.join(spec.member);
            if fs::rename(&dll, &path).is_err() {
                fsx::copy_verified(&dll, &path)?;
            }
            Ok(Extracted::Unverified(PendingDll {
                path,
                sha256,
                size: spec.dll_size,
            }))
        }
    }
}

/// Puts an [`Extracted::Unverified`] DLL into the store after the user accepted its hash.
/// The pending file is moved; returns the DLL's path in the store. Refuses (with
/// [`DriverError::HashMismatch`]) when the file no longer has the hash that was shown.
pub fn accept_unverified(
    store: &Store,
    spec: &DriverSpec,
    pending: &PendingDll,
) -> Result<PathBuf, DriverError> {
    let sha256 = fsx::sha256_file(&pending.path)?;
    if sha256 != pending.sha256 {
        return Err(DriverError::HashMismatch {
            member: spec.member.to_owned(),
            expected: pending.sha256.clone(),
            found: sha256,
        });
    }
    let path = install(store, spec, &pending.path, &sha256)?;
    if let Some(dir) = pending.path.parent() {
        let _ = fs::remove_dir(dir);
    }
    Ok(path)
}

/// Deletes an [`Extracted::Unverified`] DLL the user did not accept.
pub fn discard_unverified(pending: &PendingDll) {
    let _ = fs::remove_file(&pending.path);
    if let Some(dir) = pending.path.parent() {
        let _ = fs::remove_dir(dir);
    }
}
