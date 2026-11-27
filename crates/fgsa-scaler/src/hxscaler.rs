//! Which upscaler HelixSR Scaler runs in a game (HelixSR 3.0 and newer).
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

use std::fs;
use std::path::{Path, PathBuf};

use fgsa_core::fsx::{self, FsError};
use fgsa_core::gpu::{Gpu, Vendor, main_gpu};
use fgsa_core::pe::GraphicsApi;
use serde::{Deserialize, Serialize};
use thiserror::Error;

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
