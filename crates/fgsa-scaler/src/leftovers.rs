//! Files other tools leave in a game folder after their own removal (or ours) missed them:
//! stale backups whose original is intact, empty tool folders, logs and orphaned proxy DLLs with
//! no record. Files a game can ship itself are never guessed at, and nothing that belongs to an
//! install that is still in place (the caller's active install, a foreign install with a valid
//! record, the old Scaler Assistant's install) is ever listed.
//!
//! The patterns follow `docs/upstream/interop.md` section 6, with the stricter safety rules of
//! its section 6.2: a file is `safe_to_delete` only when nothing is lost (a backup byte-identical
//! to the file in place, an empty folder, a log, a build that carries the OptiScaler / HelixSR
//! signature and has no backup and no configuration next to it).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use fgsa_core::fsx;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use walkdir::WalkDir;

use crate::foreign::{
    Confidence, ForeignTool, PROXY_LIKE, TAKEOVER_BACKUP_DIR, detect_foreign, lexically_inside,
    own_helixsr_records, restorable_names, scan_signatures,
};
use crate::layout::{
    HX_FOLDER, HX_FSRFG, HX_SCALER_BACKUP, HX_SCALER_FILES, OPTI_INI, SCALER_FOLDER, SCALER_MARKER,
};

const OPTI_LOGS: [&str; 3] = ["OptiScaler.log", "fakenvapi.log", "dlssg_to_fsr3.log"];
const HELIX_LOGS: [&str; 3] = ["helixsr.log", "HLX_FSR.log", "helixsr_loader.log"];
const TOOL_FOLDERS: [(&str, ForeignTool); 7] = [
    (HX_FOLDER, ForeignTool::HelixSrSetup),
    (HX_FSRFG, ForeignTool::HelixSrSetup),
    (HX_SCALER_BACKUP, ForeignTool::HelixSrSetup),
    ("HelixSR-OptiScaler", ForeignTool::DeckyMultiFrameGen),
    ("D3D12_Optiscaler", ForeignTool::DeckyFramegen),
    ("OptiScaler", ForeignTool::Unknown),
    (SCALER_FOLDER, ForeignTool::ScalerAssistant),
];
const WALK_DEPTH: usize = 8;
const WALK_MAX_ENTRIES: usize = 50_000;

/// What an install that is still in use consists of, as plain data from the caller.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallMarkers {
    /// The proxy DLL name in use (`dxgi.dll`); it and its `.b` backup are never listed.
    pub proxy_dll: Option<String>,
    /// Folders in use (relative to the `.exe` folder, or absolute); nothing inside is listed.
    pub folders: Vec<PathBuf>,
    /// Single files in use (relative to the `.exe` folder, or absolute).
    pub files: Vec<PathBuf>,
}

/// Why a file is listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeftoverReason {
    /// A backup byte-identical to the file now in place: nothing is lost by deleting it.
    StaleBackup {
        /// The file in place.
        original: PathBuf,
    },
    /// A backup that differs from the file in place (the game was updated?): the user decides.
    BackupDiffers {
        /// The file in place.
        original: PathBuf,
    },
    /// A backup whose original is missing or is still the tool's file: it must be put back, not
    /// deleted.
    BackupNeedsRestore,
    /// A tool folder holding no files at all.
    EmptyFolder,
    /// A log written by a tool that is no longer there.
    Log,
    /// An OptiScaler / HelixSR Scaler build with no record, no backup and no configuration.
    OrphanedProxy,
    /// An orphaned build whose `<name>.b` still holds a game file that has to go back first.
    OrphanedProxyWithBackup,
    /// An orphaned build with an `OptiScaler.ini` next to it (possibly a manual install).
    OrphanedProxyWithConfig,
    /// `OptiScaler.ini` with no OptiScaler build next to it; it may hold the user's settings.
    ConfigFile,
    /// A helper script a tool installed (`fgmod-uninstaller.sh`, `HelixSR-Scaler-remove.sh`).
    ToolScript,
    /// `HelixSR-previous.zip`: HelixSR's copy of the previous state; kept.
    PreviousStateArchive,
}

/// A file or folder left behind by a tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leftover {
    /// The file or folder.
    pub path: PathBuf,
    /// The game's install folder it was found in; [`remove_leftovers`] never leaves it.
    pub root: PathBuf,
    /// The tool it belongs to.
    pub origin: ForeignTool,
    /// Whether deleting it loses nothing.
    pub safe_to_delete: bool,
    /// Why it is listed.
    pub reason: LeftoverReason,
}

/// Errors of [`remove_leftovers`].
#[derive(Debug, Error)]
pub enum LeftoverError {
    /// A leftover's path is outside the install folder it was found in; nothing was deleted.
    #[error("{0} is outside the install folder")]
    PathOutside(PathBuf),
    /// Deleting failed.
    #[error("i/o error on {path}: {source}")]
    Io {
        /// The path.
        path: PathBuf,
        /// The error.
        source: std::io::Error,
    },
}

/// What [`remove_leftovers`] or [`trash_leftovers`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoveReport {
    /// Deleted paths.
    pub removed: Vec<PathBuf>,
    /// Entries not deleted although they were marked safe: they changed since the scan.
    pub skipped: Vec<PathBuf>,
    /// Entries [`trash_leftovers`] did not move because the trash refused them as too large
    /// (they are still in place); always empty for [`remove_leftovers`].
    pub too_large: Vec<PathBuf>,
}

struct Scan<'a> {
    install_dir: &'a Path,
    exe_dir: &'a Path,
    protected: Vec<PathBuf>,
    out: Vec<Leftover>,
}

impl Scan<'_> {
    fn is_protected(&self, path: &Path) -> bool {
        self.protected.iter().any(|p| path.starts_with(p))
    }

    fn push(&mut self, path: PathBuf, origin: ForeignTool, safe: bool, reason: LeftoverReason) {
        if self.is_protected(&path) || self.out.iter().any(|l| l.path == path) {
            return;
        }
        self.out.push(Leftover {
            path,
            root: self.install_dir.to_path_buf(),
            origin,
            safe_to_delete: safe,
            reason,
        });
    }

    /// Classifies a backup against the file it belongs to.
    fn backup(
        &mut self,
        backup: PathBuf,
        original: PathBuf,
        origin: ForeignTool,
        is_tools_file: impl Fn(&Path) -> bool,
    ) {
        let (safe, reason) = if !original.is_file() || is_tools_file(&original) {
            (false, LeftoverReason::BackupNeedsRestore)
        } else if fsx::files_identical(&backup, &original).unwrap_or(false) {
            (true, LeftoverReason::StaleBackup { original })
        } else {
            (false, LeftoverReason::BackupDiffers { original })
        };
        self.push(backup, origin, safe, reason);
    }
}

fn resolve(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn tree_has_no_files(dir: &Path) -> bool {
    WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .all(|e| e.file_type().is_dir())
}

fn is_opti_family(path: &Path) -> bool {
    let sig = scan_signatures(path);
    sig.optiscaler || sig.helix_scaler
}

/// Looks for what other tools left in a game. `exe_dir` is the `.exe` folder, `install_dir` the
/// game's root; `active` names what the caller's own install still uses, which is never listed.
pub fn find_leftovers(
    install_dir: &Path,
    exe_dir: &Path,
    active: &InstallMarkers,
) -> Vec<Leftover> {
    let installs = detect_foreign(exe_dir, install_dir);

    // Everything that still belongs to something in use.
    let mut protected: Vec<PathBuf> = vec![exe_dir.join(TAKEOVER_BACKUP_DIR)];
    if let Some(proxy) = &active.proxy_dll {
        protected.push(exe_dir.join(proxy));
        protected.push(exe_dir.join(format!("{proxy}.b")));
    }
    protected.extend(active.folders.iter().map(|p| resolve(exe_dir, p)));
    protected.extend(active.files.iter().map(|p| resolve(exe_dir, p)));
    let scaler_record = exe_dir.join(SCALER_FOLDER).join(SCALER_MARKER);
    if scaler_record.is_file() {
        protected.push(exe_dir.join(SCALER_FOLDER));
        let proxy = fs::read(&scaler_record)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| {
                v.get("optiscaler")
                    .and_then(|n| n.as_str().map(str::to_owned))
            })
            .unwrap_or_else(|| "dxgi.dll".to_owned());
        protected.push(exe_dir.join(&proxy));
        protected.push(exe_dir.join(format!("{proxy}.b")));
    }
    for install in installs.iter().filter(|i| i.confidence == Confidence::High) {
        protected.extend(install.markers.iter().cloned());
        protected.extend(install.created.iter().cloned());
        for pair in &install.backups {
            protected.push(pair.backup.clone());
            protected.push(pair.original.clone());
        }
    }
    // Installs in HelixSR's own formats are not "foreign", but they are in use all the same.
    let own = own_helixsr_records(exe_dir, install_dir);
    protected.extend(own.paths);
    // A proxy some record accounts for is not an orphan, whatever the record's confidence.
    let mut recorded_proxies: BTreeSet<String> = installs
        .iter()
        .filter(|i| !i.reasons.contains(&crate::foreign::ManualReason::NoRecord))
        .filter_map(|i| i.proxy_dll.as_ref().map(|p| p.to_lowercase()))
        .collect();
    recorded_proxies.extend(own.proxies);

    let mut scan = Scan {
        install_dir,
        exe_dir,
        protected,
        out: Vec::new(),
    };
    stale_backups(&mut scan);
    empty_folders(&mut scan);
    let opti_proxy_present = PROXY_LIKE
        .iter()
        .any(|n| exe_dir.join(n).is_file() && is_opti_family(&exe_dir.join(n)));
    orphaned_proxies(&mut scan, &recorded_proxies);
    logs_and_scripts(&mut scan, opti_proxy_present);
    scan.out.sort_by(|a, b| a.path.cmp(&b.path));
    scan.out
}

fn stale_backups(scan: &mut Scan<'_>) {
    let exe = scan.exe_dir.to_path_buf();
    for name in restorable_names() {
        let backup = exe.join(format!("{name}.b"));
        if backup.is_file() {
            scan.backup(
                backup,
                exe.join(name),
                ForeignTool::DeckyFramegen,
                is_opti_family,
            );
        }
    }
    // HelixSR Scaler's backup folder: the game's files, layout preserved.
    let folder = exe.join(HX_SCALER_BACKUP);
    if folder.is_dir() {
        for entry in WalkDir::new(&folder)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
        {
            if let Ok(rel) = entry.path().strip_prefix(&folder) {
                scan.backup(
                    entry.path().to_path_buf(),
                    exe.join(rel),
                    ForeignTool::HelixSrSetup,
                    is_opti_family,
                );
            }
        }
    }
    // HelixSR's drop-in keeps the game's DLL as <name>.original.dll next to it.
    let walker = WalkDir::new(scan.install_dir)
        .max_depth(WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.file_name() != TAKEOVER_BACKUP_DIR);
    for (count, entry) in walker.filter_map(Result::ok).enumerate() {
        if count >= WALK_MAX_ENTRIES {
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name
            .to_lowercase()
            .strip_suffix(".original.dll")
            .filter(|stem| !stem.is_empty())
            .map(|_| name[..name.len() - ".original.dll".len()].to_owned())
        else {
            continue;
        };
        let original = entry.path().with_file_name(format!("{stem}.dll"));
        scan.backup(
            entry.path().to_path_buf(),
            original,
            ForeignTool::HelixSrSetup,
            |p| {
                let sig = scan_signatures(p);
                sig.helixsr || sig.hlx_fsr4
            },
        );
    }
}

fn empty_folders(scan: &mut Scan<'_>) {
    for (name, origin) in TOOL_FOLDERS {
        let folder = scan.exe_dir.join(name);
        if folder.is_dir() && tree_has_no_files(&folder) {
            scan.push(folder, origin, true, LeftoverReason::EmptyFolder);
        }
    }
}

fn orphaned_proxies(scan: &mut Scan<'_>, recorded: &BTreeSet<String>) {
    let exe = scan.exe_dir.to_path_buf();
    for name in PROXY_LIKE {
        let path = exe.join(name);
        if !path.is_file() || recorded.contains(&name.to_lowercase()) || scan.is_protected(&path) {
            continue;
        }
        let sig = scan_signatures(&path);
        if !(sig.optiscaler || sig.helix_scaler) {
            continue; // a file of the game's own
        }
        let origin = if sig.helix_scaler {
            ForeignTool::HelixSrSetup
        } else {
            ForeignTool::Unknown
        };
        let (safe, reason) = if exe.join(format!("{name}.b")).is_file() {
            (false, LeftoverReason::OrphanedProxyWithBackup)
        } else if exe.join(OPTI_INI).is_file() {
            (false, LeftoverReason::OrphanedProxyWithConfig)
        } else {
            (true, LeftoverReason::OrphanedProxy)
        };
        scan.push(path, origin, safe, reason);
    }
}

fn logs_and_scripts(scan: &mut Scan<'_>, opti_proxy_present: bool) {
    let exe = scan.exe_dir.to_path_buf();
    let helix_around = exe.join(HX_FOLDER).is_dir()
        || exe.join(HX_FSRFG).is_dir()
        || exe.join(HX_SCALER_FILES).is_file()
        || [
            "amd_fidelityfx_upscaler_dx12.dll",
            "amd_fidelityfx_dx12.dll",
        ]
        .iter()
        .any(|n| scan_signatures(&exe.join(n)).any_helix())
        || PROXY_LIKE
            .iter()
            .any(|n| scan_signatures(&exe.join(n)).helix_scaler)
        || fs::read_dir(&exe).is_ok_and(|rd| {
            rd.filter_map(Result::ok).any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .ends_with(".original.dll")
            })
        });
    if !opti_proxy_present {
        for name in OPTI_LOGS {
            let path = exe.join(name);
            if path.is_file() {
                scan.push(path, ForeignTool::Unknown, true, LeftoverReason::Log);
            }
        }
        if exe.join(OPTI_INI).is_file() {
            scan.push(
                exe.join(OPTI_INI),
                ForeignTool::Unknown,
                false,
                LeftoverReason::ConfigFile,
            );
        }
        if exe.join("fgmod-uninstaller.sh").is_file() {
            scan.push(
                exe.join("fgmod-uninstaller.sh"),
                ForeignTool::DeckyFramegen,
                true,
                LeftoverReason::ToolScript,
            );
        }
    }
    if !helix_around {
        for name in HELIX_LOGS {
            let path = exe.join(name);
            if path.is_file() {
                scan.push(path, ForeignTool::HelixSrSetup, true, LeftoverReason::Log);
            }
        }
        if exe.join("HelixSR-Scaler-remove.sh").is_file() {
            scan.push(
                exe.join("HelixSR-Scaler-remove.sh"),
                ForeignTool::HelixSrSetup,
                true,
                LeftoverReason::ToolScript,
            );
        }
        if exe.join("HelixSR-previous.zip").is_file() {
            scan.push(
                exe.join("HelixSR-previous.zip"),
                ForeignTool::HelixSrSetup,
                false,
                LeftoverReason::PreviousStateArchive,
            );
        }
    }
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> LeftoverError + '_ {
    move |source| LeftoverError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// The leftover's path is inside its root, also after resolving symbolic links in its folders.
fn confined(leftover: &Leftover) -> bool {
    if !lexically_inside(&leftover.root, &leftover.path) || leftover.path == leftover.root {
        return false;
    }
    let (Ok(root), Some(parent)) = (fs::canonicalize(&leftover.root), leftover.path.parent())
    else {
        return false;
    };
    fs::canonicalize(parent).is_ok_and(|p| p.starts_with(root))
}

/// Whether the leftover still has the shape it had when it was found.
fn still_safe(leftover: &Leftover) -> bool {
    let path = &leftover.path;
    match &leftover.reason {
        LeftoverReason::StaleBackup { original } => {
            fsx::files_identical(path, original).unwrap_or(false)
        }
        LeftoverReason::EmptyFolder => path.is_dir() && tree_has_no_files(path),
        LeftoverReason::OrphanedProxy => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parent = path.parent().unwrap_or(Path::new(""));
            is_opti_family(path)
                && !parent.join(format!("{name}.b")).exists()
                && !parent.join(OPTI_INI).exists()
        }
        _ => true,
    }
}

/// Deletes the entries marked `safe_to_delete` (and still as they were found); entries that are
/// not safe are never touched. Every path to delete is checked first, symbolic links included:
/// when one lies outside the install folder it was found in, nothing is deleted at all.
pub fn remove_leftovers(items: &[Leftover]) -> Result<RemoveReport, LeftoverError> {
    let doomed: Vec<&Leftover> = items.iter().filter(|l| l.safe_to_delete).collect();
    if let Some(bad) = doomed.iter().find(|l| !confined(l)) {
        return Err(LeftoverError::PathOutside(bad.path.clone()));
    }
    let mut report = RemoveReport::default();
    for leftover in doomed {
        let path = &leftover.path;
        let Ok(meta) = fs::symlink_metadata(path) else {
            continue; // already gone
        };
        if !still_safe(leftover) {
            report.skipped.push(path.clone());
            continue;
        }
        if meta.is_dir() {
            let dirs: Vec<PathBuf> = WalkDir::new(path)
                .follow_links(false)
                .contents_first(true)
                .into_iter()
                .filter_map(Result::ok)
                .map(|e| e.into_path())
                .collect();
            for dir in dirs {
                fs::remove_dir(&dir).map_err(io_err(&dir))?;
            }
        } else {
            fs::remove_file(path).map_err(io_err(path))?;
        }
        report.removed.push(path.clone());
    }
    Ok(report)
}

// ---------------------------------------------------------------------------------------------
// The trash
// ---------------------------------------------------------------------------------------------

/// Where [`trash_leftovers`] puts what it removes.
pub trait Trash {
    /// Moves the file, link or folder at `path` to the trash (not deleting it for good).
    fn trash(&self, path: &Path) -> io::Result<()>;
}

/// The largest file or folder [`XdgTrash`] copies across filesystems.
pub const TRASH_COPY_LIMIT: u64 = 64 << 20;

/// An item on another filesystem than the home trash was too large to copy into it; nothing
/// was deleted. It is the inner error of the `io::Error` that [`XdgTrash`] returns.
#[derive(Debug, Error)]
#[error("{path} ({size} bytes) is too large to move to the trash across filesystems")]
pub struct TooLargeForTrash {
    /// The item.
    pub path: PathBuf,
    /// Its size in bytes (all files of a folder together).
    pub size: u64,
}

/// The FreeDesktop trash of the user's home (`$XDG_DATA_HOME/Trash`): the item goes to
/// `files/`, a `<name>.trashinfo` in `info/` says where it came from and when.
///
/// An item on another filesystem is copied into the trash and then deleted when it is at most
/// [`TRASH_COPY_LIMIT`] bytes; larger ones give a [`TooLargeForTrash`] and stay where they are.
/// The deletion date is written in the time zone given to [`XdgTrash::with_utc_offset`]
/// (UTC by default: there is no time-zone database to ask).
#[derive(Debug, Clone)]
pub struct XdgTrash {
    data_home: PathBuf,
    utc_offset: i64,
    now: Option<i64>,
    copy_limit: u64,
    copy_only: bool,
}

impl XdgTrash {
    /// The trash below `data_home` (`$XDG_DATA_HOME`, usually `~/.local/share`).
    pub fn new(data_home: impl Into<PathBuf>) -> Self {
        Self {
            data_home: data_home.into(),
            utc_offset: 0,
            now: None,
            copy_limit: TRASH_COPY_LIMIT,
            copy_only: false,
        }
    }

    /// Changes the size up to which an item on another filesystem is copied into the trash
    /// (default [`TRASH_COPY_LIMIT`]).
    #[must_use]
    pub fn with_copy_limit(mut self, bytes: u64) -> Self {
        self.copy_limit = bytes;
        self
    }

    /// Always takes the copy-then-delete route, as for an item on another filesystem; for tests.
    #[must_use]
    pub fn copy_only(mut self) -> Self {
        self.copy_only = true;
        self
    }

    /// Writes deletion dates in local time with this offset from UTC in seconds.
    #[must_use]
    pub fn with_utc_offset(mut self, seconds: i64) -> Self {
        self.utc_offset = seconds;
        self
    }

    /// Uses a fixed time (Unix seconds) instead of the clock; for tests.
    #[must_use]
    pub fn at(mut self, unix_seconds: i64) -> Self {
        self.now = Some(unix_seconds);
        self
    }

    fn files_dir(&self) -> PathBuf {
        self.data_home.join("Trash/files")
    }

    fn info_dir(&self) -> PathBuf {
        self.data_home.join("Trash/info")
    }

    fn date(&self) -> String {
        let now = self.now.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
        });
        let local = now + self.utc_offset;
        let days = local.div_euclid(86_400);
        let secs = local.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
            secs / 3600,
            secs % 3600 / 60,
            secs % 60
        )
    }

    /// Creates `<name>.trashinfo` under a name not used yet in `files/` or `info/`.
    fn reserve(&self, path: &Path) -> io::Result<(String, PathBuf)> {
        use std::io::Write;
        let base = path
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?
            .to_string_lossy()
            .into_owned();
        let info = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent_encode(path),
            self.date()
        );
        for n in 0u32.. {
            let name = if n == 0 {
                base.clone()
            } else {
                format!("{base}.{n}")
            };
            let info_path = self.info_dir().join(format!("{name}.trashinfo"));
            if fs::symlink_metadata(self.files_dir().join(&name)).is_ok() {
                continue;
            }
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&info_path)
            {
                Ok(mut file) => {
                    file.write_all(info.as_bytes())?;
                    return Ok((name, info_path));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("no free name in the trash"))
    }
}

impl Trash for XdgTrash {
    fn trash(&self, path: &Path) -> io::Result<()> {
        use std::os::unix::fs::DirBuilderExt;
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the path to trash is not absolute",
            ));
        }
        fs::symlink_metadata(path)?;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(self.files_dir())?;
        builder.create(self.info_dir())?;
        let (name, info_path) = self.reserve(path)?;
        let target = self.files_dir().join(&name);
        let renamed = if self.copy_only {
            Err(io::Error::from(io::ErrorKind::CrossesDevices))
        } else {
            fs::rename(path, &target)
        };
        let moved = match renamed {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
                copy_then_delete(path, &target, self.copy_limit)
            }
            Err(e) => Err(e),
        };
        if moved.is_err() {
            let _ = fs::remove_file(&info_path);
        }
        moved
    }
}

/// The fallback of a move across filesystems: copy, then delete the original.
fn copy_then_delete(from: &Path, to: &Path, limit: u64) -> io::Result<()> {
    let size = tree_size(from)?;
    if size > limit {
        return Err(io::Error::other(TooLargeForTrash {
            path: from.to_path_buf(),
            size,
        }));
    }
    if let Err(e) = copy_tree(from, to) {
        let _ = remove_tree(to);
        return Err(e);
    }
    remove_tree(from)
}

fn tree_size(path: &Path) -> io::Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Ok(meta.len());
    }
    let mut total = 0;
    for entry in fs::read_dir(path)? {
        total += tree_size(&entry?.path())?;
    }
    Ok(total)
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(from)?, to)
    } else if meta.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        fs::set_permissions(to, meta.permissions())
    } else {
        fs::copy(from, to).map(|_| ())
    }
}

fn remove_tree(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// `%XX` for every byte of the path except unreserved characters and `/`.
fn percent_encode(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::new();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~/".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Year, month and day of a day count since 1970-01-01 (proleptic Gregorian calendar).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Like [`remove_leftovers`], but the entries go to the trash instead of being deleted for
/// good, with the same checks: only entries marked `safe_to_delete` and still as they were
/// found, and nothing at all when one of them lies outside its install folder. Entries the
/// trash refuses as [`TooLargeForTrash`] are listed in [`RemoveReport::too_large`] and stay in
/// place; any other trash failure is an error.
pub fn trash_leftovers(
    items: &[Leftover],
    trash: &dyn Trash,
) -> Result<RemoveReport, LeftoverError> {
    let doomed: Vec<&Leftover> = items.iter().filter(|l| l.safe_to_delete).collect();
    if let Some(bad) = doomed.iter().find(|l| !confined(l)) {
        return Err(LeftoverError::PathOutside(bad.path.clone()));
    }
    let mut report = RemoveReport::default();
    for leftover in doomed {
        let path = &leftover.path;
        if fs::symlink_metadata(path).is_err() {
            continue; // already gone
        }
        if !still_safe(leftover) {
            report.skipped.push(path.clone());
            continue;
        }
        match trash.trash(path) {
            Ok(()) => report.removed.push(path.clone()),
            Err(e)
                if e.get_ref()
                    .is_some_and(|inner| inner.is::<TooLargeForTrash>()) =>
            {
                report.too_large.push(path.clone());
            }
            Err(source) => {
                return Err(LeftoverError::Io {
                    path: path.clone(),
                    source,
                });
            }
        }
    }
    Ok(report)
}
