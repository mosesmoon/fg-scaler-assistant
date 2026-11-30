#![allow(clippy::unwrap_used)]
//! The OptiScaler-based choices this tool adds to Scaler Assistant's (Valve's FSR 4.1.1 Deck
//! build, AMD's FSR 4.1.2 Lite, OptiScaler + HelixSR): the catalogue and its GPU table, what an
//! install places and sets, switching among every choice, rollback, refusals, and the AMD
//! driver extraction.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use fgsa_core::gpu::{Gfx, Gpu, Vendor};
use fgsa_scaler::amd_driver::{
    self, DriverError, DriverSpec, Extracted, accept_unverified, discard_unverified, extract_lite,
    is_ready,
};
use fgsa_scaler::helixsr::{self, HelixSrFolder};
use fgsa_scaler::ini::{self, win_path};
use fgsa_scaler::installer::{
    ComponentId, InstallError, InstallKind, PlanInputs, ScalerPlan, VariantComponents,
    install_scaler, install_scaler_failing_at, plan_scaler, remove_scaler,
    remove_scaler_failing_at,
};
use fgsa_scaler::issues::{InstallState, issues, state};
use fgsa_scaler::layout::{Api, GameLayout, detect_layout};
use fgsa_scaler::opti_helix::{self, Refusal};
use fgsa_scaler::records::{self, Fsr4Variant, ScalerChoice, ScalerUpscaler};
use fgsa_scaler::variants::{
    self, Applicability, CATALOGUE, ComponentRole, Unavailable, Unverified, applicable, info,
};
use fgsa_testkit::helixsr::{HelixModern, make_components, make_helixsr, make_helixsr_modern};
use fgsa_testkit::steam::{FakeSteam, GameSpec};
use fgsa_testkit::{TestDir, fake_dll, sha256_file, snapshot, write};
use fgsa_updater::extract::{SevenZipTool, find_seven_zip};
use fgsa_updater::store::{ComponentRecord, RECORD_FILE, Store};
use serde_json::Value;

const EXACT: ScalerChoice = ScalerChoice::Fsr4(Fsr4Variant::Exact);
const VALVE: ScalerChoice = ScalerChoice::Fsr4(Fsr4Variant::ValveDeck);
const LITE: ScalerChoice = ScalerChoice::Fsr4(Fsr4Variant::AmdLite);
const HELIX: ScalerChoice = ScalerChoice::OptiHelix;
const FSR3: ScalerChoice = ScalerChoice::Fsr3;

const VALVE_VERSION: &str = "4.1.1-valve-2.3.0.2913";
const NIGHTLY_VERSION: &str = "nightly-20261108";
const PATCHER_VERSION: &str = "0.39";
const PACK_VERSION: &str = "dll-2026-11-05";
const USER_INI: &str = "[Upscalers]\nDx12Upscaler=xess\n; the user's own settings\n";
const UPSCALER: &str = "amd_fidelityfx_upscaler_dx12.dll";

fn stable_dll() -> Vec<u8> {
    b"MZ OptiScaler 0.9.4".to_vec()
}
fn pre10_dll() -> Vec<u8> {
    fake_dll(&["OptiScaler 0.10.0-pre1 injector"])
}
fn nightly_dll() -> Vec<u8> {
    fake_dll(&["OptiScaler v10.0.0-pre1 nightly"])
}
fn valve_ffx() -> Vec<u8> {
    fake_dll(&["Valve amdxcffx64 4.1.1 2.3.0.2913"])
}
fn valve_xc64() -> Vec<u8> {
    fake_dll(&["Valve amdxc64 8.18.10.0474"])
}
fn amd_ffx() -> Vec<u8> {
    fake_dll(&["AMD amdxcffx64 4.1.2 lite"])
}
fn patcher() -> Vec<u8> {
    b"MZ OptiPatcher pinned".to_vec()
}
const OWN_FFX: &[u8] = b"MZ the game's own amdxcffx64";
const OWN_XC64: &[u8] = b"MZ the game's own amdxc64";
const OWN_PATCHER: &[u8] = b"MZ somebody else's OptiPatcher";
const OWN_ASI: &[u8] = b"MZ another plugin";

/// Writes a component folder with a store record (what `Store::install` leaves).
fn put_component(root: &Path, key: &str, version: &str, files: &[(&str, Vec<u8>)]) {
    let base = root.join(format!("{key}-{version}"));
    let mut hashes = BTreeMap::new();
    for (member, bytes) in files {
        write(base.join(member), bytes);
        hashes.insert((*member).to_owned(), sha256_file(base.join(member)));
    }
    let record = ComponentRecord {
        key: key.to_owned(),
        version: version.to_owned(),
        url: String::new(),
        files: hashes,
    };
    write(
        base.join(RECORD_FILE),
        serde_json::to_string(&record).unwrap(),
    );
}

struct Fx {
    _tmp: TestDir,
    common: PathBuf,
    components: PathBuf,
    store: Store,
    helix: HelixSrFolder,
}

/// Games: `Plain` (DX12 + DLSS), `OwnDxgi` (own `dxgi.dll`, own `amdxcffx64.dll`,
/// `amdxc64.dll`, `plugins/OptiPatcher.asi` and another plugin), `IniGame` (a user
/// `OptiScaler.ini`) and `VkGame`.
fn fx() -> Fx {
    let tmp = TestDir::new();
    let steam = tmp.join("Steam");
    let mut fake = FakeSteam::new(steam.clone());
    let dx12 = |id, name: &str| {
        GameSpec::new(id, name)
            .exe("bin/game.exe")
            .imports(&["d3d12.dll"])
            .padding(2000)
            .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"])
    };
    fake.add_game(dx12(1, "Plain"))
        .add_game(
            dx12(2, "OwnDxgi")
                .own_dxgi("bin")
                .file("bin/amdxcffx64.dll", OWN_FFX)
                .file("bin/amdxc64.dll", OWN_XC64)
                .file("bin/plugins/OptiPatcher.asi", OWN_PATCHER)
                .file("bin/plugins/other.asi", OWN_ASI),
        )
        .add_game(dx12(3, "IniGame").file("bin/OptiScaler.ini", USER_INI))
        .add_game(
            GameSpec::new(4, "VkGame")
                .exe("bin/game.exe")
                .imports(&["vulkan-1.dll"])
                .padding(2000)
                .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"]),
        );
    fake.build();
    let components = tmp.join("components");
    make_components(&components);
    put_component(
        &components,
        variants::KEY_VALVE_DECK,
        VALVE_VERSION,
        &[
            (variants::VALVE_FFX_MEMBER, valve_ffx()),
            (variants::VALVE_XC64_MEMBER, valve_xc64()),
            (variants::VALVE_INJECTOR_MEMBER, pre10_dll()),
        ],
    );
    put_component(
        &components,
        variants::KEY_NIGHTLY,
        NIGHTLY_VERSION,
        &[(variants::NIGHTLY_MEMBER, nightly_dll())],
    );
    put_component(
        &components,
        variants::KEY_AMD_LITE,
        amd_driver::COMPONENT_VERSION,
        &[(variants::AMD_LITE_MEMBER, amd_ffx())],
    );
    put_component(
        &components,
        variants::KEY_OPTIPATCHER,
        PATCHER_VERSION,
        &[(variants::OPTIPATCHER_MEMBER, patcher())],
    );
    let helix_dir = tmp.join("HelixSR-1.9.3");
    make_helixsr(&helix_dir, "1.9.3", true);
    let helix = helixsr::inspect(&helix_dir).unwrap();
    Fx {
        common: steam.join("steamapps/common"),
        store: Store::new(&components),
        components,
        helix,
        _tmp: tmp,
    }
}

fn inputs(helix: Option<&HelixSrFolder>) -> PlanInputs<'_> {
    PlanInputs {
        fsr4_pack: Some(ComponentId::new("fsr4-rx7000", PACK_VERSION)),
        force_int8: true,
        variant_components: VariantComponents {
            valve_deck: Some(ComponentId::new(variants::KEY_VALVE_DECK, VALVE_VERSION)),
            nightly: Some(ComponentId::new(variants::KEY_NIGHTLY, NIGHTLY_VERSION)),
            amd_lite: Some(ComponentId::new(
                variants::KEY_AMD_LITE,
                amd_driver::COMPONENT_VERSION,
            )),
            optipatcher: Some(ComponentId::new(variants::KEY_OPTIPATCHER, PATCHER_VERSION)),
        },
        helixsr: helix,
        ..PlanInputs::new(ComponentId::new("optiscaler", "0.9.4"))
    }
}

impl Fx {
    fn game(&self, name: &str) -> PathBuf {
        self.common.join(name)
    }

    fn layout(&self, name: &str) -> GameLayout {
        detect_layout(&self.game(name), &[])
    }

    fn plan(&self, game: &str, choice: ScalerChoice) -> ScalerPlan {
        plan_scaler(&self.layout(game), choice, &inputs(Some(&self.helix))).unwrap()
    }

    fn apply(&self, game: &str, choice: ScalerChoice) {
        install_scaler(&self.plan(game, choice), &self.store).unwrap();
    }

    fn exe(&self, game: &str) -> PathBuf {
        self.game(game).join("bin")
    }
}

fn read(path: impl AsRef<Path>) -> Vec<u8> {
    fs::read(path).unwrap()
}

fn exists(path: impl AsRef<Path>) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn record_json(exe: &Path) -> Value {
    serde_json::from_slice(&read(records::record_path(exe))).unwrap()
}

/// The value of `key` in `[section]` of the game's `OptiScaler.ini`; `<none>` when absent.
fn ini_value(exe: &Path, section: &str, key: &str) -> String {
    let text = String::from_utf8(read(exe.join("OptiScaler.ini"))).unwrap();
    ini::get_value(&ini::section_text(&text, section), key).unwrap_or_else(|| "<none>".into())
}

fn proxy(fx: &Fx, game: &str) -> PathBuf {
    let record = records::read(&fx.exe(game)).unwrap();
    fx.exe(game).join(record.optiscaler_name())
}

fn neutral(value: &str, default: &str) -> bool {
    value == "<none>" || value == default
}

// ---- the catalogue -----------------------------------------------------------------------------

#[test]
fn the_catalogue_describes_every_choice() {
    assert_eq!(CATALOGUE.len(), ScalerChoice::EVERY.len());
    for (entry, choice) in CATALOGUE.iter().zip(ScalerChoice::EVERY) {
        assert_eq!(entry.choice, choice);
        assert_eq!(entry.id, choice.as_str());
        assert_eq!(info(choice), entry);
        assert_eq!(ScalerChoice::parse(entry.id), Some((choice, false)));
    }
    // Scaler Assistant's six keep the strings they had.
    for choice in ScalerChoice::ALL {
        assert!(ScalerChoice::EVERY.contains(&choice));
        assert!(info(choice).verified);
    }
    let ids: Vec<&str> = CATALOGUE.iter().map(|v| v.id).collect();
    assert_eq!(
        ids,
        [
            "fsr4:exact",
            "fsr4:lossy",
            "fsr4:lite",
            "fsr4:lite_lossy",
            "fsr4:native",
            "fsr4:valve_deck",
            "fsr4:amd_lite",
            "fsr3",
            "opti_helix"
        ]
    );
    let warned: Vec<&str> = CATALOGUE
        .iter()
        .filter(|v| v.warning)
        .map(|v| v.id)
        .collect();
    assert_eq!(warned, ["fsr4:lossy", "fsr4:lite_lossy"]);
    let single: Vec<&str> = CATALOGUE
        .iter()
        .filter(|v| v.single_player_only)
        .map(|v| v.id)
        .collect();
    assert_eq!(
        single,
        ["fsr4:exact", "fsr4:lossy", "fsr4:lite", "fsr4:lite_lossy"]
    );
    // The three added choices work with DirectX 12 only, the others with every API.
    for v in &CATALOGUE {
        let added = matches!(
            v.choice,
            ScalerChoice::Fsr4(Fsr4Variant::ValveDeck | Fsr4Variant::AmdLite)
                | ScalerChoice::OptiHelix
        );
        assert_eq!(
            v.apis,
            if added {
                &[Api::Dx12][..]
            } else {
                &[Api::Dx12, Api::Dx11, Api::Vulkan][..]
            }
        );
        assert_eq!(v.verified, !added, "{}", v.id);
        assert_eq!(v.unverified.is_empty(), !added, "{}", v.id);
    }
    assert!(
        info(LITE)
            .unverified
            .contains(&Unverified::AsiPluginsSection)
    );
    assert!(
        info(HELIX)
            .unverified
            .contains(&Unverified::Dx12UpscalerSpelling)
    );
}

#[test]
fn the_catalogue_lists_the_components_of_each_choice() {
    let roles = |c: ScalerChoice| -> Vec<(ComponentRole, String)> {
        info(c)
            .components
            .iter()
            .map(|n| (n.role, n.store_key(Some("rx7000"))))
            .collect()
    };
    assert_eq!(
        roles(EXACT),
        [
            (ComponentRole::OptiScaler, "optiscaler".into()),
            (ComponentRole::Fsr4Pack, "fsr4-rx7000".into())
        ]
    );
    assert_eq!(
        roles(VALVE),
        [
            (ComponentRole::OptiScaler, "optiscaler".into()),
            (ComponentRole::ValveDeck, "fsr4-valve-deck".into())
        ]
    );
    assert_eq!(
        roles(LITE),
        [
            (ComponentRole::OptiScaler, "optiscaler".into()),
            (
                ComponentRole::OptiScalerNightly,
                "optiscaler-nightly".into()
            ),
            (ComponentRole::AmdLite, "amd-fsr4-lite".into()),
            (ComponentRole::OptiPatcher, "optipatcher".into())
        ]
    );
    assert_eq!(
        roles(HELIX),
        [
            (ComponentRole::OptiScaler, "optiscaler".into()),
            (ComponentRole::HelixSr, "helixsr-legacy".into())
        ]
    );
    assert_eq!(
        roles(FSR3),
        [(ComponentRole::OptiScaler, "optiscaler".into())]
    );
}

fn amd(major: u32, minor: u32, stepping: u32, apu: bool) -> Gpu {
    Gpu {
        apu,
        ..Gpu::new(Vendor::Amd, 0x1234, Some(Gfx::new(major, minor, stepping)))
    }
}

#[test]
fn applicability_per_gpu_family() {
    use Applicability::{No, Recommended as R, Yes as Y};
    let n = |u| No(u);
    // exact, lossy, lite, lite_lossy, native, valve_deck, amd_lite, fsr3, opti_helix
    let cases: Vec<(&str, Option<Gpu>, [Applicability; 9])> = vec![
        (
            "Steam Deck",
            Some(amd(10, 3, 3, true)),
            [Y, Y, Y, R, n(Unavailable::NeedsRdna4), R, R, Y, Y],
        ),
        (
            "RX 6800",
            Some(amd(10, 3, 0, false)),
            [Y, Y, Y, Y, n(Unavailable::NeedsRdna4), Y, Y, Y, Y],
        ),
        (
            "RX 7900",
            Some(amd(11, 0, 0, false)),
            [
                Y,
                Y,
                Y,
                Y,
                n(Unavailable::NeedsRdna4),
                n(Unavailable::NeedsRdna2),
                Y,
                Y,
                Y,
            ],
        ),
        (
            "780M",
            Some(amd(11, 0, 3, true)),
            [
                Y,
                Y,
                Y,
                R,
                n(Unavailable::NeedsRdna4),
                n(Unavailable::NeedsRdna2),
                Y,
                Y,
                Y,
            ],
        ),
        (
            "Strix Point",
            Some(amd(11, 5, 0, true)),
            [
                Y,
                Y,
                Y,
                R,
                n(Unavailable::NeedsRdna4),
                n(Unavailable::NeedsRdna2),
                Y,
                Y,
                Y,
            ],
        ),
        (
            "RX 9070",
            Some(amd(12, 0, 1, false)),
            [
                n(Unavailable::Rdna4UsesAmdNative),
                n(Unavailable::Rdna4UsesAmdNative),
                n(Unavailable::Rdna4UsesAmdNative),
                n(Unavailable::Rdna4UsesAmdNative),
                R,
                n(Unavailable::Rdna4UsesAmdNative),
                n(Unavailable::Rdna4UsesAmdNative),
                Y,
                Y,
            ],
        ),
        (
            "RX 5700",
            Some(amd(10, 1, 0, false)),
            [
                n(Unavailable::Rdna1NoFsr4),
                n(Unavailable::Rdna1NoFsr4),
                n(Unavailable::Rdna1NoFsr4),
                n(Unavailable::Rdna1NoFsr4),
                n(Unavailable::Rdna1NoFsr4),
                n(Unavailable::Rdna1NoFsr4),
                n(Unavailable::Rdna1NoFsr4),
                Y,
                Y,
            ],
        ),
        (
            "Vega",
            Some(amd(9, 0, 0, false)),
            [
                Y,
                Y,
                Y,
                Y,
                n(Unavailable::NeedsRdna4),
                n(Unavailable::NeedsRdna2),
                Y,
                Y,
                Y,
            ],
        ),
        (
            "GeForce",
            Some(Gpu::new(Vendor::Nvidia, 0x2684, None)),
            [
                Y,
                Y,
                Y,
                Y,
                n(Unavailable::NeedsRdna4),
                n(Unavailable::NeedsAmdGpu),
                Y,
                Y,
                Y,
            ],
        ),
        (
            "Intel Arc",
            Some(Gpu::new(Vendor::Intel, 0x56a0, None)),
            [
                Y,
                Y,
                Y,
                R,
                n(Unavailable::NeedsRdna4),
                n(Unavailable::NeedsAmdGpu),
                Y,
                Y,
                Y,
            ],
        ),
        ("unknown GPU", None, [Y, Y, Y, Y, Y, Y, Y, Y, Y]),
    ];
    for (name, gpu, expected) in cases {
        for (choice, want) in ScalerChoice::EVERY.into_iter().zip(expected) {
            assert_eq!(
                applicable(choice, gpu.as_ref()),
                want,
                "{name}: {}",
                choice.as_str()
            );
        }
    }
    assert!(Applicability::Recommended.allowed());
    assert!(!n(Unavailable::NeedsRdna2).allowed());
}

#[test]
fn the_records_new_strings() {
    assert_eq!(
        records::Fsr4Variant::parse("valve_deck"),
        Some((Fsr4Variant::ValveDeck, false))
    );
    assert_eq!(
        records::Fsr4Variant::parse("amd_lite"),
        Some((Fsr4Variant::AmdLite, false))
    );
    assert_eq!(ScalerChoice::parse("opti_helix"), Some((HELIX, false)));
    assert_eq!(HELIX.upscaler(), ScalerUpscaler::OptiHelix);
    assert_eq!(ScalerUpscaler::OptiHelix.as_str(), "opti_helix");
    assert_eq!(HELIX.variant(), None);
    assert_eq!(VALVE.as_str(), "fsr4:valve_deck");
}

// ---- what an install places and sets -------------------------------------------------------------

/// Everything a choice puts in the game, checked against what the document specifies. `own`:
/// the game has its own `amdxcffx64.dll`, `amdxc64.dll`, `plugins/OptiPatcher.asi`.
fn assert_installed(fx: &Fx, game: &str, choice: ScalerChoice, own: bool) {
    let exe = fx.exe(game);
    let sc = exe.join("ScalerAssistant");
    let layout = fx.layout(game);
    assert_eq!(state(&layout).choice(), Some(choice), "{game} {choice:?}");
    // The OptiScaler DLL under its proxy name.
    let expected_proxy = match choice {
        VALVE => pre10_dll(),
        LITE => nightly_dll(),
        _ => stable_dll(),
    };
    assert_eq!(
        read(proxy(fx, game)),
        expected_proxy,
        "{game} {choice:?} proxy"
    );
    // Files next to the .exe.
    let ffx = match choice {
        VALVE => Some(valve_ffx()),
        LITE => Some(amd_ffx()),
        _ => own.then(|| OWN_FFX.to_vec()),
    };
    let xc64 = match choice {
        VALVE => Some(valve_xc64()),
        _ => own.then(|| OWN_XC64.to_vec()),
    };
    let asi = match choice {
        LITE => Some(patcher()),
        _ => own.then(|| OWN_PATCHER.to_vec()),
    };
    for (rel, want) in [
        ("amdxcffx64.dll", ffx),
        ("amdxc64.dll", xc64),
        ("plugins/OptiPatcher.asi", asi),
    ] {
        match want {
            Some(bytes) => assert_eq!(read(exe.join(rel)), bytes, "{game} {choice:?} {rel}"),
            None => assert!(!exists(exe.join(rel)), "{game} {choice:?} {rel} is there"),
        }
    }
    if own {
        assert_eq!(read(exe.join("plugins/other.asi")), OWN_ASI);
    } else {
        assert_eq!(
            exists(exe.join("plugins")),
            choice == LITE,
            "{game} {choice:?}"
        );
    }
    // The upscaler DLL (the stock one for the three new choices), the other FidelityFX DLLs.
    let release = fx.components.join("optiscaler-0.9.4");
    let pack = fx.components.join("fsr4-rx7000-dll-2026-11-05/exact");
    for name in [
        "amd_fidelityfx_dx12.dll",
        UPSCALER,
        "amd_fidelityfx_framegeneration_dx12.dll",
        "amd_fidelityfx_vk.dll",
    ] {
        let from = if name == UPSCALER && choice == EXACT {
            pack.join(name)
        } else {
            release.join(name)
        };
        assert_eq!(read(sc.join(name)), read(from), "{game} {choice:?} {name}");
    }
    // HelixSR's copies, only for OptiScaler + HelixSR.
    let mod_dir = sc.join("HelixSR-OptiScaler");
    if choice == HELIX {
        let dll = read(&fx.helix.dll);
        assert_eq!(read(mod_dir.join("helixsr.dll")), dll);
        assert_eq!(read(mod_dir.join("helixsr_upscaler.dll")), dll);
    } else {
        assert!(!exists(&mod_dir), "{game} {choice:?}: HelixSR folder left");
    }
    // OptiScaler.ini.
    let int8 = if choice == EXACT { "true" } else { "auto" };
    assert_eq!(ini_value(&exe, "FSR", "Fsr4ForceEnableInt8"), int8);
    let fsr4 = matches!(choice, EXACT | VALVE | LITE);
    assert_eq!(
        ini_value(&exe, "FSR", "Fsr4Update"),
        if fsr4 { "true" } else { "false" }
    );
    let (gpu_support, model, force_model, rdna2, asi_plugins) = (
        ini_value(&exe, "FSR", "Fsr4GpuSupport"),
        ini_value(&exe, "FSR", "Fsr4Model"),
        ini_value(&exe, "FSR", "Fsr4ForceModel"),
        ini_value(&exe, "Plugins", "LoadCustomAmdxc64OnRdna2"),
        ini_value(&exe, "Plugins", "LoadAsiPlugins"),
    );
    match choice {
        VALVE => {
            assert_eq!(force_model, "2");
            assert_eq!(rdna2, "true");
            assert!(neutral(&gpu_support, "auto") && neutral(&model, "auto"));
            assert!(neutral(&asi_plugins, "auto"));
        }
        LITE => {
            assert_eq!(gpu_support, "4");
            assert_eq!(model, "3");
            assert_eq!(force_model, "auto");
            assert_eq!(rdna2, "false");
            assert_eq!(asi_plugins, "true");
        }
        _ => {
            assert!(neutral(&force_model, "auto"), "{force_model}");
            assert!(neutral(&rdna2, "false"), "{rdna2}");
            assert!(neutral(&gpu_support, "auto") && neutral(&model, "auto"));
            assert!(neutral(&asi_plugins, "auto"));
        }
    }
    let at = |dir: &Path, name: &str| win_path(&dir.join(name));
    if choice == HELIX {
        assert_eq!(
            ini_value(&exe, "Libraries", "FfxDx12Path"),
            at(&mod_dir, "helixsr.dll")
        );
        assert_eq!(
            ini_value(&exe, "Libraries", "FfxDx12SRPath"),
            at(&mod_dir, "helixsr_upscaler.dll")
        );
        assert_eq!(ini_value(&exe, "Upscalers", "Dx12Upscaler"), "fsr31");
    } else {
        assert_eq!(
            ini_value(&exe, "Libraries", "FfxDx12Path"),
            at(&sc, "amd_fidelityfx_dx12.dll")
        );
        assert_eq!(
            ini_value(&exe, "Libraries", "FfxDx12SRPath"),
            at(&sc, UPSCALER)
        );
    }
    // The record.
    let record = record_json(&exe);
    let (upscaler, variant) = match choice {
        HELIX => ("opti_helix", Value::Null),
        FSR3 => ("fsr3", Value::Null),
        VALVE => ("fsr4", Value::from("valve_deck")),
        LITE => ("fsr4", Value::from("amd_lite")),
        _ => ("fsr4", Value::from("exact")),
    };
    assert_eq!(record["upscaler"], upscaler);
    assert_eq!(record["variant"], variant);
    assert_eq!(record["tool"], records::TOOL);
    let files = record["files"].as_object().unwrap();
    let placed: Vec<&str> = files
        .keys()
        .map(String::as_str)
        .filter(|k| k.contains('.') && !k.starts_with("amd_fidelityfx") && *k != "OptiScaler.dll")
        .collect();
    let want: &[&str] = match choice {
        VALVE => &["amdxc64.dll", "amdxcffx64.dll"],
        LITE => &["amdxcffx64.dll", "plugins/OptiPatcher.asi"],
        HELIX => &[
            "ScalerAssistant/HelixSR-OptiScaler/helixsr.dll",
            "ScalerAssistant/HelixSR-OptiScaler/helixsr_upscaler.dll",
        ],
        _ => &[],
    };
    assert_eq!(placed, want);
    for (key, hash) in files {
        let file = exe.join(key);
        if key == "OptiScaler.dll" {
            assert_eq!(hash, &sha256_file(proxy(fx, game)));
        } else if file.is_file() {
            assert_eq!(hash, &sha256_file(&file), "{key}");
        }
    }
    let created_dirs: Vec<&str> = record
        .get("created_dirs")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_str().unwrap()).collect())
        .unwrap_or_default();
    let want_dirs: &[&str] = match (choice, own) {
        (LITE, false) => &["plugins"],
        (HELIX, _) => &["ScalerAssistant/HelixSR-OptiScaler"],
        _ => &[],
    };
    assert_eq!(created_dirs, want_dirs, "{game} {choice:?}");
    // Healthy: nothing for `issues` to report, source as expected.
    let plan = plan_scaler(&layout, choice, &inputs(Some(&fx.helix))).unwrap();
    assert_eq!(plan.kind, InstallKind::Repair);
    assert_eq!(
        issues(&state(&layout), &layout, Some(&plan.source())),
        [],
        "{game} {choice:?}"
    );
}

#[test]
fn each_new_choice_places_its_files_and_sets_its_keys() {
    let fx = fx();
    for (game, own) in [("Plain", false), ("OwnDxgi", true), ("IniGame", false)] {
        for choice in [VALVE, LITE, HELIX] {
            let before = snapshot(fx.game(game));
            let plan = fx.plan(game, choice);
            assert_eq!(plan.kind, InstallKind::Install);
            assert_eq!(snapshot(fx.game(game)), before, "planning changed {game}");
            let outcome = install_scaler(&plan, &fx.store).unwrap();
            assert_eq!(outcome.kind, InstallKind::Install);
            assert_eq!(outcome.choice, choice);
            assert_installed(&fx, game, choice, own);
            if own && matches!(choice, VALVE | LITE) {
                assert!(outcome.moved_aside.contains(&"amdxcffx64.dll".to_owned()));
            }
            // A second install of the same choice changes nothing.
            let installed = snapshot(fx.game(game));
            let again = install_scaler(&fx.plan(game, choice), &fx.store).unwrap();
            assert_eq!(again.kind, InstallKind::Repair);
            assert_eq!(snapshot(fx.game(game)), installed, "{game} {choice:?}");
            // Install followed by remove leaves the tree as it was.
            let removed = remove_scaler(&fx.layout(game)).unwrap();
            assert!(!removed.folder_kept);
            assert_eq!(snapshot(fx.game(game)), before, "{game} {choice:?}");
        }
    }
}

#[test]
fn the_sources_are_the_components_that_make_the_choice() {
    let fx = fx();
    assert_eq!(
        fx.plan("Plain", VALVE).source(),
        format!("fsr4-valve-deck-{VALVE_VERSION}")
    );
    assert_eq!(
        fx.plan("Plain", LITE).source(),
        format!("amd-fsr4-lite-{}", amd_driver::COMPONENT_VERSION)
    );
    assert_eq!(fx.plan("Plain", HELIX).source(), "helixsr-legacy-1.9.3");
    assert_eq!(fx.plan("Plain", FSR3).source(), "optiscaler-0.9.4");
    fx.apply("Plain", VALVE);
    let layout = fx.layout("Plain");
    // A newer Valve build makes the install outdated.
    let outdated = issues(&state(&layout), &layout, Some("fsr4-valve-deck-9.9"));
    assert_eq!(outdated, [fgsa_scaler::issues::Issue::Outdated]);
}

#[test]
fn the_helixsr_ini_follows_the_spelling_the_ini_lists() {
    let dir = Path::new("/g/bin");
    let bare = "[Libraries]\nFfxDx12Path=auto\n";
    let out = opti_helix::apply_ini(bare, dir).unwrap();
    assert!(
        out.contains("FfxDx12Path=Z:\\g\\bin\\ScalerAssistant\\HelixSR-OptiScaler\\helixsr.dll")
    );
    assert!(out.contains(
        "FfxDx12SRPath=Z:\\g\\bin\\ScalerAssistant\\HelixSR-OptiScaler\\helixsr_upscaler.dll"
    ));
    assert!(out.contains("[FSR]\nFsr4Update=false"));
    assert!(out.contains("Dx12Upscaler=fsr31"));
    let ffx = "[Upscalers]\n; xess, fsr21, ffx (FSR 3.1 and 4), dlss\nDx12Upscaler=auto\n";
    assert!(
        opti_helix::apply_ini(ffx, dir)
            .unwrap()
            .contains("Dx12Upscaler=ffx")
    );
}

// ---- switching ---------------------------------------------------------------------------------

#[test]
fn switching_among_every_choice_restores_the_original_tree() {
    let fx = fx();
    let chains: [&[ScalerChoice]; 3] = [
        &[EXACT, VALVE, LITE, HELIX, FSR3],
        &[LITE, VALVE, EXACT, HELIX, LITE, FSR3, VALVE],
        &[HELIX, VALVE, HELIX, LITE],
    ];
    for (game, own) in [("Plain", false), ("OwnDxgi", true), ("IniGame", false)] {
        let before = snapshot(fx.game(game));
        for chain in chains {
            for (step, choice) in chain.iter().enumerate() {
                let plan = fx.plan(game, *choice);
                let expected = if step == 0 {
                    InstallKind::Install
                } else {
                    InstallKind::Switch
                };
                assert_eq!(plan.kind, expected, "{game} step {step}");
                let outcome = install_scaler(&plan, &fx.store).unwrap();
                assert_eq!(outcome.kind, expected);
                assert_installed(&fx, game, *choice, own);
            }
            let removed = remove_scaler(&fx.layout(game)).unwrap();
            assert!(!removed.folder_kept);
            assert_eq!(snapshot(fx.game(game)), before, "{game} {chain:?}");
        }
    }
}

#[test]
fn a_switch_swaps_only_what_differs() {
    let fx = fx();
    fx.apply("OwnDxgi", VALVE);
    let exe = fx.exe("OwnDxgi");
    let sc = exe.join("ScalerAssistant");
    let before = snapshot(&exe);
    fx.apply("OwnDxgi", LITE);
    let after = snapshot(&exe);
    let changed: Vec<String> = after
        .iter()
        .filter(|(path, hash)| before.get(*path) != Some(hash))
        .map(|(path, _)| path.to_string_lossy().into_owned())
        .collect();
    let gone: Vec<String> = before
        .keys()
        .filter(|path| !after.contains_key(*path))
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    // The proxy DLL and the shared name change content, the OptiPatcher plugin replaces the
    // game's own (kept in backup/), the ini keys change, `amdxc64.dll` goes back to the game's.
    for expected in [
        "winmm.dll",
        "amdxcffx64.dll",
        "amdxc64.dll",
        "plugins/OptiPatcher.asi",
        "OptiScaler.ini",
        "ScalerAssistant/scaler-install.json",
    ] {
        assert!(
            changed.iter().any(|c| c == expected),
            "{expected}: {changed:?}"
        );
    }
    // Only the backup of the game's `amdxc64.dll` went (it is back in place).
    assert_eq!(gone, ["ScalerAssistant/backup/amdxc64.dll"]);
    // Untouched by the switch: the FidelityFX DLLs, the README, the game's other plugin.
    for name in [
        "amd_fidelityfx_dx12.dll",
        UPSCALER,
        "amd_fidelityfx_framegeneration_dx12.dll",
        "amd_fidelityfx_vk.dll",
        "README.txt",
    ] {
        let rel = PathBuf::from("ScalerAssistant").join(name);
        assert_eq!(before.get(&rel), after.get(&rel), "{name}");
    }
    assert!(sc.is_dir());
    assert_eq!(read(exe.join("plugins/other.asi")), OWN_ASI);
    assert_eq!(read(exe.join("amdxc64.dll")), OWN_XC64);
}

#[test]
fn a_file_the_user_replaced_survives_a_repair_and_a_removal() {
    let fx = fx();
    fx.apply("Plain", VALVE);
    let exe = fx.exe("Plain");
    write(exe.join("amdxc64.dll"), b"MZ the user's own build");
    let plan = fx.plan("Plain", VALVE);
    let outcome = install_scaler(&plan, &fx.store).unwrap();
    assert_eq!(outcome.kept, ["amdxc64.dll"]);
    assert_eq!(read(exe.join("amdxc64.dll")), b"MZ the user's own build");
    // A choice that does not place the file leaves the user's copy alone.
    fx.apply("Plain", FSR3);
    assert_eq!(read(exe.join("amdxc64.dll")), b"MZ the user's own build");
    remove_scaler(&fx.layout("Plain")).unwrap();
    assert_eq!(read(exe.join("amdxc64.dll")), b"MZ the user's own build");
}

#[test]
fn a_game_that_put_its_own_file_back_is_repaired() {
    let fx = fx();
    fx.apply("OwnDxgi", VALVE);
    let exe = fx.exe("OwnDxgi");
    // Steam's "verify files": the game's own amdxcffx64.dll is back over ours.
    write(exe.join("amdxcffx64.dll"), OWN_FFX);
    let layout = fx.layout("OwnDxgi");
    let outcome = install_scaler(&fx.plan("OwnDxgi", VALVE), &fx.store).unwrap();
    assert!(outcome.kept.is_empty());
    assert_eq!(read(exe.join("amdxcffx64.dll")), valve_ffx());
    assert_eq!(issues(&state(&layout), &layout, None), []);
    remove_scaler(&layout).unwrap();
    assert_eq!(read(exe.join("amdxcffx64.dll")), OWN_FFX);
}

#[test]
fn a_missing_placed_file_is_reported() {
    let fx = fx();
    fx.apply("Plain", LITE);
    let exe = fx.exe("Plain");
    fs::remove_file(exe.join("plugins/OptiPatcher.asi")).unwrap();
    let layout = fx.layout("Plain");
    assert_eq!(
        issues(&state(&layout), &layout, None),
        [fgsa_scaler::issues::Issue::FilesReplaced]
    );
    // Repairing puts it back.
    fx.apply("Plain", LITE);
    assert_eq!(read(exe.join("plugins/OptiPatcher.asi")), patcher());
    assert!(matches!(
        state(&layout),
        InstallState::Scaler {
            variant: Some(Fsr4Variant::AmdLite),
            ..
        }
    ));
    remove_scaler(&layout).unwrap();
}

// ---- failures ----------------------------------------------------------------------------------

#[test]
fn a_failure_at_any_step_leaves_the_game_as_it_was() {
    let fx = fx();
    for game in ["Plain", "OwnDxgi", "IniGame"] {
        let pristine = snapshot(fx.game(game));
        let mut installed = pristine.clone();
        let mut previous: Option<ScalerChoice> = None;
        for choice in [VALVE, LITE, HELIX, VALVE, FSR3] {
            let plan = fx.plan(game, choice);
            assert!(!plan.actions.is_empty());
            for step in 0..plan.actions.len() {
                assert!(
                    install_scaler_failing_at(&plan, &fx.store, step).is_err(),
                    "{game} {previous:?} -> {choice:?} step {step}"
                );
                assert_eq!(
                    snapshot(fx.game(game)),
                    installed,
                    "{game} {previous:?} -> {choice:?} step {step}"
                );
            }
            install_scaler(&plan, &fx.store).unwrap();
            installed = snapshot(fx.game(game));
            previous = Some(choice);
        }
        let layout = fx.layout(game);
        let mut step = 0;
        while remove_scaler_failing_at(&layout, step).is_err() {
            assert_eq!(
                snapshot(fx.game(game)),
                installed,
                "{game} remove step {step}"
            );
            step += 1;
        }
        assert!(step > 3);
        assert_eq!(snapshot(fx.game(game)), pristine, "{game}");
    }
}

#[test]
fn a_failed_removal_of_the_new_choices_restores_them() {
    let fx = fx();
    for choice in [VALVE, LITE, HELIX] {
        fx.apply("OwnDxgi", choice);
        let installed = snapshot(fx.game("OwnDxgi"));
        let layout = fx.layout("OwnDxgi");
        let mut step = 0;
        while remove_scaler_failing_at(&layout, step).is_err() {
            assert_eq!(
                snapshot(fx.game("OwnDxgi")),
                installed,
                "{choice:?} step {step}"
            );
            step += 1;
        }
    }
}

// ---- refusals ----------------------------------------------------------------------------------

#[test]
fn the_new_choices_refuse_what_they_cannot_serve() {
    let fx = fx();
    let before = snapshot(&fx.common);
    let vk = fx.layout("VkGame");
    assert_eq!(vk.api, Some(Api::Vulkan));
    for choice in [VALVE, LITE] {
        assert!(matches!(
            plan_scaler(&vk, choice, &inputs(Some(&fx.helix))),
            Err(InstallError::NotDx12(Api::Vulkan))
        ));
    }
    assert!(matches!(
        plan_scaler(&vk, HELIX, &inputs(Some(&fx.helix))),
        Err(InstallError::OptiHelix(Refusal::NotDx12(Api::Vulkan)))
    ));
    // The choices Scaler Assistant has still work in a Vulkan game.
    plan_scaler(&vk, EXACT, &inputs(None)).unwrap();

    let dx12 = fx.layout("Plain");
    let none = PlanInputs::new(ComponentId::new("optiscaler", "0.9.4"));
    assert!(matches!(
        plan_scaler(&dx12, VALVE, &none),
        Err(InstallError::ComponentMissing(ComponentRole::ValveDeck))
    ));
    assert!(matches!(
        plan_scaler(&dx12, LITE, &none),
        Err(InstallError::ComponentMissing(
            ComponentRole::OptiScalerNightly
        ))
    ));
    let no_patcher = PlanInputs {
        variant_components: VariantComponents {
            optipatcher: None,
            ..inputs(None).variant_components
        },
        ..inputs(None)
    };
    assert!(matches!(
        plan_scaler(&dx12, LITE, &no_patcher),
        Err(InstallError::ComponentMissing(ComponentRole::OptiPatcher))
    ));
    assert!(matches!(
        plan_scaler(&dx12, HELIX, &inputs(None)),
        Err(InstallError::NoHelixSr)
    ));
    // A component that is not downloaded (completely) stops the install, not the plan.
    let missing = PlanInputs {
        variant_components: VariantComponents {
            valve_deck: Some(ComponentId::new(variants::KEY_VALVE_DECK, "0.0")),
            ..inputs(None).variant_components
        },
        ..inputs(None)
    };
    let plan = plan_scaler(&dx12, VALVE, &missing).unwrap();
    assert!(matches!(
        install_scaler(&plan, &fx.store),
        Err(InstallError::ComponentNotReady { .. })
    ));
    // A component file that is gone.
    fs::remove_file(
        fx.components
            .join(format!("optipatcher-{PATCHER_VERSION}"))
            .join(variants::OPTIPATCHER_MEMBER),
    )
    .unwrap();
    let plan = fx.plan("Plain", LITE);
    assert!(matches!(
        install_scaler(&plan, &fx.store),
        Err(InstallError::ComponentNotReady { .. })
    ));
    assert_eq!(snapshot(&fx.common), before);
}

#[test]
fn helixsr_folders_are_checked() {
    let tmp = TestDir::new();
    let inspect = |name: &str| helixsr::inspect(&tmp.join(name)).unwrap();

    make_helixsr(&tmp.join("ok"), "1.9.3", true);
    let ok = inspect("ok");
    let placement = opti_helix::prepare(&ok, Some(Api::Dx12)).unwrap();
    assert_eq!(placement.version, "1.9.3");
    assert_eq!(
        placement.files,
        [
            (
                "ScalerAssistant/HelixSR-OptiScaler/helixsr.dll".to_owned(),
                ok.dll.clone()
            ),
            (
                "ScalerAssistant/HelixSR-OptiScaler/helixsr_upscaler.dll".to_owned(),
                ok.dll.clone()
            )
        ]
    );
    assert_eq!(placement.files.len(), opti_helix::placed_names().len());
    // The API is only a refusal when it is known.
    assert!(opti_helix::prepare(&ok, None).is_ok());
    assert_eq!(
        opti_helix::prepare(&ok, Some(Api::Dx11)),
        Err(Refusal::NotDx12(Api::Dx11))
    );
    make_helixsr(&tmp.join("old18"), "1.8.0", true);
    assert!(opti_helix::prepare(&inspect("old18"), None).is_ok());

    make_helixsr(&tmp.join("unbuilt"), "1.9.3", false);
    assert_eq!(
        opti_helix::prepare(&inspect("unbuilt"), None),
        Err(Refusal::NotBuilt)
    );
    make_helixsr(&tmp.join("old"), "1.7.0", true);
    assert_eq!(
        opti_helix::prepare(&inspect("old"), None),
        Err(Refusal::TooOld("1.7.0".into()))
    );
    make_helixsr_modern(&tmp.join("modern"), &HelixModern::default());
    assert!(matches!(
        opti_helix::prepare(&inspect("modern"), None),
        Err(Refusal::WrongGeneration {
            layout: helixsr::Layout::Modern,
            ..
        })
    ));
    // Not a HelixSR DLL at all.
    make_helixsr(&tmp.join("nothelix"), "1.9.3", true);
    write(tmp.join("nothelix/amd_fidelityfx_dx12.dll"), b"MZ plain");
    assert_eq!(
        opti_helix::prepare(&inspect("nothelix"), None),
        Err(Refusal::NotHelixSr)
    );

    // Through the installer: the refusal comes with the plan, the game stays as it is.
    let fx = fx();
    let before = snapshot(&fx.common);
    let unbuilt = inspect("unbuilt");
    let modern = inspect("modern");
    for (folder, wanted) in [
        (&unbuilt, Refusal::NotBuilt),
        (
            &modern,
            Refusal::WrongGeneration {
                version: Some("2.0.0".into()),
                layout: helixsr::Layout::Modern,
            },
        ),
    ] {
        match plan_scaler(&fx.layout("Plain"), HELIX, &inputs(Some(folder))) {
            Err(InstallError::OptiHelix(found)) => assert_eq!(found, wanted),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(snapshot(&fx.common), before);
}

// ---- AMD's driver installer --------------------------------------------------------------------

fn seven_zip() -> Option<SevenZipTool> {
    let tool = find_seven_zip(
        std::env::var_os("FGSA_7Z").as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
    .filter(|t| !t.bsdtar);
    if tool.is_none() {
        eprintln!("skipped: no 7-Zip to build the fake installer with");
    }
    tool
}

struct Installer {
    _tmp: TestDir,
    archive: PathBuf,
    store: Store,
    tool: SevenZipTool,
    dll: Vec<u8>,
    size: u64,
}

/// A tiny 7z archive standing in for AMD's installer: the DLL at a deep path and a decoy of
/// the same name (another driver package) of another size.
fn installer(with_member: bool) -> Option<Installer> {
    let tool = seven_zip()?;
    let tmp = TestDir::new();
    let src = tmp.join("src");
    let dll = fake_dll(&["AMD amdxcffx64 4.1.2", "fake driver DLL"]);
    write(
        src.join("Packages/Drivers/Display/WT6A_INF/B4/readme.txt"),
        "x",
    );
    if with_member {
        write(
            src.join("Packages/Drivers/Display/WT6A_INF/B4/amdxcffx64.dll"),
            &dll,
        );
        write(
            src.join("Packages/Other/amdxcffx64.dll"),
            b"MZ an older one",
        );
    }
    let archive = tmp.join("installer.exe");
    let status = Command::new(&tool.program)
        .current_dir(&src)
        .args(["a", "-t7z", "-bso0", "-bsp0"])
        .arg(&archive)
        .arg("*")
        .status()
        .unwrap();
    assert!(status.success());
    let size = fs::metadata(&archive).unwrap().len();
    Some(Installer {
        store: Store::new(tmp.join("store")),
        archive,
        tool,
        dll,
        size,
        _tmp: tmp,
    })
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn spec_for(i: &Installer, hash: Option<String>) -> DriverSpec {
    DriverSpec {
        url: "https://example.invalid/amd.exe",
        installer_size: i.size,
        member: "amdxcffx64.dll",
        dll_size: i.dll.len() as u64,
        dll_sha256: hash.map(leak),
        component_version: "4.1.2-test",
    }
}

fn store_leftovers(store: &Store) -> Vec<String> {
    let Ok(read) = fs::read_dir(store.root()) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn the_constants_are_the_documents() {
    assert_eq!(
        amd_driver::INSTALLER_URL,
        "https://drivers.amd.com/drivers/whql-amd-software-adrenalin-edition-26.10.1-win11-c.exe"
    );
    assert_eq!(amd_driver::INSTALLER_SIZE, 1_782_243_424);
    assert_eq!(amd_driver::DLL_SIZE, 85_684_104);
    let spec = DriverSpec::ADRENALIN_26_10_1;
    assert_eq!(spec.url, amd_driver::INSTALLER_URL);
    assert_eq!(
        spec.dll_sha256,
        Some("c33a287f3048bf02311cae430b6a977500b94ca7b315cd7bff751e6b03e483e3")
    );
    assert_eq!(amd_driver::COMPONENT_KEY, "amd-fsr4-lite");
}

#[test]
fn the_dll_is_cut_out_of_the_installer_and_verified() {
    let Some(i) = installer(true) else { return };
    let expected = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(&i.dll))
    };
    let spec = spec_for(&i, Some(expected.clone()));
    assert!(!is_ready(&i.store, &spec));
    let result = extract_lite(&i.archive, &spec, &i.store, Some(&i.tool)).unwrap();
    let Extracted::Verified { path, sha256 } = result else {
        panic!("not verified");
    };
    assert_eq!(sha256, expected);
    assert_eq!(read(&path), i.dll);
    assert_eq!(
        path,
        i.store
            .path(amd_driver::COMPONENT_KEY, "4.1.2-test", "amdxcffx64.dll")
    );
    assert!(i.store.ready(
        amd_driver::COMPONENT_KEY,
        "4.1.2-test",
        &["amdxcffx64.dll".to_owned()]
    ));
    assert!(is_ready(&i.store, &spec));
    // Nothing but the component is left in the store, and a second run replaces it.
    assert_eq!(
        store_leftovers(&i.store),
        [format!("{}-4.1.2-test", amd_driver::COMPONENT_KEY)]
    );
    extract_lite(&i.archive, &spec, &i.store, Some(&i.tool)).unwrap();
    assert!(is_ready(&i.store, &spec));
}

#[test]
fn the_extracted_component_installs_amd_lite() {
    let Some(i) = installer(true) else { return };
    let expected = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(&i.dll))
    };
    let spec = spec_for(&i, Some(expected));
    extract_lite(&i.archive, &spec, &i.store, Some(&i.tool)).unwrap();

    let fx = fx();
    // The extracted component goes next to the others.
    let amd_dir = i.store.folder(amd_driver::COMPONENT_KEY, "4.1.2-test");
    let target = fx
        .components
        .join(format!("{}-4.1.2-test", amd_driver::COMPONENT_KEY));
    fs::create_dir_all(&target).unwrap();
    for name in ["amdxcffx64.dll", RECORD_FILE] {
        fs::copy(amd_dir.join(name), target.join(name)).unwrap();
    }
    let mut with = inputs(Some(&fx.helix));
    with.variant_components.amd_lite = Some(ComponentId::new(variants::KEY_AMD_LITE, "4.1.2-test"));
    let before = snapshot(fx.game("Plain"));
    let plan = plan_scaler(&fx.layout("Plain"), LITE, &with).unwrap();
    install_scaler(&plan, &fx.store).unwrap();
    assert_eq!(read(fx.exe("Plain").join("amdxcffx64.dll")), i.dll);
    remove_scaler(&fx.layout("Plain")).unwrap();
    assert_eq!(snapshot(fx.game("Plain")), before);
}

#[test]
fn a_wrong_installer_size_stops_before_anything_is_extracted() {
    let Some(i) = installer(true) else { return };
    let mut spec = spec_for(&i, None);
    spec.installer_size += 1;
    match extract_lite(&i.archive, &spec, &i.store, Some(&i.tool)) {
        Err(DriverError::InstallerSize { expected, found }) => {
            assert_eq!(expected, i.size + 1);
            assert_eq!(found, i.size);
        }
        other => panic!("{other:?}"),
    }
    assert!(!i.store.root().exists());
    // A file that is not there at all.
    let gone = i.archive.with_file_name("gone.exe");
    assert!(matches!(
        extract_lite(&gone, &spec_for(&i, None), &i.store, Some(&i.tool)),
        Err(DriverError::Io { .. })
    ));
}

#[test]
fn a_dll_with_the_wrong_hash_is_not_kept() {
    let Some(i) = installer(true) else { return };
    let wrong = "0".repeat(64);
    let spec = spec_for(&i, Some(wrong.clone()));
    match extract_lite(&i.archive, &spec, &i.store, Some(&i.tool)) {
        Err(DriverError::HashMismatch {
            expected, found, ..
        }) => {
            assert_eq!(expected, wrong);
            assert_ne!(found, wrong);
            assert_eq!(found.len(), 64);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(store_leftovers(&i.store), Vec::<String>::new());
    assert!(!is_ready(&i.store, &spec));
}

#[test]
fn a_dll_of_the_wrong_size_or_none_is_refused() {
    let Some(i) = installer(true) else { return };
    let mut spec = spec_for(&i, None);
    spec.dll_size += 5;
    match extract_lite(&i.archive, &spec, &i.store, Some(&i.tool)) {
        Err(DriverError::DllSize {
            expected,
            mut found,
            ..
        }) => {
            assert_eq!(expected, i.dll.len() as u64 + 5);
            found.sort_unstable();
            assert_eq!(found, [b"MZ an older one".len() as u64, i.dll.len() as u64]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(store_leftovers(&i.store), Vec::<String>::new());

    let Some(none) = installer(false) else { return };
    assert!(matches!(
        extract_lite(&none.archive, &spec_for(&none, None), &none.store, Some(&none.tool)),
        Err(DriverError::MemberNotFound(name)) if name == "amdxcffx64.dll"
    ));
}

#[test]
fn without_a_recorded_hash_the_result_is_unverified_and_nothing_is_ready() {
    let Some(i) = installer(true) else { return };
    let spec = spec_for(&i, None);
    let result = extract_lite(&i.archive, &spec, &i.store, Some(&i.tool)).unwrap();
    let Extracted::Unverified(pending) = result else {
        panic!("verified without a hash");
    };
    let expected = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(&i.dll))
    };
    assert_eq!(pending.sha256, expected);
    assert_eq!(pending.size, i.dll.len() as u64);
    assert_eq!(read(&pending.path), i.dll);
    // Not ready: no component folder exists.
    assert!(!is_ready(&i.store, &spec));
    assert!(
        !i.store
            .folder(amd_driver::COMPONENT_KEY, "4.1.2-test")
            .exists()
    );
    assert!(!i.store.ready(amd_driver::COMPONENT_KEY, "4.1.2-test", &[]));

    // The user accepts the hash: now it is ready.
    let path = accept_unverified(&i.store, &spec, &pending).unwrap();
    assert_eq!(read(&path), i.dll);
    assert!(is_ready(&i.store, &spec));
    assert!(!pending.path.exists());
    assert_eq!(
        store_leftovers(&i.store),
        [format!("{}-4.1.2-test", amd_driver::COMPONENT_KEY)]
    );
    let record: ComponentRecord = serde_json::from_slice(&read(
        i.store
            .folder(amd_driver::COMPONENT_KEY, "4.1.2-test")
            .join(RECORD_FILE),
    ))
    .unwrap();
    assert_eq!(record.files["amdxcffx64.dll"], expected);
}

#[test]
fn an_unverified_dll_that_changed_or_was_declined_does_not_enter_the_store() {
    let Some(i) = installer(true) else { return };
    let spec = spec_for(&i, None);
    let Extracted::Unverified(pending) =
        extract_lite(&i.archive, &spec, &i.store, Some(&i.tool)).unwrap()
    else {
        panic!("verified without a hash");
    };
    write(&pending.path, b"MZ swapped after the hash was shown");
    assert!(matches!(
        accept_unverified(&i.store, &spec, &pending),
        Err(DriverError::HashMismatch { .. })
    ));
    assert!(!is_ready(&i.store, &spec));
    discard_unverified(&pending);
    assert_eq!(store_leftovers(&i.store), Vec::<String>::new());
}

#[test]
fn a_fake_tool_that_fails_is_reported() {
    let Some(i) = installer(true) else { return };
    let tool = SevenZipTool {
        program: PathBuf::from("/bin/false"),
        bsdtar: false,
    };
    assert!(matches!(
        extract_lite(&i.archive, &spec_for(&i, None), &i.store, Some(&tool)),
        Err(DriverError::Extract(_))
    ));
    assert_eq!(store_leftovers(&i.store), Vec::<String>::new());
}
