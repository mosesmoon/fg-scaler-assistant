//! The catalogue of OptiScaler-based upscaling choices, as typed data.
//!
//! One [`VariantInfo`] per [`ScalerChoice`]: the components it needs (store key and role), the
//! graphics APIs it supports, whether it shows a one-time warning or is for single-player games
//! only, and for which GPU it is offered ([`VariantInfo::applicable`]). The six choices Scaler
//! Assistant has (`exact`, `lossy`, `lite`, `lite_lossy`, `native`, `fsr3`) are described by
//! wrapping what [`crate::records`] and [`crate::installer`] already define; three are this
//! tool's own: Valve's FSR 4.1.1 Steam Deck build, AMD's FSR 4.1.2 Lite and OptiScaler +
//! HelixSR (see `docs/upstream/scaler-variants.md`, sections 2 and 3).
//!
//! The same module holds the *recipe* of the three new choices ([`recipe`]): which component
//! file goes where next to the `.exe` and which `OptiScaler.ini` keys are set. The installer
//! reads it, so the catalogue and the install cannot disagree.
//!
//! **Two different upstream files are called `amdxcffx64.dll`**: AMD's official FSR 4.1.1 (tag
//! `fsr-4-1-1`, not used here), Valve's 4.1.1 build (tag `fsr-4-1-1-rdna2`, stored as
//! [`VALVE_FFX_MEMBER`] and placed as `amdxcffx64.dll` for [`Fsr4Variant::ValveDeck`]) and
//! AMD's 4.1.2 from the driver installer (key [`KEY_AMD_LITE`], placed under the same name for
//! [`Fsr4Variant::AmdLite`]). They are never installed together: the two choices use the same
//! name for different files, and switching replaces one by the other.

use fgsa_core::gpu::{Gpu, GpuFamily, Vendor};

use crate::layout::Api;
use crate::opti_helix;
use crate::records::{Fsr4Variant, ScalerChoice};

/// Store key of the OptiScaler release.
pub const KEY_OPTISCALER: &str = "optiscaler";
/// Store key template of an FSR 4 pack (`{pack}` is `rx7000`, `rx6000`, `igpu-rdna3`, ...).
pub const KEY_FSR4_PACK: &str = "fsr4-{pack}";
/// Store key of Valve's FSR 4.1.1 Deck build (manifest component `fsr4-valve-deck`).
pub const KEY_VALVE_DECK: &str = "fsr4-valve-deck";
/// Store key of AMD's FSR 4.1.2 Lite library (made by [`crate::amd_driver`]; not in the
/// manifest because AMD publishes no hash for its installer).
pub const KEY_AMD_LITE: &str = "amd-fsr4-lite";
/// Store key of the OptiScaler nightly (manifest component `optiscaler-nightly`).
pub const KEY_NIGHTLY: &str = "optiscaler-nightly";
/// Store key of OptiPatcher (manifest component `optipatcher`).
pub const KEY_OPTIPATCHER: &str = "optipatcher";
/// Store key HelixSR 1.9.x is downloaded under (manifest component `helixsr-legacy`).
pub const KEY_HELIXSR: &str = "helixsr-legacy";

/// Member of the Valve component: Valve's `amdxcffx64.dll` (FSR 4.1.1 `2.3.0.2913`), stored
/// under this name so it cannot be mistaken for AMD's.
pub const VALVE_FFX_MEMBER: &str = "amdxcffx64_valve_2.3.0.2913.dll";
/// Member of the Valve component: `amdxc64.dll` (version `8.18.10.0474`).
pub const VALVE_XC64_MEMBER: &str = "amdxc64.dll";
/// Member of the Valve component: the pre-release OptiScaler injector (`0.10.0-pre1`).
pub const VALVE_INJECTOR_MEMBER: &str = "OptiScaler_0.10.0-pre1.20260622_135940.dll";
/// Member of the nightly component holding OptiScaler's DLL.
pub const NIGHTLY_MEMBER: &str = "OptiScaler.dll";
/// Member of the AMD Lite component: AMD's `amdxcffx64.dll` (FSR 4.1.2).
pub const AMD_LITE_MEMBER: &str = "amdxcffx64.dll";
/// Member of the OptiPatcher component (the pinned mirror of the rolling build).
pub const OPTIPATCHER_MEMBER: &str = "OptiPatcher_rolling.asi";

/// Name of `amdxcffx64.dll` in the game folder.
pub const AMDXCFFX64: &str = "amdxcffx64.dll";
/// Name of `amdxc64.dll` in the game folder.
pub const AMDXC64: &str = "amdxc64.dll";
/// OptiPatcher's place next to the `.exe` (OptiScaler loads ASI plugins from `plugins/`).
pub const OPTIPATCHER_REL: &str = "plugins/OptiPatcher.asi";

/// What a component is used for in a choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComponentRole {
    /// The OptiScaler release: the proxy DLL, `OptiScaler.ini`, fakenvapi and the FidelityFX DLLs.
    OptiScaler,
    /// An FSR 4 pack (Cyboman's modified upscaler DLLs).
    Fsr4Pack,
    /// Valve's FSR 4.1.1 build and its pre-release OptiScaler injector.
    ValveDeck,
    /// AMD's FSR 4.1.2 Lite `amdxcffx64.dll`.
    AmdLite,
    /// The OptiScaler nightly whose `OptiScaler.dll` replaces the stable one.
    OptiScalerNightly,
    /// OptiPatcher's ASI plugin.
    OptiPatcher,
    /// A set-up HelixSR 1.x release (not a store component that is copied as it is: its built
    /// DLL is read from a [`crate::helixsr::HelixSrFolder`]).
    HelixSr,
}

/// A component a choice needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ComponentNeed {
    /// What it is used for.
    pub role: ComponentRole,
    /// The store key; [`KEY_FSR4_PACK`] for a pack (see [`ComponentNeed::store_key`]).
    pub key: &'static str,
}

impl ComponentNeed {
    /// The key in the component store; `pack` replaces `{pack}` in a pack's key template.
    pub fn store_key(&self, pack: Option<&str>) -> String {
        self.key.replace("{pack}", pack.unwrap_or(""))
    }
}

/// One `OptiScaler.ini` value a choice sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IniKey {
    /// The `[Section]`.
    pub section: &'static str,
    /// The key.
    pub key: &'static str,
    /// The value.
    pub value: &'static str,
}

impl IniKey {
    const fn new(section: &'static str, key: &'static str, value: &'static str) -> Self {
        Self {
            section,
            key,
            value,
        }
    }

    /// The value the key gets when the choice that set it is switched away from: `false` for
    /// `LoadCustomAmdxc64OnRdna2`, `auto` for every other key (Decky Framegen's reset).
    pub fn reset_value(&self) -> &'static str {
        if self.key == "LoadCustomAmdxc64OnRdna2" {
            "false"
        } else {
            "auto"
        }
    }
}

/// A component file a choice puts next to the `.exe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileRecipe {
    /// Where it goes, relative to the folder of the `.exe` (`/` separated).
    pub rel: &'static str,
    /// The component it comes from.
    pub role: ComponentRole,
    /// The file's path inside the component folder.
    pub member: &'static str,
}

/// What a choice changes beyond the four FidelityFX DLLs and `OptiScaler.ini`'s common keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipe {
    /// Where OptiScaler's own DLL comes from instead of the release: `(role, member)`.
    pub injector: Option<(ComponentRole, &'static str)>,
    /// Files placed next to the `.exe` (HelixSR's are not here: see [`crate::opti_helix`]).
    pub files: &'static [FileRecipe],
    /// `OptiScaler.ini` keys set after the common ones.
    pub ini: &'static [IniKey],
}

const NO_RECIPE: Recipe = Recipe {
    injector: None,
    files: &[],
    ini: &[],
};

const VALVE_RECIPE: Recipe = Recipe {
    injector: Some((ComponentRole::ValveDeck, VALVE_INJECTOR_MEMBER)),
    files: &[
        FileRecipe {
            rel: AMDXCFFX64,
            role: ComponentRole::ValveDeck,
            member: VALVE_FFX_MEMBER,
        },
        FileRecipe {
            rel: AMDXC64,
            role: ComponentRole::ValveDeck,
            member: VALVE_XC64_MEMBER,
        },
    ],
    ini: &[
        IniKey::new("FSR", "Fsr4ForceModel", "2"),
        IniKey::new("Plugins", "LoadCustomAmdxc64OnRdna2", "true"),
    ],
};

const AMD_LITE_RECIPE: Recipe = Recipe {
    injector: Some((ComponentRole::OptiScalerNightly, NIGHTLY_MEMBER)),
    files: &[
        FileRecipe {
            rel: AMDXCFFX64,
            role: ComponentRole::AmdLite,
            member: AMD_LITE_MEMBER,
        },
        FileRecipe {
            rel: OPTIPATCHER_REL,
            role: ComponentRole::OptiPatcher,
            member: OPTIPATCHER_MEMBER,
        },
    ],
    ini: &[
        IniKey::new("FSR", "Fsr4GpuSupport", "4"),
        IniKey::new("FSR", "Fsr4Model", "3"),
        IniKey::new("FSR", "Fsr4ForceModel", "auto"),
        IniKey::new("Plugins", "LoadCustomAmdxc64OnRdna2", "false"),
        IniKey::new("Plugins", "LoadAsiPlugins", "true"),
    ],
};

/// What a choice puts in a game besides what every OptiScaler install has; empty for the
/// choices Scaler Assistant has and for OptiScaler + HelixSR (see [`placed_names`]).
pub fn recipe(choice: ScalerChoice) -> Recipe {
    match choice {
        ScalerChoice::Fsr4(Fsr4Variant::ValveDeck) => VALVE_RECIPE,
        ScalerChoice::Fsr4(Fsr4Variant::AmdLite) => AMD_LITE_RECIPE,
        _ => NO_RECIPE,
    }
}

/// Every file a choice places next to the `.exe` or inside `ScalerAssistant`, relative to the
/// `.exe` folder (the keys under which their hashes are recorded).
pub fn placed_names(choice: ScalerChoice) -> Vec<String> {
    match choice {
        ScalerChoice::OptiHelix => opti_helix::placed_names(),
        _ => recipe(choice)
            .files
            .iter()
            .map(|f| f.rel.to_owned())
            .collect(),
    }
}

/// A detail the upstream document marks as unverified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unverified {
    /// Whether the pre-release injector / nightly is still needed with OptiScaler 0.9.5 (open
    /// question 1): the values are those of the 0.9.4 era.
    StackAgainstOptiScaler095,
    /// The section of `LoadAsiPlugins` in `OptiScaler.ini` (open question 4); `[Plugins]` is used.
    AsiPluginsSection,
    /// The nightly pin is deleted upstream after about three months (open question 6).
    NightlyPinLifetime,
    /// Extracting the DLL from AMD's installer with 7-Zip was not tried on the real installer;
    /// the document's recipe reads a byte range (open question 8).
    DriverInstallerExtraction,
    /// The spelling of `Dx12Upscaler` (`fsr31` or `ffx`) is read from the ini (open question 5).
    Dx12UpscalerSpelling,
}

/// One choice of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VariantInfo {
    /// The choice.
    pub choice: ScalerChoice,
    /// Its id: [`ScalerChoice::as_str`] (`fsr4:valve_deck`, ...), also what the UI keys on.
    pub id: &'static str,
    /// The components it needs, in the order they are used.
    pub components: &'static [ComponentNeed],
    /// The graphics APIs it works with.
    pub apis: &'static [Api],
    /// Shows a one-time warning (the variant changes the picture) before its first use.
    pub warning: bool,
    /// For single-player games only (modified AMD DLLs: never in online or anti-cheat games).
    pub single_player_only: bool,
    /// Every detail comes from a source read and tested; `false` when [`unverified`](Self::unverified)
    /// lists details the upstream document marks as unverified.
    pub verified: bool,
    /// The unverified details.
    pub unverified: &'static [Unverified],
}

const OPTISCALER: ComponentNeed = ComponentNeed {
    role: ComponentRole::OptiScaler,
    key: KEY_OPTISCALER,
};
const PACK: ComponentNeed = ComponentNeed {
    role: ComponentRole::Fsr4Pack,
    key: KEY_FSR4_PACK,
};
const VALVE: ComponentNeed = ComponentNeed {
    role: ComponentRole::ValveDeck,
    key: KEY_VALVE_DECK,
};
const AMD_LITE: ComponentNeed = ComponentNeed {
    role: ComponentRole::AmdLite,
    key: KEY_AMD_LITE,
};
const NIGHTLY: ComponentNeed = ComponentNeed {
    role: ComponentRole::OptiScalerNightly,
    key: KEY_NIGHTLY,
};
const OPTIPATCHER: ComponentNeed = ComponentNeed {
    role: ComponentRole::OptiPatcher,
    key: KEY_OPTIPATCHER,
};
const HELIXSR: ComponentNeed = ComponentNeed {
    role: ComponentRole::HelixSr,
    key: KEY_HELIXSR,
};

const ALL_APIS: &[Api] = &[Api::Dx12, Api::Dx11, Api::Vulkan];
const DX12_ONLY: &[Api] = &[Api::Dx12];

const fn existing(
    choice: ScalerChoice,
    components: &'static [ComponentNeed],
    modified: bool,
    warning: bool,
) -> VariantInfo {
    VariantInfo {
        choice,
        id: match_id(choice),
        components,
        apis: ALL_APIS,
        warning,
        single_player_only: modified,
        verified: true,
        unverified: &[],
    }
}

const fn match_id(choice: ScalerChoice) -> &'static str {
    match choice {
        ScalerChoice::Fsr4(Fsr4Variant::Exact) => "fsr4:exact",
        ScalerChoice::Fsr4(Fsr4Variant::Lossy) => "fsr4:lossy",
        ScalerChoice::Fsr4(Fsr4Variant::Lite) => "fsr4:lite",
        ScalerChoice::Fsr4(Fsr4Variant::LiteLossy) => "fsr4:lite_lossy",
        ScalerChoice::Fsr4(Fsr4Variant::Native) => "fsr4:native",
        ScalerChoice::Fsr4(Fsr4Variant::ValveDeck) => "fsr4:valve_deck",
        ScalerChoice::Fsr4(Fsr4Variant::AmdLite) => "fsr4:amd_lite",
        ScalerChoice::Fsr3 => "fsr3",
        ScalerChoice::OptiHelix => "opti_helix",
    }
}

/// The catalogue, in the order of [`ScalerChoice::EVERY`].
pub const CATALOGUE: [VariantInfo; 9] = [
    existing(
        ScalerChoice::Fsr4(Fsr4Variant::Exact),
        &[OPTISCALER, PACK],
        true,
        false,
    ),
    existing(
        ScalerChoice::Fsr4(Fsr4Variant::Lossy),
        &[OPTISCALER, PACK],
        true,
        true,
    ),
    existing(
        ScalerChoice::Fsr4(Fsr4Variant::Lite),
        &[OPTISCALER, PACK],
        true,
        false,
    ),
    existing(
        ScalerChoice::Fsr4(Fsr4Variant::LiteLossy),
        &[OPTISCALER, PACK],
        true,
        true,
    ),
    existing(
        ScalerChoice::Fsr4(Fsr4Variant::Native),
        &[OPTISCALER],
        false,
        false,
    ),
    VariantInfo {
        choice: ScalerChoice::Fsr4(Fsr4Variant::ValveDeck),
        id: "fsr4:valve_deck",
        components: &[OPTISCALER, VALVE],
        apis: DX12_ONLY,
        warning: false,
        single_player_only: false,
        verified: false,
        unverified: &[Unverified::StackAgainstOptiScaler095],
    },
    VariantInfo {
        choice: ScalerChoice::Fsr4(Fsr4Variant::AmdLite),
        id: "fsr4:amd_lite",
        components: &[OPTISCALER, NIGHTLY, AMD_LITE, OPTIPATCHER],
        apis: DX12_ONLY,
        warning: false,
        single_player_only: false,
        verified: false,
        unverified: &[
            Unverified::StackAgainstOptiScaler095,
            Unverified::AsiPluginsSection,
            Unverified::NightlyPinLifetime,
            Unverified::DriverInstallerExtraction,
        ],
    },
    existing(ScalerChoice::Fsr3, &[OPTISCALER], false, false),
    VariantInfo {
        choice: ScalerChoice::OptiHelix,
        id: "opti_helix",
        components: &[OPTISCALER, HELIXSR],
        apis: DX12_ONLY,
        warning: false,
        single_player_only: false,
        verified: false,
        unverified: &[Unverified::Dx12UpscalerSpelling],
    },
];

/// The catalogue entry of a choice.
pub fn info(choice: ScalerChoice) -> &'static VariantInfo {
    // CATALOGUE lists every choice; the first entry is a harmless fallback that is never used.
    CATALOGUE
        .iter()
        .find(|v| v.choice == choice)
        .unwrap_or(&CATALOGUE[0])
}

/// Why a choice is not offered for a GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unavailable {
    /// Radeon RX 5000 (RDNA 1): no FSR 4 build gives a picture.
    Rdna1NoFsr4,
    /// Radeon RX 9000 (RDNA 4) runs AMD's own FSR 4: only the native choice applies.
    Rdna4UsesAmdNative,
    /// Valve's build is for RDNA 2 (the Steam Deck, Radeon 680M and the like).
    NeedsRdna2,
    /// Valve's build is for an AMD GPU.
    NeedsAmdGpu,
    /// AMD's own FSR 4 DLL is for Radeon RX 9000 (RDNA 4) only.
    NeedsRdna4,
}

/// Whether a choice is offered for a GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Applicability {
    /// It can be used.
    Yes,
    /// It can be used and suits this GPU best (Scaler Assistant's pick for built-in graphics
    /// and Intel is Lite Lossy; the document makes Valve's build the Deck's default and AMD
    /// Lite the library's own pick for Van Gogh). More than one choice can be recommended.
    Recommended,
    /// It cannot be used.
    No(Unavailable),
}

impl Applicability {
    /// `Yes` or `Recommended`.
    pub fn allowed(self) -> bool {
        !matches!(self, Applicability::No(_))
    }
}

fn handheld_or_intel(gpu: Option<&Gpu>) -> bool {
    gpu.is_some_and(|g| g.vendor == Vendor::Intel || (g.vendor == Vendor::Amd && g.apu))
}

impl VariantInfo {
    /// Whether this choice is offered for `gpu` (`None`: the GPU is not known, nothing is
    /// ruled out). RDNA 1 has no FSR 4; RDNA 4 uses AMD's own FSR 4 (only
    /// [`Fsr4Variant::Native`]); Valve's build is for RDNA 2; AMD Lite suits the handheld chips
    /// AMD's library picks Lite for (RDNA 2 built into the processor). FSR 3 and
    /// OptiScaler + HelixSR run everywhere.
    pub fn applicable(&self, gpu: Option<&Gpu>) -> Applicability {
        let ScalerChoice::Fsr4(variant) = self.choice else {
            return Applicability::Yes;
        };
        let family = gpu.and_then(Gpu::family);
        let apu = gpu.is_some_and(|g| g.apu);
        match family {
            Some(GpuFamily::Rdna1) => return Applicability::No(Unavailable::Rdna1NoFsr4),
            Some(GpuFamily::Rdna4) if variant != Fsr4Variant::Native => {
                return Applicability::No(Unavailable::Rdna4UsesAmdNative);
            }
            _ => {}
        }
        match variant {
            Fsr4Variant::Native if family == Some(GpuFamily::Rdna4) => Applicability::Recommended,
            Fsr4Variant::LiteLossy if handheld_or_intel(gpu) => Applicability::Recommended,
            Fsr4Variant::ValveDeck => match (family, gpu) {
                (Some(GpuFamily::Rdna2), _) if apu => Applicability::Recommended,
                (Some(GpuFamily::Rdna2), _) | (None, None) => Applicability::Yes,
                (Some(_), _) => Applicability::No(Unavailable::NeedsRdna2),
                (None, Some(g)) if g.vendor != Vendor::Amd => {
                    Applicability::No(Unavailable::NeedsAmdGpu)
                }
                (None, Some(_)) => Applicability::Yes,
            },
            Fsr4Variant::AmdLite if family == Some(GpuFamily::Rdna2) && apu => {
                Applicability::Recommended
            }
            // AMD's own DLL only runs on RDNA 4; with no GPU known nothing is ruled out.
            Fsr4Variant::Native if family == Some(GpuFamily::Rdna4) => Applicability::Recommended,
            Fsr4Variant::Native if gpu.is_some() => Applicability::No(Unavailable::NeedsRdna4),
            _ => Applicability::Yes,
        }
    }
}

/// Whether `choice` is offered for `gpu`; see [`VariantInfo::applicable`].
pub fn applicable(choice: ScalerChoice, gpu: Option<&Gpu>) -> Applicability {
    info(choice).applicable(gpu)
}
