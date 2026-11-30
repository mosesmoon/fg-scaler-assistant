//! The combination rules of frame generation and upscaling, and the catalogue of choices offered
//! for one game, as a pure function of plain data.
//!
//! # Backends
//!
//! Every choice has a [`BackendId`]: frame generation `mako`; upscaling `fsr4:<variant>`
//! (`exact`, `lossy`, `lite`, `lite_lossy`, `native`, `valve_deck`, `amd_lite`), `fsr3`,
//! `opti_helix`, `helixsr:<way>` (`scaler`, `direct`, `optiscaler`, `dlss`) and `anr_fg`.
//!
//! # Rules ([`combine`])
//!
//! * Upscaling backends exclude each other: a game has at most one.
//! * MAKO combines with any of them.
//! * ANR FG is frame generation that occupies the upscaling slot (it brings its own OptiScaler);
//!   together with MAKO it is allowed with a typed warning ([`ComboWarning::TwoFrameGenerators`]),
//!   a decision of the project owner.
//!
//! # Options ([`options_for`])
//!
//! Every backend is returned with its [`Availability`]: unavailable options carry their typed
//! [`BackendBlock`] (the UI shows them by default). Exactly one available upscaling option is
//! [`Availability::Recommended`] when any is available: AMD native FSR 4 on RDNA 4; on RDNA 2
//! built-in graphics (Steam Deck) Valve's Deck build when its catalogue entry is verified, else
//! FSR 4.1 Lite Lossy; Lite Lossy on other built-in graphics and Intel; Exact otherwise. When
//! that choice is not available here, the first available of Lite Lossy, Exact, FSR 3, HelixSR
//! Scaler, HelixSR's FSR way is recommended instead.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use fgsa_core::gpu::{Fsr4Pack, Gpu, GpuFamily, Vendor};
use fgsa_scaler::anrfg::{self, AnrUnavailable};
use fgsa_scaler::helixsr::{self, HelixSrFolder, Problem};
use fgsa_scaler::hx_install::HxWay;
use fgsa_scaler::layout::{GameLayout, Platform, Way};
use fgsa_scaler::opti_helix;
use fgsa_scaler::records::{Fsr4Variant, ScalerChoice};
use fgsa_scaler::variants::{self, Applicability, Unavailable};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::dto::{AntiCheatVendor, ForeignToolKind, GraphicsApi};
use crate::scaler_ops::HxDownloads;
use crate::{WARN_FSR4_LITE_LOSSY, WARN_FSR4_LOSSY};

// ---------------------------------------------------------------------------------------------
// Backend ids
// ---------------------------------------------------------------------------------------------

/// A frame-generation or upscaling backend. Serialised as its id text (`fsr4:lite_lossy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TS)]
#[ts(
    export,
    export_to = "../../../packages/ui/src/generated/",
    type = "string"
)]
pub enum BackendId {
    /// MAKO frame generation.
    Mako,
    /// FSR 4 through OptiScaler with one of the DLLs.
    Fsr4(Fsr4Variant),
    /// FSR 3.1 through OptiScaler.
    Fsr3,
    /// OptiScaler with HelixSR 1.x as its FSR 3.X upscaler.
    OptiHelix,
    /// HelixSR, one of its ways.
    HelixSr(HxWay),
    /// ANR FG (experimental frame generation that occupies the upscaling slot).
    AnrFg,
}

/// Which slot of the card a backend occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum Slot {
    /// Frame generation outside the game (MAKO).
    FrameGeneration,
    /// The game's upscaler (files in the game folder).
    Upscaling,
}

/// The engine family of an upscaling backend: switching inside one family is done by that
/// family's installer; switching between families is "remove, then install".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    /// MAKO (not an upscaler).
    Mako,
    /// OptiScaler installs of this tool (FSR 4, FSR 3, OptiScaler + HelixSR).
    Scaler,
    /// HelixSR installs.
    HelixSr,
    /// ANR FG.
    Anr,
}

/// Text that is not a backend id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a backend id: {0}")]
pub struct InvalidBackendId(pub String);

impl BackendId {
    /// Every upscaling backend, in the order the UI lists them.
    pub const UPSCALING: [BackendId; 14] = [
        BackendId::Fsr4(Fsr4Variant::Exact),
        BackendId::Fsr4(Fsr4Variant::Lossy),
        BackendId::Fsr4(Fsr4Variant::Lite),
        BackendId::Fsr4(Fsr4Variant::LiteLossy),
        BackendId::Fsr4(Fsr4Variant::Native),
        BackendId::Fsr4(Fsr4Variant::ValveDeck),
        BackendId::Fsr4(Fsr4Variant::AmdLite),
        BackendId::Fsr3,
        BackendId::OptiHelix,
        BackendId::HelixSr(HxWay::Scaler),
        BackendId::HelixSr(HxWay::Direct),
        BackendId::HelixSr(HxWay::OptiScaler),
        BackendId::HelixSr(HxWay::Dlss),
        BackendId::AnrFg,
    ];

    /// The id text.
    pub fn as_str(self) -> &'static str {
        match self {
            BackendId::Mako => "mako",
            BackendId::Fsr4(Fsr4Variant::Exact) => "fsr4:exact",
            BackendId::Fsr4(Fsr4Variant::Lossy) => "fsr4:lossy",
            BackendId::Fsr4(Fsr4Variant::Lite) => "fsr4:lite",
            BackendId::Fsr4(Fsr4Variant::LiteLossy) => "fsr4:lite_lossy",
            BackendId::Fsr4(Fsr4Variant::Native) => "fsr4:native",
            BackendId::Fsr4(Fsr4Variant::ValveDeck) => "fsr4:valve_deck",
            BackendId::Fsr4(Fsr4Variant::AmdLite) => "fsr4:amd_lite",
            BackendId::Fsr3 => "fsr3",
            BackendId::OptiHelix => "opti_helix",
            BackendId::HelixSr(HxWay::Scaler) => "helixsr:scaler",
            BackendId::HelixSr(HxWay::Direct) => "helixsr:direct",
            BackendId::HelixSr(HxWay::OptiScaler) => "helixsr:optiscaler",
            BackendId::HelixSr(HxWay::Dlss) => "helixsr:dlss",
            BackendId::AnrFg => "anr_fg",
        }
    }

    /// An id text. Scaler Assistant's spellings are accepted too: `fsr4:lossy2` (now Lossy) and
    /// `helixsr:hscaler` (HelixSR Scaler).
    pub fn parse(text: &str) -> Option<BackendId> {
        match text {
            "mako" => return Some(BackendId::Mako),
            "fsr4:lossy2" => return Some(BackendId::Fsr4(Fsr4Variant::Lossy)),
            "helixsr:hscaler" => return Some(BackendId::HelixSr(HxWay::Scaler)),
            _ => {}
        }
        BackendId::UPSCALING
            .iter()
            .copied()
            .find(|b| b.as_str() == text)
    }

    /// The slot it occupies.
    pub fn slot(self) -> Slot {
        match self {
            BackendId::Mako => Slot::FrameGeneration,
            _ => Slot::Upscaling,
        }
    }

    /// The engine family.
    pub fn family(self) -> Family {
        match self {
            BackendId::Mako => Family::Mako,
            BackendId::Fsr4(_) | BackendId::Fsr3 | BackendId::OptiHelix => Family::Scaler,
            BackendId::HelixSr(_) => Family::HelixSr,
            BackendId::AnrFg => Family::Anr,
        }
    }

    /// True for backends that generate frames (MAKO, ANR FG).
    pub fn generates_frames(self) -> bool {
        matches!(self, BackendId::Mako | BackendId::AnrFg)
    }

    /// The OptiScaler choice of a Scaler-family backend.
    pub fn scaler_choice(self) -> Option<ScalerChoice> {
        match self {
            BackendId::Fsr4(variant) => Some(ScalerChoice::Fsr4(variant)),
            BackendId::Fsr3 => Some(ScalerChoice::Fsr3),
            BackendId::OptiHelix => Some(ScalerChoice::OptiHelix),
            _ => None,
        }
    }

    /// The backend of an OptiScaler choice.
    pub fn of_choice(choice: ScalerChoice) -> BackendId {
        match choice {
            ScalerChoice::Fsr4(variant) => BackendId::Fsr4(variant),
            ScalerChoice::Fsr3 => BackendId::Fsr3,
            ScalerChoice::OptiHelix => BackendId::OptiHelix,
        }
    }

    /// The HelixSR way of a HelixSR backend.
    pub fn hx_way(self) -> Option<HxWay> {
        match self {
            BackendId::HelixSr(way) => Some(way),
            _ => None,
        }
    }

    /// The one-time warning shown before the first use (FSR 4.1 Lossy, Lite Lossy).
    pub fn one_time_warning(self) -> Option<&'static str> {
        match self {
            BackendId::Fsr4(Fsr4Variant::Lossy) => Some(WARN_FSR4_LOSSY),
            BackendId::Fsr4(Fsr4Variant::LiteLossy) => Some(WARN_FSR4_LITE_LOSSY),
            _ => None,
        }
    }

    /// Experimental backends always ask before they are installed.
    pub fn experimental(self) -> bool {
        matches!(self, BackendId::AnrFg)
    }
}

impl fmt::Display for BackendId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<BackendId> for String {
    fn from(id: BackendId) -> Self {
        id.as_str().to_owned()
    }
}

impl TryFrom<String> for BackendId {
    type Error = InvalidBackendId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        BackendId::parse(&text).ok_or(InvalidBackendId(text))
    }
}

impl Serialize for BackendId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BackendId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        BackendId::try_from(text).map_err(serde::de::Error::custom)
    }
}

impl std::str::FromStr for BackendId {
    type Err = InvalidBackendId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        BackendId::parse(text).ok_or_else(|| InvalidBackendId(text.to_owned()))
    }
}

// ---------------------------------------------------------------------------------------------
// Combination rules
// ---------------------------------------------------------------------------------------------

/// A warning about a combination that is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ComboWarning {
    /// MAKO and ANR FG both generate frames (suggest MAKO's "frame generation" off, keeping its
    /// scaling and shaders).
    TwoFrameGenerators,
}

/// Whether two backends can be on in one game at the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "warning", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum Combination {
    /// Both can be on.
    Allowed,
    /// Both can be on; the UI shows the warning.
    AllowedWithWarning(ComboWarning),
    /// Only one of them: choosing one replaces the other.
    Exclusive,
}

/// The rule for two backends (symmetric). A backend combined with itself is `Allowed`.
pub fn combine(a: BackendId, b: BackendId) -> Combination {
    if a == b {
        return Combination::Allowed;
    }
    match (a.slot(), b.slot()) {
        (Slot::Upscaling, Slot::Upscaling) => Combination::Exclusive,
        (Slot::FrameGeneration, Slot::FrameGeneration) => Combination::Exclusive,
        _ if a.generates_frames() && b.generates_frames() => {
            Combination::AllowedWithWarning(ComboWarning::TwoFrameGenerators)
        }
        _ => Combination::Allowed,
    }
}

/// The warning for `backend` in this game: it generates frames and so does MAKO (MAKO is on and
/// `backend` is ANR FG, or HelixSR Scaler with its frame generation on, which an update keeps).
/// Both are allowed; this never blocks.
pub fn warning_for(backend: BackendId, game: &ComboGame) -> Option<ComboWarning> {
    if !game.mako {
        return None;
    }
    match combine(backend, BackendId::Mako) {
        Combination::AllowedWithWarning(warning) => Some(warning),
        _ => (game.hx_fg
            && backend == BackendId::HelixSr(HxWay::Scaler)
            && game.current == Some(backend))
        .then_some(ComboWarning::TwoFrameGenerators),
    }
}

// ---------------------------------------------------------------------------------------------
// Option types
// ---------------------------------------------------------------------------------------------

/// The GPU, as far as the option rules care.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum GpuKind {
    /// NVIDIA GeForce.
    Nvidia,
    /// Intel.
    Intel,
    /// AMD Vega.
    AmdVega,
    /// AMD RDNA 1 (RX 5000).
    AmdRdna1,
    /// AMD RDNA 2 (RX 6000, Steam Deck).
    AmdRdna2,
    /// AMD RDNA 3 (RX 7000).
    AmdRdna3,
    /// AMD RDNA 3.5 (Strix / Krackan).
    AmdRdna35,
    /// AMD RDNA 4 (RX 9000).
    AmdRdna4,
    /// An older or unidentified AMD GPU.
    AmdOther,
    /// Not known.
    Unknown,
}

impl GpuKind {
    /// The kind of a detected GPU.
    pub fn of(gpu: Option<&Gpu>) -> GpuKind {
        let Some(gpu) = gpu else {
            return GpuKind::Unknown;
        };
        match gpu.vendor {
            Vendor::Nvidia => GpuKind::Nvidia,
            Vendor::Intel => GpuKind::Intel,
            Vendor::Amd => match gpu.family() {
                Some(GpuFamily::Vega) => GpuKind::AmdVega,
                Some(GpuFamily::Rdna1) => GpuKind::AmdRdna1,
                Some(GpuFamily::Rdna2) => GpuKind::AmdRdna2,
                Some(GpuFamily::Rdna3) => GpuKind::AmdRdna3,
                Some(GpuFamily::Rdna35) => GpuKind::AmdRdna35,
                Some(GpuFamily::Rdna4) => GpuKind::AmdRdna4,
                Some(GpuFamily::Other) | None => GpuKind::AmdOther,
            },
        }
    }
}

/// Why a GPU cannot use a choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum GpuBlock {
    /// RX 5000 (RDNA 1): no FSR 4 build gives a picture.
    Rdna1NoFsr4,
    /// RX 9000 (RDNA 4), or the FSR 4.1 setting picks AMD's own DLL: only AMD native FSR 4.
    Rdna4UsesAmdNative,
    /// AMD's own FSR 4 is for RX 9000 (RDNA 4) only.
    NeedsRdna4,
    /// Valve's Deck build is for RDNA 2.
    NeedsRdna2,
    /// Valve's Deck build is for an AMD GPU.
    NeedsAmdGpu,
}

/// Why an option cannot be chosen for this game.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum BackendBlock {
    /// The game cannot be found (library offline, uninstalled).
    GameUnavailable,
    /// The game folder is not known (the user can pick it).
    FolderUnknown,
    /// A native Linux game: nothing to install.
    NativeLinux,
    /// No `.exe` was found in the folder.
    NoExecutable,
    /// The choice needs another graphics API.
    WrongApi {
        /// The APIs it works with.
        needs: Vec<GraphicsApi>,
        /// The game's API, when known.
        game: Option<GraphicsApi>,
    },
    /// The game ships no upscaler OptiScaler or HelixSR can take over.
    NoUpscalerToTakeOver,
    /// The game has no FSR 3.1 DLL to replace (HelixSR's FSR way).
    NoFsr31,
    /// The game has no DLSS Frame Generation (ANR FG replaces it).
    NoDlssFrameGeneration,
    /// The GPU cannot use it.
    GpuNotSupported {
        /// The GPU.
        gpu: GpuKind,
        /// Why.
        why: GpuBlock,
    },
    /// No usable HelixSR folder (none set up, not HelixSR, or older than 1.8).
    NeedsHelixSr,
    /// OptiScaler + HelixSR needs a set-up HelixSR 1.x release.
    NeedsHelixSrLegacy,
    /// HelixSR's setup has not built what the way needs.
    NeedsHelixSrBuild,
    /// The HelixSR release has no such way, or the files of the way are missing.
    HelixSrWayMissing,
    /// HelixSR's DLSS way needs an NVIDIA GPU.
    DlssNeedsNvidia,
    /// The compatibility database hides it for this game.
    HiddenByCompat {
        /// Translation key of the note.
        notes_key: Option<String>,
    },
    /// Another tool's install is in the game: take it over first.
    ForeignInstall {
        /// The tool.
        tool: ForeignToolKind,
    },
}

/// Whether an option can be chosen.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "reason", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum Availability {
    /// It can be chosen.
    Available,
    /// It can be chosen and suits this PC best (one per game).
    Recommended,
    /// It cannot be chosen.
    Unavailable(BackendBlock),
}

impl Availability {
    /// `Available` or `Recommended`.
    pub fn allowed(&self) -> bool {
        !matches!(self, Availability::Unavailable(_))
    }

    /// The reason of an unavailable option.
    pub fn block(&self) -> Option<&BackendBlock> {
        match self {
            Availability::Unavailable(block) => Some(block),
            _ => None,
        }
    }
}

/// A component (download) a choice needs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ComponentNeed {
    /// Key in the component store (`fsr4-rx7000`, `optiscaler`, ...).
    pub key: String,
    /// The manifest component it comes from (`fsr4-dll`, `optiscaler`, ...).
    pub component: String,
    /// The version to download.
    pub version: String,
    /// Download size in bytes.
    #[ts(type = "number")]
    pub size: u64,
}

/// One choice offered for a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct BackendOption {
    /// The backend.
    pub id: BackendId,
    /// Whether it can be chosen.
    pub availability: Availability,
    /// It is what the game has now.
    pub current: bool,
    /// Experimental (always asks before installing).
    pub experimental: bool,
    /// For single-player games only (modified AMD DLLs).
    pub single_player_only: bool,
    /// The one-time warning still to accept before the first use.
    pub one_time_warning: Option<String>,
    /// Components still to download.
    pub needs_download: Vec<ComponentNeed>,
    /// HelixSR has to be downloaded and built first.
    pub needs_helixsr_build: bool,
    /// What that build downloads from third parties (`hxsetup::downloads` of the HelixSR folder
    /// in use: NVIDIA's DLSS DLL and the shader compiler for 3.4); `None` unless
    /// `needs_helixsr_build`.
    pub helixsr_downloads: Option<HxDownloads>,
    /// Anti-cheat vendors the user confirms the risk of before installing.
    pub needs_confirmation: Vec<AntiCheatVendor>,
    /// Every detail comes from a source that was read and tested (HelixSR 3.4.x is not).
    pub verified: bool,
    /// A warning about combining it with what the game has.
    pub combo_warning: Option<ComboWarning>,
}

// ---------------------------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------------------------

/// What [`options_for`] reads about the game.
#[derive(Debug, Clone, Default)]
pub struct ComboGame {
    /// Why nothing can be installed in the game at all (folder unknown, game not found); `None`
    /// for a game that can be worked on.
    pub blocked: Option<BackendBlock>,
    /// The game's layout (`None` without a folder).
    pub layout: Option<GameLayout>,
    /// The game is a native Linux game (by its launcher or its folder).
    pub native_linux: bool,
    /// The upscaling backend installed by this tool (or the Python tool), if any.
    pub current: Option<BackendId>,
    /// MAKO is on for the game.
    pub mako: bool,
    /// HelixSR's own frame generation (HelixSR 3.4, or 2.0's) is on in the game's HelixSR Scaler
    /// install: it generates frames like MAKO and ANR FG do.
    pub hx_fg: bool,
    /// Compatibility `hide` ids (`helixsr-dropin`, `optiscaler`, ... or backend ids).
    pub hidden: Vec<String>,
    /// Compatibility note key.
    pub notes_key: Option<String>,
    /// Another tool's install that occupies the game.
    pub foreign: Option<ForeignToolKind>,
    /// Anti-cheat vendors in the game.
    pub anti_cheat: Vec<AntiCheatVendor>,
}

/// What [`options_for`] reads about the machine and the downloads.
#[derive(Debug, Clone, Default)]
pub struct ComboContext {
    /// The GPU games run on.
    pub gpu: Option<Gpu>,
    /// The FSR 4.1 pack in use; `None`: AMD's own FSR 4 (RDNA 4, or picked in the settings).
    pub fsr4_pack: Option<Fsr4Pack>,
    /// The HelixSR folder in use.
    pub helixsr: Option<HelixSrFolder>,
    /// The HelixSR folder in use is a release this project has not verified (3.4.x).
    pub helixsr_unverified: bool,
    /// A set-up HelixSR 1.x release (for OptiScaler + HelixSR).
    pub helixsr_legacy: Option<HelixSrFolder>,
    /// Components that are not downloaded, by store key.
    pub missing: BTreeMap<String, ComponentNeed>,
    /// One-time warnings already accepted (global and for this game).
    pub accepted_warnings: BTreeSet<String>,
}

// ---------------------------------------------------------------------------------------------
// Components a backend needs
// ---------------------------------------------------------------------------------------------

/// Store key of an FSR 4 pack (`fsr4-igpu-rdna2`).
pub fn pack_key(pack: Fsr4Pack) -> String {
    variants::KEY_FSR4_PACK.replace("{pack}", &pack.as_str().replace('_', "-"))
}

/// Store keys of the components a backend needs (in the order they are used). The FSR 4 pack is
/// the one in use (`pack`); HelixSR's folders are not components.
pub fn needed_keys(backend: BackendId, pack: Option<Fsr4Pack>) -> Vec<String> {
    match backend {
        BackendId::Mako | BackendId::HelixSr(_) => Vec::new(),
        BackendId::AnrFg => vec![KEY_ANR.to_owned()],
        BackendId::OptiHelix => vec![variants::KEY_OPTISCALER.to_owned()],
        BackendId::Fsr3 | BackendId::Fsr4(_) => {
            let choice = backend.scaler_choice().unwrap_or(ScalerChoice::Fsr3);
            variants::info(choice)
                .components
                .iter()
                .filter(|need| need.role != variants::ComponentRole::HelixSr)
                .filter_map(|need| match need.role {
                    variants::ComponentRole::Fsr4Pack => pack.map(pack_key),
                    _ => Some(need.store_key(None)),
                })
                .collect()
        }
    }
}

/// Store and manifest key of ANR FG.
pub const KEY_ANR: &str = "anr-fg";

// ---------------------------------------------------------------------------------------------
// The options
// ---------------------------------------------------------------------------------------------

fn hidden_by(hidden: &[String], backend: BackendId) -> bool {
    hidden.iter().any(|id| {
        id == backend.as_str()
            || match id.as_str() {
                "optiscaler" => matches!(backend, BackendId::Fsr4(_) | BackendId::Fsr3),
                "opti-helix" => backend == BackendId::OptiHelix,
                "helixsr-dropin" => backend == BackendId::HelixSr(HxWay::Direct),
                "helixsr-scaler" => backend == BackendId::HelixSr(HxWay::Scaler),
                "anr-fg" => backend == BackendId::AnrFg,
                _ => false,
            }
    })
}

fn dx12_only(layout: &GameLayout) -> BackendBlock {
    BackendBlock::WrongApi {
        needs: vec![GraphicsApi::Dx12],
        game: layout.api.map(GraphicsApi::from),
    }
}

fn gpu_block(gpu: Option<&Gpu>, why: GpuBlock) -> BackendBlock {
    BackendBlock::GpuNotSupported {
        gpu: GpuKind::of(gpu),
        why,
    }
}

fn scaler_block(
    choice: ScalerChoice,
    layout: &GameLayout,
    ctx: &ComboContext,
) -> Option<BackendBlock> {
    if !layout.optiscaler_possible() {
        return Some(BackendBlock::NoUpscalerToTakeOver);
    }
    let info = variants::info(choice);
    if let Some(api) = layout.api
        && !info.apis.contains(&api)
    {
        return Some(BackendBlock::WrongApi {
            needs: info.apis.iter().copied().map(GraphicsApi::from).collect(),
            game: Some(api.into()),
        });
    }
    let gpu = ctx.gpu.as_ref();
    if let Applicability::No(why) = info.applicable(gpu) {
        let why = match why {
            Unavailable::Rdna1NoFsr4 => GpuBlock::Rdna1NoFsr4,
            Unavailable::Rdna4UsesAmdNative => GpuBlock::Rdna4UsesAmdNative,
            Unavailable::NeedsRdna2 => GpuBlock::NeedsRdna2,
            Unavailable::NeedsAmdGpu => GpuBlock::NeedsAmdGpu,
            Unavailable::NeedsRdna4 => GpuBlock::NeedsRdna4,
        };
        return Some(gpu_block(gpu, why));
    }
    match (choice, ctx.fsr4_pack) {
        // The settings pick AMD's own DLL: the modified builds are not used.
        (ScalerChoice::Fsr4(variant), None) if variant.pack_folder().is_some() => {
            Some(gpu_block(gpu, GpuBlock::Rdna4UsesAmdNative))
        }
        // A pack is in use: AMD's own FSR 4 is RX 9000's.
        (ScalerChoice::Fsr4(Fsr4Variant::Native), Some(_)) => {
            Some(gpu_block(gpu, GpuBlock::NeedsRdna4))
        }
        _ => None,
    }
}

fn opti_helix_block(layout: &GameLayout, ctx: &ComboContext) -> Option<BackendBlock> {
    if !layout.optiscaler_possible() {
        return Some(BackendBlock::NoUpscalerToTakeOver);
    }
    if !layout.helixsr_possible() {
        return Some(dx12_only(layout));
    }
    let Some(folder) = &ctx.helixsr_legacy else {
        return Some(BackendBlock::NeedsHelixSrLegacy);
    };
    match opti_helix::prepare(folder, layout.api) {
        Ok(_) => None,
        Err(opti_helix::Refusal::NotBuilt) => Some(BackendBlock::NeedsHelixSrBuild),
        Err(_) => Some(BackendBlock::NeedsHelixSrLegacy),
    }
}

fn helixsr_block(way: HxWay, layout: &GameLayout, ctx: &ComboContext) -> Option<BackendBlock> {
    let Some(folder) = &ctx.helixsr else {
        return Some(BackendBlock::NeedsHelixSr);
    };
    match folder.problem() {
        Some(Problem::NotHelixSr | Problem::TooOld) => return Some(BackendBlock::NeedsHelixSr),
        Some(Problem::NotBuilt) => return Some(BackendBlock::NeedsHelixSrBuild),
        None => {}
    }
    if !folder.ways().contains(&helixsr::Way::from(way)) {
        return Some(BackendBlock::HelixSrWayMissing);
    }
    let offered = layout.ways(folder.has_loader(), folder.modern());
    if !offered.contains(&Way::from(way)) {
        return Some(match way {
            HxWay::Direct if !layout.helixsr_possible() => dx12_only(layout),
            HxWay::Direct => BackendBlock::NoFsr31,
            HxWay::Dlss if !folder.has_loader() => BackendBlock::HelixSrWayMissing,
            HxWay::OptiScaler | HxWay::Dlss if !layout.helixsr_possible() => dx12_only(layout),
            _ => BackendBlock::NoUpscalerToTakeOver,
        });
    }
    if way == HxWay::Dlss && ctx.gpu.as_ref().is_none_or(|g| g.vendor != Vendor::Nvidia) {
        return Some(BackendBlock::DlssNeedsNvidia);
    }
    if !folder.missing_for(way.into()).is_empty() {
        return Some(BackendBlock::HelixSrWayMissing);
    }
    if !folder.can_install(way.into()) {
        return Some(BackendBlock::NeedsHelixSrBuild);
    }
    None
}

fn anr_block(layout: &GameLayout) -> Option<BackendBlock> {
    match anrfg::applicable(layout) {
        // An install of this tool is removed before ANR FG is installed.
        Ok(()) | Err(AnrUnavailable::ScalerInstalled | AnrUnavailable::HelixSrInstalled) => None,
        Err(AnrUnavailable::NotWindows) => Some(BackendBlock::NativeLinux),
        Err(AnrUnavailable::NoExeFolder) => Some(BackendBlock::NoExecutable),
        Err(AnrUnavailable::NotDirectX12) => Some(dx12_only(layout)),
        Err(AnrUnavailable::NoDlssFrameGeneration) => Some(BackendBlock::NoDlssFrameGeneration),
    }
}

/// Why `backend` cannot be chosen for the game (`None`: it can).
pub fn block_of(backend: BackendId, game: &ComboGame, ctx: &ComboContext) -> Option<BackendBlock> {
    if backend == BackendId::Mako {
        return game.blocked.clone();
    }
    if let Some(block) = &game.blocked {
        return Some(block.clone());
    }
    let Some(layout) = &game.layout else {
        return Some(BackendBlock::FolderUnknown);
    };
    if game.native_linux || layout.platform == Platform::NativeLinux {
        return Some(BackendBlock::NativeLinux);
    }
    if layout.exe_dir.is_none() {
        return Some(BackendBlock::NoExecutable);
    }
    if let Some(tool) = game.foreign {
        return Some(BackendBlock::ForeignInstall { tool });
    }
    if hidden_by(&game.hidden, backend) {
        return Some(BackendBlock::HiddenByCompat {
            notes_key: game.notes_key.clone(),
        });
    }
    match backend {
        BackendId::Mako => None,
        BackendId::Fsr4(_) | BackendId::Fsr3 => scaler_block(backend.scaler_choice()?, layout, ctx),
        BackendId::OptiHelix => opti_helix_block(layout, ctx),
        BackendId::HelixSr(way) => helixsr_block(way, layout, ctx),
        BackendId::AnrFg => anr_block(layout),
    }
}

/// The upscaling choice that suits this GPU best (before checking that the game allows it).
pub fn preferred(gpu: Option<&Gpu>) -> BackendId {
    let family = gpu.and_then(Gpu::family);
    let apu = gpu.is_some_and(|g| g.apu);
    match (gpu.map(|g| g.vendor), family) {
        (_, Some(GpuFamily::Rdna4)) => BackendId::Fsr4(Fsr4Variant::Native),
        (_, Some(GpuFamily::Rdna2)) if apu => {
            if variants::info(ScalerChoice::Fsr4(Fsr4Variant::ValveDeck)).verified {
                BackendId::Fsr4(Fsr4Variant::ValveDeck)
            } else {
                BackendId::Fsr4(Fsr4Variant::LiteLossy)
            }
        }
        (Some(Vendor::Intel), _) => BackendId::Fsr4(Fsr4Variant::LiteLossy),
        (Some(Vendor::Amd), _) if apu => BackendId::Fsr4(Fsr4Variant::LiteLossy),
        _ => BackendId::Fsr4(Fsr4Variant::Exact),
    }
}

const FALLBACK: [BackendId; 5] = [
    BackendId::Fsr4(Fsr4Variant::LiteLossy),
    BackendId::Fsr4(Fsr4Variant::Exact),
    BackendId::Fsr3,
    BackendId::HelixSr(HxWay::Scaler),
    BackendId::HelixSr(HxWay::Direct),
];

/// Every backend for the game (MAKO first, then the upscaling backends in
/// [`BackendId::UPSCALING`] order) with its availability and flags.
pub fn options_for(game: &ComboGame, ctx: &ComboContext) -> Vec<BackendOption> {
    let mut list: Vec<BackendOption> = std::iter::once(BackendId::Mako)
        .chain(BackendId::UPSCALING)
        .map(|id| option(id, game, ctx))
        .collect();
    let pick = std::iter::once(preferred(ctx.gpu.as_ref()))
        .chain(FALLBACK)
        .find(|id| list.iter().any(|o| o.id == *id && o.availability.allowed()));
    if let Some(pick) = pick
        && let Some(option) = list.iter_mut().find(|o| o.id == pick)
    {
        option.availability = Availability::Recommended;
    }
    list
}

fn option(id: BackendId, game: &ComboGame, ctx: &ComboContext) -> BackendOption {
    let availability = match block_of(id, game, ctx) {
        Some(block) => Availability::Unavailable(block),
        None => Availability::Available,
    };
    let needs_download = needed_keys(id, ctx.fsr4_pack)
        .iter()
        .filter_map(|key| ctx.missing.get(key).cloned())
        .collect();
    let (single_player_only, verified) = match id.scaler_choice() {
        Some(choice) => {
            let info = variants::info(choice);
            (info.single_player_only, info.verified)
        }
        None if matches!(id, BackendId::HelixSr(_)) => (false, !ctx.helixsr_unverified),
        None => (false, !id.experimental()),
    };
    let current = match id {
        BackendId::Mako => game.mako,
        _ => game.current == Some(id),
    };
    let other = match id {
        BackendId::Mako => game.current,
        _ => game.mako.then_some(BackendId::Mako),
    };
    let combo_warning = match id {
        BackendId::Mako => other
            .and_then(|other| match combine(id, other) {
                Combination::AllowedWithWarning(warning) => Some(warning),
                _ => None,
            })
            .or_else(|| game.hx_fg.then_some(ComboWarning::TwoFrameGenerators)),
        _ => warning_for(id, game),
    };
    let needs_helixsr_build = matches!(availability.block(), Some(BackendBlock::NeedsHelixSrBuild));
    let helixsr_downloads = needs_helixsr_build
        .then(|| {
            ctx.helixsr.as_ref().map(|folder| {
                crate::scaler_ops::helixsr_build_downloads(&folder.path, false, false)
            })
        })
        .flatten();
    BackendOption {
        id,
        current,
        experimental: id.experimental(),
        single_player_only,
        one_time_warning: id
            .one_time_warning()
            .filter(|key| !ctx.accepted_warnings.contains(*key))
            .map(str::to_owned),
        needs_download,
        needs_helixsr_build,
        helixsr_downloads,
        needs_confirmation: if id == BackendId::Mako || current {
            Vec::new()
        } else {
            game.anti_cheat.clone()
        },
        verified,
        combo_warning,
        availability,
    }
}
