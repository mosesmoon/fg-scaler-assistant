//! The user's HelixSR folder: the official release they downloaded and set up.
//!
//! FG-Scaler ships none of HelixSR's files and only reads (and runs the installer of) the
//! folder the user extracted HelixSR into, after HelixSR's own `helixsr-setup.sh` has built the
//! network into the DLL on their PC. That DLL then carries NVIDIA's network and must never
//! leave the user's computer.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::bytes::Regex;
use serde::{Deserialize, Serialize};

/// HelixSR's DLL in 1.x releases (with the network after setup) and in `HelixSR-fsrfg`.
pub const DLL: &str = "amd_fidelityfx_dx12.dll";
/// HelixSR's own setup script.
pub const SETUP: &str = "helixsr-setup.sh";
/// The official OptiScaler release inside a 1.x HelixSR folder.
pub const OPTI_DIR: &str = "optiscaler";
/// OptiScaler's DLL name.
pub const OPTI_DLL: &str = "OptiScaler.dll";
/// OptiScaler's ini name.
pub const OPTI_INI: &str = "OptiScaler.ini";
/// The other files of the 1.x `optiscaler` folder.
pub const OPTI_EXTRA: [&str; 2] = ["fakenvapi.dll", "fakenvapi.ini"];
/// AMD's FidelityFx folder of a 1.x release.
pub const AMD_DIR: &str = "amd-fsr";
/// AMD's upscaler DLL name.
pub const AMD_UPSCALER: &str = "amd_fidelityfx_upscaler_dx12.dll";
/// AMD's frame generation DLL name.
pub const AMD_FG: &str = "amd_fidelityfx_framegeneration_dx12.dll";
/// Folder of the 1.x DLSS loader.
pub const LOADER_DIR: &str = "dlss-loader";
/// File name of the 1.x DLSS loader.
pub const LOADER: &str = "dxgi.dll";
/// Folder the user may put an own FSR DLL into.
pub const MY_FSR: &str = "my-fsr";
/// HelixSR 2.0's folder holding the DLL.
pub const FSRFG: &str = "HelixSR-fsrfg";
/// HelixSR 2.0 and newer's installer, run as a separate program, never copied.
pub const BRIDGE: &str = "setup/helixsr_bridge.py";
/// HelixSR Scaler's package folder (HelixSR's own OptiScaler build).
pub const SCALER_PKG: &str = "helixsr-scaler";
/// HelixSR Scaler's DLL name.
pub const SCALER_DLL: &str = "OptiScaler.dll";
/// HelixSR's frame generation folder inside `HelixSR-fsrfg`.
pub const FG_DIR: &str = "helixsr-fg";
/// What the setup puts into [`FG_DIR`] when it builds frame generation.
pub const FG_BUILT: [&str; 3] = ["_nvngx.dll", "nvngx_dlssg.dll", "hxfg_data.bin"];
/// HelixSR 3.0 and newer's DLL folder.
pub const NGX_DIR: &str = "HelixSR";
/// HelixSR 3.0 and newer's DLL (HLX DLSS).
pub const NGX_DLL: &str = "helixsr.dll";
/// Folder of HLX FSR 4.
pub const HLX_DIR: &str = "HLX-FSR4";
/// HLX FSR 4's DLL name (the FSR drop-in).
pub const HLX_DLL: &str = "amd_fidelityfx_upscaler_dx12.dll";
/// Footer magic of an HLX FSR 4 DLL whose shaders were built.
pub const HLX_MAGIC: &[u8] = b"HLXFSR4D";
/// Marker inside HLX FSR 4's DLL.
pub const HLX_MARK: &[u8] = b"HLX FSR 4 (";
/// HelixSR Scaler's folder inside a game (and inside the package's `helixsr-scaler`).
pub const OPTI_FOLDER: &str = "OptiScaler";
/// HelixSR's own frame generation (3.4 and newer), relative to the `.exe` folder / the package.
pub const CUSTOM_FG_DIR: &str = "OptiScaler/custom/HelixSR-FG";
/// The frame generation provider DLL of 3.4's custom frame generation (the file whose presence
/// means the files are there).
pub const CUSTOM_FG_DLL: &str = "OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll";
/// Settings of 3.4's custom frame generation (`[DlssFrameGeneration]`).
pub const CUSTOM_FG_INI: &str = "OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini";
/// HLX FSR 4 Full (3.4: one file) inside HelixSR Scaler's folder.
pub const HLX_FULL_DLL: &str =
    "OptiScaler/custom/HLX FSR 4 Full/ffx/amd_fidelityfx_upscaler_dx12.dll";
/// Footer magic (at -24 bytes) of HLX FSR 4 Full's single-file DLL.
pub const HLX_FULL_MAGIC: &[u8] = b"HLXFULL2";
/// Release files for building frame generation (2.0).
pub const FG_SETUP: &str = "setup/fg/fg_setup.py";
/// Footer magic of a DLL that carries the network.
pub const NETWORK_TAG: &[u8] = b"HXSRNET1";
/// Preset K's builder folder in a release (3.2.1 and newer).
pub const PRESET_K_SETUP: &str = "setup/preset-k";
/// Where a built Preset K lives in a release.
pub const PRESET_K_DIR: &str = "HelixSR/k";
/// Files of a built Preset K.
pub const PRESET_K_FILES: [&str; 3] = [
    "helixsr.dll",
    "helixsr_modelk_kernels.pak",
    "helixsr_modelk_weights.bin",
];
/// Record `helixsr-setup.sh` writes into the release.
pub const SETUP_RECORD: &str = "helixsr_setup.json";

/// Oldest supported HelixSR version.
pub const MIN_VERSION: [u32; 3] = [1, 8, 0];
/// First version that reads the `Int8` setting.
pub const INT8_VERSION: [u32; 3] = [1, 9, 0];
/// First version of the HelixSR 2.0 layout.
pub const MODERN_VERSION: [u32; 3] = [2, 0, 0];
/// First version with the optional Preset K.
pub const PRESET_K_VERSION: [u32; 3] = [3, 2, 1];
/// First version with the optional Vulkan kernels.
pub const VULKAN_VERSION: [u32; 3] = [3, 3, 0];
/// First version with HelixSR's own (custom) frame generation.
pub const CUSTOM_FG_VERSION: [u32; 3] = [3, 4, 0];
/// Most generated frames per real frame HelixSR's custom frame generation makes (6x).
pub const CUSTOM_FG_MAX_MULTIPLIER: u8 = 6;

const SCAN_BYTES: u64 = 4 << 20;
const SCALER_SCAN_BYTES: u64 = 64 << 20;

static VERSION_EXACT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?-u)\x00HelixSR ([0-9]+\.[0-9]+\.[0-9]+)\x00").ok());
static VERSION_ANY: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?-u)HelixSR ([0-9]+\.[0-9]+\.[0-9]+)").ok());
static SCALER_VERSION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?-u)HelixSR Scaler v([0-9]+\.[0-9]+\.[0-9]+)").ok());

/// `1.9.3` as `[1, 9, 3]`; empty when the text is not a dotted number.
pub fn parse_version(text: &str) -> Vec<u32> {
    text.split('.')
        .map(|part| part.parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

fn at_least(version: &[u32], minimum: [u32; 3]) -> bool {
    version >= minimum.as_slice()
}

fn read_head(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut buffer = Vec::new();
    File::open(path)
        .ok()?
        .take(limit)
        .read_to_end(&mut buffer)
        .ok()?;
    Some(buffer)
}

fn capture(regex: &LazyLock<Option<Regex>>, haystack: &[u8]) -> Option<String> {
    let caps = regex.as_ref()?.captures(haystack)?;
    Some(String::from_utf8_lossy(&caps[1]).into_owned())
}

/// HelixSR's version when the file is a HelixSR DLL (its first 4 MiB carry `HelixSR x.y.z`).
pub fn dll_version(path: &Path) -> Option<String> {
    let head = read_head(path, SCAN_BYTES)?;
    capture(&VERSION_EXACT, &head).or_else(|| capture(&VERSION_ANY, &head))
}

/// True when the file is a HelixSR DLL.
pub fn is_helixsr(path: &Path) -> bool {
    dll_version(path).is_some()
}

fn footer_is(path: &Path, from_end: i64, magic: &[u8]) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut found = vec![0; magic.len()];
    file.seek(SeekFrom::End(-from_end)).is_ok()
        && file.read_exact(&mut found).is_ok()
        && found == magic
}

/// True when `helixsr-setup` has appended the network to the DLL (`HXSRNET1` at -32 bytes).
pub fn has_network(path: &Path) -> bool {
    footer_is(path, 32, NETWORK_TAG)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    let Some(&first) = needle.first() else {
        return Some(0);
    };
    let mut from = 0;
    while let Some(offset) = haystack[from..].iter().position(|&b| b == first) {
        let start = from + offset;
        if haystack[start..].starts_with(needle) {
            return Some(start);
        }
        from = start + 1;
    }
    None
}

/// True when `needle` occurs in the first `limit` bytes of the file (false when unreadable).
pub fn file_contains(path: &Path, needle: &[u8], limit: u64) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut chunk = vec![0u8; 1 << 20];
    let mut carry: Vec<u8> = Vec::new();
    let mut remaining = limit;
    loop {
        let want = remaining.min(chunk.len() as u64) as usize;
        if want == 0 {
            return false;
        }
        let read = match file.read(&mut chunk[..want]) {
            Ok(0) | Err(_) => return false,
            Ok(read) => read,
        };
        remaining -= read as u64;
        carry.extend_from_slice(&chunk[..read]);
        if find(&carry, needle).is_some() {
            return true;
        }
        let drop = carry.len() - needle.len().saturating_sub(1).min(carry.len());
        carry.drain(..drop);
    }
}

/// True for an OptiScaler build (the name occurs in the first 32 MiB).
pub fn is_optiscaler(path: &Path) -> bool {
    file_contains(path, b"OptiScaler", 32 << 20)
}

/// True for HLX FSR 4's DLL (HelixSR 3.0's FSR drop-in).
pub fn is_hlx(path: &Path) -> bool {
    file_contains(path, HLX_MARK, 16 << 20)
}

/// True when HLX FSR 4's DLL carries the shaders HelixSR's setup builds and appends.
pub fn hlx_built(path: &Path) -> bool {
    footer_is(path, 24, HLX_MAGIC)
}

/// True for a game's FSR DLL that is HelixSR's FSR drop-in: HelixSR's own DLL or HLX FSR 4.
pub fn is_dropin(path: &Path) -> bool {
    is_helixsr(path) || is_hlx(path)
}

/// True for HelixSR's DLSS loader.
pub fn is_loader(path: &Path) -> bool {
    file_contains(path, b"HelixSR DLSS loader", 1 << 20)
}

/// True for a FidelityFX DLL (it exports `ffxCreateContext`).
pub fn is_fidelityfx(path: &Path) -> bool {
    file_contains(path, b"ffxCreateContext", 32 << 20)
}

/// The layout of a HelixSR release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// 1.8 to 1.9.x: the DLL at the root.
    Legacy,
    /// 2.0: `HelixSR-fsrfg/…`, HelixSR Scaler and `setup/helixsr_bridge.py`.
    Modern,
    /// 3.0 and newer: `HelixSR/helixsr.dll` and `HLX-FSR4/…`.
    Ngx,
}

/// HLX FSR 4 Full's single-file DLL carries its data (`HLXFULL2` footer, HelixSR 3.4).
pub fn hlx_full_built(path: &Path) -> bool {
    footer_is(path, 24, HLX_FULL_MAGIC)
}

/// The kind of frame generation a release has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameGenKind {
    /// None (1.x, 3.0 - 3.3, or a 3.4 package without its frame generation files).
    #[default]
    None,
    /// HelixSR 2.0: NVIDIA's DLSS Frame Generation run by HelixSR, built by the setup into
    /// `HelixSR-fsrfg/helixsr-fg`, switched through the release's installer.
    Dlssg,
    /// HelixSR 3.4 and newer: HelixSR's own frame generation (2x to 6x), shipped in HelixSR
    /// Scaler's package (`OptiScaler/custom/HelixSR-FG`), switched in `OptiScaler.ini`.
    Custom,
}

/// What a release's frame generation can do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameGenCaps {
    /// The kind.
    pub kind: FrameGenKind,
    /// Largest multiplier (`1 + generated frames`); 0 when there is none, 2 for 2.0's.
    pub max_multiplier: u8,
    /// Dynamic multi frame generation is supported (3.4: `[DLSSG] OverrideForceDMFG`).
    pub dynamic: bool,
}

/// A way HelixSR can be installed into a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// The FSR way: HelixSR's DLL (or HLX FSR 4) replaces the game's FSR DLL.
    Fsr,
    /// HelixSR as OptiScaler's FSR upscaler (1.8.x).
    OptiScaler,
    /// The DLSS way with HelixSR's loader (1.8.x).
    Dlss,
    /// HelixSR Scaler (2.0 and newer).
    Scaler,
}

/// Why a folder cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// The DLL carries no HelixSR version.
    NotHelixSr,
    /// The version is older than [`MIN_VERSION`].
    TooOld,
    /// The setup has not built the network (nor HLX FSR 4).
    NotBuilt,
}

/// Preset K (HelixSR 3.2.1 and newer): NVIDIA's DLSS 4 Preset K for HLX DLSS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetK {
    /// The release can build it (`setup/preset-k`) or already has it.
    pub available: bool,
    /// `HelixSR/k` holds the built files.
    pub built: bool,
}

/// A HelixSR release folder, as found on disk by [`inspect`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelixSrFolder {
    /// The release folder.
    pub path: PathBuf,
    /// HelixSR's version, from its DLL.
    pub version: Option<String>,
    /// The release layout.
    pub layout: Layout,
    /// The DLL carries the network (`HXSRNET1` footer).
    pub network_built: bool,
    /// HLX FSR 4 carries its built shaders (`HLXFSR4D` footer).
    pub hlx_built: bool,
    /// The release can build HelixSR's frame generation (2.0 only).
    pub fg_available: bool,
    /// Preset K state.
    pub preset_k: PresetK,
    /// The setup offers the Vulkan kernels option (3.3 and newer).
    pub vulkan_option: bool,
    /// The setup built the Vulkan kernels (`helixsr_setup.json` says so).
    pub vulkan_built: bool,
    /// What the release's frame generation is and can do.
    pub frame_gen: FrameGenCaps,
    /// HLX FSR 4 Full as a single file is in HelixSR Scaler's package (3.4).
    pub hlx_full: bool,
    /// HelixSR's DLL in the release.
    pub dll: PathBuf,
    /// HLX FSR 4's DLL (3.0 and newer), when the release has it.
    pub hlx_dll: Option<PathBuf>,
    /// The release's installer script.
    pub bridge: PathBuf,
    /// HelixSR Scaler's package folder.
    pub scaler_pkg: PathBuf,
}

impl HelixSrFolder {
    /// The version as numbers (empty when unknown).
    pub fn version_tuple(&self) -> Vec<u32> {
        self.version
            .as_deref()
            .map(parse_version)
            .unwrap_or_default()
    }

    /// True for the 2.0 and 3.0 layouts (installed through the release's installer).
    pub fn modern(&self) -> bool {
        self.layout != Layout::Legacy
    }

    /// The version is known and at least [`MIN_VERSION`].
    pub fn supported(&self) -> bool {
        at_least(&self.version_tuple(), MIN_VERSION)
    }

    /// Supported and built (the network, or HLX FSR 4 for HelixSR 3.0 and newer).
    pub fn ready(&self) -> bool {
        self.supported() && (self.network_built || self.hlx_built)
    }

    /// Why the folder cannot be used, or `None`.
    pub fn problem(&self) -> Option<Problem> {
        if self.version.is_none() {
            Some(Problem::NotHelixSr)
        } else if !self.supported() {
            Some(Problem::TooOld)
        } else if !(self.network_built || self.hlx_built) {
            Some(Problem::NotBuilt)
        } else {
            None
        }
    }

    /// The ways this version supports: 1.8.x three, 1.9.x the FSR way, 2.0 and newer HelixSR
    /// Scaler and the FSR way. Use [`missing_for`](Self::missing_for) to see what a way lacks.
    pub fn ways(&self) -> Vec<Way> {
        let version = self.version_tuple();
        if self.modern() || at_least(&version, MODERN_VERSION) {
            vec![Way::Scaler, Way::Fsr]
        } else if at_least(&version, INT8_VERSION) {
            vec![Way::Fsr]
        } else if self.supported() {
            vec![Way::Fsr, Way::OptiScaler, Way::Dlss]
        } else {
            Vec::new()
        }
    }

    /// What the way needs is built: the network, or for HelixSR 3.0's FSR drop-in HLX FSR 4.
    pub fn can_install(&self, way: Way) -> bool {
        if self.layout == Layout::Ngx && way == Way::Fsr {
            self.hlx_built
        } else {
            self.network_built
        }
    }

    /// The `Int8` setting is read by this version.
    pub fn reads_int8(&self) -> bool {
        at_least(&self.version_tuple(), INT8_VERSION)
    }

    /// The 1.x DLSS loader is in the folder.
    pub fn has_loader(&self) -> bool {
        !self.modern() && self.path.join(LOADER_DIR).join(LOADER).is_file()
    }

    /// The 1.x `optiscaler` folder is complete.
    pub fn has_optiscaler(&self) -> bool {
        if self.modern() {
            return false;
        }
        let base = self.path.join(OPTI_DIR);
        [OPTI_DLL, OPTI_INI]
            .into_iter()
            .chain(OPTI_EXTRA)
            .all(|name| base.join(name).is_file())
    }

    /// The kind of frame generation the release has.
    pub fn frame_gen_kind(&self) -> FrameGenKind {
        self.frame_gen.kind
    }

    /// Frame generation is ready to be switched on from the release's side: HelixSR 2.0's setup
    /// built it, or 3.4's files are in HelixSR Scaler's package (nothing to build).
    pub fn fg_ready(&self) -> bool {
        if self.frame_gen.kind == FrameGenKind::Custom {
            return true;
        }
        let Some(dir) = self.dll.parent().map(|p| p.join(FG_DIR)) else {
            return false;
        };
        if !self.modern() || !dir.join("nvexec64.dll").is_file() {
            return false;
        }
        let names: Vec<String> = walkdir::WalkDir::new(&dir)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
            .map(|e| e.file_name().to_string_lossy().to_lowercase())
            .collect();
        FG_BUILT.iter().all(|n| names.iter().any(|f| f == n))
    }

    /// HelixSR Scaler's version, from its DLL (HelixSR 2.0 and newer).
    pub fn scaler_version(&self) -> Option<String> {
        let head = read_head(&self.scaler_pkg.join(SCALER_DLL), SCALER_SCAN_BYTES)?;
        capture(&SCALER_VERSION, &head)
    }

    /// The FSR DLL OptiScaler lists next to HelixSR: one the user put into `my-fsr`, else AMD's.
    pub fn fsr_source(&self) -> PathBuf {
        let mine = self.path.join(MY_FSR);
        if let Ok(read) = fs::read_dir(&mine) {
            let mut names: Vec<PathBuf> = read.filter_map(Result::ok).map(|e| e.path()).collect();
            names.sort();
            let found = names.into_iter().find(|p| {
                p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")) && is_fidelityfx(p)
            });
            if let Some(found) = found {
                return found;
            }
        }
        self.path.join(AMD_DIR).join(AMD_UPSCALER)
    }

    /// Files of this folder that a way copies but that are not there.
    pub fn missing_for(&self, way: Way) -> Vec<PathBuf> {
        let mut needed = vec![self.dll.clone()];
        if self.modern() {
            needed.push(self.bridge.clone());
            match way {
                Way::Scaler => needed.push(self.scaler_pkg.join(SCALER_DLL)),
                Way::Fsr if self.layout == Layout::Ngx => {
                    needed = vec![self.path.join(HLX_DIR).join(HLX_DLL), self.bridge.clone()];
                }
                _ => {}
            }
        } else {
            match way {
                Way::OptiScaler => {
                    let base = self.path.join(OPTI_DIR);
                    needed.extend(
                        [OPTI_DLL, OPTI_INI]
                            .into_iter()
                            .chain(OPTI_EXTRA)
                            .map(|n| base.join(n)),
                    );
                    needed.push(self.fsr_source());
                    needed.push(self.path.join(AMD_DIR).join(AMD_FG));
                }
                Way::Dlss => needed.push(self.path.join(LOADER_DIR).join(LOADER)),
                _ => {}
            }
        }
        needed.retain(|p| !p.is_file());
        needed
    }
}

/// Describes a HelixSR release folder; `None` when it has no HelixSR DLL in any layout.
///
/// Unlike HelixSR's own tools this does not expand `~`: pass a real path.
pub fn inspect(folder: &Path) -> Option<HelixSrFolder> {
    let ngx = folder.join(NGX_DIR).join(NGX_DLL);
    let bridge = folder.join(BRIDGE);
    let (layout, dll) = if ngx.is_file() && bridge.is_file() {
        (Layout::Ngx, ngx)
    } else if folder.join(FSRFG).join(DLL).is_file() {
        (Layout::Modern, folder.join(FSRFG).join(DLL))
    } else {
        (Layout::Legacy, folder.join(DLL))
    };
    if !dll.is_file() {
        return None;
    }
    let version = dll_version(&dll);
    let tuple = version.as_deref().map(parse_version).unwrap_or_default();
    let hlx_dll =
        Some(folder.join(HLX_DIR).join(HLX_DLL)).filter(|p| layout == Layout::Ngx && p.is_file());
    let preset_k_built = layout == Layout::Ngx
        && PRESET_K_FILES
            .iter()
            .all(|n| folder.join(PRESET_K_DIR).join(n).is_file());
    let preset_k = PresetK {
        available: layout == Layout::Ngx
            && at_least(&tuple, PRESET_K_VERSION)
            && (preset_k_built || folder.join(PRESET_K_SETUP).is_dir()),
        built: preset_k_built,
    };
    let vulkan_option = layout == Layout::Ngx && at_least(&tuple, VULKAN_VERSION);
    let scaler_pkg = folder.join(SCALER_PKG);
    let custom_fg = layout == Layout::Ngx
        && at_least(&tuple, CUSTOM_FG_VERSION)
        && scaler_pkg.join(CUSTOM_FG_DLL).is_file();
    let frame_gen = match (layout, custom_fg) {
        (_, true) => FrameGenCaps {
            kind: FrameGenKind::Custom,
            max_multiplier: CUSTOM_FG_MAX_MULTIPLIER,
            dynamic: true,
        },
        (Layout::Modern, false) => FrameGenCaps {
            kind: FrameGenKind::Dlssg,
            max_multiplier: 2,
            dynamic: false,
        },
        _ => FrameGenCaps::default(),
    };
    Some(HelixSrFolder {
        path: folder.to_path_buf(),
        network_built: has_network(&dll),
        hlx_built: hlx_dll.as_deref().is_some_and(hlx_built),
        fg_available: layout == Layout::Modern && folder.join(FG_SETUP).is_file(),
        preset_k,
        vulkan_option,
        vulkan_built: vulkan_option && vulkan_recorded(folder),
        frame_gen,
        hlx_full: layout == Layout::Ngx && scaler_pkg.join(HLX_FULL_DLL).is_file(),
        version,
        layout,
        dll,
        hlx_dll,
        bridge,
        scaler_pkg,
    })
}

fn vulkan_recorded(folder: &Path) -> bool {
    fs::read(folder.join(SETUP_RECORD))
        .ok()
        .and_then(|bytes| {
            serde_json::from_slice::<BTreeMap<String, serde_json::Value>>(&bytes).ok()
        })
        .and_then(|record| {
            record
                .get("vulkan")
                .map(|v| v == &serde_json::Value::Bool(true))
        })
        .unwrap_or(false)
}

/// True for a folder that holds HelixSR's setup script and a HelixSR DLL (any layout).
pub fn looks_like_helixsr(path: &Path) -> bool {
    path.join(SETUP).is_file()
        && (path.join(DLL).is_file()
            || path.join(FSRFG).join(DLL).is_file()
            || path.join(NGX_DIR).join(NGX_DLL).is_file())
}

/// A folder searched for HelixSR releases, with how many levels below it are searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRoot {
    /// The folder.
    pub path: PathBuf,
    /// Levels searched: 1 looks at its direct children only.
    pub depth: usize,
}

/// The usual places: the folder FG-Scaler downloads into, the home folder and the folders
/// people extract downloads into.
pub fn default_roots(home: &Path, data_home: &Path) -> Vec<SearchRoot> {
    let mut roots = vec![
        SearchRoot {
            path: data_home.join("fg-scaler-assistant").join("helixsr"),
            depth: 1,
        },
        SearchRoot {
            path: home.to_path_buf(),
            depth: 2,
        },
    ];
    for name in [
        "Downloads",
        "下載",
        "下载",
        "ダウンロード",
        "Desktop",
        "桌面",
        "デスクトップ",
        "Games",
        "Applications",
        "Apps",
        "Programs",
        "Tools",
        "opt",
    ] {
        roots.push(SearchRoot {
            path: home.join(name),
            depth: 2,
        });
    }
    roots
}

fn subfolders(folder: &Path) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// HelixSR folders below the given roots, best first (ready, supported, newest).
pub fn find_candidates(roots: &[SearchRoot]) -> Vec<HelixSrFolder> {
    let mut found: BTreeMap<PathBuf, HelixSrFolder> = BTreeMap::new();
    for root in roots {
        let mut todo = vec![(root.path.clone(), 0usize)];
        while let Some((folder, level)) = todo.pop() {
            for path in subfolders(&folder) {
                if looks_like_helixsr(&path) {
                    let key = path.canonicalize().unwrap_or_else(|_| path.clone());
                    if !found.contains_key(&key)
                        && let Some(inspected) = inspect(&key)
                    {
                        found.insert(key, inspected);
                    }
                } else if level + 1 < root.depth {
                    todo.push((path, level + 1));
                }
            }
        }
    }
    let mut list: Vec<HelixSrFolder> = found.into_values().collect();
    list.sort_by_cached_key(|f| std::cmp::Reverse((f.ready(), f.supported(), f.version_tuple())));
    list
}
