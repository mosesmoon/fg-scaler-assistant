//! ANR FG (Apex Neural Rendering frame generation): **experimental, closed-source beta**.
//!
//! This module does not re-implement Apex's installer. It runs the package's own
//! `install.sh` / `uninstall.sh` in the game's `.exe` folder (through an [`AnrRunner`]) and
//! verifies the result. Because the package's script behaviour is only known second-hand,
//! every run is wrapped in a safety net: a file-list and hash inventory of the folder is
//! taken before the script runs, the change list is computed afterwards and stored in this
//! tool's own record (`fgsa-anrfg.json` beside the install), and a removal that leaves the
//! folder different from the pre-install inventory is reported as a typed list of
//! [`Difference`]s. Differences are never fixed automatically.
//!
//! Statements taken from `docs/upstream/anrfg.md` that its authors mark unverified (the real
//! scripts' backup behaviour, the `nr_fg_install.json` fields beyond `proxy`, `winmm.dll` for
//! Vulkan games, the default model size, anti-cheat behaviour) are implemented as documented.
//! Nothing here touches launch options: outcomes carry the DLL name to add or remove.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fgsa_core::fsx::{self, FsError};
use fgsa_core::hostenv::{HostEnv, HostError};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use walkdir::WalkDir;

use crate::anticheat::AntiCheat;
use crate::issues::{self, InstallState};
use crate::layout::{Api, GameLayout, Platform};

/// This tool's record file beside the install (experimental).
pub const RECORD_FILE: &str = "fgsa-anrfg.json";
/// The package's own install record, relative to the `.exe` folder (experimental).
pub const PACKAGE_RECORD: &str = "OptiScaler/nr_fg_install.json";
/// ANR FG's settings file, relative to the `.exe` folder (experimental).
pub const SETTINGS_FILE: &str = "OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini";
/// Package script that installs (experimental).
pub const INSTALL_SCRIPT: &str = "install.sh";
/// Package script that uninstalls (experimental).
pub const UNINSTALL_SCRIPT: &str = "uninstall.sh";
/// Default proxy DLL (experimental).
pub const DEFAULT_PROXY: &str = "dxgi.dll";
/// Proxy DLL in Vulkan games (experimental; unverified for ANR FG itself).
pub const VULKAN_PROXY: &str = "winmm.dll";
/// Timeout of a package script, as DMFG uses (experimental).
pub const SCRIPT_TIMEOUT: Duration = Duration::from_secs(180);
/// Files up to this size are hashed in an inventory; larger ones are compared by size only.
pub const HASH_LIMIT: u64 = 64 << 20;

const RECORD_VERSION: u32 = 1;
const MODEL_KEY: &str = "model_size";

/// Why ANR FG cannot be used in a game (experimental).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnrUnavailable {
    /// A native Linux game.
    NotWindows,
    /// No folder with the game's `.exe` is known.
    NoExeFolder,
    /// The game uses a graphics API other than Direct3D 12.
    NotDirectX12,
    /// The game does not offer DLSS frame generation.
    NoDlssFrameGeneration,
    /// This tool's OptiScaler install (FSR 4 / FSR 3) occupies the game.
    ScalerInstalled,
    /// A HelixSR install occupies the game.
    HelixSrInstalled,
}

/// What [`install`] will do (experimental).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnrPlan {
    /// The game's `.exe` folder; `None` when unknown (then [`install`] refuses).
    pub exe_dir: Option<PathBuf>,
    /// The unpacked package.
    pub package_dir: PathBuf,
    /// Proxy DLL the package installs: `dxgi.dll`, `winmm.dll` in Vulkan games.
    pub proxy: String,
    /// The `WINEDLLOVERRIDES` entry the game needs (`dxgi=n,b`).
    pub override_entry: String,
    /// The user must confirm that ANR FG is experimental and untested.
    pub requires_experimental_confirmation: bool,
    /// The user must confirm the anti-cheat risk (a proxy DLL is placed in the game folder).
    pub requires_anticheat_confirmation: bool,
    /// Anti-cheat vendors found in the game.
    pub anti_cheat: Vec<AntiCheat>,
}

/// One entry of a folder inventory (experimental).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    /// A file; `sha256` is `None` above [`HASH_LIMIT`].
    File {
        /// Size in bytes.
        size: u64,
        /// SHA-256 (hex).
        sha256: Option<String>,
    },
    /// A directory.
    Dir,
    /// A symlink (never followed).
    Symlink {
        /// Link target.
        target: String,
    },
}

/// Relative path (with `/`) to entry (experimental).
pub type Inventory = BTreeMap<String, Entry>;

/// How a path differs between two inventories (experimental).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DifferenceKind {
    /// Present now, absent before.
    Added,
    /// Present before, absent now.
    Removed,
    /// Present in both with other content or kind.
    Modified,
}

/// One path that differs (experimental).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    /// Path relative to the `.exe` folder, with `/`.
    pub path: String,
    /// How it differs.
    pub kind: DifferenceKind,
}

/// This tool's record of an ANR FG install (experimental).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnrRecord {
    /// Record format version.
    pub version: u32,
    /// Proxy DLL name.
    pub proxy: String,
    /// The package the install came from (its `uninstall.sh` is used to remove).
    pub package_dir: PathBuf,
    /// Package version from its `nr_fg_package.json`, when readable.
    pub package_version: Option<String>,
    /// Inventory of the folder before the first install.
    pub baseline: Inventory,
    /// False when the folder already held the package's record before this tool's first run
    /// (installed by another tool): `baseline` then cannot verify a removal.
    pub clean_baseline: bool,
    /// Changes against `baseline`, after the latest install.
    pub changes: Vec<Difference>,
}

/// ANR FG as found in a game (experimental).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnrInstall {
    /// The `.exe` folder.
    pub exe_dir: PathBuf,
    /// Proxy DLL name (from the package's record, else this tool's, else `dxgi.dll`).
    pub proxy: String,
    /// The package's `OptiScaler/nr_fg_install.json` exists.
    pub package_record: bool,
    /// This tool's record, when present and readable.
    pub record: Option<AnrRecord>,
}

/// Output of a package script (experimental).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptOutput {
    /// Exit code; `None` when killed by a signal.
    pub code: Option<i32>,
    /// Standard output and standard error.
    pub output: String,
}

impl ScriptOutput {
    /// The last non-empty output line.
    pub fn last_line(&self) -> &str {
        self.output
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
    }
}

/// Runs a package script as `sh <script> <target>` (experimental).
pub trait AnrRunner {
    /// Runs `script` with the game's `.exe` folder as its only argument.
    fn run(&self, script: &Path, target: &Path) -> Result<ScriptOutput, HostError>;
}

/// The default runner: goes through [`HostEnv`], stdin closed, timeout [`SCRIPT_TIMEOUT`],
/// `LD_LIBRARY_PATH` replaced by `LD_LIBRARY_PATH_ORIG` or emptied (experimental).
#[derive(Debug, Clone)]
pub struct HostRunner {
    host: HostEnv,
    timeout: Duration,
}

impl HostRunner {
    /// A runner on `host` with the default timeout.
    pub fn new(host: HostEnv) -> Self {
        Self {
            host,
            timeout: SCRIPT_TIMEOUT,
        }
    }

    /// The same runner with another timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

impl AnrRunner for HostRunner {
    fn run(&self, script: &Path, target: &Path) -> Result<ScriptOutput, HostError> {
        let ld = self
            .host
            .vars
            .get("LD_LIBRARY_PATH_ORIG")
            .cloned()
            .unwrap_or_default();
        let argv = [
            "env".to_owned(),
            format!("LD_LIBRARY_PATH={ld}"),
            "sh".to_owned(),
            script.to_string_lossy().into_owned(),
            target.to_string_lossy().into_owned(),
        ];
        let out = self.host.run(&argv, self.timeout)?;
        Ok(ScriptOutput {
            code: out.code,
            output: format!("{}{}", out.stdout, out.stderr),
        })
    }
}

/// Result of [`install`] (experimental).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnrOutcome {
    /// Proxy DLL the package's record names.
    pub proxy: String,
    /// DLL name to add to `WINEDLLOVERRIDES` (`dxgi.dll`).
    pub override_add: String,
    /// What the script changed in the folder, against the inventory before the first install.
    pub changes: Vec<Difference>,
    /// The script's last output line.
    pub message: String,
}

/// Result of [`remove`] (experimental).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnrRemoveOutcome {
    /// DLL name to take out of `WINEDLLOVERRIDES`, when the proxy is known.
    pub override_remove: Option<String>,
    /// Paths that differ from the pre-install inventory (empty when the folder is restored).
    pub differences: Vec<Difference>,
    /// False when there was no usable pre-install inventory to compare with.
    pub verified: bool,
    /// The script's last output line (empty when no script ran).
    pub message: String,
}

/// Errors of this module (experimental).
#[derive(Debug, Error)]
pub enum AnrError {
    /// No `.exe` folder is known.
    #[error("the game's exe folder is unknown")]
    NoExeFolder,
    /// A file the package must contain is missing.
    #[error("package file missing: {0}")]
    PackageIncomplete(PathBuf),
    /// ANR FG is not installed in the game (or the settings file is missing).
    #[error("ANR FG is not installed")]
    NotInstalled,
    /// No record of this tool names the package; give the package directory.
    #[error("no record names the package that installed ANR FG")]
    NoRecord,
    /// A file operation failed.
    #[error("i/o error on {path}: {source}")]
    Io {
        /// The path.
        path: PathBuf,
        /// The error.
        source: std::io::Error,
    },
    /// A safe file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// The script could not be run or timed out.
    #[error("running the package script failed: {source}")]
    Run {
        /// The error.
        source: HostError,
        /// Folder changes seen afterwards (against the baseline).
        changes: Vec<Difference>,
    },
    /// The script ran and exited with failure.
    #[error("the package script failed (exit code {code:?})")]
    ScriptFailed {
        /// Exit code.
        code: Option<i32>,
        /// Script output.
        output: String,
        /// Folder changes seen afterwards (against the baseline).
        changes: Vec<Difference>,
    },
    /// The install script succeeded but the package's record is missing.
    #[error("the install script left no package record")]
    RecordMissing {
        /// Folder changes seen afterwards.
        changes: Vec<Difference>,
    },
    /// The settings file holds a `model_size` outside `auto`, `large`, `small`.
    #[error("invalid model_size value: {0}")]
    InvalidModelSize(String),
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> AnrError + '_ {
    move |source| AnrError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Whether ANR FG can be used in the game (experimental).
pub fn applicable(layout: &GameLayout) -> Result<(), AnrUnavailable> {
    if layout.platform != Platform::Windows {
        return Err(AnrUnavailable::NotWindows);
    }
    if layout.exe_dir.is_none() {
        return Err(AnrUnavailable::NoExeFolder);
    }
    if matches!(layout.api, Some(Api::Dx11 | Api::Vulkan)) {
        return Err(AnrUnavailable::NotDirectX12);
    }
    if !layout.dlss_fg {
        return Err(AnrUnavailable::NoDlssFrameGeneration);
    }
    match issues::state(layout) {
        InstallState::Scaler { .. } => Err(AnrUnavailable::ScalerInstalled),
        InstallState::HelixSrPresent { .. } => Err(AnrUnavailable::HelixSrInstalled),
        InstallState::NotInstalled => Ok(()),
    }
}

/// What installing the package into the game would do (experimental).
pub fn plan(layout: &GameLayout, package_dir: &Path) -> AnrPlan {
    let proxy = if layout.api == Some(Api::Vulkan) {
        VULKAN_PROXY
    } else {
        DEFAULT_PROXY
    };
    AnrPlan {
        exe_dir: layout.exe_dir.clone(),
        package_dir: package_dir.to_path_buf(),
        proxy: proxy.to_owned(),
        override_entry: format!("{}=n,b", crate::dlloverride::base(proxy)),
        requires_experimental_confirmation: true,
        requires_anticheat_confirmation: true,
        anti_cheat: layout.anti_cheat.clone(),
    }
}

/// File list and hash inventory of a folder, without this tool's own record (experimental).
pub fn inventory(folder: &Path) -> Result<Inventory, AnrError> {
    let mut out = Inventory::new();
    for item in WalkDir::new(folder).min_depth(1).follow_links(false) {
        let item = item.map_err(|e| AnrError::Io {
            path: e.path().unwrap_or(folder).to_path_buf(),
            source: e.into(),
        })?;
        let path = item.path();
        let rel = path
            .strip_prefix(folder)
            .unwrap_or(path)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        if rel == RECORD_FILE {
            continue;
        }
        let kind = item.file_type();
        let entry = if kind.is_symlink() {
            let target = fs::read_link(path).map_err(io_err(path))?;
            Entry::Symlink {
                target: target.to_string_lossy().into_owned(),
            }
        } else if kind.is_dir() {
            Entry::Dir
        } else {
            let meta = item.metadata().map_err(|e| AnrError::Io {
                path: path.to_path_buf(),
                source: e.into(),
            })?;
            let size = meta.len();
            let sha256 = if size <= HASH_LIMIT {
                Some(fsx::sha256_file(path)?)
            } else {
                None
            };
            Entry::File { size, sha256 }
        };
        out.insert(rel, entry);
    }
    Ok(out)
}

/// Paths that differ between `before` and `after`, sorted by path (experimental).
pub fn diff(before: &Inventory, after: &Inventory) -> Vec<Difference> {
    let mut out = Vec::new();
    for (path, old) in before {
        match after.get(path) {
            None => out.push(Difference {
                path: path.clone(),
                kind: DifferenceKind::Removed,
            }),
            Some(new) if new != old => out.push(Difference {
                path: path.clone(),
                kind: DifferenceKind::Modified,
            }),
            Some(_) => {}
        }
    }
    for path in after.keys().filter(|p| !before.contains_key(*p)) {
        out.push(Difference {
            path: path.clone(),
            kind: DifferenceKind::Added,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn read_record(exe_dir: &Path) -> Option<AnrRecord> {
    let bytes = fs::read(exe_dir.join(RECORD_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_record(exe_dir: &Path, record: &AnrRecord) -> Result<(), AnrError> {
    let path = exe_dir.join(RECORD_FILE);
    let bytes = serde_json::to_vec_pretty(record).map_err(|e| AnrError::Io {
        path: path.clone(),
        source: e.into(),
    })?;
    fsx::atomic_write(&path, &bytes)?;
    Ok(())
}

fn package_record_exists(exe_dir: &Path) -> bool {
    exe_dir.join(PACKAGE_RECORD).is_file()
}

fn json_string(path: &Path, key: &str) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    value
        .get(key)?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn package_proxy(exe_dir: &Path) -> Option<String> {
    json_string(&exe_dir.join(PACKAGE_RECORD), "proxy")
}

/// ANR FG in the game: the package's record and/or this tool's record (experimental).
pub fn state(layout: &GameLayout) -> Option<AnrInstall> {
    let exe_dir = layout.exe_dir.as_deref()?;
    let package_record = package_record_exists(exe_dir);
    let record = read_record(exe_dir);
    if !package_record && record.is_none() {
        return None;
    }
    let proxy = package_proxy(exe_dir)
        .or_else(|| record.as_ref().map(|r| r.proxy.clone()))
        .unwrap_or_else(|| DEFAULT_PROXY.to_owned());
    Some(AnrInstall {
        exe_dir: exe_dir.to_path_buf(),
        proxy,
        package_record,
        record,
    })
}

fn check_package(package_dir: &Path, members: &[&str]) -> Result<(), AnrError> {
    for member in members {
        let path = package_dir.join(member);
        if !path.is_file() {
            return Err(AnrError::PackageIncomplete(path));
        }
    }
    Ok(())
}

/// Runs the package's `install.sh` in the game's `.exe` folder and records what changed
/// (experimental).
pub fn install(plan: &AnrPlan, runner: &dyn AnrRunner) -> Result<AnrOutcome, AnrError> {
    let exe_dir = plan.exe_dir.as_deref().ok_or(AnrError::NoExeFolder)?;
    check_package(
        &plan.package_dir,
        &[INSTALL_SCRIPT, UNINSTALL_SCRIPT, "game/dxgi.dll"],
    )?;
    let previous = read_record(exe_dir);
    let clean = !package_record_exists(exe_dir);
    // The baseline of a first install is the folder as it is now; an update keeps the
    // original baseline so removal is still checked against the game's own state.
    let (baseline, clean_baseline) = match previous {
        Some(r) => (r.baseline, r.clean_baseline),
        None => (inventory(exe_dir)?, clean),
    };
    let run = runner.run(&plan.package_dir.join(INSTALL_SCRIPT), exe_dir);
    let changes = diff(&baseline, &inventory(exe_dir)?);
    let output = match run {
        Ok(o) => o,
        Err(source) => return Err(AnrError::Run { source, changes }),
    };
    if output.code != Some(0) {
        return Err(AnrError::ScriptFailed {
            code: output.code,
            output: output.output,
            changes,
        });
    }
    if !package_record_exists(exe_dir) {
        return Err(AnrError::RecordMissing { changes });
    }
    let proxy = package_proxy(exe_dir).unwrap_or_else(|| DEFAULT_PROXY.to_owned());
    write_record(
        exe_dir,
        &AnrRecord {
            version: RECORD_VERSION,
            proxy: proxy.clone(),
            package_dir: plan.package_dir.clone(),
            package_version: json_string(&plan.package_dir.join("nr_fg_package.json"), "version"),
            baseline,
            clean_baseline,
            changes: changes.clone(),
        },
    )?;
    Ok(AnrOutcome {
        override_add: proxy.clone(),
        proxy,
        changes,
        message: output.last_line().to_owned(),
    })
}

/// Runs the package's `uninstall.sh` (the package named in this tool's record) and compares
/// the folder with the pre-install inventory (experimental).
pub fn remove(layout: &GameLayout, runner: &dyn AnrRunner) -> Result<AnrRemoveOutcome, AnrError> {
    let exe_dir = layout.exe_dir.as_deref().ok_or(AnrError::NoExeFolder)?;
    let record = read_record(exe_dir).ok_or_else(|| {
        if package_record_exists(exe_dir) {
            AnrError::NoRecord
        } else {
            AnrError::NotInstalled
        }
    })?;
    remove_with_package(layout, &record.package_dir, runner)
}

/// Like [`remove`], with the package directory given (for an install this tool did not
/// record). Without this tool's record nothing can be verified (experimental).
pub fn remove_with_package(
    layout: &GameLayout,
    package_dir: &Path,
    runner: &dyn AnrRunner,
) -> Result<AnrRemoveOutcome, AnrError> {
    let exe_dir = layout.exe_dir.as_deref().ok_or(AnrError::NoExeFolder)?;
    let record = read_record(exe_dir);
    let has_package_record = package_record_exists(exe_dir);
    if record.is_none() && !has_package_record {
        return Err(AnrError::NotInstalled);
    }
    let proxy = package_proxy(exe_dir).or_else(|| record.as_ref().map(|r| r.proxy.clone()));
    let verifiable = record.as_ref().filter(|r| r.clean_baseline);
    let compare = || -> Result<Vec<Difference>, AnrError> {
        match verifiable {
            Some(r) => Ok(diff(&r.baseline, &inventory(exe_dir)?)),
            None => Ok(Vec::new()),
        }
    };
    let mut message = String::new();
    if has_package_record {
        check_package(package_dir, &[UNINSTALL_SCRIPT])?;
        let output = match runner.run(&package_dir.join(UNINSTALL_SCRIPT), exe_dir) {
            Ok(o) => o,
            Err(source) => {
                return Err(AnrError::Run {
                    source,
                    changes: compare()?,
                });
            }
        };
        if output.code != Some(0) {
            return Err(AnrError::ScriptFailed {
                code: output.code,
                output: output.output,
                changes: compare()?,
            });
        }
        message = output.last_line().to_owned();
    }
    let differences = compare()?;
    if record.is_some() {
        let path = exe_dir.join(RECORD_FILE);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_err(&path)(e)),
        }
    }
    Ok(AnrRemoveOutcome {
        override_remove: proxy,
        differences,
        verified: verifiable.is_some(),
        message,
    })
}

/// ANR FG's model size (experimental).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSize {
    /// `auto`.
    Auto,
    /// `large`.
    Large,
    /// `small`.
    Small,
}

impl ModelSize {
    /// The value written to `nr_fg.ini`.
    pub fn as_str(self) -> &'static str {
        match self {
            ModelSize::Auto => "auto",
            ModelSize::Large => "large",
            ModelSize::Small => "small",
        }
    }

    /// Parses an allowed value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(ModelSize::Auto),
            "large" => Some(ModelSize::Large),
            "small" => Some(ModelSize::Small),
            _ => None,
        }
    }
}

fn settings_path(layout: &GameLayout) -> Result<PathBuf, AnrError> {
    let exe_dir = layout.exe_dir.as_deref().ok_or(AnrError::NoExeFolder)?;
    Ok(exe_dir.join(SETTINGS_FILE))
}

fn read_settings(path: &Path) -> Result<String, AnrError> {
    match fs::read(path) {
        Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(AnrError::NotInstalled),
        Err(e) => Err(io_err(path)(e)),
    }
}

/// The value of a `model_size = ...` line, if this line is one.
fn model_line_value(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix(MODEL_KEY)?;
    let rest = rest.trim_start().strip_prefix('=')?;
    Some(rest.split_whitespace().next().unwrap_or(""))
}

/// The game's model size; `None` when the key is not in the file (experimental).
pub fn model_size(layout: &GameLayout) -> Result<Option<ModelSize>, AnrError> {
    let text = read_settings(&settings_path(layout)?)?;
    let Some(value) = text.lines().find_map(model_line_value) else {
        return Ok(None);
    };
    ModelSize::parse(value)
        .map(Some)
        .ok_or_else(|| AnrError::InvalidModelSize(value.to_owned()))
}

/// Sets `model_size` in the game's `nr_fg.ini`, leaving every other line as it is
/// (experimental).
pub fn set_model_size(layout: &GameLayout, size: ModelSize) -> Result<(), AnrError> {
    let path = settings_path(layout)?;
    let text = read_settings(&path)?;
    let new = format!("{MODEL_KEY} = {}", size.as_str());
    let mut done = false;
    let mut out = String::with_capacity(text.len() + new.len() + 2);
    for line in text.split_inclusive('\n') {
        if !done && model_line_value(line).is_some() {
            let body = line.trim_end_matches(['\r', '\n']);
            out.push_str(&new);
            out.push_str(&line[body.len()..]);
            done = true;
        } else {
            out.push_str(line);
        }
    }
    if !done {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(eol);
        }
        out.push_str(&new);
        out.push_str(eol);
    }
    fsx::atomic_write(&path, out.as_bytes())?;
    Ok(())
}
