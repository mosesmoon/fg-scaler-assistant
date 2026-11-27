//! What upscaler install a game has, and what is wrong with it.
//!
//! [`state`] reports this tool's OptiScaler install (FSR 4 / FSR 3), or that a HelixSR install
//! occupies the game (recognised by HelixSR's own marker files only; managing it belongs to the
//! HelixSR modules). [`issues`] lists the problems of an install. "Launch option missing" is
//! added by the caller, which reads the launch options.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::bytes::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::layout::{GameLayout, HX_FOLDER, HX_MARKER, HX_SCALER_FILES};
use crate::records::{self, BACKUP, FfxRole, Fsr4Variant, IniOrigin, ScalerChoice, ScalerUpscaler};

/// The kind of HelixSR install found in a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HelixSrKind {
    /// HelixSR Scaler (HelixSR 2.0 and newer): `HelixSR-Scaler.files` next to the `.exe`.
    Scaler,
    /// HelixSR in OptiScaler (HelixSR 1.x): `HelixSR/helixsr-install.json` next to the `.exe`.
    OptiScaler,
    /// HelixSR's DLSS loader way: `HelixSR/helixsr-install.json` with `"route": "dlss"`.
    Dlss,
    /// HelixSR in place of the game's FSR 3.1 DLL: `*.original.dll` beside it, or the DLL is
    /// HelixSR's drop-in.
    Direct,
}

/// The upscaler install of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallState {
    /// Nothing installed.
    NotInstalled,
    /// FSR 4 / FSR 3 through OptiScaler, installed by this tool or Scaler Assistant.
    Scaler {
        /// FSR 4 or FSR 3.
        upscaler: ScalerUpscaler,
        /// The FSR 4 variant (`None` for FSR 3).
        variant: Option<Fsr4Variant>,
        /// The record names a legacy or unknown variant (`lossy2`): the install is outdated.
        legacy_variant: bool,
        /// OptiScaler's file name next to the `.exe`.
        optiscaler_name: String,
        /// `<component key>-<version>` the upscaler DLL came from (empty when unknown).
        source: String,
        /// OptiScaler's version as recorded.
        optiscaler_version: String,
        /// Who installed (as recorded).
        installed_by: String,
        /// SHA-256 of the copies made, by file name.
        files: BTreeMap<String, String>,
        /// OptiScaler took the name of a game file (kept in `backup/`) that is not OptiScaler.
        over_game_file: bool,
    },
    /// A HelixSR install occupies the game.
    HelixSrPresent {
        /// Which HelixSR way.
        kind: HelixSrKind,
    },
}

impl InstallState {
    /// The FSR choice of a Scaler install.
    pub fn choice(&self) -> Option<ScalerChoice> {
        match self {
            InstallState::Scaler {
                upscaler: ScalerUpscaler::OptiHelix,
                ..
            } => Some(ScalerChoice::OptiHelix),
            InstallState::Scaler {
                variant: Some(v), ..
            } => Some(ScalerChoice::Fsr4(*v)),
            InstallState::Scaler { .. } => Some(ScalerChoice::Fsr3),
            _ => None,
        }
    }

    /// True for anything but [`InstallState::NotInstalled`].
    pub fn is_installed(&self) -> bool {
        !matches!(self, InstallState::NotInstalled)
    }
}

/// A problem with an install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    /// Files of the install are missing or were replaced (OptiScaler gone, a FidelityFX DLL
    /// missing, or HelixSR's setup put its drop-in in place of the upscaler DLL).
    FilesReplaced,
    /// The game put its own file back where OptiScaler (or HelixSR's drop-in) was, e.g. after
    /// a game update.
    GameUpdated,
    /// A game file that was moved aside has no copy in the backup any more.
    NoBackup,
    /// The upscaler DLL came from another download than the expected one, or the record names
    /// a variant that no longer exists.
    Outdated,
}

const OPTISCALER_SCAN: u64 = 32 << 20;
const HELIXSR_SCAN: u64 = 4 << 20;
const HLX_SCAN: u64 = 16 << 20;
const HLX_MARK: &[u8] = b"HLX FSR 4 (";

static HELIXSR_VERSION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"HelixSR \d+\.\d+\.\d+").ok());

/// True when the first `limit` bytes of the file contain `needle` (read in chunks).
pub(crate) fn contains(path: &Path, needle: &[u8], limit: u64) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut reader = file.take(limit);
    let mut carry: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => return false,
            Ok(n) => n,
        };
        carry.extend_from_slice(&buf[..n]);
        if carry.windows(needle.len()).any(|w| w == needle) {
            return true;
        }
        let keep = needle.len().saturating_sub(1);
        if carry.len() > keep {
            carry.drain(..carry.len() - keep);
        }
    }
}

/// An OptiScaler build (the file contains `OptiScaler`).
pub(crate) fn is_optiscaler(path: &Path) -> bool {
    contains(path, b"OptiScaler", OPTISCALER_SCAN)
}

/// A HelixSR DLL (carries HelixSR's version marker).
fn is_helixsr(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut head = Vec::new();
    if file.take(HELIXSR_SCAN).read_to_end(&mut head).is_err() {
        return false;
    }
    HELIXSR_VERSION
        .as_ref()
        .is_some_and(|re| re.is_match(&head))
}

/// HelixSR's FSR drop-in: HelixSR's own DLL or HLX FSR 4.
pub(crate) fn is_dropin(path: &Path) -> bool {
    is_helixsr(path) || contains(path, HLX_MARK, HLX_SCAN)
}

/// HelixSR's backup name of a replaced DLL: `<stem>.original.dll`.
pub(crate) fn original(target: &Path) -> PathBuf {
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    target.with_file_name(format!("{stem}.original.dll"))
}

/// A file or a symlink (dangling or not) is at `path`.
pub(crate) fn present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn helixsr_folder_kind(exe: &Path) -> Option<HelixSrKind> {
    if exe.join(HX_SCALER_FILES).is_file() {
        return Some(HelixSrKind::Scaler);
    }
    let marker = exe.join(HX_FOLDER).join(HX_MARKER);
    if !marker.is_file() {
        return None;
    }
    let route = fs::read(&marker)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("route").and_then(Value::as_str).map(str::to_owned));
    Some(if route.as_deref() == Some("dlss") {
        HelixSrKind::Dlss
    } else {
        HelixSrKind::OptiScaler
    })
}

fn direct_targets(layout: &GameLayout) -> Vec<&Path> {
    layout
        .fsr_targets
        .iter()
        .map(PathBuf::as_path)
        .filter(|t| original(t).exists() || is_dropin(t))
        .collect()
}

/// The HelixSR install in the game, if any, whatever else is installed there.
pub fn helixsr_present(layout: &GameLayout) -> Option<HelixSrKind> {
    if let Some(kind) = layout.exe_dir.as_deref().and_then(helixsr_folder_kind) {
        return Some(kind);
    }
    (!direct_targets(layout).is_empty()).then_some(HelixSrKind::Direct)
}

/// The upscaler install of a game. HelixSR Scaler and HelixSR's `HelixSR` folder are looked
/// for first, then this tool's record, then HelixSR in the game's FSR 3.1 DLLs (the order
/// Scaler Assistant uses).
pub fn state(layout: &GameLayout) -> InstallState {
    let exe = layout.exe_dir.as_deref();
    if let Some(kind) = exe.and_then(helixsr_folder_kind) {
        return InstallState::HelixSrPresent { kind };
    }
    if let Some(exe) = exe
        && let Some(record) = records::read(exe)
    {
        let (choice, legacy_variant) = record.choice();
        let name = record.optiscaler_name().to_owned();
        let saved = records::scaler_dir(exe).join(BACKUP).join(&name);
        let over_game_file =
            record.moved.contains(&name) && present(&saved) && !is_optiscaler(&saved);
        return InstallState::Scaler {
            upscaler: choice.upscaler(),
            variant: choice.variant(),
            legacy_variant,
            optiscaler_name: name,
            source: record.source.clone().unwrap_or_default(),
            optiscaler_version: record.optiscaler_version.clone().unwrap_or_default(),
            installed_by: record.installed_by.clone().unwrap_or_default(),
            files: record.files.clone(),
            over_game_file,
        };
    }
    if !direct_targets(layout).is_empty() {
        return InstallState::HelixSrPresent {
            kind: HelixSrKind::Direct,
        };
    }
    InstallState::NotInstalled
}

fn scaler_issues(exe: &Path, name: &str, expected_source: Option<&str>) -> Vec<Issue> {
    let mut issues = Vec::new();
    let record = records::read(exe).unwrap_or_default();
    let sc = records::scaler_dir(exe);
    let opti = exe.join(name);
    let upscaler = sc.join(FfxRole::Upscaler.file_name());
    let ffx_missing = FfxRole::ALL
        .iter()
        .any(|r| !sc.join(r.file_name()).is_file());
    // The files Valve Deck, AMD Lite and OptiScaler + HelixSR place next to the `.exe`.
    let placed_missing = record
        .placed_names()
        .iter()
        .any(|rel| !present(&exe.join(rel)));
    if !present(&opti) || ffx_missing || placed_missing || is_dropin(&upscaler) {
        issues.push(Issue::FilesReplaced);
    }
    if present(&opti) && !is_optiscaler(&opti) {
        issues.push(Issue::GameUpdated);
    }
    let backup = sc.join(BACKUP);
    let moved_lost = record.moved.iter().any(|m| !present(&backup.join(m)));
    let ini_lost =
        record.ini == Some(IniOrigin::Edited) && !backup.join(crate::layout::OPTI_INI).is_file();
    if moved_lost || ini_lost {
        issues.push(Issue::NoBackup);
    }
    let (_, legacy) = record.choice();
    let source = record.source.as_deref().unwrap_or("");
    if legacy || expected_source.is_some_and(|e| e != source) {
        issues.push(Issue::Outdated);
    }
    issues
}

fn direct_issues(layout: &GameLayout) -> Vec<Issue> {
    let mut issues = Vec::new();
    let targets = direct_targets(layout);
    if targets
        .iter()
        .any(|t| original(t).exists() && !is_dropin(t))
    {
        issues.push(Issue::GameUpdated);
    }
    if targets
        .iter()
        .any(|t| is_dropin(t) && !original(t).exists())
    {
        issues.push(Issue::NoBackup);
    }
    issues
}

/// The problems of the install `state` describes. `expected_source` is the
/// `<component key>-<version>` the current choice would install now; `None` when the caller
/// does not know it (then only a legacy variant makes a Scaler install outdated). For HelixSR
/// installs only the HelixSR-in-FSR-DLL way is checked (game updated / no backup), as
/// Scaler Assistant does; the other HelixSR ways report nothing here.
pub fn issues(
    state: &InstallState,
    layout: &GameLayout,
    expected_source: Option<&str>,
) -> Vec<Issue> {
    match state {
        InstallState::NotInstalled => Vec::new(),
        InstallState::Scaler {
            optiscaler_name, ..
        } => match layout.exe_dir.as_deref() {
            Some(exe) => scaler_issues(exe, optiscaler_name, expected_source),
            None => Vec::new(),
        },
        InstallState::HelixSrPresent {
            kind: HelixSrKind::Direct,
        } => direct_issues(layout),
        InstallState::HelixSrPresent { .. } => Vec::new(),
    }
}
