//! Install, update, repair and remove HelixSR in one game, for every HelixSR generation.
//!
//! * HelixSR 1.x (the three ways: the FSR drop-in, HelixSR in OptiScaler, the DLSS loader) is
//!   installed here. The steps are the ones HelixSR's README documents, and HelixSR's own
//!   names and record are kept (`HelixSR/helixsr-install.json`, `*.original.dll` beside the
//!   replaced FSR DLL, `HelixSR/backup/`), so HelixSR's own setup and uninstaller recognise
//!   what this tool installed and the other way round. Every HelixSR file comes from the
//!   user's own HelixSR folder.
//! * HelixSR 2.0 and newer (HelixSR Scaler or the FSR drop-in) is installed by the release's
//!   own installer ([`Bridge`]); the result is verified on disk afterwards.
//! * HelixSR's frame generation: 2.0's is switched through the installer; 3.4's (shipped in
//!   HelixSR Scaler's package, `FrameGenKind::Custom`) is switched and configured by writing
//!   `OptiScaler.ini` directly, because the shipped installers cannot do it (see
//!   `docs/upstream/helixsr-3.4.md`). [`set_frame_generation`] dispatches on the release.
//!
//! Every file operation of this module is a step of a transaction: a file that would be
//! replaced or removed is first moved into a staging folder that is deleted once everything
//! succeeded, and when a step fails the steps already done are undone in reverse order, so the
//! game folder is as it was before. Install followed by remove leaves the game tree
//! byte-identical.
//!
//! The caller guarantees the game is not running and applies the launch-option changes
//! ([`HxOutcome::override_add`] / `override_remove`) itself.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fgsa_core::fsx::{self, FsError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use walkdir::WalkDir;

use crate::bridge::{Bridge, BridgeError, Command, InstallRequest, InstallWay};
use crate::dlloverride::needs_override;
use crate::helixsr::{self, FrameGenKind, HelixSrFolder, Layout, Problem};
use crate::hxscaler::{self, FgChoice};
use crate::hxsettings::{self, SettingsError};
use crate::ini::{self, IniError};
use crate::issues::{self, InstallState, original, present};
use crate::layout::{
    Api, GameLayout, HX_FOLDER, HX_FSRFG, HX_MARKER, HX_SCALER_BACKUP, HX_SCALER_FILES, OPTI_INI,
    Platform, Way,
};
use crate::naming::{self, NameInputs, NameReason};
use crate::records::{self, INSTALLED_BY, IniOrigin, OPTI_LOG};

/// HelixSR's backup folder inside its `HelixSR` folder (1.x).
pub const BACKUP: &str = "backup";
/// HelixSR's DLL as OptiScaler's `FfxDx12Path` (1.x OptiScaler way).
pub const OWN: &str = "helixsr.dll";
/// A second copy for `FfxDx12SRPath` (it must be a second file).
pub const OWN_SR: &str = "helixsr_upscaler.dll";
/// AMD's FSR DLL, listed next to HelixSR in OptiScaler's menu.
pub const AMD_FSR_COPY: &str = "amd_fidelityfx_upscaler_dx12.amd.dll";
/// HelixSR under the DLSS core's name (the DLSS way).
pub const CORE: &str = "nvngx.dll";
/// HelixSR's log.
pub const LOG: &str = "helixsr.log";
/// The DLSS loader's log.
pub const LOADER_LOG: &str = "helixsr_loader.log";
/// The README HelixSR's `my-fsr` folder carries.
pub const MY_FSR_NOTE: &str = "README.txt";
/// Archive of the files an update of HelixSR Scaler replaced.
pub const PREVIOUS_ZIP: &str = "HelixSR-previous.zip";

/// Separate network files of HelixSR 1.4 to 1.7; one-file DLLs read their own copy.
const NETWORK_FILES: [&str; 2] = ["helixsr_weights.bin", "helixsr_kernels.pak"];
/// HelixSR DLLs that older versions left in the game's `HelixSR` folder.
const OLD_COPIES: [&str; 3] = [CORE, helixsr::DLL, "amd_fidelityfx_upscaler_dx12.dll"];
const STAGING_PREFIX: &str = ".fgsa-hx-txn-";

/// The text of the `my-fsr` README.
pub const MY_FSR_TEXT: &str = "FG-Scaler Assistant (or Scaler Assistant) made this folder for \
HelixSR.\r\n\r\nPut an FSR upscaler DLL here (for example FSR 4) and start the game again: \
OptiScaler lists\r\nit next to HelixSR (press Insert in the game: Upscaling > Upscalers > FFX \
Upscaler).\r\nDelete the DLL to go back. This folder is left in place on removal if you put \
files here.\r\n";

/// The way HelixSR is installed into a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HxWay {
    /// HelixSR's DLL (or HLX FSR 4) replaces the game's FSR 3.1 DLL.
    Direct,
    /// HelixSR as OptiScaler's FSR upscaler (1.x).
    OptiScaler,
    /// HelixSR's DLSS loader and HelixSR as `nvngx.dll` (1.x, experimental).
    Dlss,
    /// HelixSR Scaler, HelixSR's own OptiScaler build (2.0 and newer).
    Scaler,
}

impl From<HxWay> for helixsr::Way {
    fn from(way: HxWay) -> Self {
        match way {
            HxWay::Direct => helixsr::Way::Fsr,
            HxWay::OptiScaler => helixsr::Way::OptiScaler,
            HxWay::Dlss => helixsr::Way::Dlss,
            HxWay::Scaler => helixsr::Way::Scaler,
        }
    }
}

impl From<helixsr::Way> for HxWay {
    fn from(way: helixsr::Way) -> Self {
        match way {
            helixsr::Way::Fsr => HxWay::Direct,
            helixsr::Way::OptiScaler => HxWay::OptiScaler,
            helixsr::Way::Dlss => HxWay::Dlss,
            helixsr::Way::Scaler => HxWay::Scaler,
        }
    }
}

impl From<HxWay> for Way {
    fn from(way: HxWay) -> Self {
        match way {
            HxWay::Direct => Way::Direct,
            HxWay::OptiScaler => Way::Optiscaler,
            HxWay::Dlss => Way::Dlss,
            HxWay::Scaler => Way::Hscaler,
        }
    }
}

impl From<Way> for HxWay {
    fn from(way: Way) -> Self {
        match way {
            Way::Direct => HxWay::Direct,
            Way::Optiscaler => HxWay::OptiScaler,
            Way::Dlss => HxWay::Dlss,
            Way::Hscaler => HxWay::Scaler,
        }
    }
}

impl HxWay {
    /// The way puts an OptiScaler build next to the `.exe` under a name this tool chooses.
    pub fn uses_optiscaler_name(self) -> bool {
        matches!(self, HxWay::OptiScaler | HxWay::Scaler)
    }
}

/// Why nothing (or nothing lasting) was done.
#[derive(Debug, Error)]
pub enum HxInstallError {
    /// A native Linux game: HelixSR cannot be used.
    #[error("native Linux game")]
    NativeLinux,
    /// An install of this tool's FSR / OptiScaler path occupies the game.
    #[error("an install of this tool's FSR path occupies the game")]
    ScalerInstallPresent,
    /// The HelixSR folder cannot be used at all.
    #[error("the HelixSR folder cannot be used: {0:?}")]
    FolderUnusable(Problem),
    /// The game (its graphics API, its upscalers, its executable) does not allow the way, or
    /// the HelixSR release has no such way.
    #[error("the {0:?} way is not available for this game and HelixSR release")]
    WayUnavailable(HxWay),
    /// The DLSS way needs an NVIDIA GPU.
    #[error("the DLSS way needs an NVIDIA GPU")]
    DlssNeedsNvidia,
    /// Files of the HelixSR folder the way copies are missing.
    #[error("files of the HelixSR folder are missing: {0:?}")]
    MissingFiles(Vec<PathBuf>),
    /// HelixSR's setup has not built what the way needs.
    #[error("HelixSR's setup has not built the network for this way")]
    NotBuilt,
    /// The game has an anti-cheat and the user has not confirmed the risk.
    #[error("the anti-cheat risk of HelixSR Scaler is not confirmed")]
    AntiCheatNotConfirmed,
    /// HelixSR's frame generation cannot be switched on here.
    #[error("frame generation is unavailable: {0:?}")]
    FrameGenerationUnavailable(FgBlock),
    /// An old HelixSR 1.5 record (it only edited an `OptiScaler.ini` the user had).
    #[error("{0} holds a record of HelixSR 1.5; remove that install first")]
    OldRecord(PathBuf),
    /// The plan was made for another HelixSR folder than the one given.
    #[error("the plan was made for another HelixSR folder")]
    FolderChanged,
    /// No HelixSR install in the game.
    #[error("no HelixSR install in the game")]
    NotInstalled,
    /// The HelixSR installer failed (its own message and progress lines inside).
    #[error(transparent)]
    Bridge(#[from] BridgeError),
    /// The HelixSR installer said it succeeded but the files are not in the game.
    #[error("the HelixSR installer reported success but {0:?} is not installed")]
    NotInstalledByBridge(HxWay),
    /// `OptiScaler.ini` could not be edited.
    #[error("OptiScaler.ini: {0}")]
    Ini(#[from] IniError),
    /// HelixSR's settings file could not be carried over.
    #[error(transparent)]
    Settings(#[from] SettingsError),
    /// Something other than a file is where a file is replaced (left alone).
    #[error("{0} is not a file")]
    NotAFile(PathBuf),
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
    /// A step failed and undoing the steps already done failed for these paths.
    #[error("{cause}; could not undo the changes to {paths:?}")]
    RollbackIncomplete {
        /// The error that stopped the transaction.
        cause: Box<HxInstallError>,
        /// Paths whose change could not be undone.
        paths: Vec<PathBuf>,
    },
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> HxInstallError + '_ {
    move |source| HxInstallError::Io {
        path: path.to_path_buf(),
        source,
    }
}

// ---- what is in the game ---------------------------------------------------------------------

/// A problem with a HelixSR install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HxIssue {
    /// Files of the install are missing or were replaced (OptiScaler or HelixSR's DLL gone).
    FilesReplaced,
    /// The game put its own file back where HelixSR's drop-in was (e.g. after a game update).
    GameUpdated,
    /// HelixSR's drop-in has no `.original.dll` beside it.
    NoBackup,
    /// The HelixSR folder holds another build than the game (version or size differs).
    Outdated,
    /// HelixSR's own setup (FSR way) replaced the FSR DLL inside this tool's `ScalerAssistant`
    /// folder, taking it for a game's FSR 3.1 DLL.
    TakenOver,
}

impl HxIssue {
    /// The issue as [`issues::Issue`] reports it for the other installs
    /// (`TakenOver` is `FilesReplaced` there).
    pub fn to_issue(self) -> issues::Issue {
        match self {
            HxIssue::FilesReplaced | HxIssue::TakenOver => issues::Issue::FilesReplaced,
            HxIssue::GameUpdated => issues::Issue::GameUpdated,
            HxIssue::NoBackup => issues::Issue::NoBackup,
            HxIssue::Outdated => issues::Issue::Outdated,
        }
    }
}

/// HelixSR's install in a game, as found on disk by [`hx_state`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HxState {
    /// The way installed; `None` when the game has no HelixSR install ([`HxIssue::TakenOver`]
    /// is reported in `issues` without a way).
    pub way: Option<HxWay>,
    /// HelixSR's version (from the DLL; HLX FSR 4 has none inside, the record's).
    pub version: Option<String>,
    /// What is wrong with the install.
    pub issues: Vec<HxIssue>,
    /// HelixSR's DLL(s) inside the game.
    pub dll_files: Vec<PathBuf>,
    /// Folders where `helixsr.ini` is read.
    pub ini_dirs: Vec<PathBuf>,
    /// HelixSR's log files.
    pub log_files: Vec<PathBuf>,
    /// OptiScaler or the DLSS loader.
    pub helper_files: Vec<PathBuf>,
    /// OptiScaler was picked for a game that also has an FSR 3.1 DLL (1.x OptiScaler way).
    pub chosen: bool,
    /// Who installed (as recorded).
    pub installed_by: String,
    /// OptiScaler's file name next to the `.exe` (OptiScaler and Scaler ways).
    pub optiscaler_name: Option<String>,
    /// OptiScaler took the name of a game file (kept in `backup/`) that is not OptiScaler.
    pub over_game_file: bool,
    /// HelixSR Scaler: HelixSR's frame generation is on.
    pub fg: Option<bool>,
    /// HelixSR Scaler: frame generation's files are in the game.
    pub fg_files: bool,
}

impl HxState {
    /// A HelixSR install is in the game.
    pub fn installed(&self) -> bool {
        self.way.is_some()
    }

    /// The HelixSR folder holds another build than the game.
    pub fn outdated(&self) -> bool {
        self.issues.contains(&HxIssue::Outdated)
    }
}

type Record = Map<String, Value>;
/// Tells whether a file in the game is one of HelixSR's.
type FileCheck = fn(&Path) -> bool;

/// HelixSR's install record in `dir` (`helixsr-install.json`); empty when missing or damaged.
fn read_record(dir: &Path) -> Record {
    fs::read(dir.join(HX_MARKER))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default()
}

/// The record as Python's `json.dumps(record, indent=1) + "\n"` writes it.
fn record_bytes(record: &Record) -> Vec<u8> {
    let value = Value::Object(record.clone());
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
    if Serialize::serialize(&value, &mut serializer).is_err() {
        out = value.to_string().into_bytes();
    }
    out.push(b'\n');
    out
}

fn text_of(record: &Record, key: &str) -> Option<String> {
    record.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn list_of(record: &Record, key: &str) -> Vec<String> {
    match record.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn set_list(record: &mut Record, key: &str, items: &[String]) {
    record.insert(
        key.to_owned(),
        Value::Array(items.iter().cloned().map(Value::String).collect()),
    );
}

fn push_unique(items: &mut Vec<String>, item: &str) {
    if !items.iter().any(|i| i == item) {
        items.push(item.to_owned());
    }
}

/// A plain file name: one normal path component (a record never names anything else).
fn safe_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    )
}

/// A relative path made of normal components only.
fn safe_relative(rel: &str) -> Option<PathBuf> {
    let path = Path::new(rel);
    (!rel.is_empty() && path.components().all(|c| matches!(c, Component::Normal(_))))
        .then(|| path.to_path_buf())
}

/// HelixSR Scaler's install record, `HelixSR-Scaler.files` next to the `.exe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScalerFiles {
    /// OptiScaler's file name in the game (`dxgi.dll` when the record names none).
    pub name: String,
    /// HelixSR Scaler's version (`# version=`).
    pub version: Option<String>,
    /// Every file installed, relative to the `.exe` folder.
    pub files: Vec<String>,
    /// Who installed (`# HelixSR Scaler, installed by ...`).
    pub by: String,
    /// The HelixSR 3.0 layout (`# layout=ngx`, and the DLL is listed).
    pub ngx: bool,
}

impl ScalerFiles {
    /// HelixSR's folder in the game: `HelixSR` (3.0 layout) or `HelixSR-fsrfg` (2.0).
    pub fn helix_dir(&self) -> &'static str {
        if self.ngx { helixsr::NGX_DIR } else { HX_FSRFG }
    }

    /// HelixSR's DLL in the game, relative to the `.exe` folder.
    pub fn dll(&self) -> String {
        if self.ngx {
            format!("{}/{}", helixsr::NGX_DIR, helixsr::NGX_DLL)
        } else {
            format!("{HX_FSRFG}/{}", helixsr::DLL)
        }
    }
}

/// HelixSR Scaler's install record (`HelixSR-Scaler.files`) next to the `.exe`.
pub fn hscaler_record(exe_dir: &Path) -> Option<ScalerFiles> {
    let bytes = fs::read(exe_dir.join(HX_SCALER_FILES)).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut record = ScalerFiles {
        name: "dxgi.dll".to_owned(),
        version: None,
        files: Vec::new(),
        by: String::new(),
        ngx: false,
    };
    let mut ngx_line = false;
    for line in text.lines() {
        let line = line.trim();
        if line == "# layout=ngx" {
            ngx_line = true;
        } else if let Some(version) = line.strip_prefix("# version=") {
            let version = version.trim();
            record.version = (!version.is_empty()).then(|| version.to_owned());
        } else if let Some(by) = line.strip_prefix("# HelixSR Scaler, installed by ") {
            record.by = by.trim().to_owned();
        } else if let Some(name) = line.strip_prefix("name=") {
            let name = name.trim();
            if !name.is_empty() {
                record.name = name.to_owned();
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            record.files.push(line.to_owned());
        }
    }
    let ngx_dll = format!("{}/{}", helixsr::NGX_DIR, helixsr::NGX_DLL);
    record.ngx = ngx_line && record.files.contains(&ngx_dll);
    Some(record)
}

/// HelixSR's frame generation in a game with HelixSR Scaler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FgState {
    /// `OptiScaler.ini`'s `[FrameGen]` picks HelixSR's frame generation and its files are there.
    pub on: bool,
    /// Frame generation's files are in HelixSR's folder in the game.
    pub files: bool,
}

/// Every byte becomes the char of the same value, so a file round-trips unchanged.
fn decode(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn encode(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

fn fg_of(exe: &Path, helix_dir: &str) -> FgState {
    let dir = exe.join(helix_dir).join("helixsr-fg");
    let files = fs::read_dir(&dir).is_ok_and(|read| {
        read.filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".dll"))
    });
    let Ok(bytes) = fs::read(exe.join(OPTI_INI)) else {
        return FgState { on: false, files };
    };
    let section = ini::section_text(&decode(&bytes), "FrameGen");
    let value = |key: &str| {
        ini::get_value(&section, key)
            .unwrap_or_default()
            .to_lowercase()
    };
    // HelixSR's provider under any of its names (2.0 `HelixSR`, 3.0 - 3.3 `HelixFG`, 3.4
    // `HelixSR-FG`), as other tools and older installers wrote it
    let picked = value("FGInput") == hxscaler::FG_INPUT_ON
        && hxscaler::is_helixsr_provider(&value("FGNvngxReplacement"));
    FgState {
        on: picked && files,
        files,
    }
}

/// HelixSR 3.4's custom frame generation in a game with HelixSR Scaler: on when
/// `OptiScaler.ini` picks it and its files are in the game.
fn custom_fg_of(exe: &Path) -> FgState {
    let files = exe.join(helixsr::CUSTOM_FG_DLL).is_file();
    FgState {
        on: files && hxscaler::fg_choice(exe) == Some(FgChoice::HelixSr),
        files,
    }
}

/// HelixSR's frame generation in the game. HelixSR 2.0's Scaler install: `Some` always. A 3.x
/// (ngx) Scaler install: `Some` only when it has HelixSR 3.4's frame generation files
/// (`OptiScaler/custom/HelixSR-FG`, recorded in `HelixSR-Scaler.files`); HelixSR 3.0 - 3.3
/// have none.
pub fn frame_generation_state(layout: &GameLayout) -> Option<FgState> {
    let exe = layout.exe_dir.as_deref()?;
    let record = hscaler_record(exe)?;
    if !record.ngx {
        return Some(fg_of(exe, record.helix_dir()));
    }
    let state = custom_fg_of(exe);
    (state.files || record.files.iter().any(|f| f == helixsr::CUSTOM_FG_DLL)).then_some(state)
}

/// The frame generation settings of a game with HelixSR 3.4's frame generation (multiplier,
/// dynamic mode, cap, scene change, latency pacing, pause in menu), `None` without it.
/// Missing files and keys read as the defaults.
pub fn custom_frame_generation_config(layout: &GameLayout) -> Option<hxscaler::FgConfig> {
    let exe = layout.exe_dir.as_deref()?;
    frame_generation_state(layout).filter(|_| hscaler_record(exe).is_some_and(|r| r.ngx))?;
    Some(hxscaler::read_fg_config(exe))
}

fn over_game_file(record: &Record, store: &Path, name: &str) -> bool {
    let saved = store.join(name);
    list_of(record, "moved").iter().any(|m| m == name)
        && saved.exists()
        && !helixsr::is_optiscaler(&saved)
}

fn sorted_parents(paths: &[PathBuf]) -> Vec<PathBuf> {
    let set: BTreeSet<PathBuf> = paths
        .iter()
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .collect();
    set.into_iter().collect()
}

fn scaler_state(exe: &Path, record: ScalerFiles) -> HxState {
    let dll = exe.join(record.dll());
    let mut issues = Vec::new();
    if !(helixsr::is_optiscaler(&exe.join(&record.name)) && helixsr::is_helixsr(&dll)) {
        issues.push(HxIssue::FilesReplaced);
    }
    let fg = if record.ngx {
        custom_fg_of(exe)
    } else {
        fg_of(exe, record.helix_dir())
    };
    HxState {
        way: Some(HxWay::Scaler),
        version: helixsr::dll_version(&dll),
        issues,
        log_files: vec![exe.join(record.helix_dir()).join(LOG), exe.join(OPTI_LOG)],
        dll_files: vec![dll],
        helper_files: vec![exe.join(&record.name)],
        optiscaler_name: Some(record.name),
        installed_by: record.by,
        fg: Some(fg.on),
        fg_files: fg.files,
        ..HxState::default()
    }
}

fn dlss_state(exe: &Path, record: &Record) -> HxState {
    let (core, loader) = (exe.join(CORE), exe.join(helixsr::LOADER));
    let mut issues = Vec::new();
    if !(helixsr::is_helixsr(&core) && helixsr::is_loader(&loader)) {
        issues.push(HxIssue::FilesReplaced);
    }
    HxState {
        way: Some(HxWay::Dlss),
        version: helixsr::dll_version(&core).or_else(|| text_of(record, "helixsr")),
        issues,
        dll_files: vec![core],
        ini_dirs: vec![exe.to_path_buf()],
        log_files: vec![
            exe.join(LOG),
            exe.join(LOADER_LOG),
            exe.join(HX_FOLDER).join(LOG),
        ],
        helper_files: vec![loader],
        installed_by: text_of(record, "installed_by").unwrap_or_default(),
        ..HxState::default()
    }
}

fn optiscaler_state(exe: &Path, record: &Record) -> HxState {
    let hx = exe.join(HX_FOLDER);
    let name = text_of(record, "optiscaler").unwrap_or_else(|| "dxgi.dll".to_owned());
    let opti = exe.join(&name);
    let own = hx.join(OWN);
    let mut issues = Vec::new();
    if !(helixsr::is_optiscaler(&opti) && helixsr::is_helixsr(&own)) {
        issues.push(HxIssue::FilesReplaced);
    }
    HxState {
        way: Some(HxWay::OptiScaler),
        version: helixsr::dll_version(&own).or_else(|| text_of(record, "helixsr")),
        issues,
        dll_files: vec![own, hx.join(OWN_SR)],
        ini_dirs: vec![hx.clone()],
        log_files: vec![hx.join(LOG), exe.join(OPTI_LOG)],
        chosen: text_of(record, "chosen").as_deref() == Some("optiscaler"),
        installed_by: text_of(record, "installed_by").unwrap_or_default(),
        over_game_file: over_game_file(record, &hx.join(BACKUP), &name),
        optiscaler_name: Some(name),
        helper_files: vec![opti],
        ..HxState::default()
    }
}

fn direct_state(layout: &GameLayout) -> HxState {
    let dropped: Vec<PathBuf> = layout
        .fsr_targets
        .iter()
        .filter(|t| original(t).exists() || helixsr::is_dropin(t))
        .cloned()
        .collect();
    if dropped.is_empty() {
        return HxState::default();
    }
    let mut issues = Vec::new();
    if dropped
        .iter()
        .any(|t| original(t).exists() && !helixsr::is_dropin(t))
    {
        issues.push(HxIssue::GameUpdated);
    }
    if dropped
        .iter()
        .any(|t| helixsr::is_dropin(t) && !original(t).exists())
    {
        issues.push(HxIssue::NoBackup);
    }
    let helix_files: Vec<PathBuf> = dropped
        .iter()
        .filter(|t| helixsr::is_dropin(t))
        .cloned()
        .collect();
    let record = dropped
        .first()
        .and_then(|t| t.parent())
        .map(read_record)
        .unwrap_or_default();
    // HLX FSR 4 (HelixSR 3.0) has no HelixSR version inside: the install record has it.
    let version = helix_files
        .first()
        .and_then(|f| helixsr::dll_version(f).or_else(|| text_of(&record, "helixsr")));
    let dirs = sorted_parents(&dropped);
    HxState {
        way: Some(HxWay::Direct),
        version,
        issues,
        log_files: dirs.iter().map(|d| d.join(LOG)).collect(),
        ini_dirs: dirs,
        installed_by: text_of(&record, "installed_by").unwrap_or_default(),
        dll_files: if helix_files.is_empty() {
            dropped
        } else {
            helix_files
        },
        ..HxState::default()
    }
}

fn detect(layout: &GameLayout) -> HxState {
    if let Some(exe) = layout.exe_dir.as_deref() {
        if let Some(record) = hscaler_record(exe) {
            return scaler_state(exe, record);
        }
        let hx = exe.join(HX_FOLDER);
        let record = read_record(&hx);
        if text_of(&record, "route").as_deref() == Some("dlss") {
            return dlss_state(exe, &record);
        }
        if hx.join(HX_MARKER).is_file() {
            return optiscaler_state(exe, &record);
        }
        if records::read(exe).is_some() {
            // This tool's FSR path is in the game; HelixSR's own setup (FSR way) may have taken
            // our FidelityFX DLL for a game's FSR 3.1 DLL.
            let sc = records::scaler_dir(exe);
            let upscaler = sc.join(records::FfxRole::Upscaler.file_name());
            let taken = text_of(&read_record(&sc), "route").as_deref() == Some("direct")
                || original(&upscaler).exists()
                || helixsr::is_dropin(&upscaler);
            return HxState {
                issues: if taken {
                    vec![HxIssue::TakenOver]
                } else {
                    Vec::new()
                },
                ..HxState::default()
            };
        }
    }
    direct_state(layout)
}

fn is_outdated(state: &HxState, folder: &HelixSrFolder) -> bool {
    if !folder.ready() {
        return false;
    }
    for path in &state.dll_files {
        // The game's own file where the drop-in was (a game update) is `GameUpdated`, not a
        // HelixSR build to compare.
        if state.way == Some(HxWay::Direct) && !helixsr::is_dropin(path) {
            continue;
        }
        // HelixSR 3.0's FSR drop-in is HLX FSR 4: compared with the folder's HLX FSR 4; its
        // version is the install record's.
        let hlx = helixsr::is_hlx(path);
        let source = if hlx {
            folder.hlx_dll.as_deref()
        } else {
            Some(folder.dll.as_path())
        };
        let Some(source) = source else {
            return true;
        };
        let version = if hlx {
            state.version.clone()
        } else {
            helixsr::dll_version(path)
        };
        if version != folder.version {
            return true;
        }
        if let (Ok(a), Ok(b)) = (fs::metadata(path), fs::metadata(source))
            && a.len() != b.len()
        {
            return true;
        }
    }
    false
}

/// HelixSR's install in the game (any way, any HelixSR generation) and what is wrong with it.
/// With the HelixSR folder given, an install of another build than the folder's is reported as
/// [`HxIssue::Outdated`].
pub fn hx_state(layout: &GameLayout, folder: Option<&HelixSrFolder>) -> HxState {
    let mut state = detect(layout);
    if let Some(folder) = folder
        && state.way.is_some()
        && is_outdated(&state, folder)
    {
        state.issues.push(HxIssue::Outdated);
    }
    state
}

// ---- frame generation ------------------------------------------------------------------------

/// Why HelixSR's frame generation cannot be switched here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FgBlock {
    /// The HelixSR folder has no frame generation (neither HelixSR 2.0's nor 3.4's).
    NoFolder,
    /// HelixSR Scaler (of the release's kind: 2.0, or a 3.x install for 3.4) is not installed
    /// in the game.
    NotInstalled,
    /// The game has no DLSS Frame Generation (`sl.dlss_g.dll`) to replace.
    NoDlssFrameGen,
    /// HelixSR 2.0: the setup has not built frame generation (and the game has none of its
    /// files).
    NotBuilt,
    /// HelixSR 3.4: nothing is built; the game's HelixSR Scaler install lacks the frame
    /// generation files (installed from a release without them, or they were deleted): update
    /// the install.
    FilesMissing,
}

/// Why [`set_frame_generation`] would refuse (for the release's [`FrameGenKind`]). `NotBuilt`
/// only blocks switching it on (2.0); 3.4 is gated on HelixSR Scaler's install, the game's
/// DLSS Frame Generation and the frame generation files being in the game
/// ([`FgBlock::FilesMissing`]).
pub fn frame_generation_block(layout: &GameLayout, folder: &HelixSrFolder) -> Option<FgBlock> {
    match folder.frame_gen_kind() {
        FrameGenKind::Custom => custom_block(layout),
        FrameGenKind::Dlssg => {
            let Some(fg) = frame_generation_state(layout) else {
                return Some(FgBlock::NotInstalled);
            };
            if !layout.dlss_fg {
                return Some(FgBlock::NoDlssFrameGen);
            }
            if !fg.files && !folder.fg_ready() {
                return Some(FgBlock::NotBuilt);
            }
            None
        }
        FrameGenKind::None => Some(FgBlock::NoFolder),
    }
}

/// HelixSR Scaler's 3.x install record, when the game has one.
fn ngx_record(layout: &GameLayout) -> Option<ScalerFiles> {
    hscaler_record(layout.exe_dir.as_deref()?).filter(|r| r.ngx)
}

fn custom_block(layout: &GameLayout) -> Option<FgBlock> {
    let Some(exe) = layout
        .exe_dir
        .as_deref()
        .filter(|_| ngx_record(layout).is_some())
    else {
        return Some(FgBlock::NotInstalled);
    };
    if !layout.dlss_fg {
        return Some(FgBlock::NoDlssFrameGen);
    }
    if !exe.join(helixsr::CUSTOM_FG_DLL).is_file() {
        return Some(FgBlock::FilesMissing);
    }
    None
}

/// Switches HelixSR's frame generation on or off in a game with HelixSR Scaler.
///
/// * HelixSR 2.0 ([`FrameGenKind::Dlssg`]): through the release's own installer (it only
///   changes `OptiScaler.ini`'s `[FrameGen]` choice and, when they are missing, copies frame
///   generation's files from the HelixSR folder). Returns the installer's messages.
/// * HelixSR 3.4 ([`FrameGenKind::Custom`]): the installer cannot switch it, so
///   `OptiScaler.ini` is written directly ([`hxscaler::set_fg`]); `bridge` is not used and no
///   message is returned. On needs the game's DLSS Frame Generation and the files in the game;
///   off only needs the HelixSR Scaler install (and leaves another frame generation the user
///   picked alone).
pub fn set_frame_generation(
    layout: &GameLayout,
    folder: &HelixSrFolder,
    on: bool,
    bridge: &Bridge<'_>,
) -> Result<Vec<String>, HxInstallError> {
    if folder.frame_gen_kind() == FrameGenKind::Custom {
        match custom_block(layout) {
            Some(FgBlock::NotInstalled) => {
                return Err(HxInstallError::FrameGenerationUnavailable(
                    FgBlock::NotInstalled,
                ));
            }
            Some(block) if on => return Err(HxInstallError::FrameGenerationUnavailable(block)),
            _ => {}
        }
        let exe = layout
            .exe_dir
            .as_deref()
            .ok_or(HxInstallError::FrameGenerationUnavailable(
                FgBlock::NotInstalled,
            ))?;
        hxscaler::set_fg(exe, on).map_err(scaler_error)?;
        return Ok(Vec::new());
    }
    match frame_generation_block(layout, folder) {
        Some(FgBlock::NotBuilt) if !on => {}
        Some(block) => return Err(HxInstallError::FrameGenerationUnavailable(block)),
        None => {}
    }
    let exe = layout
        .exe_dir
        .clone()
        .ok_or(HxInstallError::FrameGenerationUnavailable(
            FgBlock::NotInstalled,
        ))?;
    let answer = bridge.run(folder, &Command::ScalerFg { game: exe, on })?;
    Ok(answer.messages)
}

/// Why [`set_custom_frame_generation_config`] refused.
#[derive(Debug, thiserror::Error)]
pub enum FgConfigWriteError {
    /// Frame generation is not available in this game.
    #[error("frame generation is unavailable: {0:?}")]
    Unavailable(FgBlock),
    /// A value is out of range, or a file could not be read or written.
    #[error(transparent)]
    Settings(#[from] hxscaler::HxScalerError),
}

/// Writes the frame generation settings of a game with HelixSR 3.4's frame generation
/// (multiplier, dynamic mode, cap, scene change, latency pacing, pause in menu): the same gate
/// as switching it on, minus the game's DLSS Frame Generation (settings can be prepared
/// before). Every value is checked before anything is written.
pub fn set_custom_frame_generation_config(
    layout: &GameLayout,
    folder: &HelixSrFolder,
    config: &hxscaler::FgConfig,
) -> Result<(), FgConfigWriteError> {
    if folder.frame_gen_kind() != FrameGenKind::Custom {
        return Err(FgConfigWriteError::Unavailable(FgBlock::NoFolder));
    }
    let exe = layout
        .exe_dir
        .as_deref()
        .filter(|_| ngx_record(layout).is_some())
        .ok_or(FgConfigWriteError::Unavailable(FgBlock::NotInstalled))?;
    if !exe.join(helixsr::CUSTOM_FG_DLL).is_file() {
        return Err(FgConfigWriteError::Unavailable(FgBlock::FilesMissing));
    }
    hxscaler::write_fg_config(exe, config)?;
    Ok(())
}

/// A failure of `OptiScaler.ini` as the install functions report it.
fn scaler_error(error: hxscaler::HxScalerError) -> HxInstallError {
    use hxscaler::HxScalerError as E;
    match error {
        E::Read { path, source } => HxInstallError::Io { path, source },
        E::Ini(e) => HxInstallError::Ini(e),
        E::Write(e) => HxInstallError::Fs(e),
        E::Setting(_) | E::FgConfig(_) => HxInstallError::Io {
            path: PathBuf::from(hxscaler::OPTI_INI),
            source: io::Error::new(io::ErrorKind::InvalidInput, error.to_string()),
        },
    }
}

// ---- the transaction -------------------------------------------------------------------------

enum Undo {
    /// A folder this transaction created.
    Dir(PathBuf),
    /// The staging folder (removed with whatever is left in it).
    Staging(PathBuf),
    /// An empty folder this transaction removed.
    DirRemoved(PathBuf),
    /// A file or folder moved from `from` to `to`.
    Moved { from: PathBuf, to: PathBuf },
    /// A file this transaction created.
    Created(PathBuf),
    /// A file edited in place; its earlier content.
    Contents { path: PathBuf, bytes: Vec<u8> },
}

static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Carries out file operations and remembers how to undo each one.
struct Txn {
    anchor: PathBuf,
    staging: Option<PathBuf>,
    stashed: usize,
    journal: Vec<Undo>,
    ops: usize,
    fail_at: Option<usize>,
}

fn injected(step: usize) -> HxInstallError {
    HxInstallError::Io {
        path: PathBuf::from(format!("<fault injected at step {step}>")),
        source: io::Error::other("fault injected"),
    }
}

impl Txn {
    fn new(anchor: PathBuf, fail_at: Option<usize>) -> Self {
        Self {
            anchor,
            staging: None,
            stashed: 0,
            journal: Vec::new(),
            ops: 0,
            fail_at,
        }
    }

    /// Counts a step that changes the disk (and fails it when a fault is injected there).
    fn tick(&mut self) -> Result<(), HxInstallError> {
        if self.fail_at == Some(self.ops) {
            return Err(injected(self.ops));
        }
        self.ops += 1;
        Ok(())
    }

    fn mkdir_all(&mut self, dir: &Path) -> Result<(), HxInstallError> {
        let mut missing = Vec::new();
        let mut current = dir;
        while !current.is_dir() {
            missing.push(current);
            match current.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => current = parent,
                _ => break,
            }
        }
        for directory in missing.into_iter().rev() {
            self.tick()?;
            fs::create_dir(directory).map_err(io_err(directory))?;
            self.journal.push(Undo::Dir(directory.to_path_buf()));
        }
        Ok(())
    }

    fn staging(&mut self) -> Result<PathBuf, HxInstallError> {
        if let Some(dir) = &self.staging {
            return Ok(dir.clone());
        }
        loop {
            let n = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = self
                .anchor
                .join(format!("{STAGING_PREFIX}{}-{n}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    self.journal.push(Undo::Staging(dir.clone()));
                    self.staging = Some(dir.clone());
                    return Ok(dir);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_err(&dir)(e)),
            }
        }
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), HxInstallError> {
        if present(to) {
            return Err(io_err(to)(io::Error::from(io::ErrorKind::AlreadyExists)));
        }
        self.tick()?;
        fs::rename(from, to).map_err(io_err(from))?;
        self.journal.push(Undo::Moved {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
        });
        Ok(())
    }

    /// Moves a file, link or folder out of the way until the transaction ends.
    fn stash(&mut self, path: &Path) -> Result<(), HxInstallError> {
        if !present(path) {
            return Ok(());
        }
        let staging = self.staging()?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.stashed += 1;
        let to = staging.join(format!("{}-{name}", self.stashed));
        self.rename(path, &to)
    }

    /// Moves `from` to `to`; whatever is at `to` is kept until the end of the transaction.
    fn move_to(&mut self, from: &Path, to: &Path) -> Result<(), HxInstallError> {
        if let Some(parent) = to.parent() {
            self.mkdir_all(parent)?;
        }
        self.stash(to)?;
        self.rename(from, to)
    }

    fn copy(&mut self, src: &Path, dst: &Path) -> Result<(), HxInstallError> {
        if let Some(parent) = dst.parent() {
            self.mkdir_all(parent)?;
        }
        if present(dst) {
            if dst.is_file() && fsx::files_identical(src, dst)? {
                return Ok(());
            }
            self.stash(dst)?;
        }
        self.tick()?;
        fsx::copy_verified(src, dst)?;
        self.journal.push(Undo::Created(dst.to_path_buf()));
        Ok(())
    }

    fn write(&mut self, dst: &Path, bytes: &[u8]) -> Result<(), HxInstallError> {
        if let Some(parent) = dst.parent() {
            self.mkdir_all(parent)?;
        }
        match fs::symlink_metadata(dst) {
            Ok(meta) if meta.is_file() => {
                let old = fs::read(dst).map_err(io_err(dst))?;
                if old == bytes {
                    return Ok(());
                }
                self.tick()?;
                fsx::atomic_write(dst, bytes)?;
                self.journal.push(Undo::Contents {
                    path: dst.to_path_buf(),
                    bytes: old,
                });
            }
            Ok(_) => {
                self.stash(dst)?;
                self.tick()?;
                fsx::atomic_write(dst, bytes)?;
                self.journal.push(Undo::Created(dst.to_path_buf()));
            }
            Err(_) => {
                self.tick()?;
                fsx::atomic_write(dst, bytes)?;
                self.journal.push(Undo::Created(dst.to_path_buf()));
            }
        }
        Ok(())
    }

    /// Deletes a file or link (kept until the end of the transaction); false when none is there.
    fn remove(&mut self, path: &Path) -> Result<bool, HxInstallError> {
        match fs::symlink_metadata(path) {
            Err(_) => Ok(false),
            Ok(meta) if meta.is_dir() => Err(HxInstallError::NotAFile(path.to_path_buf())),
            Ok(_) => {
                self.stash(path)?;
                Ok(true)
            }
        }
    }

    /// Deletes a whole folder (kept until the end of the transaction).
    fn remove_tree(&mut self, path: &Path) -> Result<(), HxInstallError> {
        self.stash(path)
    }

    /// Removes an empty folder; false when there is none or it holds something.
    fn rmdir(&mut self, path: &Path) -> Result<bool, HxInstallError> {
        let is_empty_dir = fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
            && fs::read_dir(path).is_ok_and(|mut r| r.next().is_none());
        if !is_empty_dir {
            return Ok(false);
        }
        self.tick()?;
        fs::remove_dir(path).map_err(io_err(path))?;
        self.journal.push(Undo::DirRemoved(path.to_path_buf()));
        Ok(true)
    }

    /// Writes HelixSR's settings into `dst`, keeping the lines it already has.
    fn put_settings(
        &mut self,
        dst: &Path,
        values: &BTreeMap<String, String>,
    ) -> Result<(), HxInstallError> {
        let scratch = self.staging()?.join("helixsr.ini.scratch");
        if dst.is_file() {
            fs::copy(dst, &scratch).map_err(io_err(&scratch))?;
        }
        hxsettings::write(&scratch, values)?;
        if scratch.is_file() {
            let bytes = fs::read(&scratch).map_err(io_err(&scratch))?;
            self.write(dst, &bytes)?;
        }
        let _ = fs::remove_file(&scratch);
        let _ = fs::remove_file(fsx::backup_path(&scratch));
        Ok(())
    }

    /// Undoes every step in reverse order; returns the paths that could not be restored.
    fn rollback(self) -> Vec<PathBuf> {
        let mut failed = Vec::new();
        for undo in self.journal.into_iter().rev() {
            match undo {
                Undo::Dir(dir) => match fs::remove_dir(&dir) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => failed.push(dir),
                },
                Undo::Staging(dir) => match fs::remove_dir_all(&dir) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => failed.push(dir),
                },
                Undo::DirRemoved(dir) => {
                    if fs::create_dir(&dir).is_err() && !dir.is_dir() {
                        failed.push(dir);
                    }
                }
                Undo::Moved { from, to } => {
                    if present(&from) || fs::rename(&to, &from).is_err() {
                        failed.push(from);
                    }
                }
                Undo::Created(path) => match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => failed.push(path),
                },
                Undo::Contents { path, bytes } => {
                    if fsx::atomic_write(&path, &bytes).is_err() {
                        failed.push(path);
                    }
                }
            }
        }
        for path in &failed {
            log::error!("could not undo the change to {}", path.display());
        }
        failed
    }

    fn fail(self, cause: HxInstallError) -> HxInstallError {
        let paths = self.rollback();
        if paths.is_empty() {
            cause
        } else {
            HxInstallError::RollbackIncomplete {
                cause: Box::new(cause),
                paths,
            }
        }
    }

    /// Ends the transaction: the files moved out of the way are deleted.
    fn commit(self) {
        if let Some(staging) = self.staging
            && let Err(e) = fs::remove_dir_all(&staging)
        {
            log::warn!("could not delete {}: {e}", staging.display());
        }
    }
}

// ---- plan --------------------------------------------------------------------------------------

/// What [`plan_helixsr`] needs besides the game and the HelixSR folder.
#[derive(Debug, Clone)]
pub struct HxInputs<'a> {
    /// The game's install folder (the HelixSR installer scans it).
    pub game_dir: &'a Path,
    /// Names the game is known by (for OptiScaler's compatibility list).
    pub game_names: &'a [&'a str],
    /// OptiScaler's file name picked by hand.
    pub chosen_name: Option<&'a str>,
    /// Names the user's `WINEDLLOVERRIDES` keeps from loading natively.
    pub blocked: &'a [&'a str],
    /// Name from the remote compatibility database.
    pub db_name: Option<&'a str>,
    /// The PC's main GPU is NVIDIA (the DLSS way needs one).
    pub nvidia_gpu: bool,
    /// The user accepted the anti-cheat risk of HelixSR Scaler.
    pub anticheat_ok: bool,
    /// HelixSR's frame generation requested on or off (HelixSR 2.0's Scaler); `None`: an
    /// update keeps it as it was, a new install is off.
    pub fg: Option<bool>,
    /// The `installed_by` value recorded by 1.x installs.
    pub installed_by: &'a str,
}

impl<'a> HxInputs<'a> {
    /// Inputs with nothing chosen by hand, no NVIDIA GPU and no anti-cheat confirmation.
    pub fn new(game_dir: &'a Path) -> Self {
        Self {
            game_dir,
            game_names: &[],
            chosen_name: None,
            blocked: &[],
            db_name: None,
            nvidia_gpu: false,
            anticheat_ok: false,
            fg: None,
            installed_by: INSTALLED_BY,
        }
    }
}

/// What kind of change an install is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HxInstallKind {
    /// No HelixSR in the game before.
    Install,
    /// HelixSR was installed another way before; that install is taken out first.
    Switch,
    /// The same way again: updates and repairs (a new OptiScaler file name is an update that
    /// installs afresh).
    Update,
}

/// An install prepared by [`plan_helixsr`]: what will be done, before anything is touched.
#[derive(Debug, Clone, PartialEq)]
pub struct HxPlan {
    /// The game.
    pub layout: GameLayout,
    /// The HelixSR folder the plan was made for.
    pub folder: PathBuf,
    /// The way to install.
    pub way: HxWay,
    /// Install, switch or update.
    pub kind: HxInstallKind,
    /// The way installed in the game now.
    pub current: Option<HxWay>,
    /// The game's install folder.
    pub game_dir: PathBuf,
    /// The folder of the game's `.exe`.
    pub exe_dir: Option<PathBuf>,
    /// The release's own installer does the work (HelixSR 2.0 and newer).
    pub via_bridge: bool,
    /// OptiScaler's file name next to the `.exe` (OptiScaler and Scaler ways).
    pub optiscaler_name: Option<String>,
    /// Why that name.
    pub name_reason: Option<NameReason>,
    /// OptiScaler's previous file name when it changes.
    pub renamed_from: Option<String>,
    /// The game's FSR 3.1 DLLs the FSR drop-in replaces.
    pub targets: Vec<PathBuf>,
    /// Files the install puts into the game (exact for 1.x; for the release's installer only
    /// what is known beforehand).
    pub placed: Vec<PathBuf>,
    /// Game files that will be moved aside (from, to).
    pub moved_aside: Vec<(PathBuf, PathBuf)>,
    /// The DLL name that needs a `WINEDLLOVERRIDES` entry.
    pub override_add: Option<String>,
    /// The DLL name whose `WINEDLLOVERRIDES` entry is no longer needed.
    pub override_remove: Option<String>,
    /// The anti-cheat confirmation is required (HelixSR Scaler in a game with an anti-cheat).
    pub anticheat_required: bool,
    /// The user confirmed it.
    pub anticheat_ok: bool,
    /// HelixSR's frame generation to pass to the installer (`None`: leave it).
    pub fg: Option<bool>,
    /// HelixSR Scaler's version, from its DLL.
    pub scaler_version: Option<String>,
    /// HelixSR's version, from the folder.
    pub version: Option<String>,
    /// The `installed_by` value 1.x installs record.
    pub installed_by: String,
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn pick_name(
    layout: &GameLayout,
    exe: &Path,
    current: &HxState,
    inputs: &HxInputs<'_>,
) -> naming::NameChoice {
    let own = current
        .optiscaler_name
        .as_deref()
        .filter(|_| current.way.is_some_and(HxWay::uses_optiscaler_name));
    let is_ours = |n: &str| own == Some(n);
    let beside: Vec<&str> = naming::NAMES
        .iter()
        .copied()
        .filter(|n| is_ours(n) || helixsr::is_optiscaler(&exe.join(n)))
        .collect();
    let foreign: Vec<&str> = naming::NAMES
        .iter()
        .copied()
        .filter(|n| !is_ours(n) && present(&exe.join(n)) && !helixsr::is_optiscaler(&exe.join(n)))
        .collect();
    naming::choose_name(&NameInputs {
        is_vulkan: layout.api == Some(Api::Vulkan),
        game_names: inputs.game_names,
        chosen: inputs.chosen_name,
        blocked: inputs.blocked,
        optiscaler_beside: &beside,
        foreign_beside: &foreign,
        db_name: inputs.db_name,
    })
}

fn legacy_preview(
    plan: &mut HxPlan,
    folder: &HelixSrFolder,
    exe: Option<&Path>,
    name: Option<&str>,
) {
    match plan.way {
        HxWay::Direct => {
            for target in plan.targets.clone() {
                if !helixsr::is_dropin(&target) {
                    plan.moved_aside.push((target.clone(), original(&target)));
                }
                plan.placed.push(target);
            }
        }
        HxWay::OptiScaler => {
            let (Some(exe), Some(name)) = (exe, name) else {
                return;
            };
            let hx = exe.join(HX_FOLDER);
            let target = exe.join(name);
            if present(&target) && !helixsr::is_optiscaler(&target) {
                plan.moved_aside
                    .push((target.clone(), hx.join(BACKUP).join(name)));
            }
            plan.placed.push(target);
            plan.placed.extend(
                helixsr::OPTI_EXTRA
                    .iter()
                    .map(|n| exe.join(n))
                    .filter(|p| !p.exists()),
            );
            if !exe.join(OPTI_INI).is_file() {
                plan.placed.push(exe.join(OPTI_INI));
            }
            plan.placed.extend(
                [OWN, OWN_SR, AMD_FSR_COPY, helixsr::AMD_FG]
                    .iter()
                    .map(|n| hx.join(n)),
            );
        }
        HxWay::Dlss => {
            let Some(exe) = exe else { return };
            let backup = exe.join(HX_FOLDER).join(BACKUP);
            for (file, ours) in [
                (helixsr::LOADER, helixsr::is_loader as FileCheck),
                (CORE, helixsr::is_helixsr),
            ] {
                let path = exe.join(file);
                if path.exists() && !ours(&path) {
                    plan.moved_aside.push((path.clone(), backup.join(file)));
                }
                plan.placed.push(path);
            }
        }
        HxWay::Scaler => {}
    }
    let _ = folder;
}

/// Checks that the way can be installed and describes what the install will do. Nothing is
/// touched.
pub fn plan_helixsr(
    layout: &GameLayout,
    folder: &HelixSrFolder,
    way: HxWay,
    inputs: &HxInputs<'_>,
) -> Result<HxPlan, HxInstallError> {
    if layout.platform == Platform::NativeLinux {
        return Err(HxInstallError::NativeLinux);
    }
    if matches!(issues::state(layout), InstallState::Scaler { .. }) {
        return Err(HxInstallError::ScalerInstallPresent);
    }
    if let Some(problem @ (Problem::NotHelixSr | Problem::TooOld)) = folder.problem() {
        return Err(HxInstallError::FolderUnusable(problem));
    }
    let allowed = layout
        .ways(folder.has_loader(), folder.modern())
        .contains(&Way::from(way));
    if !allowed {
        return Err(HxInstallError::WayUnavailable(way));
    }
    if way == HxWay::Dlss && !inputs.nvidia_gpu {
        return Err(HxInstallError::DlssNeedsNvidia);
    }
    let missing = folder.missing_for(way.into());
    if !missing.is_empty() {
        return Err(HxInstallError::MissingFiles(missing));
    }
    if !folder.can_install(way.into()) {
        return Err(HxInstallError::NotBuilt);
    }
    let current = hx_state(layout, Some(folder));
    let exe = layout.exe_dir.as_deref();
    let choice = if way.uses_optiscaler_name() {
        let exe = exe.ok_or(HxInstallError::WayUnavailable(way))?;
        Some(pick_name(layout, exe, &current, inputs))
    } else {
        None
    };
    let name = choice.as_ref().map(|c| c.name.clone());
    let previous_name = current
        .optiscaler_name
        .clone()
        .filter(|_| current.way.is_some_and(HxWay::uses_optiscaler_name));
    let renamed_from = if current.way == Some(way) && way.uses_optiscaler_name() {
        previous_name.clone().filter(|p| Some(p) != name.as_ref())
    } else {
        None
    };
    let kind = match current.way {
        None => HxInstallKind::Install,
        Some(c) if c != way => HxInstallKind::Switch,
        Some(_) => HxInstallKind::Update,
    };
    let anticheat_required = way == HxWay::Scaler && !layout.anti_cheat.is_empty();
    let fg = frame_generation_request(layout, folder, way, &current, inputs.fg)?;
    let mut plan = HxPlan {
        layout: layout.clone(),
        folder: folder.path.clone(),
        way,
        kind,
        current: current.way,
        game_dir: inputs.game_dir.to_path_buf(),
        exe_dir: layout.exe_dir.clone(),
        via_bridge: folder.modern(),
        name_reason: choice.as_ref().map(|c| c.reason),
        override_add: name.clone().filter(|n| needs_override(n)),
        override_remove: previous_name.filter(|p| needs_override(p) && Some(p) != name.as_ref()),
        optiscaler_name: name.clone(),
        renamed_from,
        targets: if way == HxWay::Direct {
            layout.fsr_targets.clone()
        } else {
            Vec::new()
        },
        placed: Vec::new(),
        moved_aside: Vec::new(),
        anticheat_required,
        anticheat_ok: inputs.anticheat_ok,
        fg,
        scaler_version: (way == HxWay::Scaler)
            .then(|| folder.scaler_version())
            .flatten(),
        version: folder.version.clone(),
        installed_by: inputs.installed_by.to_owned(),
    };
    if folder.modern() {
        match (way, exe, name.as_deref()) {
            (HxWay::Scaler, Some(exe), Some(name)) => {
                plan.placed.push(exe.join(name));
                plan.placed.push(exe.join(if folder.layout == Layout::Ngx {
                    helixsr::NGX_DIR
                } else {
                    HX_FSRFG
                }));
            }
            _ => plan.placed.clone_from(&plan.targets),
        }
    } else {
        legacy_preview(&mut plan, folder, exe, name.as_deref());
    }
    Ok(plan)
}

/// The frame-generation flag to pass to the installer: the request (gated as
/// [`frame_generation_block`] gates it), else "keep it on" for an update of an install that has
/// it on.
fn frame_generation_request(
    layout: &GameLayout,
    folder: &HelixSrFolder,
    way: HxWay,
    current: &HxState,
    requested: Option<bool>,
) -> Result<Option<bool>, HxInstallError> {
    if way != HxWay::Scaler {
        return Ok(None);
    }
    if folder.frame_gen_kind() == FrameGenKind::Custom {
        // HelixSR 3.4: its files come with the package; the choice is written to
        // `OptiScaler.ini` after the installer ran (the installer ignores `--fg`)
        return match requested {
            Some(true) if !layout.dlss_fg => Err(HxInstallError::FrameGenerationUnavailable(
                FgBlock::NoDlssFrameGen,
            )),
            Some(value) => Ok(Some(value)),
            None => Ok((current.way == Some(HxWay::Scaler)
                && layout.dlss_fg
                && layout
                    .exe_dir
                    .as_deref()
                    .and_then(hxscaler::fg_choice)
                    .is_some_and(|choice| choice == FgChoice::HelixSr))
            .then_some(true)),
        };
    }
    match requested {
        Some(true) => {
            if folder.layout != Layout::Modern {
                return Err(HxInstallError::FrameGenerationUnavailable(
                    FgBlock::NoFolder,
                ));
            }
            if !layout.dlss_fg {
                return Err(HxInstallError::FrameGenerationUnavailable(
                    FgBlock::NoDlssFrameGen,
                ));
            }
            if !(current.fg_files || folder.fg_ready()) {
                return Err(HxInstallError::FrameGenerationUnavailable(
                    FgBlock::NotBuilt,
                ));
            }
            Ok(Some(true))
        }
        Some(false) => Ok(Some(false)),
        None => Ok((current.way == Some(HxWay::Scaler)
            && folder.layout == Layout::Modern
            && current.fg == Some(true))
        .then_some(true)),
    }
}

// ---- outcomes --------------------------------------------------------------------------------

/// What an install did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HxOutcome {
    /// The way now installed.
    pub way: HxWay,
    /// Install, switch or update.
    pub kind: HxInstallKind,
    /// The way that was installed before and taken out first.
    pub switched_from: Option<HxWay>,
    /// HelixSR's version, from the HelixSR folder.
    pub version: Option<String>,
    /// OptiScaler's file name next to the `.exe`.
    pub optiscaler_name: Option<String>,
    /// OptiScaler's previous file name when it changed.
    pub renamed_from: Option<String>,
    /// Game files moved aside by this install (file names).
    pub moved_aside: Vec<String>,
    /// Files the user replaced by hand that were left as they are.
    pub kept: Vec<String>,
    /// The game had put its own file back where HelixSR's was; it was moved aside again.
    pub game_file_repaired: bool,
    /// HelixSR's drop-in found without a `.original.dll`, updated in place.
    pub no_backup: Vec<PathBuf>,
    /// HelixSR's settings were carried over from the way installed before.
    pub settings_carried: bool,
    /// How `OptiScaler.ini` came to be (1.x OptiScaler way, first install).
    pub ini: Option<IniOrigin>,
    /// `OptiScaler.ini` had been deleted since the last install and was created again.
    pub ini_recreated: bool,
    /// The game has an `OptiScaler.ini` of its own that HelixSR's FSR or DLSS way does not use.
    pub foreign_optiscaler: bool,
    /// The release's installer's messages.
    pub messages: Vec<String>,
    /// The DLL name that needs a `WINEDLLOVERRIDES` entry (the caller makes sure it is there).
    pub override_add: Option<String>,
    /// The DLL name whose `WINEDLLOVERRIDES` entry the caller should take out.
    pub override_remove: Option<String>,
    /// HelixSR Scaler way: HelixSR's frame generation was on in the game before the install
    /// (`OptiScaler.ini` picked it, under any of its provider names); `None` when the game had
    /// no HelixSR Scaler install or no `OptiScaler.ini`. The release's installer turns it off
    /// on an update (3.0 - 3.3 to 3.4: its provider name is gone), so a caller that did not
    /// ask for a state can put this one back with [`set_frame_generation`].
    pub fg_before: Option<bool>,
    /// HelixSR's frame generation is on in the game after the install (`None` as above).
    pub fg_after: Option<bool>,
}

impl HxOutcome {
    fn new(plan: &HxPlan) -> Self {
        Self {
            way: plan.way,
            kind: plan.kind,
            switched_from: None,
            version: plan.version.clone(),
            optiscaler_name: plan.optiscaler_name.clone(),
            renamed_from: plan.renamed_from.clone(),
            moved_aside: Vec::new(),
            kept: Vec::new(),
            game_file_repaired: false,
            no_backup: Vec::new(),
            settings_carried: false,
            ini: None,
            ini_recreated: false,
            foreign_optiscaler: false,
            messages: Vec::new(),
            override_add: plan.override_add.clone(),
            override_remove: plan.override_remove.clone(),
            fg_before: None,
            fg_after: None,
        }
    }
}

/// What a removal did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HxRemoveOutcome {
    /// The way that was installed.
    pub way: Option<HxWay>,
    /// The release's installer removed HelixSR Scaler.
    pub via_bridge: bool,
    /// The release's installer's messages.
    pub messages: Vec<String>,
    /// Game files put back (names relative to where they belong).
    pub restored: Vec<String>,
    /// The file under OptiScaler's name is no longer OptiScaler; it was left in place.
    pub optiscaler_replaced: bool,
    /// Drop-in targets where the game's own (updated) file is in place: left as they are.
    pub left_in_place: Vec<PathBuf>,
    /// HelixSR's drop-ins that had no `.original.dll` (nothing to put back).
    pub no_backup: Vec<PathBuf>,
    /// HelixSR's settings file was the user's and stays.
    pub settings_kept: bool,
    /// The `my-fsr` folder holds the user's files and stays.
    pub my_fsr_kept: bool,
    /// The DLL name whose `WINEDLLOVERRIDES` entry the caller should take out.
    pub override_remove: Option<String>,
}

// ---- removal ---------------------------------------------------------------------------------

/// What happens to `helixsr.ini` on removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsMode {
    /// HelixSR's untouched template goes, the user's settings stay.
    Keep,
    /// Always removed (the user asked).
    Remove,
    /// Removed because they are written again next to the new install.
    Move,
}

/// `helixsr.ini` next to a removed install; true when it stays (the user's).
fn finish_settings(
    txn: &mut Txn,
    dir: &Path,
    record: &Record,
    mode: SettingsMode,
) -> Result<bool, HxInstallError> {
    let path = dir.join(hxsettings::INI);
    if !path.is_file() {
        return Ok(false);
    }
    let untouched = text_of(record, "ini_made")
        .filter(|made| !made.is_empty())
        .is_some_and(|made| fsx::sha256_file(&path).is_ok_and(|sha| sha == made));
    if mode != SettingsMode::Keep || untouched || hxsettings::is_empty(&path) {
        txn.remove(&path)?;
        return Ok(false);
    }
    Ok(true)
}

/// A file of a removed install that moved into a backup: put back, unless the game has its own
/// there again.
fn put_back_moved(
    txn: &mut Txn,
    store: &Path,
    exe: &Path,
    names: &[String],
    out: &mut HxRemoveOutcome,
) -> Result<(), HxInstallError> {
    for name in names.iter().filter(|n| safe_name(n)) {
        let saved = store.join(name);
        if !present(&saved) {
            continue;
        }
        let target = exe.join(name);
        if target.exists() {
            txn.remove(&saved)?; // the game has its current file in place already
        } else {
            txn.move_to(&saved, &target)?;
            out.restored.push(name.clone());
        }
    }
    Ok(())
}

fn remove_my_fsr(
    txn: &mut Txn,
    hx: &Path,
    out: &mut HxRemoveOutcome,
) -> Result<(), HxInstallError> {
    let dir = hx.join(helixsr::MY_FSR);
    let note = dir.join(MY_FSR_NOTE);
    if note.is_file() {
        txn.remove(&note)?;
    }
    if present(&dir) && !txn.rmdir(&dir)? {
        out.my_fsr_kept = true;
    }
    Ok(())
}

fn remove_optiscaler_way(
    txn: &mut Txn,
    exe: &Path,
    mode: SettingsMode,
    out: &mut HxRemoveOutcome,
) -> Result<(), HxInstallError> {
    let hx = exe.join(HX_FOLDER);
    if !hx.join(HX_MARKER).is_file() {
        return Ok(());
    }
    let record = read_record(&hx);
    let name = text_of(&record, "optiscaler")
        .filter(|n| safe_name(n))
        .unwrap_or_else(|| "dxgi.dll".to_owned());
    let opti = exe.join(&name);
    if opti.exists() && !helixsr::is_optiscaler(&opti) {
        out.optiscaler_replaced = true;
    } else {
        txn.remove(&opti)?;
    }
    let saved_ini = hx.join(BACKUP).join(OPTI_INI);
    if text_of(&record, "ini").as_deref() == Some("created") {
        txn.remove(&exe.join(OPTI_INI))?;
        txn.remove(&exe.join(OPTI_LOG))?;
    } else if saved_ini.is_file() {
        txn.move_to(&saved_ini, &exe.join(OPTI_INI))?;
        out.restored.push(OPTI_INI.to_owned());
    }
    for created in list_of(&record, "created").iter().filter(|n| safe_name(n)) {
        txn.remove(&exe.join(created))?;
    }
    put_back_moved(txn, &hx.join(BACKUP), exe, &list_of(&record, "moved"), out)?;
    for file in [OWN, OWN_SR, AMD_FSR_COPY, helixsr::AMD_FG, LOG]
        .into_iter()
        .chain(NETWORK_FILES)
    {
        txn.remove(&hx.join(file))?;
    }
    for file in OLD_COPIES {
        if helixsr::is_helixsr(&hx.join(file)) {
            txn.remove(&hx.join(file))?;
        }
    }
    if finish_settings(txn, &hx, &record, mode)? {
        out.settings_kept = true;
    }
    txn.remove(&hx.join(HX_MARKER))?;
    remove_my_fsr(txn, &hx, out)?;
    txn.rmdir(&hx.join(BACKUP))?;
    txn.rmdir(&hx)?;
    Ok(())
}

fn remove_dlss_way(
    txn: &mut Txn,
    exe: &Path,
    mode: SettingsMode,
    out: &mut HxRemoveOutcome,
) -> Result<(), HxInstallError> {
    let hx = exe.join(HX_FOLDER);
    let record = read_record(&hx);
    if text_of(&record, "route").as_deref() != Some("dlss") {
        return Ok(());
    }
    let loader = exe.join(helixsr::LOADER);
    if helixsr::is_loader(&loader) {
        txn.remove(&loader)?;
    }
    let core = exe.join(CORE);
    if helixsr::is_helixsr(&core) {
        txn.remove(&core)?;
    }
    put_back_moved(txn, &hx.join(BACKUP), exe, &list_of(&record, "moved"), out)?;
    if finish_settings(txn, exe, &record, mode)? {
        out.settings_kept = true;
    }
    for path in [
        hx.join(HX_MARKER),
        hx.join(LOG),
        exe.join(LOG),
        exe.join(LOADER_LOG),
    ] {
        txn.remove(&path)?;
    }
    txn.rmdir(&hx.join(BACKUP))?;
    txn.rmdir(&hx)?;
    Ok(())
}

fn remove_direct_way(
    txn: &mut Txn,
    layout: &GameLayout,
    mode: SettingsMode,
    out: &mut HxRemoveOutcome,
) -> Result<(), HxInstallError> {
    for target in &layout.fsr_targets {
        let backup = original(target);
        if !backup.exists() {
            if helixsr::is_dropin(target) {
                out.no_backup.push(target.clone());
            }
            continue;
        }
        if target.exists() && !helixsr::is_dropin(target) {
            out.left_in_place.push(target.clone());
        } else {
            txn.remove(target)?;
            txn.move_to(&backup, target)?;
            out.restored.push(name_of(target));
        }
        let Some(dir) = target.parent() else { continue };
        let record = read_record(dir);
        if finish_settings(txn, dir, &record, mode)? {
            out.settings_kept = true;
        }
        for file in [HX_MARKER, LOG, PREVIOUS_ZIP]
            .into_iter()
            .chain(NETWORK_FILES)
        {
            txn.remove(&dir.join(file))?;
        }
    }
    Ok(())
}

/// Files HelixSR Scaler makes while the game runs; removed with it.
fn scaler_made() -> Vec<String> {
    let mut made: Vec<String> = ["OptiScaler.log", "HelixSR-Scaler-remove.sh", PREVIOUS_ZIP]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    for dir in [HX_FSRFG, helixsr::NGX_DIR] {
        for file in [
            "helixsr.log",
            "helixsr.ini",
            "helixsr-fg/nvexec.log",
            "amd_fidelityfx_upscaler_dx12.amd.dll",
            "k/helixsr.log",
        ] {
            made.push(format!("{dir}/{file}"));
        }
    }
    made
}

/// HelixSR Scaler taken out the way its record describes, the game's files put back.
fn remove_scaler_record(
    txn: &mut Txn,
    exe: &Path,
    out: &mut HxRemoveOutcome,
) -> Result<(), HxInstallError> {
    let Some(record) = hscaler_record(exe) else {
        return Ok(());
    };
    for rel in record.files.iter().cloned().chain(scaler_made()) {
        let Some(rel) = safe_relative(&rel) else {
            continue;
        };
        let target = exe.join(rel);
        if fs::symlink_metadata(&target).is_ok_and(|m| !m.is_dir()) {
            txn.remove(&target)?;
        }
    }
    let dirs: &[&str] = if record.ngx {
        &[HX_FSRFG, helixsr::NGX_DIR]
    } else {
        &[HX_FSRFG]
    };
    for dir in dirs {
        let off = exe.join(dir).join("helixsr-fg.off");
        if present(&off) {
            txn.remove_tree(&off)?;
        }
    }
    let backup = exe.join(HX_SCALER_BACKUP);
    if backup.is_dir() {
        let files: Vec<PathBuf> = WalkDir::new(&backup)
            .follow_links(false)
            .sort_by_file_name()
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| !e.file_type().is_dir())
            .map(walkdir::DirEntry::into_path)
            .collect();
        for item in files {
            if let Ok(rel) = item.strip_prefix(&backup) {
                let target = exe.join(rel);
                txn.move_to(&item, &target)?;
                out.restored.push(rel.to_string_lossy().into_owned());
            }
        }
        txn.remove_tree(&backup)?;
    }
    txn.remove(&exe.join(HX_SCALER_FILES))?;
    let mut folders: BTreeSet<PathBuf> = record
        .files
        .iter()
        .filter_map(|rel| safe_relative(rel))
        .filter_map(|rel| exe.join(rel).parent().map(Path::to_path_buf))
        .collect();
    folders.insert(exe.join(record.helix_dir()));
    let mut folders: Vec<PathBuf> = folders.into_iter().collect();
    folders.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for folder in folders {
        let mut folder = folder;
        while folder != exe && folder.starts_with(exe) && txn.rmdir(&folder)? {
            match folder.parent() {
                Some(parent) => folder = parent.to_path_buf(),
                None => break,
            }
        }
    }
    Ok(())
}

fn remove_current(
    txn: &mut Txn,
    layout: &GameLayout,
    way: HxWay,
    mode: SettingsMode,
    out: &mut HxRemoveOutcome,
) -> Result<(), HxInstallError> {
    let exe = layout.exe_dir.as_deref();
    match (way, exe) {
        (HxWay::Scaler, Some(exe)) => remove_scaler_record(txn, exe, out),
        (HxWay::Dlss, Some(exe)) => remove_dlss_way(txn, exe, mode, out),
        (HxWay::OptiScaler, Some(exe)) => remove_optiscaler_way(txn, exe, mode, out),
        (HxWay::Direct, _) => remove_direct_way(txn, layout, mode, out),
        _ => Ok(()),
    }
}

fn anchor_of(layout: &GameLayout) -> Result<PathBuf, HxInstallError> {
    layout
        .exe_dir
        .clone()
        .or_else(|| {
            layout
                .fsr_targets
                .first()
                .and_then(|t| t.parent())
                .map(Path::to_path_buf)
        })
        .ok_or(HxInstallError::NotInstalled)
}

fn run_remove(
    layout: &GameLayout,
    folder: Option<&HelixSrFolder>,
    bridge: &Bridge<'_>,
    remove_settings: bool,
    fail_at: Option<usize>,
) -> Result<HxRemoveOutcome, HxInstallError> {
    let state = hx_state(layout, None);
    let Some(way) = state.way else {
        return Err(HxInstallError::NotInstalled);
    };
    let mut out = HxRemoveOutcome {
        way: Some(way),
        override_remove: state
            .optiscaler_name
            .clone()
            .filter(|n| way.uses_optiscaler_name() && needs_override(n)),
        ..HxRemoveOutcome::default()
    };
    if way == HxWay::Scaler
        && let (Some(folder), Some(exe)) = (folder, layout.exe_dir.as_ref())
        && folder.modern()
        && folder.bridge.is_file()
    {
        match bridge.run(folder, &Command::Remove { game: exe.clone() }) {
            Ok(answer) => {
                out.via_bridge = true;
                out.messages = answer.messages;
            }
            // The installer cannot be started: HelixSR Scaler's own record says what to remove.
            Err(BridgeError::NotRunnable(_)) => {}
            Err(error) => return Err(error.into()),
        }
    }
    let mode = if remove_settings {
        SettingsMode::Remove
    } else {
        SettingsMode::Keep
    };
    let mut txn = Txn::new(anchor_of(layout)?, fail_at);
    match remove_current(&mut txn, layout, way, mode, &mut out) {
        Ok(()) => {
            txn.commit();
            Ok(out)
        }
        Err(error) => Err(txn.fail(error)),
    }
}

/// Removes HelixSR from the game and puts the game's files back. HelixSR 1.x installs and the
/// FSR drop-in are removed here from their records; HelixSR Scaler (2.0 and newer) through the
/// release's own installer when `folder` is given (the record `HelixSR-Scaler.files` finishes
/// the job when the installer cannot run or left files), otherwise from that record alone.
/// `remove_settings`: also delete the user's `helixsr.ini` (an untouched template always goes).
/// The caller takes [`HxRemoveOutcome::override_remove`] out of the launch options.
pub fn remove_helixsr(
    layout: &GameLayout,
    folder: Option<&HelixSrFolder>,
    bridge: &Bridge<'_>,
    remove_settings: bool,
) -> Result<HxRemoveOutcome, HxInstallError> {
    run_remove(layout, folder, bridge, remove_settings, None)
}

/// [`remove_helixsr`] with a fault injected before step `step` (tests of the rollback).
#[doc(hidden)]
pub fn remove_helixsr_failing_at(
    layout: &GameLayout,
    folder: Option<&HelixSrFolder>,
    bridge: &Bridge<'_>,
    remove_settings: bool,
    step: usize,
) -> Result<HxRemoveOutcome, HxInstallError> {
    run_remove(layout, folder, bridge, remove_settings, Some(step))
}

// ---- install: HelixSR 1.x --------------------------------------------------------------------

/// Moves the game's file into `HelixSR/backup` (a newer one replaces an older backup).
fn backup_game_file(
    txn: &mut Txn,
    exe: &Path,
    name: &str,
    moved: &mut Vec<String>,
    out: &mut HxOutcome,
) -> Result<(), HxInstallError> {
    let source = exe.join(name);
    if !present(&source) {
        return Ok(());
    }
    txn.move_to(&source, &exe.join(HX_FOLDER).join(BACKUP).join(name))?;
    push_unique(moved, name);
    out.moved_aside.push(name.to_owned());
    Ok(())
}

/// Copies a file the user may have replaced by hand since: their copy is kept.
fn copy_tracked(
    txn: &mut Txn,
    src: &Path,
    dst: &Path,
    record: &mut Record,
    key: &str,
    out: &mut HxOutcome,
) -> Result<(), HxInstallError> {
    if dst.exists()
        && let Some(recorded) = text_of(record, key).filter(|r| !r.is_empty())
        && fsx::sha256_file(dst)? != recorded
    {
        out.kept.push(name_of(dst));
        return Ok(());
    }
    txn.copy(src, dst)?;
    record.insert(key.to_owned(), Value::String(fsx::sha256_file(dst)?));
    Ok(())
}

fn version_value(version: &Option<String>) -> Value {
    version.clone().map_or(Value::Null, Value::String)
}

fn install_direct_way(
    txn: &mut Txn,
    plan: &HxPlan,
    folder: &HelixSrFolder,
    out: &mut HxOutcome,
) -> Result<(), HxInstallError> {
    if plan.targets.is_empty() {
        return Err(HxInstallError::WayUnavailable(HxWay::Direct));
    }
    for target in &plan.targets {
        let backup = original(target);
        if helixsr::is_dropin(target) {
            if !backup.exists() {
                out.no_backup.push(target.clone());
            }
            txn.copy(&folder.dll, target)?;
        } else {
            let repaired = backup.exists();
            // the game's file (after a game update: its new one)
            txn.move_to(target, &backup)?;
            txn.copy(&folder.dll, target)?;
            out.game_file_repaired |= repaired;
            out.moved_aside.push(name_of(target));
        }
        let Some(dir) = target.parent() else { continue };
        for file in NETWORK_FILES {
            txn.remove(&dir.join(file))?;
        }
        let mut record = read_record(dir);
        record.insert("helixsr".into(), version_value(&folder.version));
        record.insert(
            "files".into(),
            Value::Array(vec![Value::String(name_of(target))]),
        );
        record.insert("route".into(), Value::String("direct".into()));
        record.insert(
            "installed_by".into(),
            Value::String(plan.installed_by.clone()),
        );
        record.entry("ini_made").or_insert(Value::Null);
        txn.write(&dir.join(HX_MARKER), &record_bytes(&record))?;
    }
    Ok(())
}

fn install_optiscaler_way(
    txn: &mut Txn,
    plan: &HxPlan,
    folder: &HelixSrFolder,
    out: &mut HxOutcome,
) -> Result<(), HxInstallError> {
    let exe = plan
        .exe_dir
        .as_deref()
        .ok_or(HxInstallError::WayUnavailable(HxWay::OptiScaler))?;
    let hx = exe.join(HX_FOLDER);
    // OptiScaler reads these paths under Proton: the real folder, links resolved.
    let hx_win = fs::canonicalize(exe)
        .unwrap_or_else(|_| exe.to_path_buf())
        .join(HX_FOLDER);
    let mut record = read_record(&hx);
    if record.contains_key("previous") {
        return Err(HxInstallError::OldRecord(hx));
    }
    let mut moved = list_of(&record, "moved");
    let mut created = list_of(&record, "created");
    txn.mkdir_all(&hx)?;
    let opti = text_of(&record, "optiscaler")
        .or_else(|| plan.optiscaler_name.clone())
        .unwrap_or_else(|| "dxgi.dll".to_owned());
    let source = folder.path.join(helixsr::OPTI_DIR);
    let exe_ini = exe.join(OPTI_INI);
    if !record.contains_key("optiscaler") {
        // first install: keep what the game had
        backup_game_file(txn, exe, &opti, &mut moved, out)?;
        if exe_ini.is_file() {
            txn.copy(&exe_ini, &hx.join(BACKUP).join(OPTI_INI))?;
            record.insert("ini".into(), Value::String("edited".into()));
            out.ini = Some(IniOrigin::Edited);
        } else {
            txn.copy(&source.join(helixsr::OPTI_INI), &exe_ini)?;
            record.insert("ini".into(), Value::String("created".into()));
            out.ini = Some(IniOrigin::Created);
        }
        record.insert("optiscaler".into(), Value::String(opti.clone()));
    } else if exe.join(&opti).exists() && !helixsr::is_optiscaler(&exe.join(&opti)) {
        // a game update put its own file back
        backup_game_file(txn, exe, &opti, &mut moved, out)?;
        out.game_file_repaired = true;
    }
    for extra in helixsr::OPTI_EXTRA {
        if !exe.join(extra).exists() {
            txn.copy(&source.join(extra), &exe.join(extra))?;
            push_unique(&mut created, extra);
        }
    }
    let target = exe.join(&opti);
    if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
        txn.remove(&target)?;
    }
    txn.copy(&source.join(helixsr::OPTI_DLL), &target)?;
    for file in OLD_COPIES {
        if helixsr::is_helixsr(&hx.join(file)) {
            txn.remove(&hx.join(file))?;
        }
    }
    for file in NETWORK_FILES {
        txn.remove(&hx.join(file))?;
    }
    txn.copy(&folder.dll, &hx.join(OWN))?;
    txn.copy(&folder.dll, &hx.join(OWN_SR))?;
    txn.write(
        &hx.join(helixsr::MY_FSR).join(MY_FSR_NOTE),
        MY_FSR_TEXT.as_bytes(),
    )?;
    copy_tracked(
        txn,
        &folder.fsr_source(),
        &hx.join(AMD_FSR_COPY),
        &mut record,
        "amd_fsr",
        out,
    )?;
    copy_tracked(
        txn,
        &folder.path.join(helixsr::AMD_DIR).join(helixsr::AMD_FG),
        &hx.join(helixsr::AMD_FG),
        &mut record,
        "amd_fg",
        out,
    )?;
    if !exe_ini.is_file() {
        // deleted by hand since the last install
        txn.copy(&source.join(helixsr::OPTI_INI), &exe_ini)?;
        out.ini_recreated = true;
    }
    let mut text = decode(&fs::read(&exe_ini).map_err(io_err(&exe_ini))?);
    for (section, key, value) in [
        ("Upscalers", "Dx12Upscaler", "fsr31".to_owned()),
        ("Libraries", "FfxDx12Path", ini::win_path(&hx_win.join(OWN))),
        (
            "Libraries",
            "FfxDx12SRPath",
            ini::win_path(&hx_win.join(OWN_SR)),
        ),
        (
            "Libraries",
            "FfxDx12FGPath",
            ini::win_path(&hx_win.join(helixsr::AMD_FG)),
        ),
    ] {
        text = ini::set_value(&text, section, key, &value)?;
    }
    txn.write(&exe_ini, &encode(&text))?;
    record.insert("helixsr".into(), version_value(&folder.version));
    record.insert("route".into(), Value::String("optiscaler".into()));
    record.insert(
        "installed_by".into(),
        Value::String(plan.installed_by.clone()),
    );
    if plan.layout.has_fsr31() {
        // HelixSR's setup keeps this game on OptiScaler
        record.insert("chosen".into(), Value::String("optiscaler".into()));
    } else {
        record.remove("chosen");
    }
    record.entry("ini_made").or_insert(Value::Null);
    set_list(&mut record, "moved", &moved);
    set_list(&mut record, "created", &created);
    txn.write(&hx.join(HX_MARKER), &record_bytes(&record))?;
    Ok(())
}

fn install_dlss_way(
    txn: &mut Txn,
    plan: &HxPlan,
    folder: &HelixSrFolder,
    out: &mut HxOutcome,
) -> Result<(), HxInstallError> {
    let exe = plan
        .exe_dir
        .as_deref()
        .ok_or(HxInstallError::WayUnavailable(HxWay::Dlss))?;
    let hx = exe.join(HX_FOLDER);
    let mut record = read_record(&hx);
    let mut moved = list_of(&record, "moved");
    txn.mkdir_all(&hx)?;
    let checks: [(&str, FileCheck); 2] = [
        (helixsr::LOADER, helixsr::is_loader),
        (CORE, helixsr::is_helixsr),
    ];
    for (name, ours) in checks {
        let path = exe.join(name);
        if path.exists() && !ours(&path) {
            backup_game_file(txn, exe, name, &mut moved, out)?;
        }
    }
    txn.copy(
        &folder.path.join(helixsr::LOADER_DIR).join(helixsr::LOADER),
        &exe.join(helixsr::LOADER),
    )?;
    txn.copy(&folder.dll, &exe.join(CORE))?;
    record.insert("helixsr".into(), version_value(&folder.version));
    record.insert("route".into(), Value::String("dlss".into()));
    record.insert(
        "files".into(),
        Value::Array(vec![
            Value::String(helixsr::LOADER.into()),
            Value::String(CORE.into()),
        ]),
    );
    record.insert(
        "installed_by".into(),
        Value::String(plan.installed_by.clone()),
    );
    record.entry("ini_made").or_insert(Value::Null);
    set_list(&mut record, "moved", &moved);
    txn.write(&hx.join(HX_MARKER), &record_bytes(&record))?;
    Ok(())
}

/// The folders where HelixSR reads `helixsr.ini` after a legacy install of this plan.
fn settings_dirs(plan: &HxPlan) -> Vec<PathBuf> {
    let exe = plan.exe_dir.clone();
    match plan.way {
        HxWay::Direct => sorted_parents(&plan.targets),
        HxWay::OptiScaler => exe.map(|e| vec![e.join(HX_FOLDER)]).unwrap_or_default(),
        HxWay::Dlss => exe.map(|e| vec![e]).unwrap_or_default(),
        HxWay::Scaler => Vec::new(),
    }
}

fn settings_of(state: &HxState) -> BTreeMap<String, String> {
    state
        .ini_dirs
        .iter()
        .filter_map(|dir| hxsettings::read(&dir.join(hxsettings::INI)).ok())
        .find(|values| !values.is_empty())
        .unwrap_or_default()
}

fn install_legacy(
    txn: &mut Txn,
    plan: &HxPlan,
    folder: &HelixSrFolder,
    current: &HxState,
) -> Result<HxOutcome, HxInstallError> {
    let way = plan.way;
    let mut out = HxOutcome::new(plan);
    let renamed = way == HxWay::OptiScaler
        && current.way == Some(HxWay::OptiScaler)
        && current.optiscaler_name.is_some()
        && current.optiscaler_name != plan.optiscaler_name;
    let switching = current.way.is_some_and(|w| w != way) || renamed;
    let carried = if switching {
        settings_of(current)
    } else {
        BTreeMap::new()
    };
    if let (true, Some(previous)) = (switching, current.way) {
        out.switched_from = (previous != way).then_some(previous);
        let mode = if carried.is_empty() {
            SettingsMode::Keep
        } else {
            SettingsMode::Move
        };
        remove_current(
            txn,
            &plan.layout,
            previous,
            mode,
            &mut HxRemoveOutcome::default(),
        )?;
    }
    match way {
        HxWay::Direct => install_direct_way(txn, plan, folder, &mut out)?,
        HxWay::OptiScaler => install_optiscaler_way(txn, plan, folder, &mut out)?,
        HxWay::Dlss => install_dlss_way(txn, plan, folder, &mut out)?,
        HxWay::Scaler => return Err(HxInstallError::WayUnavailable(way)),
    }
    if !carried.is_empty() {
        for dir in settings_dirs(plan) {
            txn.put_settings(&dir.join(hxsettings::INI), &carried)?;
        }
        out.settings_carried = true;
    }
    out.foreign_optiscaler = matches!(way, HxWay::Direct | HxWay::Dlss)
        && plan
            .exe_dir
            .as_deref()
            .is_some_and(|e| e.join(OPTI_INI).is_file());
    Ok(out)
}

// ---- install: HelixSR 2.0 and newer ------------------------------------------------------------

fn install_modern(
    txn: &mut Txn,
    plan: &HxPlan,
    folder: &HelixSrFolder,
    bridge: &Bridge<'_>,
    current: &HxState,
) -> Result<HxOutcome, HxInstallError> {
    let way = plan.way;
    let exe = plan.exe_dir.as_deref();
    let mut out = HxOutcome::new(plan);
    let fg_on = |exe: &Path| hxscaler::fg_choice(exe).map(|c| c == FgChoice::HelixSr);
    if way == HxWay::Scaler && current.way == Some(HxWay::Scaler) {
        out.fg_before = exe.and_then(fg_on);
    }
    // What was installed another way (earlier HelixSR ways) is taken out first, so the
    // installer finds the game as the game ships; so is HelixSR Scaler when it gets another
    // OptiScaler file name or moves to another layout (2.0's HelixSR-fsrfg to 3.x's HelixSR).
    if let Some(previous) = current.way {
        let recorded = exe.and_then(hscaler_record);
        let fresh = previous == HxWay::Scaler
            && way == HxWay::Scaler
            && recorded.as_ref().is_some_and(|r| {
                Some(&r.name) != plan.optiscaler_name.as_ref()
                    || r.ngx != (folder.layout == Layout::Ngx)
            });
        if previous != way || fresh {
            out.switched_from = (previous != way).then_some(previous);
            remove_current(
                txn,
                &plan.layout,
                previous,
                SettingsMode::Keep,
                &mut HxRemoveOutcome::default(),
            )?;
        }
    }
    let request = InstallRequest {
        game: plan.game_dir.clone(),
        way: if way == HxWay::Scaler {
            InstallWay::Scaler
        } else {
            InstallWay::Fsr
        },
        scaler_name: if way == HxWay::Scaler {
            plan.optiscaler_name.clone()
        } else {
            None
        },
        scaler_version: plan.scaler_version.clone(),
        anticheat_ok: plan.anticheat_required && plan.anticheat_ok,
        fg: plan.fg,
    };
    let answer = bridge.run(folder, &Command::Install(request))?;
    out.messages = answer.messages;
    let installed = match way {
        HxWay::Scaler => exe.and_then(hscaler_record).inspect(|record| {
            out.optiscaler_name = Some(record.name.clone());
        }),
        _ => None,
    };
    let verified = match way {
        HxWay::Scaler => installed
            .as_ref()
            .zip(exe)
            .is_some_and(|(record, exe)| exe.join(&record.name).is_file()),
        _ => plan.targets.iter().any(|t| helixsr::is_dropin(t)),
    };
    if !verified {
        return Err(HxInstallError::NotInstalledByBridge(way));
    }
    if way == HxWay::Scaler {
        // HelixSR 3.4's frame generation: its installer cannot switch it, the choice goes into
        // `OptiScaler.ini` here (a request, or the state an update keeps)
        if let (Some(exe), Some(on), FrameGenKind::Custom) = (exe, plan.fg, folder.frame_gen_kind())
            && exe.join(hxscaler::OPTI_INI).is_file()
        {
            hxscaler::set_fg(exe, on).map_err(scaler_error)?;
        }
        out.fg_after = exe.and_then(fg_on);
        let previous = current
            .optiscaler_name
            .clone()
            .filter(|_| current.way.is_some_and(HxWay::uses_optiscaler_name));
        out.override_add = out.optiscaler_name.clone().filter(|n| needs_override(n));
        out.override_remove =
            previous.filter(|p| needs_override(p) && Some(p) != out.optiscaler_name.as_ref());
    }
    Ok(out)
}

fn run_install(
    plan: &HxPlan,
    folder: &HelixSrFolder,
    bridge: &Bridge<'_>,
    fail_at: Option<usize>,
) -> Result<HxOutcome, HxInstallError> {
    if plan.folder != folder.path {
        return Err(HxInstallError::FolderChanged);
    }
    if plan.anticheat_required && !plan.anticheat_ok {
        return Err(HxInstallError::AntiCheatNotConfirmed);
    }
    let current = hx_state(&plan.layout, Some(folder));
    let mut txn = Txn::new(anchor_of(&plan.layout)?, fail_at);
    let result = if folder.modern() {
        install_modern(&mut txn, plan, folder, bridge, &current)
    } else {
        install_legacy(&mut txn, plan, folder, &current)
    };
    match result {
        Ok(outcome) => {
            txn.commit();
            Ok(outcome)
        }
        Err(error) => Err(txn.fail(error)),
    }
}

/// Installs HelixSR the way the plan says; also switches from another way, updates and repairs.
///
/// HelixSR 1.x is installed here; HelixSR 2.0 and newer through the release's own installer
/// (`bridge`), after which the result is checked on disk. When a step fails, or the installer
/// fails, the game folder is as it was before.
pub fn install_helixsr(
    plan: &HxPlan,
    folder: &HelixSrFolder,
    bridge: &Bridge<'_>,
) -> Result<HxOutcome, HxInstallError> {
    run_install(plan, folder, bridge, None)
}

/// [`install_helixsr`] with a fault injected before step `step` (tests of the rollback).
#[doc(hidden)]
pub fn install_helixsr_failing_at(
    plan: &HxPlan,
    folder: &HelixSrFolder,
    bridge: &Bridge<'_>,
    step: usize,
) -> Result<HxOutcome, HxInstallError> {
    run_install(plan, folder, bridge, Some(step))
}
