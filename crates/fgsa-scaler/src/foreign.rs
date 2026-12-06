//! Upscaler and frame-generation installs made by other tools (Decky Framegen, HelixSR Manager,
//! HelixSR's own setup, Decky MultiFrameGen): recognise them in a game folder, find their
//! launch-option fragments and describe how to take them over safely.
//!
//! Detection is conservative. A tool's own record (its marker file) plus the files it names give
//! `Confidence::High`; anything unverified (a build with no record, a layout the specification
//! marks as unverified, a record whose files are gone, two tools claiming the same file) gives
//! `Confidence::Low` and only `TakeoverPlan::Manual`. The exceptions are an OptiScaler build
//! with no record at all and the FSR 4 injector pair on its own: they get a conservative plan
//! limited to the files that are provably theirs (by signature, by a name only OptiScaler uses,
//! or the two AMD driver files of the injector); libraries a game may ship itself are left in
//! place and reported.
//!
//! A takeover never deletes: every file the other tool created is moved into
//! `fgsa-takeover-backup/` beside the `.exe` (keeping its relative folder), and a file the tool
//! displaced is put back from its own backup. The old Scaler Assistant's installs (and the
//! installs this project makes) are never reported here.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use fgsa_core::fsx::{self, FsError};
use regex::bytes::RegexSet;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use walkdir::WalkDir;

use crate::layout::{
    HX_FOLDER, HX_FSRFG, HX_MARKER, HX_SCALER_BACKUP, HX_SCALER_FILES, OPTI_INI, SCALER_FOLDER,
    SCALER_MARKER,
};

/// Version of the detection rules; results cached by a caller under another version must be
/// detected again. Raise it whenever [`detect_foreign`] can answer differently for the same files.
pub const DETECTION_VERSION: u32 = 2;
/// Folder beside the `.exe` that receives everything a takeover moves out of the way.
pub const TAKEOVER_BACKUP_DIR: &str = "fgsa-takeover-backup";
/// Decky Framegen's per-game record.
pub const FRAMEGEN_MARKER: &str = "FRAMEGEN_PATCH";

const ANR_FOLDER: &str = "OptiScaler";
const ANR_RECORD: &str = "nr_fg_install.json";
const ANR_CUSTOM: &str = "custom/Apex Neural Rendering FG";
const MANAGER_RECORD: &str = "helixsr-decky-optiscaler.json";
const MANAGER_INI_BACKUP: &str = "OptiScaler.ini.helixsr-backup";
const DMFG_FOLDER: &str = "HelixSR-OptiScaler";
const DMFG_RECORD: &str = "multifg-helixsr.json";
const HX_NETWORK_FILES: [&str; 2] = ["helixsr_weights.bin", "helixsr_kernels.pak"];
const HX_DROPIN_LOGS: [&str; 2] = ["helixsr.log", "HLX_FSR.log"];

/// Names OptiScaler can be loaded under (Decky Framegen's allowed proxy names).
pub(crate) const PROXY_NAMES: [&str; 7] = [
    "dxgi.dll",
    "winmm.dll",
    "dbghelp.dll",
    "version.dll",
    "wininet.dll",
    "winhttp.dll",
    "OptiScaler.asi",
];
/// Every name an OptiScaler build is found under (DMFG's leftover sweep list).
pub(crate) const PROXY_LIKE: [&str; 10] = [
    "dxgi.dll",
    "winmm.dll",
    "dbghelp.dll",
    "version.dll",
    "wininet.dll",
    "winhttp.dll",
    "OptiScaler.asi",
    "d3d12.dll",
    "nvngx.dll",
    "OptiScaler.dll",
];
/// Game files Decky Framegen moves aside as `<name>.b` before copying its own over them.
const ORIGINAL_BACKUPS: [&str; 11] = [
    "d3dcompiler_47.dll",
    "amd_fidelityfx_dx12.dll",
    "amd_fidelityfx_framegeneration_dx12.dll",
    "amd_fidelityfx_upscaler_dx12.dll",
    "amdxcffx64.dll",
    "amdxc64.dll",
    "amd_fidelityfx_vk.dll",
    "libxess.dll",
    "libxess_dx11.dll",
    "libxess_fg.dll",
    "libxell.dll",
];
/// Other game files Decky MultiFrameGen keeps aside on a first patch.
const OTHER_BACKUPS: [&str; 10] = [
    "nvngx.dll",
    "_nvngx.dll",
    "nvngx-wrapper.dll",
    "dlss-enabler.dll",
    "dlss-enabler-upscaler.dll",
    "OptiScaler.dll",
    "nvapi64.dll",
    "fakenvapi.dll",
    "dlssg_to_fsr3_amd_is_better.dll",
    "dlssg_to_fsr3_amd_is_better-3.0.dll",
];
/// Files only OptiScaler / Decky Framegen put in a game folder.
const OWN_FILES: [&str; 18] = [
    FRAMEGEN_MARKER,
    "OptiScaler.ini",
    "OptiScaler.log",
    "OptiScaler.dll",
    "OptiScaler.asi",
    "fgmod-uninstaller.sh",
    "fakenvapi.dll",
    "fakenvapi.ini",
    "fakenvapi.log",
    "dlssg_to_fsr3_amd_is_better.dll",
    "dlssg_to_fsr3_amd_is_better-3.0.dll",
    "dlssg_to_fsr3.ini",
    "dlssg_to_fsr3.log",
    "dlss-enabler.dll",
    "dlss-enabler-upscaler.dll",
    "dlss-enabler.log",
    "nvngx-wrapper.dll",
    "nvngx.ini",
];
/// Names a game may ship itself: removed only when their bytes say OptiScaler.
const AMBIGUOUS_FILES: [&str; 3] = ["nvngx.dll", "_nvngx.dll", "nvapi64.dll"];
/// Support files the tool backs up before overwriting: without a `.b` the game had none.
const COVERED_FILES: [&str; 6] = [
    "amd_fidelityfx_dx12.dll",
    "amd_fidelityfx_framegeneration_dx12.dll",
    "amd_fidelityfx_upscaler_dx12.dll",
    "amd_fidelityfx_vk.dll",
    "amdxcffx64.dll",
    "amdxc64.dll",
];
/// XeSS files: backed up by Decky MultiFrameGen only.
const XESS_FILES: [&str; 4] = [
    "libxess.dll",
    "libxess_dx11.dll",
    "libxess_fg.dll",
    "libxell.dll",
];
/// The FSR 4 injector's two files (AMD driver libraries; see `detect_injector`).
const INJECTOR_PAIR: [&str; 2] = ["amdxc64.dll", "amdxcffx64.dll"];
const OPTI_DIR: &str = "D3D12_Optiscaler";
const PLUGINS_DIR: &str = "plugins";
const OPTIPATCHER: &str = "plugins/OptiPatcher.asi";
const DECKY_STEMS: [&str; 6] = ["dxgi", "winmm", "dbghelp", "version", "wininet", "winhttp"];
const NVAPI_ENV: [&str; 3] = [
    "PROTON_FORCE_NVAPI=1",
    "DXVK_NVAPI_GPU_ARCH=AD100",
    "DXVK_NVAPI_ALLOW_OTHER_DRIVERS=1",
];

const MAX_JSON_BYTES: u64 = 4 << 20;
const MAX_SCAN_BYTES: u64 = 512 << 20;
const SCAN_CHUNK: usize = 1 << 20;
const SCAN_OVERLAP: usize = 32;
const WALK_DEPTH: usize = 8;
const WALK_MAX_ENTRIES: usize = 50_000;

/// Whether `<name>.b` can be a backup one of the tools made.
pub(crate) fn is_restorable(name: &str) -> bool {
    restorable_names().any(|n| n == name)
}

/// Every name a tool keeps aside as `<name>.b`.
pub(crate) fn restorable_names() -> impl Iterator<Item = &'static str> {
    PROXY_NAMES
        .iter()
        .chain(ORIGINAL_BACKUPS.iter())
        .chain(OTHER_BACKUPS.iter())
        .copied()
}

/// A tool that installs upscalers or frame generation into game folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForeignTool {
    /// Decky Framegen (`~/fgmod`, marker `FRAMEGEN_PATCH`).
    DeckyFramegen,
    /// DeckyHelixSRManager.
    HelixSrManager,
    /// HelixSR's own setup / installer.
    HelixSrSetup,
    /// Decky MultiFrameGen.
    DeckyMultiFrameGen,
    /// The old Python Scaler Assistant. Its installs are never reported by [`detect_foreign`];
    /// the variant exists for [`crate::leftovers::Leftover::origin`].
    ScalerAssistant,
    /// Nothing identifies the tool (an OptiScaler build with no record).
    Unknown,
}

/// What an install is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForeignKind {
    /// OptiScaler under a proxy DLL name.
    OptiScaler,
    /// HelixSR replacing the game's FSR DLL.
    HelixSrDropIn,
    /// HelixSR Scaler (an OptiScaler build with HelixSR).
    HelixSrScaler,
    /// HelixSR inside OptiScaler (its own folder next to `OptiScaler.ini`).
    OptiHelix,
    /// ANR FG.
    AnrFg,
    /// FSR 4 Injector (`amdxc64.dll` shim).
    Fsr4Injector,
    /// Something is there but its kind is not known.
    Unknown,
}

/// How far a detection can be trusted. Only `High` yields a takeover plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Unverified or inconsistent evidence.
    Low,
    /// A valid record whose files are all in place.
    High,
}

/// Why an install cannot be taken over automatically.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManualReason {
    /// Evidence is not strong enough.
    LowConfidence,
    /// An OptiScaler / HelixSR build with no record of any known tool.
    NoRecord,
    /// The tool's record cannot be read or lacks required fields.
    InvalidRecord,
    /// The record names a proxy DLL that is missing.
    ProxyMissing,
    /// The proxy DLL (or the HelixSR DLL) in place is not the tool's build any more.
    FileReplaced,
    /// A file the tool says it backed up has no backup.
    BackupMissing(PathBuf),
    /// Two records claim the same proxy DLL or file.
    ConflictingMarkers,
    /// The layout is described in the specification as unverified.
    UnverifiedLayout,
    /// The tool's own uninstaller is the only safe way out.
    UseToolUninstaller,
    /// The record names a path that is absolute or leaves the game folder.
    UnsafePath(PathBuf),
}

/// A game file the tool moved aside, and where it belongs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPair {
    /// The kept copy (`<name>.b`, `<name>.original.dll`, a file in a backup folder).
    pub backup: PathBuf,
    /// Where it goes back to.
    pub original: PathBuf,
}

/// `OptiScaler.ini` keys a tool changed, and what they were before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IniRestore {
    /// The `OptiScaler.ini` to edit.
    pub ini: PathBuf,
    /// `"Section/Key"` to the value before the tool's change (`None`: the key was absent).
    pub previous: BTreeMap<String, Option<String>>,
    /// `"Section/Key"` to the value the tool wrote. A key is restored only while its current
    /// value still equals this one (`auto` when there was no previous value).
    pub set: BTreeMap<String, String>,
}

/// One install made by another tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignInstall {
    /// The tool that made it.
    pub tool: ForeignTool,
    /// What it is.
    pub kind: ForeignKind,
    /// Proxy DLL name (OptiScaler, HelixSR Scaler, ANR FG), when the install has one.
    pub proxy_dll: Option<String>,
    /// The folder the install lives in (the `.exe` folder, or the folder of the replaced DLL).
    pub dir: PathBuf,
    /// The evidence: record files, folders and the DLLs that carry the signature.
    pub markers: Vec<PathBuf>,
    /// The game files the tool kept aside.
    pub backups: Vec<BackupPair>,
    /// Launch-option fragments the tool adds (what `strip_fragment` removes again).
    pub launch_fragments: Vec<String>,
    /// How far the detection can be trusted.
    pub confidence: Confidence,
    /// Why the confidence is `Low` (empty for `High`).
    pub reasons: Vec<ManualReason>,
    /// The launch options the user had before the tool (from its record), when it keeps them.
    pub original_launch_options: Option<String>,
    /// Files and folders the tool created and that its record or fixed file list accounts for.
    pub created: Vec<PathBuf>,
    /// Folders to remove when the takeover left them empty.
    pub empty_dirs: Vec<PathBuf>,
    /// Files that look like the tool's but cannot be proven so; a takeover leaves them alone.
    pub left_in_place: Vec<PathBuf>,
    /// `OptiScaler.ini` keys to put back.
    pub ini_restore: Option<IniRestore>,
}

impl ForeignInstall {
    fn new(tool: ForeignTool, kind: ForeignKind, dir: &Path) -> Self {
        Self {
            tool,
            kind,
            proxy_dll: None,
            dir: dir.to_path_buf(),
            markers: Vec::new(),
            backups: Vec::new(),
            launch_fragments: Vec::new(),
            confidence: Confidence::High,
            reasons: Vec::new(),
            original_launch_options: None,
            created: Vec::new(),
            empty_dirs: Vec::new(),
            left_in_place: Vec::new(),
            ini_restore: None,
        }
    }

    fn demote(&mut self, reason: ManualReason) {
        self.confidence = Confidence::Low;
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// File helpers
// ---------------------------------------------------------------------------------------------

fn present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn read_json(path: &Path) -> Option<Value> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_JSON_BYTES {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// `path` lies under `dir` without `..` parts.
pub(crate) fn lexically_inside(dir: &Path, path: &Path) -> bool {
    path.starts_with(dir)
        && path
            .components()
            .all(|c| !matches!(c, Component::ParentDir | Component::CurDir))
}

/// What a file's bytes say it is.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Signatures {
    /// Contains `OptiScaler`.
    pub optiscaler: bool,
    /// Contains `HelixSR Scaler v`.
    pub helix_scaler: bool,
    /// Contains `HelixSR <digit>` (a HelixSR DLL).
    pub helixsr: bool,
    /// Contains `HLX FSR 4 (`.
    pub hlx_fsr4: bool,
}

impl Signatures {
    /// A HelixSR DLL of either family.
    pub(crate) fn any_helix(self) -> bool {
        self.helixsr || self.hlx_fsr4 || self.helix_scaler
    }
}

static SIGNATURE_SET: LazyLock<Option<RegexSet>> = LazyLock::new(|| {
    RegexSet::new([
        "OptiScaler",
        "HelixSR Scaler v",
        "HelixSR [0-9]",
        r"HLX FSR 4 \(",
    ])
    .ok()
});

/// Scans a file (at most 512 MiB) for the signatures of OptiScaler and HelixSR.
pub(crate) fn scan_signatures(path: &Path) -> Signatures {
    let mut found = Signatures::default();
    let Some(set) = SIGNATURE_SET.as_ref() else {
        return found;
    };
    let Ok(mut file) = File::open(path) else {
        return found;
    };
    match file.metadata() {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_SCAN_BYTES => {}
        _ => return found,
    }
    let mut chunk = vec![0u8; SCAN_CHUNK];
    let mut carry: Vec<u8> = Vec::new();
    loop {
        let n = match file.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let mut data = std::mem::take(&mut carry);
        data.extend_from_slice(&chunk[..n]);
        for index in set.matches(&data).iter() {
            match index {
                0 => found.optiscaler = true,
                1 => found.helix_scaler = true,
                2 => found.helixsr = true,
                _ => found.hlx_fsr4 = true,
            }
        }
        let keep = data.len().saturating_sub(SCAN_OVERLAP);
        carry = data.split_off(keep);
    }
    found
}

fn has_optiscaler(path: &Path) -> bool {
    scan_signatures(path).optiscaler
}

fn list_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn proxy_canonical(name: &str) -> Option<&'static str> {
    PROXY_NAMES
        .iter()
        .find(|n| n.eq_ignore_ascii_case(name))
        .copied()
}

fn stem_of(dll: &str) -> String {
    let lower = dll.to_lowercase();
    lower.strip_suffix(".dll").unwrap_or(&lower).to_owned()
}

fn override_fragment(proxy: &str, quoted: bool) -> Option<String> {
    if proxy.to_lowercase().ends_with(".asi") {
        return None;
    }
    let stem = stem_of(proxy);
    Some(if quoted {
        format!("WINEDLLOVERRIDES=\"{stem}=n,b\"")
    } else {
        format!("WINEDLLOVERRIDES={stem}=n,b")
    })
}

fn string_map(value: Option<&Value>) -> BTreeMap<String, Option<String>> {
    let mut map = BTreeMap::new();
    if let Some(obj) = value.and_then(Value::as_object) {
        for (key, v) in obj {
            map.insert(key.clone(), v.as_str().map(str::to_owned));
        }
    }
    map
}

fn win_path(path: &Path) -> String {
    format!("Z:{}", path.to_string_lossy().replace('/', "\\"))
}

/// The tool a record's "installed by" text names.
enum Owner {
    Ours,
    Manager,
    Dmfg,
    Other,
}

fn owner_of(by: &str) -> Owner {
    let lower = by.to_lowercase();
    if lower.contains("scaler assistant")
        || lower.contains("scaler-assistant")
        || lower.contains("fg-scaler")
        || lower.contains("fgscaler")
        || lower.contains("fgsa")
    {
        Owner::Ours
    } else if lower.contains("manager") || lower.contains("deckyhelixsr") {
        Owner::Manager
    } else if lower.contains("multiframegen") || lower.contains("multifg") || lower.contains("dmfg")
    {
        Owner::Dmfg
    } else {
        Owner::Other
    }
}

fn tool_of(owner: &Owner) -> ForeignTool {
    match owner {
        Owner::Manager => ForeignTool::HelixSrManager,
        Owner::Dmfg => ForeignTool::DeckyMultiFrameGen,
        _ => ForeignTool::HelixSrSetup,
    }
}

fn depth_sorted(mut dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    dirs.sort_by(|a, b| {
        b.components()
            .count()
            .cmp(&a.components().count())
            .then_with(|| a.cmp(b))
    });
    dirs.dedup();
    dirs
}

// ---------------------------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------------------------

struct Ctx {
    dir: PathBuf,
    /// Lower-case proxy names some record (a foreign tool's or ours) accounts for.
    explained: BTreeSet<String>,
    /// Scaler Assistant's own install is here.
    ours: bool,
    ours_proxy: Option<String>,
    /// HelixSR's own records (read and managed by `hx_install`) are here, whoever installed.
    own_helix: bool,
    /// Files and folders HelixSR's own records account for (a live install, not leftovers).
    own_paths: Vec<PathBuf>,
    /// Proxy DLL names those records account for.
    own_proxies: Vec<String>,
}

/// What [`own_helixsr_records`] found: parts of installs in HelixSR's own formats.
#[derive(Debug, Default)]
pub(crate) struct OwnRecords {
    /// Files and folders that belong to such an install.
    pub(crate) paths: Vec<PathBuf>,
    /// Lower-case proxy DLL names such a record accounts for.
    pub(crate) proxies: BTreeSet<String>,
}

impl Ctx {
    /// HelixSR's own record is here: it is not foreign, and `paths` / `proxy` are in use.
    fn own_record(&mut self, paths: Vec<PathBuf>, proxy: Option<&str>) {
        self.ours = true;
        self.own_helix = true;
        self.own_paths.extend(paths);
        self.own_proxies.extend(proxy.map(str::to_lowercase));
    }
}

fn candidate_dirs(exe_dir: &Path, install_dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push = |dir: &Path, dirs: &mut Vec<PathBuf>| {
        if dir.is_dir() && seen.insert(dir.to_path_buf()) {
            dirs.push(dir.to_path_buf());
        }
    };
    push(exe_dir, &mut dirs);
    let walker = WalkDir::new(install_dir)
        .max_depth(WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.file_name() != TAKEOVER_BACKUP_DIR);
    let mut found: Vec<PathBuf> = Vec::new();
    for (count, entry) in walker.filter_map(Result::ok).enumerate() {
        if count >= WALK_MAX_ENTRIES {
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(parent) = entry.path().parent() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let parent_name = parent
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let grandparent = parent.parent();
        match name.as_str() {
            FRAMEGEN_MARKER | HX_SCALER_FILES => found.push(parent.to_path_buf()),
            HX_MARKER => {
                found.push(parent.to_path_buf());
                if parent_name == HX_FOLDER
                    && let Some(g) = grandparent
                {
                    found.push(g.to_path_buf());
                }
            }
            ANR_RECORD if parent_name == ANR_FOLDER => {
                found.extend(grandparent.map(Path::to_path_buf));
            }
            MANAGER_RECORD if parent_name == HX_FOLDER => {
                found.extend(grandparent.map(Path::to_path_buf));
            }
            DMFG_RECORD if parent_name == DMFG_FOLDER => {
                found.extend(grandparent.map(Path::to_path_buf));
            }
            n if n.to_lowercase().ends_with(".original.dll") => found.push(parent.to_path_buf()),
            _ => {}
        }
    }
    found.sort();
    for dir in found {
        push(&dir, &mut dirs);
    }
    dirs
}

/// Finds the installs other tools made in a game. `exe_dir` is the folder of the game's `.exe`,
/// `install_dir` the game's root (records and replaced DLLs further down are found too).
///
/// The old Scaler Assistant's own installs and every install in HelixSR's own record formats
/// (`HelixSR-Scaler.files`; `helixsr-install.json` with `*.original.dll`, or in the `HelixSR`
/// folder) are left out whoever ran the installer, as is every proxy DLL their records account
/// for: `hx_install` reads, updates and removes those natively.
pub fn detect_foreign(exe_dir: &Path, install_dir: &Path) -> Vec<ForeignInstall> {
    let mut all = Vec::new();
    for dir in candidate_dirs(exe_dir, install_dir) {
        all.extend(scan_dir(&dir).0);
    }
    all
}

/// The parts of installs in HelixSR's own record formats (not reported by [`detect_foreign`]):
/// what a "leftovers" scan must treat as in use.
pub(crate) fn own_helixsr_records(exe_dir: &Path, install_dir: &Path) -> OwnRecords {
    let mut out = OwnRecords::default();
    for dir in candidate_dirs(exe_dir, install_dir) {
        let ctx = scan_dir(&dir).1;
        out.paths.extend(ctx.own_paths);
        out.proxies.extend(ctx.own_proxies);
    }
    out
}

fn scan_dir(dir: &Path) -> (Vec<ForeignInstall>, Ctx) {
    let mut ctx = Ctx {
        dir: dir.to_path_buf(),
        explained: BTreeSet::new(),
        ours: false,
        ours_proxy: None,
        own_helix: false,
        own_paths: Vec::new(),
        own_proxies: Vec::new(),
    };
    detect_scaler_assistant(&mut ctx);
    let mut installs = Vec::new();
    installs.extend(detect_framegen(&mut ctx));
    installs.extend(detect_helix_dropin(&mut ctx));
    detect_helix_scaler(&mut ctx);
    installs.extend(detect_manager_optihelix(&ctx));
    installs.extend(detect_dmfg_optihelix(&ctx));
    installs.extend(detect_official_optihelix(&mut ctx));
    installs.extend(detect_anr(&mut ctx));
    installs.extend(detect_unexplained(&ctx, &installs));
    installs.extend(detect_injector(&ctx, &installs));
    resolve_conflicts(&ctx, &mut installs);
    (installs, ctx)
}

fn detect_scaler_assistant(ctx: &mut Ctx) {
    let record = ctx.dir.join(SCALER_FOLDER).join(SCALER_MARKER);
    if !record.is_file() {
        return;
    }
    ctx.ours = true;
    let proxy = read_json(&record)
        .and_then(|v| {
            v.get("optiscaler")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "dxgi.dll".to_owned())
        .to_lowercase();
    ctx.explained.insert(proxy.clone());
    ctx.ours_proxy = Some(proxy);
}

fn resolve_conflicts(ctx: &Ctx, installs: &mut [ForeignInstall]) {
    let count = installs.len();
    let mut clash = vec![false; count];
    for i in 0..count {
        let proxy = installs[i].proxy_dll.as_ref().map(|p| p.to_lowercase());
        if let (Some(p), Some(ours)) = (&proxy, &ctx.ours_proxy)
            && p == ours
        {
            clash[i] = true;
        }
        for j in (i + 1)..count {
            let same_proxy = proxy.is_some()
                && proxy == installs[j].proxy_dll.as_ref().map(|p| p.to_lowercase());
            let shared = installs[i]
                .created
                .iter()
                .any(|p| installs[j].created.contains(p));
            if same_proxy || shared {
                clash[i] = true;
                clash[j] = true;
            }
        }
    }
    for (install, clash) in installs.iter_mut().zip(clash) {
        if clash {
            install.demote(ManualReason::ConflictingMarkers);
        }
    }
}

fn collect_backups(dir: &Path, install: &mut ForeignInstall) {
    for name in restorable_names() {
        let backup = dir.join(format!("{name}.b"));
        if backup.is_file() {
            install.markers.push(backup.clone());
            install.backups.push(BackupPair {
                backup,
                original: dir.join(name),
            });
        }
    }
}

fn detect_framegen(ctx: &mut Ctx) -> Vec<ForeignInstall> {
    let dir = ctx.dir.clone();
    let marker = dir.join(FRAMEGEN_MARKER);
    if !marker.is_file() {
        return Vec::new();
    }
    let value = read_json(&marker);
    let obj = value.as_ref().and_then(Value::as_object);
    // DMFG adds `file_stamps`; Decky Framegen never writes it.
    let tool = if obj.is_some_and(|o| o.contains_key("file_stamps")) {
        ForeignTool::DeckyMultiFrameGen
    } else {
        ForeignTool::DeckyFramegen
    };
    let mut install = ForeignInstall::new(tool, ForeignKind::OptiScaler, &dir);
    install.markers.push(marker);

    let proxy = obj
        .and_then(|o| o.get("dll_name"))
        .and_then(Value::as_str)
        .and_then(proxy_canonical);
    match proxy {
        None => install.demote(ManualReason::InvalidRecord),
        Some(name) => {
            install.proxy_dll = Some(name.to_owned());
            ctx.explained.insert(name.to_lowercase());
            let path = dir.join(name);
            if !path.is_file() {
                install.demote(ManualReason::ProxyMissing);
            } else {
                install.markers.push(path.clone());
                if !has_optiscaler(&path) {
                    install.demote(ManualReason::FileReplaced);
                }
            }
        }
    }
    install.original_launch_options = obj
        .and_then(|o| o.get("original_launch_options"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    collect_backups(&dir, &mut install);
    if let Some(listed) = obj
        .and_then(|o| o.get("backed_up_files"))
        .and_then(Value::as_array)
    {
        for name in listed.iter().filter_map(Value::as_str) {
            if is_restorable(name) && !dir.join(format!("{name}.b")).is_file() {
                install.demote(ManualReason::BackupMissing(dir.join(format!("{name}.b"))));
            }
        }
    }
    if dir.join(OPTI_INI).is_file() {
        install.markers.push(dir.join(OPTI_INI));
    }
    framegen_created(&dir, &mut install);
    install.launch_fragments.extend(
        install
            .proxy_dll
            .as_deref()
            .and_then(|p| override_fragment(p, false)),
    );
    install.launch_fragments.push("SteamDeck=0".to_owned());
    install.launch_fragments.push("~/fgmod/fgmod".to_owned());
    vec![install]
}

/// Sorts what is in the folder into: restored from a backup, created by the tool (removable),
/// or ambiguous (left in place).
fn framegen_created(dir: &Path, install: &mut ForeignInstall) {
    let has_backup = |name: &str| dir.join(format!("{name}.b")).is_file();
    let mut created: Vec<PathBuf> = Vec::new();
    let mut add = |name: &str| created.push(dir.join(name));
    for name in OWN_FILES {
        if present(&dir.join(name)) && !has_backup(name) {
            add(name);
        }
    }
    for name in PROXY_NAMES {
        let path = dir.join(name);
        if path.is_file()
            && !has_backup(name)
            && has_optiscaler(&path)
            && !OWN_FILES.contains(&name)
        {
            add(name);
        }
    }
    for name in AMBIGUOUS_FILES {
        let path = dir.join(name);
        if path.is_file() && !has_backup(name) && has_optiscaler(&path) {
            add(name);
        }
    }
    for name in COVERED_FILES {
        if present(&dir.join(name)) && !has_backup(name) {
            add(name);
        }
    }
    for name in XESS_FILES {
        if present(&dir.join(name)) && !has_backup(name) {
            if install.tool == ForeignTool::DeckyMultiFrameGen {
                add(name);
            } else {
                install.left_in_place.push(dir.join(name));
            }
        }
    }
    let opti_dir = dir.join(OPTI_DIR);
    if opti_dir.is_dir() {
        install.markers.push(opti_dir.clone());
        created.push(opti_dir);
    }
    if dir.join(OPTIPATCHER).is_file() {
        created.push(dir.join(OPTIPATCHER));
        install.empty_dirs.push(dir.join(PLUGINS_DIR));
    }
    install.created = created;
}

fn detect_helix_dropin(ctx: &mut Ctx) -> Vec<ForeignInstall> {
    let dir = ctx.dir.clone();
    let record_path = dir.join(HX_MARKER);
    if !record_path.is_file() {
        return Vec::new();
    }
    let value = read_json(&record_path);
    let obj = value.as_ref().and_then(Value::as_object);
    let get = |key: &str| obj.and_then(|o| o.get(key));
    let route = get("route").and_then(Value::as_str).unwrap_or("direct");
    if route != "direct" || get("previous").is_some() {
        return Vec::new(); // HelixSR in OptiScaler: handled by its own detector
    }
    let owner = owner_of(get("installed_by").and_then(Value::as_str).unwrap_or(""));
    let listed: Vec<String> = get("files")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(stem_of).collect())
        .unwrap_or_default();

    let names = list_names(&dir);
    let mut stems: BTreeSet<String> = listed.iter().cloned().collect();
    for name in &names {
        let lower = name.to_lowercase();
        for suffix in [".original.dll", ".helixsr-disabled.dll"] {
            if let Some(stem) = lower.strip_suffix(suffix) {
                stems.insert(stem.to_owned());
            }
        }
    }
    // HelixSR's own format: the record plus `<stem>.original.dll`, which `hx_install` reads and
    // updates natively, whoever ran the installer (and whatever the record's "installed by" says).
    // Only a parked `.helixsr-disabled.dll` (HelixSR Manager) or a record whose backup is gone is
    // something else.
    let own_format = !stems.is_empty()
        && stems.iter().all(|stem| {
            names
                .iter()
                .any(|n| n.to_lowercase() == format!("{stem}.original.dll"))
        });
    if matches!(owner, Owner::Ours) || own_format {
        let mut paths = vec![record_path.clone()];
        for stem in &stems {
            paths.extend(
                names
                    .iter()
                    .filter(|n| {
                        let n = n.to_lowercase();
                        n == format!("{stem}.dll") || n == format!("{stem}.original.dll")
                    })
                    .map(|n| dir.join(n)),
            );
        }
        paths.extend(
            HX_DROPIN_LOGS
                .iter()
                .chain(HX_NETWORK_FILES.iter())
                .map(|n| dir.join(n)),
        );
        ctx.own_record(paths, None);
        return Vec::new();
    }

    let mut tool = tool_of(&owner);
    let mut install = ForeignInstall::new(tool, ForeignKind::HelixSrDropIn, &dir);
    let mut evidence = false;
    for stem in &stems {
        let find = |suffix: &str| {
            names
                .iter()
                .find(|n| n.to_lowercase() == format!("{stem}{suffix}"))
                .map(|n| dir.join(n))
        };
        let dll = find(".dll");
        let original = find(".original.dll");
        let disabled = find(".helixsr-disabled.dll");
        let dll_is_helix = dll.as_ref().is_some_and(|p| scan_signatures(p).any_helix());
        match (original, disabled) {
            (Some(original), _) => {
                evidence = true;
                install.markers.push(original.clone());
                match dll {
                    Some(dll) if dll_is_helix => {
                        install.markers.push(dll.clone());
                        install.backups.push(BackupPair {
                            backup: original,
                            original: dll,
                        });
                    }
                    Some(dll) => {
                        install.markers.push(dll.clone());
                        install.backups.push(BackupPair {
                            backup: original,
                            original: dll,
                        });
                        install.demote(ManualReason::FileReplaced);
                    }
                    None => install.demote(ManualReason::FileReplaced),
                }
            }
            (None, Some(disabled)) => {
                evidence = true;
                tool = ForeignTool::HelixSrManager;
                install.markers.push(disabled.clone());
                install.created.push(disabled);
                if dll_is_helix {
                    install.demote(ManualReason::FileReplaced);
                }
            }
            (None, None) => {
                if let Some(dll) = dll.filter(|_| listed.contains(stem) && dll_is_helix) {
                    install.demote(ManualReason::BackupMissing(
                        dir.join(format!("{stem}.original.dll")),
                    ));
                    install.markers.push(dll);
                    evidence = true;
                }
            }
        }
    }
    if !evidence {
        return Vec::new();
    }
    install.tool = tool;
    install.markers.insert(0, record_path.clone());
    install.created.push(record_path);
    for name in HX_DROPIN_LOGS.iter().chain(HX_NETWORK_FILES.iter()) {
        if present(&dir.join(name)) {
            install.created.push(dir.join(name));
        }
    }
    // An edited helixsr.ini is the user's; an untouched one cannot be told from it here.
    if dir.join("helixsr.ini").is_file() {
        install.left_in_place.push(dir.join("helixsr.ini"));
    }
    vec![install]
}

/// The OptiScaler DLL name `HelixSR-Scaler.files` records (`name=`, default `dxgi.dll`).
fn scaler_record_name(text: &str) -> String {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("name="))
        .map(str::trim)
        .find(|name| !name.is_empty())
        .unwrap_or("dxgi.dll")
        .to_owned()
}

/// `HelixSR-Scaler.files` is HelixSR's own record: `hx_install` updates and removes that install
/// natively, whatever the "installed by" line says (the release's bridge writes its own), so it
/// is never reported. Its proxy DLL is accounted for.
fn detect_helix_scaler(ctx: &mut Ctx) {
    let record_path = ctx.dir.join(HX_SCALER_FILES);
    let Ok(text) = fs::read_to_string(&record_path) else {
        return;
    };
    let proxy = proxy_canonical(&scaler_record_name(&text));
    if let Some(proxy) = proxy {
        ctx.explained.insert(proxy.to_lowercase());
    }
    let dir = ctx.dir.clone();
    let paths = [
        HX_SCALER_FILES,
        HX_SCALER_BACKUP,
        HX_FOLDER,
        HX_FSRFG,
        "HelixSR-Scaler-remove.sh",
        "HelixSR-previous.zip",
        "OptiScaler.log",
    ]
    .iter()
    .map(|n| dir.join(n))
    .chain(proxy.map(|p| dir.join(p)))
    .collect();
    ctx.own_record(paths, proxy);
}

fn ini_restore_from_record(
    ini: PathBuf,
    previous: BTreeMap<String, Option<String>>,
    set: BTreeMap<String, String>,
) -> IniRestore {
    IniRestore { ini, previous, set }
}

fn detect_manager_optihelix(ctx: &Ctx) -> Vec<ForeignInstall> {
    let dir = ctx.dir.clone();
    let folder = dir.join(HX_FOLDER);
    let record_path = folder.join(MANAGER_RECORD);
    if !record_path.is_file() {
        return Vec::new();
    }
    let value = read_json(&record_path);
    let obj = value.as_ref().and_then(Value::as_object);
    let mut install =
        ForeignInstall::new(ForeignTool::HelixSrManager, ForeignKind::OptiHelix, &dir);
    install.markers.push(record_path);
    install.markers.push(folder.clone());
    let previous = string_map(obj.and_then(|o| o.get("previous")));
    let set: BTreeMap<String, String> = string_map(obj.and_then(|o| o.get("set")))
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| (k, v)))
        .collect();
    if obj.is_none() || !obj.is_some_and(|o| o.contains_key("previous") && o.contains_key("set")) {
        install.demote(ManualReason::InvalidRecord);
    }
    if dir.join(OPTI_INI).is_file() {
        install.markers.push(dir.join(OPTI_INI));
        install.ini_restore = Some(ini_restore_from_record(dir.join(OPTI_INI), previous, set));
    } else {
        install.demote(ManualReason::UnverifiedLayout);
    }
    install.created.push(folder);
    if dir.join(MANAGER_INI_BACKUP).is_file() {
        install.created.push(dir.join(MANAGER_INI_BACKUP));
    }
    vec![install]
}

fn detect_dmfg_optihelix(ctx: &Ctx) -> Vec<ForeignInstall> {
    let dir = ctx.dir.clone();
    let folder = dir.join(DMFG_FOLDER);
    let record_path = folder.join(DMFG_RECORD);
    if !record_path.is_file() {
        return Vec::new();
    }
    let value = read_json(&record_path);
    let obj = value.as_ref().and_then(Value::as_object);
    let mut install = ForeignInstall::new(
        ForeignTool::DeckyMultiFrameGen,
        ForeignKind::OptiHelix,
        &dir,
    );
    install.markers.push(record_path);
    install.markers.push(folder.clone());
    if obj.is_none_or(|o| !o.contains_key("previous")) {
        install.demote(ManualReason::InvalidRecord);
    }
    let previous = string_map(obj.and_then(|o| o.get("previous")));
    // The values DMFG wrote (`helix_opti.settings`).
    let set: BTreeMap<String, String> = [
        (
            "Libraries/FfxDx12Path".to_owned(),
            win_path(&folder.join("helixsr.dll")),
        ),
        (
            "Libraries/FfxDx12SRPath".to_owned(),
            win_path(&folder.join("helixsr_upscaler.dll")),
        ),
        ("FSR/Fsr4Update".to_owned(), "false".to_owned()),
        ("Upscalers/Dx12Upscaler".to_owned(), "fsr31".to_owned()),
    ]
    .into_iter()
    .collect();
    if dir.join(OPTI_INI).is_file() {
        install.markers.push(dir.join(OPTI_INI));
        install.ini_restore = Some(ini_restore_from_record(dir.join(OPTI_INI), previous, set));
    } else {
        install.demote(ManualReason::UnverifiedLayout);
    }
    install.created.push(folder);
    vec![install]
}

fn detect_official_optihelix(ctx: &mut Ctx) -> Vec<ForeignInstall> {
    let dir = ctx.dir.clone();
    let folder = dir.join(HX_FOLDER);
    let record_path = folder.join(HX_MARKER);
    if !record_path.is_file() {
        return Vec::new();
    }
    let value = read_json(&record_path);
    let obj = value.as_ref().and_then(Value::as_object);
    let get = |key: &str| obj.and_then(|o| o.get(key));
    let route = get("route").and_then(Value::as_str).unwrap_or("");
    let has_previous = get("previous").is_some();
    let owner = owner_of(get("installed_by").and_then(Value::as_str).unwrap_or(""));
    if !has_previous && route != "optiscaler" && route != "dlss" {
        // Not a record of HelixSR in OptiScaler. A drop-in record kept in the `HelixSR` folder
        // (the "direct" route) is HelixSR's own format as well.
        if route == "direct" || matches!(owner, Owner::Ours) {
            let mut paths = vec![record_path];
            for file in get("files").and_then(Value::as_array).into_iter().flatten() {
                if let Some(stem) = file.as_str().map(stem_of) {
                    paths.push(dir.join(format!("{stem}.dll")));
                    paths.push(dir.join(format!("{stem}.original.dll")));
                }
            }
            ctx.own_record(paths, None);
        }
        return Vec::new();
    }
    if matches!(owner, Owner::Ours) {
        let name = get("optiscaler").and_then(Value::as_str).map(str::to_owned);
        if let Some(name) = &name {
            ctx.explained.insert(name.to_lowercase());
        }
        ctx.own_record(vec![folder], name.as_deref());
        return Vec::new();
    }
    if has_previous {
        // The NGX way written by HelixSR Manager.
        let mut install =
            ForeignInstall::new(ForeignTool::HelixSrManager, ForeignKind::OptiHelix, &dir);
        install.markers.push(record_path);
        install.markers.push(folder.clone());
        let mut previous = BTreeMap::new();
        for (key, value) in string_map(get("previous")) {
            let key = match key.as_str() {
                "Dx12Upscaler" => "Upscalers/Dx12Upscaler".to_owned(),
                "NvngxPath" => "Libraries/NvngxPath".to_owned(),
                _ => key,
            };
            previous.insert(key, value);
        }
        let set: BTreeMap<String, String> = [
            ("Upscalers/Dx12Upscaler".to_owned(), "dlss".to_owned()),
            (
                "Libraries/NvngxPath".to_owned(),
                win_path(&folder.join("nvngx.dll")),
            ),
        ]
        .into_iter()
        .collect();
        if dir.join(OPTI_INI).is_file() {
            install.markers.push(dir.join(OPTI_INI));
            install.ini_restore = Some(ini_restore_from_record(dir.join(OPTI_INI), previous, set));
        } else {
            install.demote(ManualReason::UnverifiedLayout);
        }
        install.created.push(folder);
        install.launch_fragments = NVAPI_ENV.iter().map(|s| (*s).to_owned()).collect();
        return vec![install];
    }
    // HelixSR's own record (OptiScaler or DLSS way, no `previous`): `hx_install` reads and manages
    // it whoever ran the installer.
    let name = get("optiscaler").and_then(Value::as_str).map(str::to_owned);
    if let Some(name) = &name {
        ctx.explained.insert(name.to_lowercase());
    }
    ctx.own_record(vec![folder], name.as_deref());
    Vec::new()
}

fn detect_anr(ctx: &mut Ctx) -> Vec<ForeignInstall> {
    let dir = ctx.dir.clone();
    let record_path = dir.join(ANR_FOLDER).join(ANR_RECORD);
    if !record_path.is_file() {
        return Vec::new();
    }
    let value = read_json(&record_path);
    if dir.join(crate::anrfg::RECORD_FILE).is_file() {
        // An ANR FG install this tool made (its own record sits beside it).
        ctx.ours = true;
        let proxy = read_json(&dir.join(crate::anrfg::RECORD_FILE))
            .and_then(|v| {
                v.get("proxy")
                    .and_then(Value::as_str)
                    .map(str::to_lowercase)
            })
            .or_else(|| {
                value
                    .as_ref()
                    .and_then(|v| v.get("proxy"))
                    .and_then(Value::as_str)
                    .map(str::to_lowercase)
            })
            .unwrap_or_else(|| "dxgi.dll".to_owned());
        ctx.explained.insert(proxy.clone());
        ctx.ours_proxy = Some(proxy);
        return Vec::new();
    }
    let proxy = value
        .as_ref()
        .and_then(|v| v.get("proxy"))
        .and_then(Value::as_str)
        .unwrap_or("dxgi.dll");
    let proxy = proxy_canonical(proxy).unwrap_or("dxgi.dll");
    ctx.explained.insert(proxy.to_lowercase());
    let mut install = ForeignInstall::new(ForeignTool::Unknown, ForeignKind::AnrFg, &dir);
    install.proxy_dll = Some(proxy.to_owned());
    install.markers.push(record_path);
    let custom = dir.join(ANR_FOLDER).join(ANR_CUSTOM);
    if custom.is_dir() {
        install.markers.push(custom);
    }
    if dir.join(proxy).is_file() {
        install.markers.push(dir.join(proxy));
    }
    install
        .launch_fragments
        .extend(override_fragment(proxy, true));
    // The real installer's backup layout is unverified: only its own uninstall.sh is safe.
    install.demote(ManualReason::UnverifiedLayout);
    install.demote(ManualReason::UseToolUninstaller);
    vec![install]
}

fn detect_unexplained(ctx: &Ctx, found: &[ForeignInstall]) -> Vec<ForeignInstall> {
    let dir = &ctx.dir;
    let mut out = Vec::new();
    let mut first_proxy: Option<(String, Signatures)> = None;
    let mut other_proxies = Vec::new();
    for name in PROXY_LIKE {
        let path = dir.join(name);
        if !path.is_file() || ctx.explained.contains(&name.to_lowercase()) {
            continue;
        }
        let sig = scan_signatures(&path);
        if !(sig.optiscaler || sig.helix_scaler) {
            continue;
        }
        if first_proxy.is_none() {
            first_proxy = Some((name.to_owned(), sig));
        } else {
            other_proxies.push(path);
        }
    }
    if let Some((name, sig)) = first_proxy {
        let (tool, kind) = if sig.helix_scaler {
            (ForeignTool::HelixSrSetup, ForeignKind::HelixSrScaler)
        } else {
            (ForeignTool::Unknown, ForeignKind::OptiScaler)
        };
        let mut install = ForeignInstall::new(tool, kind, dir);
        install.proxy_dll = Some(name.clone());
        install.markers.push(dir.join(&name));
        install.markers.extend(other_proxies);
        if dir.join(OPTI_INI).is_file() {
            install.markers.push(dir.join(OPTI_INI));
        }
        collect_backups(dir, &mut install);
        install
            .launch_fragments
            .extend(override_fragment(&name, false));
        account_unrecorded(dir, &mut install);
        install.demote(ManualReason::NoRecord);
        out.push(install);
    } else if !ctx.ours
        && found.is_empty()
        && dir.join(OPTI_INI).is_file()
        && PROXY_LIKE.iter().all(|n| !dir.join(n).is_file())
    {
        // A configuration file with no OptiScaler build next to it: a half-removed install.
        let mut install = ForeignInstall::new(ForeignTool::Unknown, ForeignKind::Unknown, dir);
        install.markers.push(dir.join(OPTI_INI));
        collect_backups(dir, &mut install);
        install.demote(ManualReason::NoRecord);
        out.push(install);
    }
    // HelixSR's drop-in with no record (a HelixSR DLL where the game's FSR DLL was).
    let covered: BTreeSet<&PathBuf> = found.iter().flat_map(|i| i.markers.iter()).collect();
    let own_helix_record = ctx.own_helix;
    for name in [
        "amd_fidelityfx_upscaler_dx12.dll",
        "amd_fidelityfx_dx12.dll",
    ] {
        let path = dir.join(name);
        if !path.is_file() || covered.contains(&path) || own_helix_record {
            continue;
        }
        let sig = scan_signatures(&path);
        if sig.helixsr || sig.hlx_fsr4 {
            let mut install =
                ForeignInstall::new(ForeignTool::HelixSrSetup, ForeignKind::HelixSrDropIn, dir);
            install.markers.push(path);
            install.demote(ManualReason::NoRecord);
            out.push(install);
        }
    }
    out
}

/// Sorts the files of an OptiScaler build nobody recorded into what a conservative takeover may
/// move aside and what it must leave. With no record there is no file list, so only what the
/// files themselves prove counts as the build's:
///
/// * the proxy DLLs whose bytes carry the OptiScaler signature (already in `markers`);
/// * names only OptiScaler puts in a game folder ([`OWN_FILES`]), its `OptiScaler/` and
///   `D3D12_Optiscaler/` folders and `plugins/OptiPatcher.asi`;
/// * a name a game may ship itself ([`AMBIGUOUS_FILES`]) only when its bytes say OptiScaler.
///
/// * the FSR 4 injector pair ([`INJECTOR_PAIR`]) when both files are there.
///
/// Support libraries a game can also ship (FSR, XeSS) are listed in `left_in_place` unless a `.b` backup proves they replaced a game file, in which case the
/// backup pair restores them.
fn account_unrecorded(dir: &Path, install: &mut ForeignInstall) {
    let mut created: Vec<PathBuf> = install
        .markers
        .iter()
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| PROXY_LIKE.iter().any(|p| p.eq_ignore_ascii_case(n)))
        })
        .cloned()
        .collect();
    for name in OWN_FILES {
        let path = dir.join(name);
        if path.is_file() {
            created.push(path);
        }
    }
    for name in [ANR_FOLDER, OPTI_DIR] {
        let path = dir.join(name);
        if path.is_dir() {
            created.push(path);
        }
    }
    let patcher = dir.join(OPTIPATCHER);
    if patcher.is_file() {
        created.push(patcher);
        install.empty_dirs.push(dir.join(PLUGINS_DIR));
    }
    for name in AMBIGUOUS_FILES {
        let path = dir.join(name);
        if path.is_file() && has_optiscaler(&path) {
            created.push(path);
        }
    }
    // The FSR 4 injector pair: AMD driver files no game ships, put next to OptiScaler to load
    // FSR 4. Left behind they would be reported as an injector install of their own, so the
    // pair goes with the build it belongs to (only when both are there).
    let injector: Vec<PathBuf> = INJECTOR_PAIR.iter().map(|name| dir.join(name)).collect();
    let pair_present = injector.iter().all(|path| path.is_file());
    if pair_present {
        created.extend(injector.iter().cloned());
    }
    let restored: BTreeSet<&PathBuf> = install.backups.iter().map(|b| &b.original).collect();
    let mut left = Vec::new();
    for name in COVERED_FILES.iter().chain(XESS_FILES.iter()) {
        let path = dir.join(name);
        if path.is_file()
            && !restored.contains(&path)
            && !(pair_present && injector.contains(&path))
        {
            left.push(path);
        }
    }
    created.retain(|path| !restored.contains(path));
    created.sort();
    created.dedup();
    install.created = created;
    install.left_in_place = left;
}

fn detect_injector(ctx: &Ctx, found: &[ForeignInstall]) -> Vec<ForeignInstall> {
    let dir = &ctx.dir;
    let shim = dir.join(INJECTOR_PAIR[0]);
    let amd = dir.join(INJECTOR_PAIR[1]);
    let opti_around = ctx.ours
        || !found.is_empty()
        || dir.join(OPTI_INI).is_file()
        || PROXY_LIKE
            .iter()
            .any(|n| dir.join(n).is_file() && has_optiscaler(&dir.join(n)));
    if !(shim.is_file() && amd.is_file()) || opti_around {
        return Vec::new();
    }
    // The pair alone names no tool: Decky MultiFrameGen's injector leaves no record of its own
    // here, and the same two files are just as often copied in by hand.
    let mut install = ForeignInstall::new(ForeignTool::Unknown, ForeignKind::Fsr4Injector, dir);
    install.markers.push(shim.clone());
    install.markers.push(amd.clone());
    install
        .launch_fragments
        .push("WINEDLLOVERRIDES=amdxc64=n,b".to_owned());
    // What a conservative takeover may move: the pair itself (AMD driver files no game ships)
    // and an `OptiScaler/` folder left next to it. Anything else the injector may have put
    // elsewhere is unverified, hence the low confidence.
    install.created.push(shim);
    install.created.push(amd);
    let folder = dir.join(ANR_FOLDER);
    if folder.is_dir() {
        install.created.push(folder);
    }
    install.demote(ManualReason::UnverifiedLayout);
    vec![install]
}

// ---------------------------------------------------------------------------------------------
// Launch-option fragments
// ---------------------------------------------------------------------------------------------

/// What kind of text a tool adds to launch options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FragmentKind {
    /// `WINEDLLOVERRIDES=<dll>=n,b` as a whole assignment.
    WineDllOverride,
    /// `SteamDeck=0`.
    SteamDeck,
    /// The `~/fgmod/fgmod` wrapper.
    FgmodWrapper,
    /// The `~/fgmod/fgmod-uninstaller.sh` wrapper.
    FgmodUninstaller,
    /// One of the three NVAPI variables HelixSR Manager's NGX way sets.
    NvapiEnv,
}

/// A fragment of a launch-option string that another tool added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignFragment {
    /// The tool that adds it (best guess; `Unknown` when several tools write the same text).
    pub tool: ForeignTool,
    /// What it is.
    pub kind: FragmentKind,
    /// The exact text in the options.
    pub text: String,
    /// Byte offset of the text in the options it was found in.
    pub start: usize,
    /// Byte offset just after the text.
    pub end: usize,
}

/// Byte ranges of the whitespace-separated words of `opts`; quotes keep a word together.
fn tokens(opts: &str) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    let mut start: Option<usize> = None;
    let mut quote: Option<char> = None;
    for (i, c) in opts.char_indices() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                start.get_or_insert(i);
            }
            None if c.is_whitespace() => {
                if let Some(s) = start.take() {
                    result.push((s, i));
                }
            }
            None => {
                start.get_or_insert(i);
            }
        }
    }
    if let Some(s) = start {
        result.push((s, opts.len()));
    }
    result
}

fn unquoted(text: &str) -> String {
    text.chars().filter(|c| *c != '"' && *c != '\'').collect()
}

fn classify_token(token: &str) -> Option<(ForeignTool, FragmentKind)> {
    let plain = unquoted(token);
    if plain.ends_with("fgmod/fgmod-uninstaller.sh") {
        return Some((ForeignTool::DeckyFramegen, FragmentKind::FgmodUninstaller));
    }
    if plain.ends_with("fgmod/fgmod") {
        return Some((ForeignTool::DeckyFramegen, FragmentKind::FgmodWrapper));
    }
    if plain == "SteamDeck=0" {
        return Some((ForeignTool::DeckyFramegen, FragmentKind::SteamDeck));
    }
    if NVAPI_ENV.contains(&plain.as_str()) {
        return Some((ForeignTool::HelixSrManager, FragmentKind::NvapiEnv));
    }
    if let Some(value) = plain.strip_prefix("WINEDLLOVERRIDES=")
        && let Some(stem) = value.strip_suffix("=n,b")
        && !stem.is_empty()
        && !stem.contains(['=', ',', ';'])
    {
        let stem = stem.to_lowercase();
        let quoted = token.contains(['"', '\'']);
        if DECKY_STEMS.contains(&stem.as_str()) {
            let tool = if quoted {
                ForeignTool::Unknown
            } else {
                ForeignTool::DeckyFramegen
            };
            return Some((tool, FragmentKind::WineDllOverride));
        }
        if stem == "amdxc64" {
            return Some((
                ForeignTool::DeckyMultiFrameGen,
                FragmentKind::WineDllOverride,
            ));
        }
    }
    None
}

/// Finds the fragments of other tools' launch options in `opts`, in order of appearance.
///
/// Recognised: `~/fgmod/fgmod` (and `fgmod-uninstaller.sh`) wrappers in any path form,
/// `SteamDeck=0`, a `WINEDLLOVERRIDES` assignment whose whole value is one `<proxy>=n,b`, and the
/// three NVAPI variables (only when all three are present). Everything else is the user's.
pub fn launch_fragment_in(opts: &str) -> Vec<ForeignFragment> {
    let mut found: Vec<ForeignFragment> = tokens(opts)
        .into_iter()
        .filter_map(|(start, end)| {
            let text = &opts[start..end];
            classify_token(text).map(|(tool, kind)| ForeignFragment {
                tool,
                kind,
                text: text.to_owned(),
                start,
                end,
            })
        })
        .collect();
    let nvapi: BTreeSet<String> = found
        .iter()
        .filter(|f| f.kind == FragmentKind::NvapiEnv)
        .map(|f| unquoted(&f.text))
        .collect();
    if nvapi.len() < NVAPI_ENV.len() {
        found.retain(|f| f.kind != FragmentKind::NvapiEnv);
    }
    found
}

/// Removes exactly one fragment (and one separating space) from `opts`; everything else stays
/// byte for byte. When the options no longer have the fragment at its recorded place, the first
/// word with the same text is removed; without one, `opts` is returned unchanged.
pub fn strip_fragment(opts: &str, fragment: &ForeignFragment) -> String {
    let at_place = opts.get(fragment.start..fragment.end) == Some(fragment.text.as_str())
        && tokens(opts).contains(&(fragment.start, fragment.end));
    let range = if at_place {
        Some((fragment.start, fragment.end))
    } else {
        tokens(opts)
            .into_iter()
            .find(|(s, e)| opts[*s..*e] == fragment.text)
    };
    match range {
        Some((start, end)) => cut_word(opts, start, end),
        None => opts.to_owned(),
    }
}

fn cut_word(opts: &str, start: usize, end: usize) -> String {
    let after = opts[end..].chars().next().filter(|c| c.is_whitespace());
    let before = opts[..start]
        .chars()
        .next_back()
        .filter(|c| c.is_whitespace());
    let (from, to) = match (after, before) {
        (Some(c), _) => (start, end + c.len_utf8()),
        (None, Some(c)) => (start - c.len_utf8(), end),
        (None, None) => (start, end),
    };
    format!("{}{}", &opts[..from], &opts[to..])
}

// ---------------------------------------------------------------------------------------------
// Takeover
// ---------------------------------------------------------------------------------------------

/// One step of a takeover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TakeoverStep {
    /// Put a kept game file back: the file now at `original` (the tool's) is moved into the
    /// takeover backup folder, then `backup` is renamed to `original`.
    Restore {
        /// The kept copy.
        backup: PathBuf,
        /// Where it belongs.
        original: PathBuf,
    },
    /// Move a file or folder the tool created into the takeover backup folder.
    MoveAside {
        /// What to move.
        path: PathBuf,
    },
    /// Remove a folder if the steps before left it empty.
    RemoveDirIfEmpty {
        /// The folder.
        path: PathBuf,
    },
    /// Put `OptiScaler.ini` keys back (done by the caller with its ini editor).
    RestoreIniKeys(IniRestore),
    /// Take a fragment out of the game's launch options (done by the caller; see
    /// [`TakeoverPlan::strip_launch_options`]).
    RemoveLaunchFragment {
        /// The fragment's text.
        text: String,
    },
}

/// How to take an install over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TakeoverPlan {
    /// Safe, ordered steps.
    Steps {
        /// The `.exe` folder; `fgsa-takeover-backup/` is created in it.
        exe_dir: PathBuf,
        /// The steps, in order.
        steps: Vec<TakeoverStep>,
        /// Files that may belong to the tool but were not provable; the plan leaves them.
        left_in_place: Vec<PathBuf>,
    },
    /// Not safe to automate; the user must remove it by hand or with the tool's own uninstaller.
    Manual {
        /// Why.
        reasons: Vec<ManualReason>,
    },
}

/// A file moved by [`apply_takeover`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedFile {
    /// Where it was.
    pub from: PathBuf,
    /// Where it is now (inside `fgsa-takeover-backup/`).
    pub to: PathBuf,
}

/// Errors of [`apply_takeover`].
#[derive(Debug, Error)]
pub enum ForeignError {
    /// A file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// An I/O operation failed.
    #[error("i/o error on {path}: {source}")]
    Io {
        /// The path.
        path: PathBuf,
        /// The error.
        source: std::io::Error,
    },
    /// A step names a path outside the game folder.
    #[error("{0} is outside the game folder")]
    PathOutside(PathBuf),
    /// A backup to restore does not exist.
    #[error("backup {0} is missing")]
    MissingBackup(PathBuf),
}

impl TakeoverPlan {
    /// The launch-option fragments the plan removes.
    pub fn launch_fragments(&self) -> Vec<&str> {
        match self {
            TakeoverPlan::Steps { steps, .. } => steps
                .iter()
                .filter_map(|s| match s {
                    TakeoverStep::RemoveLaunchFragment { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect(),
            TakeoverPlan::Manual { .. } => Vec::new(),
        }
    }

    /// `opts` with every fragment of the plan taken out (one occurrence each, nothing else).
    pub fn strip_launch_options(&self, opts: &str) -> String {
        let mut result = opts.to_owned();
        for text in self.launch_fragments() {
            let wanted = classify_token(text).map(|(_, kind)| kind);
            let hit = launch_fragment_in(&result).into_iter().find(|f| {
                Some(f.kind) == wanted
                    && match f.kind {
                        FragmentKind::FgmodWrapper | FragmentKind::FgmodUninstaller => true,
                        _ => unquoted(&f.text) == unquoted(text),
                    }
            });
            if let Some(fragment) = hit {
                result = strip_fragment(&result, &fragment);
            }
        }
        result
    }
}

/// Describes how to undo `foreign`'s install so that this project's installer can install
/// normally: restore its backups, move the files it created aside, put its ini keys and launch
/// fragments back. A `High` confidence install with every path inside the game folder gets
/// steps, and so does an OptiScaler build with no record, limited to the files that are provably
/// its own; anything else is `Manual`.
pub fn takeover_plan(foreign: &ForeignInstall) -> TakeoverPlan {
    let manual = |reasons: Vec<ManualReason>| TakeoverPlan::Manual { reasons };
    // An OptiScaler build with no record still gets steps, for the files its own bytes and
    // names prove (see `account_unrecorded`); everything else of it stays where it is. Any
    // other doubt (a replaced file, clashing records, an unverified layout) stays manual.
    let unrecorded = !foreign.created.is_empty()
        && match foreign.kind {
            ForeignKind::OptiScaler | ForeignKind::HelixSrScaler => {
                foreign.reasons == [ManualReason::NoRecord]
            }
            // The FSR 4 injector pair on its own (see `detect_injector`).
            ForeignKind::Fsr4Injector => foreign.reasons == [ManualReason::UnverifiedLayout],
            _ => false,
        };
    if foreign.confidence != Confidence::High && !unrecorded {
        let reasons = if foreign.reasons.is_empty() {
            vec![ManualReason::LowConfidence]
        } else {
            foreign.reasons.clone()
        };
        return manual(reasons);
    }
    let dir = &foreign.dir;
    let all_paths = foreign
        .backups
        .iter()
        .flat_map(|b| [&b.backup, &b.original])
        .chain(&foreign.created)
        .chain(&foreign.empty_dirs);
    for path in all_paths {
        if !lexically_inside(dir, path) || path == dir {
            return manual(vec![ManualReason::UnsafePath(path.clone())]);
        }
    }
    let originals: BTreeSet<&PathBuf> = foreign.backups.iter().map(|b| &b.original).collect();
    let mut steps: Vec<TakeoverStep> = foreign
        .backups
        .iter()
        .map(|b| TakeoverStep::Restore {
            backup: b.backup.clone(),
            original: b.original.clone(),
        })
        .collect();
    let mut moved: BTreeSet<&PathBuf> = BTreeSet::new();
    for path in &foreign.created {
        if originals.contains(path) || !moved.insert(path) {
            continue;
        }
        steps.push(TakeoverStep::MoveAside { path: path.clone() });
    }
    steps.extend(
        depth_sorted(foreign.empty_dirs.clone())
            .into_iter()
            .map(|path| TakeoverStep::RemoveDirIfEmpty { path }),
    );
    if let Some(ini) = &foreign.ini_restore {
        steps.push(TakeoverStep::RestoreIniKeys(ini.clone()));
    }
    steps.extend(
        foreign
            .launch_fragments
            .iter()
            .map(|text| TakeoverStep::RemoveLaunchFragment { text: text.clone() }),
    );
    TakeoverPlan::Steps {
        exe_dir: dir.clone(),
        steps,
        left_in_place: foreign.left_in_place.clone(),
    }
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> ForeignError + '_ {
    move |source| ForeignError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Moves `path` into `takeover/<its folder relative to exe_dir>/`.
fn aside(exe_dir: &Path, takeover: &Path, path: &Path) -> Result<MovedFile, ForeignError> {
    let relative = path
        .strip_prefix(exe_dir)
        .map_err(|_| ForeignError::PathOutside(path.to_path_buf()))?;
    let target_dir = match relative.parent() {
        Some(p) if !p.as_os_str().is_empty() => takeover.join(p),
        _ => takeover.to_path_buf(),
    };
    let to = fsx::move_aside(path, &target_dir)?;
    Ok(MovedFile {
        from: path.to_path_buf(),
        to,
    })
}

fn rename_file(from: &Path, to: &Path) -> Result<(), ForeignError> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to).map_err(io_err(to))?;
    fs::remove_file(from).map_err(io_err(from))
}

/// Runs the file steps of a plan: nothing is deleted, every file taken out of the way is moved to
/// `<exe_dir>/fgsa-takeover-backup/` (its folder layout kept) and returned. Launch-option and ini
/// steps are for the caller (see [`TakeoverPlan::strip_launch_options`]). A `Manual` plan does
/// nothing. All paths and backups are checked before the first move. The caller must make sure
/// the game is not running.
pub fn apply_takeover(plan: &TakeoverPlan) -> Result<Vec<MovedFile>, ForeignError> {
    let TakeoverPlan::Steps { exe_dir, steps, .. } = plan else {
        return Ok(Vec::new());
    };
    for step in steps {
        let paths: Vec<&PathBuf> = match step {
            TakeoverStep::Restore { backup, original } => {
                if !present(backup) {
                    return Err(ForeignError::MissingBackup(backup.clone()));
                }
                vec![backup, original]
            }
            TakeoverStep::MoveAside { path } | TakeoverStep::RemoveDirIfEmpty { path } => {
                vec![path]
            }
            _ => Vec::new(),
        };
        for path in paths {
            if !lexically_inside(exe_dir, path) || path == exe_dir {
                return Err(ForeignError::PathOutside(path.clone()));
            }
        }
    }
    let takeover = exe_dir.join(TAKEOVER_BACKUP_DIR);
    let mut moved = Vec::new();
    for step in steps {
        match step {
            TakeoverStep::Restore { backup, original } => {
                if !present(backup) {
                    continue; // done by an earlier run
                }
                if present(original) {
                    moved.push(aside(exe_dir, &takeover, original)?);
                }
                rename_file(backup, original)?;
            }
            TakeoverStep::MoveAside { path } => {
                if present(path) {
                    moved.push(aside(exe_dir, &takeover, path)?);
                }
            }
            TakeoverStep::RemoveDirIfEmpty { path } => {
                // Only an empty folder goes; a folder with anything in it is not ours to remove.
                let _ = fs::remove_dir(path);
            }
            TakeoverStep::RestoreIniKeys(_) | TakeoverStep::RemoveLaunchFragment { .. } => {}
        }
    }
    Ok(moved)
}
