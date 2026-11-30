//! What a game folder offers: its upscaler DLLs, the folder of its `.exe`, its graphics API
//! and its anti-cheat.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use fgsa_core::executables::{LaunchEntry, detect_executables, is_junk_exe};
use fgsa_core::pe::{self, GraphicsApi};
use serde::{Deserialize, Serialize};

use crate::anticheat::{ANTI_CHEAT_DEPTH, AntiCheat, anti_cheat_of_name};

/// Version of the scan logic; cached layouts of another version must be scanned again.
pub const LAYOUT_VERSION: u32 = 2;

const WALK_DEPTH: usize = 7;
const WALK_MAX_DIRS: usize = 20_000;

/// HelixSR's folder next to the `.exe`.
pub const HX_FOLDER: &str = "HelixSR";
/// HelixSR's install record.
pub const HX_MARKER: &str = "helixsr-install.json";
/// This tool's folder next to the `.exe`.
pub const SCALER_FOLDER: &str = "ScalerAssistant";
/// This tool's install record.
pub const SCALER_MARKER: &str = "scaler-install.json";
/// OptiScaler's settings file.
pub const OPTI_INI: &str = "OptiScaler.ini";
/// HelixSR 2.0's folder in a game with HelixSR Scaler.
pub const HX_FSRFG: &str = "HelixSR-fsrfg";
/// HelixSR Scaler's install record.
pub const HX_SCALER_FILES: &str = "HelixSR-Scaler.files";
/// HelixSR Scaler's backup folder.
pub const HX_SCALER_BACKUP: &str = "HelixSR-Scaler-backup";
/// HelixSR Scaler's own FidelityFX / XeSS DLLs.
pub const HX_SCALER_SUB: &str = "OptiScaler";

const FSR_UPSCALER: &str = "amd_fidelityfx_upscaler_dx12.dll";
const FSR_COMBINED: &str = "amd_fidelityfx_dx12.dll";
const DLSS_FG: &str = "sl.dlss_g.dll";

/// An upscaler a game ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Upscaler {
    /// NVIDIA DLSS.
    Dlss,
    /// Intel XeSS.
    Xess,
    /// FSR 2.
    Fsr2,
    /// FSR 3.0 (before FidelityFX's FSR 3.1 DLLs).
    Fsr3,
    /// FSR 3.1 (reported by [`GameLayout::upscalers`]; never in `inputs`).
    Fsr31,
}

fn input_of(lower_name: &str) -> Option<Upscaler> {
    match lower_name {
        "nvngx_dlss.dll" => Some(Upscaler::Dlss),
        "libxess.dll" => Some(Upscaler::Xess),
        "ffx_fsr2_api_x64.dll" | "ffx_fsr2_api_dx12_x64.dll" => Some(Upscaler::Fsr2),
        "ffx_fsr3upscaler_x64.dll" => Some(Upscaler::Fsr3),
        _ => None,
    }
}

/// How HelixSR gets into a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// The game's FSR 3.1 DLL is replaced.
    Direct,
    /// OptiScaler next to the `.exe` hands DLSS, XeSS, FSR 2 or FSR 3.0 inputs to HelixSR.
    Optiscaler,
    /// HelixSR's DLSS loader and HelixSR as `nvngx.dll` next to the `.exe` (experimental).
    Dlss,
    /// HelixSR Scaler next to the `.exe` (HelixSR 2.0 and newer).
    Hscaler,
}

/// The graphics API of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Api {
    /// Direct3D 12.
    Dx12,
    /// Direct3D 11.
    Dx11,
    /// Vulkan.
    Vulkan,
}

impl From<GraphicsApi> for Api {
    fn from(api: GraphicsApi) -> Self {
        match api {
            GraphicsApi::Dx12 => Api::Dx12,
            GraphicsApi::Dx11 => Api::Dx11,
            GraphicsApi::Vulkan => Api::Vulkan,
        }
    }
}

/// The kind of build a game folder holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    /// A Windows game (run through Proton or Wine).
    #[default]
    Windows,
    /// A native Linux game: no `.exe` anywhere, nothing to install.
    NativeLinux,
}

/// What a game folder offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameLayout {
    /// [`LAYOUT_VERSION`] the layout was scanned with.
    pub version: u32,
    /// Windows or native Linux build.
    pub platform: Platform,
    /// DLSS, XeSS, FSR 2 and FSR 3.0 the game ships, in that order.
    pub inputs: Vec<Upscaler>,
    /// The game's FSR 3.1 DLLs.
    pub fsr_targets: Vec<PathBuf>,
    /// Folder of the main `.exe`.
    pub exe_dir: Option<PathBuf>,
    /// Anti-cheat vendors found.
    pub anti_cheat: Vec<AntiCheat>,
    /// Graphics API; `None` when unknown.
    pub api: Option<Api>,
    /// The main `.exe`, when it exists.
    pub exe: Option<PathBuf>,
    /// DLSS Frame Generation (`sl.dlss_g.dll`).
    pub dlss_fg: bool,
}

impl Default for GameLayout {
    fn default() -> Self {
        Self {
            version: LAYOUT_VERSION,
            platform: Platform::Windows,
            inputs: Vec::new(),
            fsr_targets: Vec::new(),
            exe_dir: None,
            anti_cheat: Vec::new(),
            api: None,
            exe: None,
            dlss_fg: false,
        }
    }
}

impl GameLayout {
    /// True when the game has FSR 3.1 DLLs.
    pub fn has_fsr31(&self) -> bool {
        !self.fsr_targets.is_empty()
    }

    /// HelixSR is Direct3D 12 only (an unknown API gets the benefit of the doubt).
    pub fn helixsr_possible(&self) -> bool {
        matches!(self.api, None | Some(Api::Dx12))
    }

    /// FSR 4.1 and FSR 3 go through OptiScaler, which needs an upscaler the game already has.
    pub fn optiscaler_possible(&self) -> bool {
        self.exe_dir.is_some() && (!self.inputs.is_empty() || !self.fsr_targets.is_empty())
    }

    /// HelixSR ways that work for this game, the default first. `modern`: HelixSR 2.0 and newer.
    pub fn ways(&self, loader_available: bool, modern: bool) -> Vec<Way> {
        let has_exe = self.exe_dir.is_some();
        if modern {
            let mut ways = Vec::new();
            if self.optiscaler_possible() {
                ways.push(Way::Hscaler);
            }
            if self.has_fsr31() && self.helixsr_possible() {
                let at = if self.anti_cheat.is_empty() {
                    ways.len()
                } else {
                    0
                };
                ways.insert(at, Way::Direct);
            }
            return ways;
        }
        if !self.helixsr_possible() {
            return Vec::new();
        }
        let mut ways = Vec::new();
        if self.has_fsr31() {
            ways.push(Way::Direct);
        }
        if !self.inputs.is_empty() && has_exe {
            ways.push(Way::Optiscaler);
        }
        if self.inputs.contains(&Upscaler::Dlss) && has_exe && loader_available {
            ways.push(Way::Dlss);
        }
        ways
    }

    /// Every upscaler the game ships, for display.
    pub fn upscalers(&self) -> Vec<Upscaler> {
        let mut all = self.inputs.clone();
        if self.has_fsr31() {
            all.push(Upscaler::Fsr31);
        }
        all
    }

    /// True when the layout was scanned with the current [`LAYOUT_VERSION`].
    pub fn is_current(&self) -> bool {
        self.version == LAYOUT_VERSION
    }

    /// The layout as JSON.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// A cached layout; `None` when it is malformed or from another [`LAYOUT_VERSION`]
    /// (the caller then scans the game again).
    pub fn from_json(value: &serde_json::Value) -> Option<GameLayout> {
        let layout: GameLayout = serde_json::from_value(value.clone()).ok()?;
        layout.is_current().then_some(layout)
    }
}

/// One directory of a walk.
#[derive(Debug)]
pub(crate) struct DirEntryInfo {
    pub path: PathBuf,
    pub level: usize,
    pub dirs: Vec<String>,
    pub files: Vec<String>,
}

/// Name prefix of this tool's transaction staging folders.
const TXN_PREFIX: &str = ".fgsa-txn-";

/// Directories under `folder` down to `depth` levels, without following links. HelixSR's
/// and this tool's own folders are skipped: what is inside them is not the game's.
pub(crate) fn walk(folder: &Path, depth: usize) -> Vec<DirEntryInfo> {
    let mut out = Vec::new();
    let mut todo = vec![(folder.to_path_buf(), 0usize)];
    while out.len() < WALK_MAX_DIRS {
        let Some((directory, level)) = todo.pop() else {
            break;
        };
        let Ok(read) = fs::read_dir(&directory) else {
            continue;
        };
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                Ok(t) if t.is_dir() => dirs.push(name),
                Ok(t) if t.is_file() || t.is_symlink() => files.push(name),
                _ => {}
            }
        }
        dirs.sort();
        files.sort();
        if level < depth {
            let hx_scaler = files.iter().any(|f| f == HX_SCALER_FILES);
            for name in &dirs {
                let skipped = [
                    HX_FOLDER,
                    SCALER_FOLDER,
                    HX_FSRFG,
                    HX_SCALER_BACKUP,
                    crate::foreign::TAKEOVER_BACKUP_DIR,
                ]
                .contains(&name.as_str())
                    || name.starts_with(TXN_PREFIX)
                    || (hx_scaler && name == HX_SCALER_SUB);
                if !skipped {
                    todo.push((directory.join(name), level + 1));
                }
            }
        }
        out.push(DirEntryInfo {
            path: directory,
            level,
            dirs,
            files,
        });
    }
    out
}

/// Anti-cheat vendors named by the folders and files of a walk, within the search depth.
pub(crate) fn anti_cheat_in(tree: &[DirEntryInfo]) -> Vec<AntiCheat> {
    let mut found = BTreeSet::new();
    for entry in tree.iter().filter(|e| e.level < ANTI_CHEAT_DEPTH) {
        for name in entry.dirs.iter().chain(&entry.files) {
            if let Some(vendor) = anti_cheat_of_name(name) {
                found.insert(vendor);
            }
        }
    }
    found.into_iter().collect()
}

fn is_exe_name(name: &str) -> bool {
    name.to_lowercase().ends_with(".exe")
}

fn largest_exe(tree: &[DirEntryInfo], directory: Option<&Path>) -> Option<PathBuf> {
    let mut best: Option<(PathBuf, u64)> = None;
    for entry in tree {
        if directory.is_some_and(|d| entry.path != d) {
            continue;
        }
        for name in &entry.files {
            if !is_exe_name(name) || is_junk_exe(name) {
                continue;
            }
            let path = entry.path.join(name);
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let mut size = meta.len();
            if name.to_lowercase().ends_with("-win64-shipping.exe") {
                size += 1 << 40; // Unreal Engine: always the game itself
            }
            if best.as_ref().is_none_or(|(_, s)| size > *s) {
                best = Some((path, size));
            }
        }
    }
    best.map(|(p, _)| p)
}

fn find_exe(install_dir: &Path, tree: &[DirEntryInfo], launch: &[LaunchEntry]) -> Option<PathBuf> {
    // A folder that already has HelixSR, this tool or OptiScaler wins.
    for entry in tree {
        let has_dir = |name: &str| entry.dirs.iter().any(|d| d == name);
        let has_file = |name: &str| entry.files.iter().any(|f| f == name);
        if (has_dir(HX_FOLDER) && entry.path.join(HX_FOLDER).join(HX_MARKER).is_file())
            || (has_dir(SCALER_FOLDER)
                && entry.path.join(SCALER_FOLDER).join(SCALER_MARKER).is_file())
            || has_file(HX_SCALER_FILES)
            || has_file(OPTI_INI)
        {
            return largest_exe(tree, Some(&entry.path)).or_else(|| Some(entry.path.join("?")));
        }
    }
    detect_executables(install_dir, launch)
        .into_iter()
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .or_else(|| largest_exe(tree, None))
}

/// True when the file contains `needle` (lower-case ASCII, matched case-insensitively), read in
/// chunks so the file is never loaded whole (the workspace forbids the `unsafe` memory maps need).
fn mentions(path: &Path, needle: &[u8]) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut carry: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let Ok(n) = file.read(&mut buf) else {
            return false;
        };
        if n == 0 {
            return false;
        }
        carry.extend(buf[..n].iter().map(u8::to_ascii_lowercase));
        if carry.windows(needle.len()).any(|w| w == needle) {
            return true;
        }
        let keep = needle.len() - 1;
        if carry.len() > keep {
            carry.drain(..carry.len() - keep);
        }
    }
}

fn detect_api(exe: &Path, tree: &[DirEntryInfo], exe_dir: Option<&Path>) -> Option<Api> {
    let exe = Some(exe).filter(|p| p.is_file());
    let mut api = exe
        .and_then(|p| pe::imported_dlls(p).ok())
        .and_then(|d| pe::graphics_api(&d))
        .map(Api::from);
    if api == Some(Api::Dx12) {
        return api;
    }
    let has_name = |wanted: &[&str]| {
        tree.iter()
            .flat_map(|e| &e.files)
            .any(|n| wanted.contains(&n.to_lowercase().as_str()))
    };
    let agility = exe_dir.is_some_and(|d| d.join("D3D12").join("D3D12Core.dll").is_file());
    if agility || has_name(&[FSR_UPSCALER, FSR_COMBINED, "ffx_fsr2_api_dx12_x64.dll"]) {
        return Some(Api::Dx12);
    }
    if matches!(api, None | Some(Api::Dx11)) && exe.is_some_and(|p| mentions(p, b"d3d12.dll")) {
        api = Some(Api::Dx12);
    }
    if api.is_some() {
        return api;
    }
    if has_name(&["libxess.dll"]) {
        return Some(Api::Dx12);
    }
    if has_name(&["libxess_dx11.dll"]) {
        return Some(Api::Dx11);
    }
    None
}

/// Scan a game's install folder. A folder without any `.exe` is a native Linux game: the
/// layout then has `platform = NativeLinux` and offers no upscaler ways.
pub fn detect_layout(install_dir: &Path, launch_entries: &[LaunchEntry]) -> GameLayout {
    let tree = walk(install_dir, WALK_DEPTH);
    let anti_cheat = anti_cheat_in(&tree);
    let has_exe = tree.iter().flat_map(|e| &e.files).any(|n| is_exe_name(n));
    if !has_exe {
        return GameLayout {
            platform: Platform::NativeLinux,
            anti_cheat,
            ..GameLayout::default()
        };
    }
    let mut inputs = BTreeSet::new();
    let mut upscaler = Vec::new();
    let mut combined = Vec::new();
    let mut dlss_fg = false;
    for entry in &tree {
        for name in &entry.files {
            let lower = name.to_lowercase();
            if let Some(kind) = input_of(&lower) {
                inputs.insert(kind);
            } else if lower == FSR_UPSCALER {
                upscaler.push(entry.path.join(name));
            } else if lower == FSR_COMBINED {
                combined.push(entry.path.join(name));
            } else if lower == DLSS_FG {
                dlss_fg = true;
            }
        }
    }
    // HelixSR replaces the upscaler DLL; only games without one use the combined DLL.
    let mut targets = if upscaler.is_empty() {
        combined
    } else {
        upscaler
    };
    targets.sort();
    let exe = (!inputs.is_empty() || !targets.is_empty())
        .then(|| find_exe(install_dir, &tree, launch_entries))
        .flatten();
    let exe_dir = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let api = exe
        .as_deref()
        .and_then(|e| detect_api(e, &tree, exe_dir.as_deref()));
    GameLayout {
        version: LAYOUT_VERSION,
        platform: Platform::Windows,
        inputs: inputs.into_iter().collect(),
        fsr_targets: targets,
        exe_dir,
        anti_cheat,
        api,
        exe: exe.filter(|p| p.is_file()),
        dlss_fg,
    }
}
