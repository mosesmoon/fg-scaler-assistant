//! Which upscaler HelixSR Scaler runs in a game (HelixSR 3.0 and newer), and, from HelixSR 3.4,
//! its own frame generation and the typed settings of HelixSR Scaler (see the second half of
//! this module: [`set_fg`], [`HX_SETTINGS`], [`FgConfig`]).
//!
//! HelixSR Scaler, HelixSR's own OptiScaler build, reads it from the game's `OptiScaler.ini`,
//! the same keys its in-game menu (Insert) writes:
//!
//! * HLX DLSS (`HelixSR/helixsr.dll`), HelixSR Scaler's DLSS upscaler and its default:
//!   `[Upscalers]` left on auto; `[HelixSR] DlssModel` = auto (Model E, "Preset E") or `k`
//!   (NVIDIA's DLSS 4 Preset K, `HelixSR/k` in the game, built only on request).
//! * HLX FSR 4 (`OptiScaler/amd_fidelityfx_upscaler_dx12.dll`, first in its FidelityFX list):
//!   `Dx12Upscaler = ffx`, DirectX 11 and Vulkan through DirectX 12 (`ffx_12`), or in Vulkan
//!   games its own Vulkan build (`OptiScaler/custom/HLX FSR 4/ffx_vk`, HelixSR 3.3).
//! * HLX FSR 4 Full (`OptiScaler/custom/HLX FSR 4 Full`, HelixSR 3.2.1): `Dx12Upscaler` = the
//!   folder's name. DirectX 12 only, and HelixSR Scaler only lists it on the AMD GPUs it is made
//!   for (BC-250, RDNA 1, RDNA 2, RDNA 3, Steam Deck).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fgsa_core::fsx::{self, FsError};
use fgsa_core::gpu::{Gpu, Vendor, main_gpu};
use fgsa_core::pe::GraphicsApi;
use regex::Regex;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::helixsr;
use crate::ini::{self, IniError};

/// The game's ini file.
pub const OPTI_INI: &str = "OptiScaler.ini";
/// Preset K's DLL inside the game.
pub const K_DLL: &str = "HelixSR/k/helixsr.dll";
/// Name of HLX FSR 4 Full's folder, and its `Dx12Upscaler` value.
pub const FULL: &str = "HLX FSR 4 Full";
/// HLX FSR 4 Full's DLL inside the game.
pub const FULL_DLL: &str = "OptiScaler/custom/HLX FSR 4 Full/ffx/amd_fidelityfx_upscaler_dx12.dll";
/// Name of HLX FSR 4's Vulkan build, and its `VulkanUpscaler` value.
pub const VK: &str = "HLX FSR 4";
/// HLX FSR 4's Vulkan DLL inside the game.
pub const VK_DLL: &str = "OptiScaler/custom/HLX FSR 4/ffx_vk/amd_fidelityfx_upscaler_vk.dll";

const AUTO: [&str; 4] = ["", "auto", "dlss", "dlss_12"];
const FFX: [&str; 4] = ["ffx", "ffx_12", "fsr31", "fsr31_12"];

/// The upscaler HelixSR Scaler runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HxUpscaler {
    /// HLX DLSS, Preset E (HelixSR Scaler's default).
    DlssE,
    /// HLX DLSS, Preset K.
    DlssK,
    /// HLX FSR 4.
    Fsr4,
    /// HLX FSR 4 Full (DirectX 12 only, some AMD GPUs).
    Fsr4Full,
}

impl HxUpscaler {
    /// All four, in the order they are offered.
    pub const ALL: [HxUpscaler; 4] = [Self::DlssE, Self::DlssK, Self::Fsr4, Self::Fsr4Full];

    fn is_dlss(self) -> bool {
        matches!(self, Self::DlssE | Self::DlssK)
    }
}

/// Failures while changing a game's `OptiScaler.ini`.
#[derive(Debug, Error)]
pub enum HxScalerError {
    /// The ini could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The ini.
        path: PathBuf,
        /// The reason.
        source: std::io::Error,
    },
    /// The ini could not be edited.
    #[error(transparent)]
    Ini(#[from] IniError),
    /// The ini could not be written.
    #[error(transparent)]
    Write(#[from] FsError),
    /// A setting was refused.
    #[error(transparent)]
    Setting(SettingError),
    /// The frame generation settings are out of range.
    #[error(transparent)]
    FgConfig(FgConfigError),
}

/// BC-250 and RDNA 1 (HelixSR Scaler's `CustomProviders.h`).
fn fp16(device: u32) -> bool {
    matches!(device, 0x13FE | 0x143F)
        || (0x7310..=0x731F).contains(&device)
        || (0x7340..=0x734F).contains(&device)
        || (0x7360..=0x736F).contains(&device)
}

/// RDNA 2, RDNA 3 and their APUs, the Steam Deck.
fn int8(device: u32) -> bool {
    (0x73A0..=0x73FF).contains(&device)
        || (0x7420..=0x743F).contains(&device)
        || (0x7440..=0x74FF).contains(&device)
        || matches!(
            device,
            0x1681
                | 0x164E
                | 0x15BF
                | 0x15C8
                | 0x1900
                | 0x1901
                | 0x150E
                | 0x1586
                | 0x1114
                | 0x163F
                | 0x1435
                | 0x1490
        )
}

/// True for the AMD PCI device ids HLX FSR 4 Full is made for.
pub fn full_gpu(device_id: u32) -> bool {
    fp16(device_id) || int8(device_id)
}

/// HLX FSR 4 Full runs on this PC's main GPU (HelixSR Scaler hides it on every other GPU);
/// with no GPU known the answer is yes.
pub fn full_gpu_for(gpus: &[Gpu]) -> bool {
    match main_gpu(gpus) {
        None => true,
        Some(gpu) => gpu.vendor == Vendor::Amd && full_gpu(gpu.device_id),
    }
}

/// Reads bytes as text without losing any (every byte becomes the char of the same value).
fn decode(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn encode(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

fn upscaler_key(api: GraphicsApi) -> &'static str {
    match api {
        GraphicsApi::Dx11 => "Dx11Upscaler",
        GraphicsApi::Vulkan => "VulkanUpscaler",
        GraphicsApi::Dx12 => "Dx12Upscaler",
    }
}

fn value_of(text: &str, section: &str, key: &str) -> Option<String> {
    ini::get_value(&ini::section_text(text, section), key)
}

/// What the game's `OptiScaler.ini` picks for its graphics API; `None` when it picks something
/// else (AMD's FSR, XeSS... chosen in HelixSR Scaler's menu) or there is no `OptiScaler.ini`.
pub fn current(exe_dir: &Path, api: GraphicsApi) -> Option<HxUpscaler> {
    let text = decode(&fs::read(exe_dir.join(OPTI_INI)).ok()?);
    let value = value_of(&text, "Upscalers", upscaler_key(api))
        .unwrap_or_default()
        .to_lowercase();
    if value == FULL.to_lowercase() {
        return Some(HxUpscaler::Fsr4Full);
    }
    if value == VK.to_lowercase() || FFX.contains(&value.as_str()) {
        let index = value_of(&text, "FSR", "UpscalerIndex")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "auto".to_owned())
            .to_lowercase();
        return matches!(index.as_str(), "auto" | "0").then_some(HxUpscaler::Fsr4);
    }
    if AUTO.contains(&value.as_str()) {
        let model = value_of(&text, "HelixSR", "DlssModel")
            .unwrap_or_default()
            .to_lowercase();
        return Some(if model == "k" {
            HxUpscaler::DlssK
        } else {
            HxUpscaler::DlssE
        });
    }
    None
}

/// Makes HelixSR Scaler in the game run `value`. All three APIs are set, so a wrongly guessed
/// API still gets it where it can run. The file belongs to the HelixSR Scaler install, so it is
/// replaced atomically without a backup.
pub fn write(exe_dir: &Path, value: HxUpscaler) -> Result<(), HxScalerError> {
    let path = exe_dir.join(OPTI_INI);
    let mut text = decode(&fs::read(&path).map_err(|source| HxScalerError::Read {
        path: path.clone(),
        source,
    })?);
    let mut set = |section: &str, key: &str, value: &str| -> Result<(), IniError> {
        text = ini::set_value(&text, section, key, value)?;
        Ok(())
    };
    if value.is_dlss() {
        set("Upscalers", "Dx12Upscaler", "auto")?;
        set("Upscalers", "Dx11Upscaler", "auto")?;
        set("Upscalers", "VulkanUpscaler", "auto")?;
        set(
            "HelixSR",
            "DlssModel",
            if value == HxUpscaler::DlssK {
                "k"
            } else {
                "auto"
            },
        )?;
    } else {
        let dx12 = if value == HxUpscaler::Fsr4Full {
            FULL
        } else {
            "ffx"
        };
        let vulkan = if exe_dir.join(VK_DLL).is_file() {
            VK
        } else {
            "ffx_12"
        };
        set("Upscalers", "Dx12Upscaler", dx12)?;
        set("Upscalers", "Dx11Upscaler", "ffx_12")?;
        set("Upscalers", "VulkanUpscaler", vulkan)?;
        set("FSR", "UpscalerIndex", "auto")?;
    }
    fsx::atomic_write(&path, &encode(&text))?;
    Ok(())
}

// ---- HelixSR Scaler's settings and HelixSR 3.4's frame generation ------------------------------
//
// HelixSR 3.4's own frame generation is not switched by the release's installer (its
// `scaler-fg` command cannot do it, see `docs/upstream/helixsr-3.4.md`): it is two lines in the
// game's `OptiScaler.ini`, written here directly (atomically, without a backup: the file belongs
// to the HelixSR Scaler install, as for the upscaler choice above).

/// The provider name 3.4's frame generation is switched on with (`[FrameGen]
/// FGNvngxReplacement`): the name of the folder its files live in under `OptiScaler/custom`.
pub const FG_PROVIDER: &str = "HelixSR-FG";
/// `[FrameGen] FGInput` when HelixSR's frame generation is on.
pub const FG_INPUT_ON: &str = "nvngxfg";
/// `[FrameGen] FGInput` when it is off (OptiScaler.ini's template default).
pub const FG_INPUT_OFF: &str = "auto";
/// What `FGNvngxReplacement` may say for HelixSR's frame generation when read (any case):
/// 3.4's name, the 2.0 built-in provider and the name a 3.0 - 3.3 installer used.
pub const FG_PROVIDERS: [&str; 3] = ["helixsr-fg", "helixsr", "helixfg"];

/// True when the `FGNvngxReplacement` value is one of HelixSR's providers.
pub fn is_helixsr_provider(value: &str) -> bool {
    let value = value.trim().to_lowercase();
    FG_PROVIDERS.contains(&value.as_str())
}

/// What `OptiScaler.ini`'s `[FrameGen]` picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FgChoice {
    /// Frame generation is left on auto or off.
    Off,
    /// HelixSR's frame generation (`FGInput = nvngxfg` with one of [`FG_PROVIDERS`]).
    HelixSr,
    /// Another input or provider (the user's choice, e.g. AMD FSR or XeSS frame generation).
    Other,
}

fn frame_gen_value(text: &str, key: &str) -> String {
    value_of(text, "FrameGen", key)
        .unwrap_or_default()
        .to_lowercase()
}

/// What the game's `OptiScaler.ini` picks for frame generation; `None` without the file.
/// Provider names are read leniently ([`FG_PROVIDERS`]), so installs touched by other tools or
/// older installers are recognised. `FGInput` on `auto`/`nofg` is off whatever the provider says
/// (HelixSR Scaler's menu switches it off by setting both keys to `auto`), and so is `nvngxfg`
/// with the provider on `auto` (nothing of HelixSR's is picked).
pub fn fg_choice(exe_dir: &Path) -> Option<FgChoice> {
    let text = decode(&fs::read(exe_dir.join(OPTI_INI)).ok()?);
    let input = frame_gen_value(&text, "FGInput");
    let provider = frame_gen_value(&text, "FGNvngxReplacement");
    Some(if matches!(input.as_str(), "" | "auto" | "nofg") {
        FgChoice::Off
    } else if input == FG_INPUT_ON && is_helixsr_provider(&provider) {
        FgChoice::HelixSr
    } else if input == FG_INPUT_ON && matches!(provider.as_str(), "" | "auto") {
        FgChoice::Off
    } else {
        FgChoice::Other
    })
}

/// Switches HelixSR's frame generation (3.4) on or off in the game's `OptiScaler.ini`. On:
/// `FGInput = nvngxfg` and `FGNvngxReplacement = HelixSR-FG`. Off: `FGInput` back to the
/// template's `auto`, but only when it is HelixSR's choice that is on (another frame generation
/// the user picked stays); the provider key stays as it is. Every other line stays.
pub fn set_fg(exe_dir: &Path, on: bool) -> Result<(), HxScalerError> {
    let path = exe_dir.join(OPTI_INI);
    let mut text = read_text(&path)?;
    if on {
        text = set_if_different(&text, "FrameGen", "FGNvngxReplacement", FG_PROVIDER)?;
        text = set_if_different(&text, "FrameGen", "FGInput", FG_INPUT_ON)?;
    } else if fg_choice(exe_dir) == Some(FgChoice::HelixSr) {
        text = set_if_different(&text, "FrameGen", "FGInput", FG_INPUT_OFF)?;
    } else {
        return Ok(());
    }
    fsx::atomic_write(&path, &encode(&text))?;
    Ok(())
}

fn read_text(path: &Path) -> Result<String, HxScalerError> {
    Ok(decode(&fs::read(path).map_err(|source| {
        HxScalerError::Read {
            path: path.to_path_buf(),
            source,
        }
    })?))
}

/// `key=value` unless the key already has that value (any case), so a line that is right keeps
/// its exact spelling.
fn set_if_different(text: &str, section: &str, key: &str, value: &str) -> Result<String, IniError> {
    let current = value_of(text, section, key);
    if current
        .as_deref()
        .is_some_and(|c| c.eq_ignore_ascii_case(value))
    {
        return Ok(text.to_owned());
    }
    match replace_in_place(text, section, key, value) {
        Some(edited) => Ok(edited),
        None => ini::set_value(text, section, key, value),
    }
}

/// Replaces the value of an existing `key = value` line in `[section]`, keeping the line's own
/// spacing, comment and line ending (`helixsr.ini` is written `Key = value`).
fn replace_in_place(text: &str, section: &str, key: &str, value: &str) -> Option<String> {
    let key_line = Regex::new(&format!(
        r"^(\s*{}\s*=\s*)([^\r\n;]*?)(\s*(?:;[^\r\n]*)?)$",
        regex::escape(key)
    ))
    .ok()?;
    let header = Regex::new(r"^\s*\[([^\]]*)\]\s*$").ok()?;
    let mut in_section = false;
    let mut done = false;
    let mut out = String::with_capacity(text.len() + value.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = &line[body.len()..];
        if let Some(caps) = header.captures(body) {
            in_section = caps[1].trim().eq_ignore_ascii_case(section);
        } else if in_section
            && !done
            && let Some(caps) = key_line.captures(body)
        {
            out.push_str(&format!("{}{value}{}{ending}", &caps[1], &caps[3]));
            done = true;
            continue;
        }
        out.push_str(line);
    }
    done.then_some(out)
}

/// The file a setting lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingFile {
    /// The game's `OptiScaler.ini`.
    OptiScalerIni,
    /// `OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini` (3.4's frame generation).
    FrameGenIni,
}

/// What a setting's stored value looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    /// One of the listed values (any case).
    Choice(&'static [&'static str]),
    /// A whole number in the range.
    Range {
        /// Smallest value.
        min: u32,
        /// Largest value.
        max: u32,
    },
}

/// One typed setting of HelixSR Scaler or of HelixSR 3.4's frame generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct HxSetting {
    /// The file.
    pub file: SettingFile,
    /// The ini section.
    pub section: &'static str,
    /// The ini key.
    pub key: &'static str,
    /// What the stored value looks like (for the multiplier and the cap this is the stored
    /// encoding, not what callers pass: see [`FgConfig`]).
    pub kind: ValueKind,
    /// The value that means "HelixSR's own default": `auto` in `OptiScaler.ini`, the file's
    /// documented default elsewhere.
    pub default: &'static str,
    /// The first HelixSR release that reads it.
    pub min_version: [u32; 3],
    /// The setting is part of the frame generation.
    pub frame_generation: bool,
    /// The release's files document this setting's encoding and effect. `false`: only read
    /// from the files, not confirmed by running HelixSR (the UI labels it).
    pub verified: bool,
}

const AUTO_TRUE_FALSE: &[&str] = &["auto", "true", "false"];
const ON_OFF: &[&str] = &["on", "off"];

/// The typed settings (HelixSR 3.0 and newer): `[HelixSR]` in `OptiScaler.ini`, the frame
/// generation keys in `[DLSSG]`, and `helixsr.ini` of the custom frame generation.
pub const HX_SETTINGS: [HxSetting; 12] = [
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "HelixSR",
        key: "Int8",
        kind: ValueKind::Choice(&["auto", "on", "off"]),
        default: "auto",
        min_version: [3, 0, 0],
        frame_generation: false,
        verified: true,
    },
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "HelixSR",
        key: "WaveSize",
        kind: ValueKind::Choice(&["auto", "64", "32"]),
        default: "auto",
        min_version: [3, 0, 0],
        frame_generation: false,
        verified: true,
    },
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "HelixSR",
        key: "DeepReuse",
        kind: ValueKind::Choice(&["auto", "exact", "1:2", "1:4"]),
        default: "auto",
        min_version: [3, 4, 1],
        frame_generation: false,
        verified: true,
    },
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "HelixSR",
        key: "VulkanComputeQueue",
        kind: ValueKind::Choice(AUTO_TRUE_FALSE),
        default: "auto",
        min_version: [3, 4, 0],
        frame_generation: false,
        verified: true,
    },
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "HelixSR",
        key: "QuickFlow",
        kind: ValueKind::Choice(&["auto", "off", "fast", "fastest"]),
        default: "auto",
        min_version: [2, 0, 0],
        frame_generation: true,
        // documented for NVIDIA's frame generation of 3.0 - 3.3; 3.4's custom one is not said to read it
        verified: false,
    },
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "HelixSR",
        key: "PauseFGInMenu",
        kind: ValueKind::Choice(AUTO_TRUE_FALSE),
        default: "auto",
        min_version: [3, 4, 1],
        frame_generation: true,
        verified: true,
    },
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "DLSSG",
        key: "OverrideInterpolationCount",
        // stored as generated frames per real frame (1 = 2x ... 5 = 6x), `auto` = the game's own
        kind: ValueKind::Range { min: 1, max: 5 },
        default: "auto",
        min_version: [3, 4, 0],
        frame_generation: true,
        verified: false,
    },
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "DLSSG",
        key: "OverrideForceDMFG",
        kind: ValueKind::Choice(AUTO_TRUE_FALSE),
        default: "auto",
        min_version: [3, 4, 0],
        frame_generation: true,
        verified: false,
    },
    HxSetting {
        file: SettingFile::OptiScalerIni,
        section: "DLSSG",
        key: "FramerateTargetDMFG",
        kind: ValueKind::Range { min: 10, max: 600 },
        default: "auto",
        min_version: [3, 4, 0],
        frame_generation: true,
        verified: false,
    },
    HxSetting {
        file: SettingFile::FrameGenIni,
        section: "DlssFrameGeneration",
        key: "MaxGeneratedFrames",
        // generated frames per real frame, 1 - 5 (2x - 6x)
        kind: ValueKind::Range { min: 1, max: 5 },
        default: "5",
        min_version: [3, 4, 0],
        frame_generation: true,
        verified: false,
    },
    HxSetting {
        file: SettingFile::FrameGenIni,
        section: "DlssFrameGeneration",
        key: "SceneChange",
        kind: ValueKind::Choice(ON_OFF),
        default: "on",
        min_version: [3, 4, 0],
        frame_generation: true,
        verified: true,
    },
    HxSetting {
        file: SettingFile::FrameGenIni,
        section: "DlssFrameGeneration",
        key: "LatencyPacing",
        kind: ValueKind::Choice(ON_OFF),
        default: "on",
        min_version: [3, 4, 0],
        frame_generation: true,
        verified: true,
    },
];

/// Settings an older HelixSR Scaler or installer knew that are no longer written (accepted and
/// ignored when asked for, as the release's installer does): `HelixSR.FGPreset` (Preset C is
/// gone), `HelixSR.FrameGeneration` and `HelixSR.FGPresent` (replaced by `[FrameGen]`).
pub const RETIRED: [&str; 3] = [
    "HelixSR.FGPreset",
    "HelixSR.FrameGeneration",
    "HelixSR.FGPresent",
];

/// A setting's name, `Section.Key`.
pub fn setting_name(setting: &HxSetting) -> String {
    format!("{}.{}", setting.section, setting.key)
}

/// The typed setting for a `Section.Key` name (any case).
pub fn setting(name: &str) -> Option<&'static HxSetting> {
    HX_SETTINGS
        .iter()
        .find(|s| setting_name(s).eq_ignore_ascii_case(name.trim()))
}

/// The settings a release of this version reads.
pub fn settings_for(version: &[u32]) -> impl Iterator<Item = &'static HxSetting> {
    let version = version.to_vec();
    HX_SETTINGS
        .iter()
        .filter(move |s| version.as_slice() >= s.min_version.as_slice())
}

/// The setting's stored value for a value the caller gave: lower case for a choice, a number
/// for a range; `default` (or nothing) is the setting's default.
pub fn normalize(setting: &HxSetting, value: &str) -> Option<String> {
    let text = value.trim().to_lowercase();
    if text.is_empty() || text == "default" || text == setting.default.to_lowercase() {
        return Some(setting.default.to_owned());
    }
    match setting.kind {
        ValueKind::Choice(values) => values.contains(&text.as_str()).then_some(text),
        ValueKind::Range { min, max } => text
            .parse::<u32>()
            .ok()
            .filter(|n| (min..=max).contains(n))
            .map(|n| n.to_string()),
    }
}

fn file_of(exe_dir: &Path, setting: &HxSetting) -> PathBuf {
    match setting.file {
        SettingFile::OptiScalerIni => exe_dir.join(OPTI_INI),
        SettingFile::FrameGenIni => exe_dir.join(helixsr::CUSTOM_FG_INI),
    }
}

/// The stored value of a setting in `text`, tolerant: a missing key, an unreadable value or
/// `auto` give the default. A range value may carry decimals (`120.0`).
fn stored(setting: &HxSetting, text: &str) -> String {
    let Some(raw) = value_of(text, setting.section, setting.key) else {
        return setting.default.to_owned();
    };
    let raw = raw.trim();
    let raw = match setting.kind {
        ValueKind::Range { .. } => raw.split('.').next().unwrap_or(raw),
        ValueKind::Choice(_) => raw,
    };
    normalize(setting, raw).unwrap_or_else(|| setting.default.to_owned())
}

/// The values of the settings a release of this version reads, by `Section.Key`; a missing
/// file or key, or a value that is not valid, reads as the setting's default.
pub fn read_settings(exe_dir: &Path, version: &[u32]) -> BTreeMap<String, String> {
    let mut texts: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for s in settings_for(version) {
        let path = file_of(exe_dir, s);
        let text = texts
            .entry(path.clone())
            .or_insert_with(|| fs::read(&path).map(|b| decode(&b)).unwrap_or_default());
        out.insert(setting_name(s), stored(s, text));
    }
    out
}

/// Why a setting could not be written.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SettingError {
    /// No such setting (retired names are accepted and ignored).
    #[error("unknown setting {0}")]
    Unknown(String),
    /// The release does not read this setting.
    #[error("{0} is not read by this HelixSR release")]
    NotForVersion(String),
    /// The value is not allowed for the setting.
    #[error("{name}: {value} is not a valid value")]
    BadValue {
        /// The setting.
        name: String,
        /// The value given.
        value: String,
    },
}

/// Checks and writes settings (by `Section.Key`; `default` writes the setting's default: `auto`
/// in `OptiScaler.ini`, the documented value in `helixsr.ini`). Every value is checked before
/// anything is written; retired names are ignored; other lines stay. A line that already has
/// the value is not touched.
pub fn write_settings(
    exe_dir: &Path,
    version: &[u32],
    values: &BTreeMap<String, String>,
) -> Result<(), HxScalerError> {
    let mut checked: Vec<(&'static HxSetting, String)> = Vec::new();
    for (name, value) in values {
        if RETIRED.iter().any(|r| r.eq_ignore_ascii_case(name.trim())) {
            continue;
        }
        let Some(s) = setting(name) else {
            return Err(HxScalerError::Setting(SettingError::Unknown(name.clone())));
        };
        if version < s.min_version.as_slice() {
            return Err(HxScalerError::Setting(SettingError::NotForVersion(
                name.clone(),
            )));
        }
        let Some(stored) = normalize(s, value) else {
            return Err(HxScalerError::Setting(SettingError::BadValue {
                name: name.clone(),
                value: value.clone(),
            }));
        };
        checked.push((s, stored));
    }
    write_checked(exe_dir, &checked)
}

fn write_checked(
    exe_dir: &Path,
    checked: &[(&'static HxSetting, String)],
) -> Result<(), HxScalerError> {
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    for (s, value) in checked {
        let path = file_of(exe_dir, s);
        let index = match files.iter().position(|(p, _)| *p == path) {
            Some(i) => i,
            None => {
                let text = match s.file {
                    // the frame generation's own file ships with the package: a missing one is made
                    SettingFile::FrameGenIni => {
                        fs::read(&path).map(|b| decode(&b)).unwrap_or_default()
                    }
                    SettingFile::OptiScalerIni => read_text(&path)?,
                };
                files.push((path, text));
                files.len() - 1
            }
        };
        let text = &mut files[index].1;
        // `auto` that is not there is not added
        if value == "auto"
            && s.file == SettingFile::OptiScalerIni
            && value_of(text, s.section, s.key).is_none()
        {
            continue;
        }
        *text = set_if_different(text, s.section, s.key, value)?;
    }
    for (path, text) in files {
        fsx::atomic_write(&path, &encode(&text))?;
    }
    Ok(())
}

/// What a game's frame generation settings (HelixSR 3.4) say, in the terms callers use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FgConfig {
    /// Multiplier 2 to 6 forced through `[DLSSG] OverrideInterpolationCount` (stored as the
    /// multiplier minus 1; unverified encoding); `None`: the game's own setting.
    pub multiplier: Option<u8>,
    /// Dynamic multi frame generation (`[DLSSG] OverrideForceDMFG`); unverified.
    pub dynamic: bool,
    /// Frame rate dynamic multi frame generation aims for (`[DLSSG] FramerateTargetDMFG`,
    /// 10 to 600); `None`: the monitor's refresh rate. Unverified.
    pub target_fps: Option<u32>,
    /// Most generated frames per real frame HelixSR makes, 1 to 5 (`helixsr.ini
    /// [DlssFrameGeneration] MaxGeneratedFrames`, default 5); unverified how it combines with
    /// the multiplier.
    pub max_generated_frames: u8,
    /// `SceneChange`: handle camera cuts (default on).
    pub scene_change: bool,
    /// `LatencyPacing`: lower input latency where frame generation makes the game wait
    /// (default on).
    pub latency_pacing: bool,
    /// `[HelixSR] PauseFGInMenu`: frame generation off while HelixSR Scaler's menu is open
    /// (default off).
    pub pause_in_menu: bool,
}

impl Default for FgConfig {
    fn default() -> Self {
        Self {
            multiplier: None,
            dynamic: false,
            target_fps: None,
            max_generated_frames: 5,
            scene_change: true,
            latency_pacing: true,
            pause_in_menu: false,
        }
    }
}

/// Why an [`FgConfig`] is not valid.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FgConfigError {
    /// The multiplier is not 2 to 6.
    #[error("the multiplier {0} is not 2 to 6")]
    Multiplier(u8),
    /// The target frame rate is not 10 to 600.
    #[error("the target frame rate {0} is not 10 to 600")]
    TargetFps(u32),
    /// The cap is not 1 to 5 generated frames.
    #[error("the cap {0} is not 1 to 5 generated frames")]
    MaxGeneratedFrames(u8),
}

impl FgConfig {
    /// Checks the ranges.
    pub fn validate(&self) -> Result<(), FgConfigError> {
        if let Some(m) = self.multiplier
            && !(2..=helixsr::CUSTOM_FG_MAX_MULTIPLIER).contains(&m)
        {
            return Err(FgConfigError::Multiplier(m));
        }
        if let Some(f) = self.target_fps
            && !(10..=600).contains(&f)
        {
            return Err(FgConfigError::TargetFps(f));
        }
        if !(1..=helixsr::CUSTOM_FG_MAX_MULTIPLIER - 1).contains(&self.max_generated_frames) {
            return Err(FgConfigError::MaxGeneratedFrames(self.max_generated_frames));
        }
        Ok(())
    }
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

/// The game's frame generation settings (3.4). Tolerant: a missing file or key reads as the
/// default, a value that is not valid too.
pub fn read_fg_config(exe_dir: &Path) -> FgConfig {
    let all = read_settings(exe_dir, &[3, 4, 1]);
    let get = |name: &str| all.get(name).map(String::as_str).unwrap_or_default();
    let number = |name: &str| get(name).parse::<u32>().ok();
    let defaults = FgConfig::default();
    FgConfig {
        multiplier: number("DLSSG.OverrideInterpolationCount")
            .and_then(|n| u8::try_from(n + 1).ok()),
        dynamic: get("DLSSG.OverrideForceDMFG") == "true",
        target_fps: number("DLSSG.FramerateTargetDMFG"),
        max_generated_frames: number("DlssFrameGeneration.MaxGeneratedFrames")
            .and_then(|n| u8::try_from(n).ok())
            .unwrap_or(defaults.max_generated_frames),
        scene_change: get("DlssFrameGeneration.SceneChange") != "off",
        latency_pacing: get("DlssFrameGeneration.LatencyPacing") != "off",
        pause_in_menu: get("HelixSR.PauseFGInMenu") == "true",
    }
}

/// Writes the frame generation settings (3.4) after checking them; a value that is the default
/// is written as `auto` in `OptiScaler.ini` (or left out if there is no line) and as the
/// documented value in `helixsr.ini`. Other lines stay.
pub fn write_fg_config(exe_dir: &Path, config: &FgConfig) -> Result<(), HxScalerError> {
    config.validate().map_err(HxScalerError::FgConfig)?;
    let pairs: [(&str, String); 7] = [
        (
            "DLSSG.OverrideInterpolationCount",
            config
                .multiplier
                .map_or("auto".to_owned(), |m| (m - 1).to_string()),
        ),
        (
            "DLSSG.OverrideForceDMFG",
            if config.dynamic { "true" } else { "auto" }.to_owned(),
        ),
        (
            "DLSSG.FramerateTargetDMFG",
            config
                .target_fps
                .map_or("auto".to_owned(), |f| f.to_string()),
        ),
        (
            "DlssFrameGeneration.MaxGeneratedFrames",
            config.max_generated_frames.to_string(),
        ),
        (
            "DlssFrameGeneration.SceneChange",
            on_off(config.scene_change).to_owned(),
        ),
        (
            "DlssFrameGeneration.LatencyPacing",
            on_off(config.latency_pacing).to_owned(),
        ),
        (
            "HelixSR.PauseFGInMenu",
            if config.pause_in_menu { "true" } else { "auto" }.to_owned(),
        ),
    ];
    let values: BTreeMap<String, String> = pairs
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    write_settings(exe_dir, &[3, 4, 1], &values)
}
