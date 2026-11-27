//! OptiScaler + HelixSR: HelixSR 1.x as OptiScaler's FSR 3.X upscaler.
//!
//! HelixSR's built DLL (`amd_fidelityfx_dx12.dll` of a 1.x release after its own setup built
//! the network into it) is copied twice into a `HelixSR-OptiScaler` folder, as `helixsr.dll`
//! (for `FfxDx12Path`: FSR 3.1 in one DLL) and `helixsr_upscaler.dll` (for `FfxDx12SRPath`:
//! FSR 3.1's separate upscaler DLL); `OptiScaler.ini` then points OptiScaler's FSR 3.1
//! upscaler at them. The game's own files are not touched, so it also works in games whose
//! anti-cheat checks the game's FSR DLL. In OptiScaler's menu HelixSR is the FSR 3.X upscaler.
//! HelixSR 2.0 and newer do not run inside a stock OptiScaler (they need HelixSR Scaler), which
//! is why only the 1.x layout is accepted (the manifest pins 1.9.3, `helixsr-legacy`).
//!
//! The folder lives inside `ScalerAssistant` (`<exe dir>/ScalerAssistant/HelixSR-OptiScaler/`)
//! and not next to the `.exe` as Decky MultiFrameGen puts it: [`crate::leftovers`] and
//! [`crate::foreign`] read a `HelixSR-OptiScaler` folder next to the `.exe` as that tool's own
//! install. The installer and remover of [`crate::installer`] place and take out the files;
//! the install record's `upscaler` is `opti_helix`, which Scaler Assistant (the Python tool)
//! does not recognise. HelixSR's network files never leave the user's PC: they are copied from
//! the user's own folder into that user's game only.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::helixsr::{self, HelixSrFolder, Layout};
use crate::ini::{self, IniError};
use crate::layout::{Api, SCALER_FOLDER};

/// The folder holding the copies, inside `ScalerAssistant`.
pub const MOD_DIR: &str = "HelixSR-OptiScaler";
/// The built DLL as OptiScaler's `FfxDx12Path` (FSR 3.1 in one DLL).
pub const OWN: &str = "helixsr.dll";
/// The built DLL as OptiScaler's `FfxDx12SRPath` (FSR 3.1's separate upscaler DLL).
pub const OWN_SR: &str = "helixsr_upscaler.dll";
/// The newest HelixSR layout that runs inside a stock OptiScaler (HelixSR 2.0 changed it).
pub const FIRST_UNSUPPORTED: [u32; 3] = helixsr::MODERN_VERSION;

/// Why a HelixSR folder (or the game) cannot be used for OptiScaler + HelixSR.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Refusal {
    /// The folder's DLL carries no HelixSR version.
    #[error("not a HelixSR release")]
    NotHelixSr,
    /// HelixSR 2.0 or newer (or its folder layout): its DLL only runs inside HelixSR Scaler.
    #[error("HelixSR {version:?} ({layout:?} layout) does not run inside OptiScaler")]
    WrongGeneration {
        /// The release's version.
        version: Option<String>,
        /// The release layout.
        layout: Layout,
    },
    /// Older than the oldest supported HelixSR (1.8.0).
    #[error("HelixSR {0} is too old")]
    TooOld(String),
    /// HelixSR's setup has not built the network into the DLL yet.
    #[error("HelixSR's network is not built")]
    NotBuilt,
    /// The game is not a DirectX 12 game.
    #[error("the game does not use DirectX 12 ({0:?})")]
    NotDx12(Api),
}

/// What [`prepare`] works out: the files of a ready HelixSR release and where they go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// HelixSR's version (`1.9.3`).
    pub version: String,
    /// `(path relative to the folder of the .exe, source file)`.
    pub files: Vec<(String, PathBuf)>,
}

/// The place of the copies relative to the folder of the `.exe`.
pub fn mod_dir_rel() -> String {
    format!("{SCALER_FOLDER}/{MOD_DIR}")
}

/// The files this choice places, relative to the folder of the `.exe`.
pub fn placed_names() -> Vec<String> {
    let dir = mod_dir_rel();
    [OWN, OWN_SR]
        .into_iter()
        .map(|name| format!("{dir}/{name}"))
        .collect()
}

/// Checks a HelixSR folder and the game's graphics API (`None`: unknown, allowed) and says
/// which file is copied where. Refuses: not HelixSR, HelixSR 2.0 and newer, older than 1.8.0,
/// a network that is not built (embedded in the DLL, `HXSRNET1`), a game that is not DX12.
pub fn prepare(folder: &HelixSrFolder, api: Option<Api>) -> Result<Placement, Refusal> {
    let Some(version) = folder.version.clone() else {
        return Err(Refusal::NotHelixSr);
    };
    let tuple = folder.version_tuple();
    if folder.layout != Layout::Legacy || tuple.as_slice() >= FIRST_UNSUPPORTED.as_slice() {
        return Err(Refusal::WrongGeneration {
            version: Some(version),
            layout: folder.layout,
        });
    }
    if !folder.supported() {
        return Err(Refusal::TooOld(version));
    }
    if !folder.network_built {
        return Err(Refusal::NotBuilt);
    }
    if let Some(api) = api.filter(|a| *a != Api::Dx12) {
        return Err(Refusal::NotDx12(api));
    }
    let files = placed_names()
        .into_iter()
        .map(|rel| (rel, folder.dll.clone()))
        .collect();
    Ok(Placement { version, files })
}

/// The `OptiScaler.ini` keys OptiScaler + HelixSR sets, as `(section, key, value)`:
/// `Libraries.FfxDx12Path` and `FfxDx12SRPath` (the copies, as Wine sees the paths),
/// `FSR.Fsr4Update=false` (FSR 4 would take the FSR 3.1 upscaler's place) and
/// `Upscalers.Dx12Upscaler` (`fsr31`, or `ffx` where that version of OptiScaler lists FSR 3.1
/// under that name).
pub fn ini_settings(text: &str, exe_dir: &Path) -> Vec<(&'static str, &'static str, String)> {
    let dir = exe_dir.join(SCALER_FOLDER).join(MOD_DIR);
    vec![
        ("Libraries", "FfxDx12Path", ini::win_path(&dir.join(OWN))),
        (
            "Libraries",
            "FfxDx12SRPath",
            ini::win_path(&dir.join(OWN_SR)),
        ),
        ("FSR", "Fsr4Update", "false".to_owned()),
        (
            "Upscalers",
            "Dx12Upscaler",
            ini::dx12_upscaler_spelling(text).to_owned(),
        ),
    ]
}

/// `text` with the keys of [`ini_settings`] set (every other line kept as it is).
pub fn apply_ini(text: &str, exe_dir: &Path) -> Result<String, IniError> {
    let mut out = text.to_owned();
    for (section, key, value) in ini_settings(text, exe_dir) {
        out = ini::set_value(&out, section, key, &value)?;
    }
    Ok(out)
}
