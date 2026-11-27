#![allow(clippy::unwrap_used)]
//! Install / switch / repair / remove of FSR 4 and FSR 3 through OptiScaler, the install record
//! and install-state detection. Ported from scaler-assistant's `tests/test_core.py` (FsrTest)
//! plus byte-identity, rollback and interoperability cases.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use fgsa_scaler::ini::win_path;
use fgsa_scaler::installer::{
    Action, ComponentId, InstallError, InstallKind, InstallOutcome, PlanInputs, ScalerPlan,
    install_scaler, install_scaler_failing_at, plan_scaler, remove_scaler,
    remove_scaler_failing_at,
};
use fgsa_scaler::issues::{HelixSrKind, InstallState, Issue, issues, state};
use fgsa_scaler::layout::{GameLayout, Platform, detect_layout};
use fgsa_scaler::naming::NameReason;
use fgsa_scaler::records::{
    self, Fsr4Variant, INSTALLED_BY, IniOrigin, ScalerChoice, ScalerRecord, ScalerUpscaler, TOOL,
};
use fgsa_testkit::helixsr::{
    ComponentSpec, fsr4_component, helixsr_dll, make_components, optiscaler_component,
    write_component,
};
use fgsa_testkit::steam::{FakeSteam, GameSpec};
use fgsa_testkit::{TestDir, fake_dll, sha256_file, snapshot, write};
use fgsa_updater::store::{ComponentRecord, RECORD_FILE, Store};
use serde_json::{Value, json};

const EXACT: ScalerChoice = ScalerChoice::Fsr4(Fsr4Variant::Exact);
const LOSSY: ScalerChoice = ScalerChoice::Fsr4(Fsr4Variant::Lossy);
const LITE: ScalerChoice = ScalerChoice::Fsr4(Fsr4Variant::Lite);
const LITE_LOSSY: ScalerChoice = ScalerChoice::Fsr4(Fsr4Variant::LiteLossy);
const NATIVE: ScalerChoice = ScalerChoice::Fsr4(Fsr4Variant::Native);
const FSR3: ScalerChoice = ScalerChoice::Fsr3;
const UPSCALER: &str = "amd_fidelityfx_upscaler_dx12.dll";
const PACK_VERSION: &str = "dll-2026-11-05";
const USER_INI: &str = "[Upscalers]\nDx12Upscaler=xess\n; the user's own settings\n";

struct Fx {
    _tmp: TestDir,
    common: PathBuf,
    components: PathBuf,
    store: Store,
}

/// Writes the store's record file for a component folder made by `write_component`.
fn register(root: &Path, spec: &ComponentSpec) {
    let base = root.join(spec.folder_name());
    let mut files = BTreeMap::new();
    for member in &spec.members {
        files.insert(member.clone(), sha256_file(base.join(member)));
    }
    let record = ComponentRecord {
        key: spec.key.clone(),
        version: spec.version.clone(),
        url: String::new(),
        files,
    };
    write(
        base.join(RECORD_FILE),
        serde_json::to_string(&record).unwrap(),
    );
}

fn fx() -> Fx {
    let tmp = TestDir::new();
    let steam = tmp.join("Steam");
    let mut fake = FakeSteam::standard(steam.clone());
    fake.add_game(
        GameSpec::new(400, "IniGame")
            .exe("bin/game.exe")
            .padding(2000)
            .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"])
            .file("bin/OptiScaler.ini", USER_INI),
    )
    .add_game(
        GameSpec::new(500, "VkGame")
            .exe("bin/game.exe")
            .imports(&["vulkan-1.dll"])
            .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"]),
    );
    fake.build();
    let components = tmp.join("components");
    make_components(&components);
    register(&components, &optiscaler_component());
    for pack in ["rx7000", "rx6000", "igpu-rdna3", "igpu-rdna2"] {
        register(&components, &fsr4_component(pack));
    }
    Fx {
        common: steam.join("steamapps/common"),
        store: Store::new(&components),
        components,
        _tmp: tmp,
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
        plan_scaler(&self.layout(game), choice, &inputs()).unwrap()
    }

    fn apply(&self, game: &str, choice: ScalerChoice) -> InstallOutcome {
        install_scaler(&self.plan(game, choice), &self.store).unwrap()
    }
}

fn opti_id() -> ComponentId {
    ComponentId::new("optiscaler", "0.9.4")
}

fn pack_id(pack: &str) -> ComponentId {
    ComponentId::new(format!("fsr4-{pack}"), PACK_VERSION)
}

/// An RX 7900: FSR 4 from the rx7000 pack, forced INT8.
fn inputs() -> PlanInputs<'static> {
    PlanInputs {
        fsr4_pack: Some(pack_id("rx7000")),
        force_int8: true,
        ..PlanInputs::new(opti_id())
    }
}

fn read(path: impl AsRef<Path>) -> Vec<u8> {
    fs::read(path).unwrap()
}

fn pack_dll(pack: &str, folder: &str) -> Vec<u8> {
    let member = format!("{folder}/{UPSCALER}");
    fake_dll(&["ffxCreateContext", &format!("fsr4-{pack}"), &member])
}

fn opti_dll(member: &str) -> Vec<u8> {
    fake_dll(&["ffxCreateContext", "optiscaler", member])
}

fn record_json(exe: &Path) -> Value {
    serde_json::from_slice(&read(records::record_path(exe))).unwrap()
}

fn choice_of(layout: &GameLayout) -> Option<ScalerChoice> {
    state(layout).choice()
}

/// Running as root ignores permission bits: the permission tests then have nothing to test.
fn permissions_enforced(dir: &Path) -> bool {
    let probe = dir.join("probe");
    fs::create_dir(&probe).unwrap();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o555)).unwrap();
    let enforced = fs::write(probe.join("x"), b"x").is_err();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&probe).unwrap();
    enforced
}

// ---- byte identity ---------------------------------------------------------------------------

#[test]
fn every_choice_in_every_kind_of_game_is_removed_byte_for_byte() {
    let fx = fx();
    let games = [
        ("FsrGame", "dxgi.dll", NameReason::Default),
        ("DlssGame", "winmm.dll", NameReason::Taken),
        ("IniGame", "dxgi.dll", NameReason::Default),
        ("VkGame", "winmm.dll", NameReason::Vulkan),
    ];
    for (game, name, reason) in games {
        for choice in ScalerChoice::ALL {
            let before = snapshot(fx.game(game));
            let layout = fx.layout(game);
            let plan = plan_scaler(&layout, choice, &inputs()).unwrap();
            assert_eq!(
                (plan.optiscaler_name.as_str(), plan.name_reason),
                (name, reason)
            );
            assert_eq!(plan.kind, InstallKind::Install);
            assert_eq!(snapshot(fx.game(game)), before, "planning changed {game}");
            let outcome = install_scaler(&plan, &fx.store).unwrap();
            assert_eq!(outcome.kind, InstallKind::Install);
            let exe = layout.exe_dir.clone().unwrap();
            assert_eq!(choice_of(&layout), Some(choice), "{game} {choice:?}");
            assert_eq!(
                issues(&state(&layout), &layout, Some(&plan.source())),
                [],
                "{game} {choice:?}"
            );
            if game == "IniGame" {
                assert_eq!(outcome.ini, IniOrigin::Edited);
                assert_eq!(
                    read(exe.join("ScalerAssistant/backup/OptiScaler.ini")),
                    USER_INI.as_bytes()
                );
            } else {
                assert_eq!(outcome.ini, IniOrigin::Created);
            }
            let removed = remove_scaler(&layout).unwrap();
            assert!(!removed.folder_kept);
            assert_eq!(snapshot(fx.game(game)), before, "{game} {choice:?}");
            assert_eq!(state(&layout), InstallState::NotInstalled);
        }
    }
}

#[test]
fn fsr4_install_switch_and_remove_put_everything_back() {
    let fx = fx();
    let before = snapshot(fx.game("DlssGame"));
    let bin = fx.game("DlssGame/bin");
    let sc = bin.join("ScalerAssistant");
    let layout = fx.layout("DlssGame");
    let plan = fx.plan("DlssGame", EXACT);
    assert_eq!(
        (plan.optiscaler_name.as_str(), plan.name_reason),
        ("winmm.dll", NameReason::Taken)
    );
    assert_eq!(plan.override_add.as_deref(), Some("winmm.dll"));
    assert_eq!(plan.source(), "fsr4-rx7000-dll-2026-11-05");

    let outcome = install_scaler(&plan, &fx.store).unwrap();
    assert_eq!(outcome.override_add.as_deref(), Some("winmm.dll"));
    assert_eq!(
        read(bin.join("dxgi.dll")),
        fake_dll(&["the game's own dxgi"])
    );
    assert_eq!(read(bin.join("winmm.dll")), b"MZ OptiScaler 0.9.4");
    assert_eq!(read(sc.join(UPSCALER)), pack_dll("rx7000", "exact"));
    let ini = String::from_utf8(read(bin.join("OptiScaler.ini"))).unwrap();
    let win = win_path(&sc);
    for line in [
        "Dx12Upscaler=fsr31".to_string(),
        "Dx11Upscaler=fsr31_12".into(),
        "VulkanUpscaler=fsr31_12".into(),
        "UpscalerIndex=0".into(),
        "Fsr4Update=true".into(),
        "Fsr4ForceEnableInt8=true".into(),
        format!("FfxDx12Path={win}\\amd_fidelityfx_dx12.dll"),
        format!("FfxDx12SRPath={win}\\amd_fidelityfx_upscaler_dx12.dll"),
        format!("FfxDx12FGPath={win}\\amd_fidelityfx_framegeneration_dx12.dll"),
        format!("FfxVkPath={win}\\amd_fidelityfx_vk.dll"),
        "Scale=auto".into(),
    ] {
        assert!(
            ini.contains(&format!("{line}\r\n")),
            "{line} missing in {ini}"
        );
    }
    let expected = pack_id("rx7000").source();
    match state(&layout) {
        InstallState::Scaler {
            upscaler,
            variant,
            optiscaler_name,
            source,
            legacy_variant,
            installed_by,
            ..
        } => {
            assert_eq!(upscaler, ScalerUpscaler::Fsr4);
            assert_eq!(variant, Some(Fsr4Variant::Exact));
            assert_eq!(optiscaler_name, "winmm.dll");
            assert_eq!(source, expected);
            assert!(!legacy_variant);
            assert_eq!(installed_by, INSTALLED_BY);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(issues(&state(&layout), &layout, Some(&expected)), []);

    let installed = snapshot(fx.game("DlssGame"));
    let outcome = fx.apply("DlssGame", LOSSY);
    assert_eq!(outcome.kind, InstallKind::Switch);
    assert_eq!(read(sc.join(UPSCALER)), pack_dll("rx7000", "lossy"));
    assert_eq!(choice_of(&layout), Some(LOSSY));
    // A switch between FSR 4 variants changes only the upscaler DLL and the record.
    let switched = snapshot(fx.game("DlssGame"));
    let changed: Vec<_> = installed
        .iter()
        .filter(|(k, v)| switched.get(*k) != Some(v))
        .map(|(k, _)| k.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(changed, [UPSCALER, "scaler-install.json"]);

    fx.apply("DlssGame", LITE);
    assert_eq!(read(sc.join(UPSCALER)), pack_dll("rx7000", "4.1.2l-exact"));
    assert_eq!(choice_of(&layout), Some(LITE));
    fx.apply("DlssGame", LITE_LOSSY);
    assert_eq!(read(sc.join(UPSCALER)), pack_dll("rx7000", "4.1.2l-lossy"));
    assert_eq!(choice_of(&layout), Some(LITE_LOSSY));

    // A game set up with Lossy2 of dll-2026-10-22: shown as outdated, updated to Lossy.
    let mut data = record_json(&bin);
    data["variant"] = json!("lossy2");
    data["source"] = json!("fsr4-rx7000-dll-2026-10-22");
    write(records::record_path(&bin), data.to_string());
    let current = state(&layout);
    assert_eq!(current.choice(), Some(LOSSY));
    assert!(matches!(
        current,
        InstallState::Scaler {
            legacy_variant: true,
            ..
        }
    ));
    assert_eq!(
        issues(&current, &layout, Some(&expected)),
        [Issue::Outdated]
    );
    assert_eq!(issues(&current, &layout, None), [Issue::Outdated]);
    fx.apply("DlssGame", current.choice().unwrap());
    assert_eq!(read(sc.join(UPSCALER)), pack_dll("rx7000", "lossy"));
    assert_eq!(choice_of(&layout), Some(LOSSY));
    assert_eq!(issues(&state(&layout), &layout, Some(&expected)), []);
    let ini = String::from_utf8(read(bin.join("OptiScaler.ini"))).unwrap();
    assert!(ini.contains("Fsr4ForceEnableInt8=true\r\n"));

    let outcome = fx.apply("DlssGame", FSR3);
    assert_eq!(outcome.kind, InstallKind::Switch);
    let ini = String::from_utf8(read(bin.join("OptiScaler.ini"))).unwrap();
    for line in [
        "Dx11Upscaler=fsr31\r\n",
        "VulkanUpscaler=fsr31\r\n",
        "UpscalerIndex=1\r\n",
        "Fsr4Update=false\r\n",
        "Fsr4ForceEnableInt8=auto\r\n",
    ] {
        assert!(ini.contains(line), "{line}");
    }
    assert_eq!(read(sc.join(UPSCALER)), opti_dll(UPSCALER));
    assert_eq!(record_json(&bin)["variant"], Value::Null);
    assert_eq!(record_json(&bin)["source"], json!("optiscaler-0.9.4"));

    let removed = remove_scaler(&layout).unwrap();
    assert_eq!(removed.override_remove.as_deref(), Some("winmm.dll"));
    assert_eq!(snapshot(fx.game("DlssGame")), before);
    assert_eq!(state(&layout), InstallState::NotInstalled);
}

#[test]
fn exact_lossy_fsr3_then_remove_restores_the_original_tree() {
    let fx = fx();
    // A game with its own dxgi.dll that OptiScaler takes the place of (picked by hand) and its
    // own OptiScaler.ini.
    write(fx.game("IniGame/bin/dxgi.dll"), fake_dll(&["own dxgi"]));
    let before = snapshot(fx.game("IniGame"));
    let layout = fx.layout("IniGame");
    let by_hand = PlanInputs {
        chosen_name: Some("dxgi.dll"),
        ..inputs()
    };
    for (choice, kind) in [
        (EXACT, InstallKind::Install),
        (LOSSY, InstallKind::Switch),
        (FSR3, InstallKind::Switch),
        (FSR3, InstallKind::Repair),
    ] {
        let plan = plan_scaler(&layout, choice, &by_hand).unwrap();
        assert_eq!(plan.kind, kind);
        assert_eq!(plan.override_add, None);
        install_scaler(&plan, &fx.store).unwrap();
        assert_eq!(choice_of(&layout), Some(choice));
    }
    let bin = fx.game("IniGame/bin");
    assert_eq!(
        read(bin.join("ScalerAssistant/backup/dxgi.dll")),
        fake_dll(&["own dxgi"])
    );
    let removed = remove_scaler(&layout).unwrap();
    assert_eq!(removed.restored, ["dxgi.dll"]);
    assert_eq!(removed.override_remove, None);
    assert_eq!(snapshot(fx.game("IniGame")), before);
}

// ---- failures ---------------------------------------------------------------------------------

/// Every step of an install, a switch, a rename and a removal fails once: each time the game
/// is exactly as before the attempt.
#[test]
fn a_failure_at_any_step_leaves_the_game_as_it_was() {
    let fx = fx();
    write(fx.game("IniGame/bin/dxgi.dll"), fake_dll(&["own dxgi"]));
    let layout = fx.layout("IniGame");
    let by_hand = PlanInputs {
        chosen_name: Some("dxgi.dll"),
        ..inputs()
    };
    let pristine = snapshot(fx.game("IniGame"));
    let plan = plan_scaler(&layout, EXACT, &by_hand).unwrap();
    assert!(plan.actions.len() > 10, "{:?}", plan.actions);
    for step in 0..plan.actions.len() {
        assert!(install_scaler_failing_at(&plan, &fx.store, step).is_err());
        assert_eq!(
            snapshot(fx.game("IniGame")),
            pristine,
            "install step {step}"
        );
    }
    install_scaler(&plan, &fx.store).unwrap();
    let installed = snapshot(fx.game("IniGame"));

    let switch = plan_scaler(&layout, FSR3, &by_hand).unwrap();
    for step in 0..switch.actions.len() {
        assert!(install_scaler_failing_at(&switch, &fx.store, step).is_err());
        assert_eq!(
            snapshot(fx.game("IniGame")),
            installed,
            "switch step {step}"
        );
    }

    let rename_inputs = PlanInputs {
        chosen_name: Some("version.dll"),
        ..inputs()
    };
    let rename = plan_scaler(&layout, EXACT, &rename_inputs).unwrap();
    assert_eq!(rename.renamed_from.as_deref(), Some("dxgi.dll"));
    assert!(
        rename
            .actions
            .iter()
            .any(|a| matches!(a, Action::MoveOptiScaler { .. }))
    );
    for step in 0..rename.actions.len() {
        assert!(install_scaler_failing_at(&rename, &fx.store, step).is_err());
        assert_eq!(
            snapshot(fx.game("IniGame")),
            installed,
            "rename step {step}"
        );
    }

    let mut step = 0;
    while remove_scaler_failing_at(&layout, step).is_err() {
        assert_eq!(
            snapshot(fx.game("IniGame")),
            installed,
            "remove step {step}"
        );
        step += 1;
    }
    assert!(step > 5);
    assert_eq!(snapshot(fx.game("IniGame")), pristine);
}

#[test]
fn an_unreadable_component_file_partway_through_undoes_everything() {
    let fx = fx();
    let tmp = TestDir::new();
    if !permissions_enforced(tmp.path()) {
        return;
    }
    let layout = fx.layout("DlssGame");
    let before = snapshot(fx.game("DlssGame"));
    let by_hand = PlanInputs {
        chosen_name: Some("dxgi.dll"),
        ..inputs()
    };
    let plan = plan_scaler(&layout, EXACT, &by_hand).unwrap();
    // The last FidelityFX DLL copied: the game's dxgi.dll was moved aside and OptiScaler and
    // three DLLs were copied before it fails.
    let vk = fx.components.join("optiscaler-0.9.4/amd_fidelityfx_vk.dll");
    fs::set_permissions(&vk, fs::Permissions::from_mode(0o000)).unwrap();
    let result = install_scaler(&plan, &fx.store);
    fs::set_permissions(&vk, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(result, Err(InstallError::Fs(_))), "{result:?}");
    assert_eq!(snapshot(fx.game("DlssGame")), before);
}

#[test]
fn an_unwritable_folder_partway_through_undoes_everything() {
    let fx = fx();
    let tmp = TestDir::new();
    if !permissions_enforced(tmp.path()) {
        return;
    }
    let layout = fx.layout("DlssGame");
    fx.apply("DlssGame", EXACT);
    let installed = snapshot(fx.game("DlssGame"));
    // Renaming OptiScaler moves it next to the .exe first; writing the record into the
    // read-only ScalerAssistant folder then fails, and the move must be undone.
    let sc = fx.game("DlssGame/bin/ScalerAssistant");
    fs::set_permissions(&sc, fs::Permissions::from_mode(0o555)).unwrap();
    let rename_inputs = PlanInputs {
        chosen_name: Some("version.dll"),
        ..inputs()
    };
    let result = plan_scaler(&layout, EXACT, &rename_inputs)
        .and_then(|plan| install_scaler(&plan, &fx.store));
    fs::set_permissions(&sc, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err());
    assert_eq!(snapshot(fx.game("DlssGame")), installed);
    assert!(fx.game("DlssGame/bin/winmm.dll").is_file());
}

#[test]
fn needs_its_components_first() {
    let fx = fx();
    let before = snapshot(&fx.common);
    let plan = fx.plan("DlssGame", EXACT);
    fs::remove_file(
        fx.components
            .join(format!("fsr4-rx7000-{PACK_VERSION}/{RECORD_FILE}")),
    )
    .unwrap();
    assert!(matches!(
        install_scaler(&plan, &fx.store),
        Err(InstallError::ComponentNotReady { key, .. }) if key == "fsr4-rx7000"
    ));
    fs::remove_file(fx.components.join("optiscaler-0.9.4/fakenvapi.ini")).unwrap();
    assert!(matches!(
        install_scaler(&fx.plan("DlssGame", FSR3), &fx.store),
        Err(InstallError::ComponentNotReady { .. })
    ));
    let no_pack = PlanInputs {
        fsr4_pack: None,
        ..inputs()
    };
    assert!(matches!(
        plan_scaler(&fx.layout("DlssGame"), LITE, &no_pack),
        Err(InstallError::NoFsr4Pack(Fsr4Variant::Lite))
    ));
    assert_eq!(snapshot(&fx.common), before);
}

#[test]
fn refuses_games_it_cannot_serve() {
    let fx = fx();
    let before = snapshot(&fx.common);
    assert!(matches!(
        plan_scaler(&fx.layout("PlainGame"), FSR3, &inputs()),
        Err(InstallError::NoUpscaler)
    ));
    let native = GameLayout {
        platform: Platform::NativeLinux,
        ..fx.layout("DlssGame")
    };
    assert!(matches!(
        plan_scaler(&native, FSR3, &inputs()),
        Err(InstallError::NativeLinux)
    ));
    let no_exe = GameLayout {
        exe_dir: None,
        ..fx.layout("DlssGame")
    };
    assert!(matches!(
        plan_scaler(&no_exe, FSR3, &inputs()),
        Err(InstallError::NoExeFolder)
    ));
    let gone = GameLayout {
        exe_dir: Some(fx.game("DlssGame/missing")),
        ..fx.layout("DlssGame")
    };
    assert!(matches!(
        plan_scaler(&gone, FSR3, &inputs()),
        Err(InstallError::NoExeFolder)
    ));
    assert!(matches!(
        remove_scaler(&fx.layout("DlssGame")),
        Err(InstallError::NotInstalled)
    ));
    // A plan made for a game that has since become unusable is refused too.
    let plan = fx.plan("DlssGame", FSR3);
    let stale = ScalerPlan {
        layout: native,
        ..plan
    };
    assert!(matches!(
        install_scaler(&stale, &fx.store),
        Err(InstallError::NativeLinux)
    ));
    assert_eq!(snapshot(&fx.common), before);
}

// ---- HelixSR ----------------------------------------------------------------------------------

#[test]
fn a_game_with_helixsr_is_refused_untouched() {
    let fx = fx();
    let win64 = fx.game("FsrGame/Game/Binaries/Win64");
    let layout = fx.layout("FsrGame");
    let early_plan = fx.plan("FsrGame", EXACT);

    // HelixSR in place of the game's FSR 3.1 DLL (the FSR way), the game's DLL kept beside.
    let target = win64.join(UPSCALER);
    fs::rename(
        &target,
        win64.join("amd_fidelityfx_upscaler_dx12.original.dll"),
    )
    .unwrap();
    write(&target, helixsr_dll("1.9.0", true, b""));
    let before = snapshot(fx.game("FsrGame"));
    let present = state(&layout);
    assert_eq!(
        present,
        InstallState::HelixSrPresent {
            kind: HelixSrKind::Direct
        }
    );
    assert_eq!(issues(&present, &layout, None), []);
    assert!(matches!(
        plan_scaler(&layout, EXACT, &inputs()),
        Err(InstallError::HelixSrPresent(HelixSrKind::Direct))
    ));
    assert!(matches!(
        install_scaler(&early_plan, &fx.store),
        Err(InstallError::HelixSrPresent(HelixSrKind::Direct))
    ));
    assert_eq!(snapshot(fx.game("FsrGame")), before);
    // A game update put its own DLL back over HelixSR's.
    write(
        &target,
        fake_dll(&["ffxCreateContext", "game", "FSR", "1.1"]),
    );
    assert_eq!(issues(&state(&layout), &layout, None), [Issue::GameUpdated]);
    // HelixSR's drop-in without the game's DLL kept.
    fs::remove_file(win64.join("amd_fidelityfx_upscaler_dx12.original.dll")).unwrap();
    write(&target, helixsr_dll("1.9.0", true, b""));
    assert_eq!(issues(&state(&layout), &layout, None), [Issue::NoBackup]);
    fs::remove_file(&target).unwrap();
    write(&target, fake_dll(&["ffxCreateContext", "game", "FSR"]));
    assert_eq!(state(&layout), InstallState::NotInstalled);

    // The other HelixSR ways, by their marker files next to the .exe.
    let dlss = fx.game("DlssGame/bin");
    let dlss_layout = fx.layout("DlssGame");
    let cases = [
        (
            "HelixSR-Scaler.files",
            "name=dxgi.dll\n",
            HelixSrKind::Scaler,
        ),
        (
            "HelixSR/helixsr-install.json",
            r#"{"route": "dlss", "helixsr": "1.9.0"}"#,
            HelixSrKind::Dlss,
        ),
        (
            "HelixSR/helixsr-install.json",
            r#"{"route": "optiscaler", "helixsr": "1.9.0"}"#,
            HelixSrKind::OptiScaler,
        ),
    ];
    for (file, text, kind) in cases {
        write(dlss.join(file), text);
        let before = snapshot(fx.game("DlssGame"));
        assert_eq!(state(&dlss_layout), InstallState::HelixSrPresent { kind });
        assert!(matches!(
            plan_scaler(&dlss_layout, FSR3, &inputs()),
            Err(InstallError::HelixSrPresent(k)) if k == kind
        ));
        assert_eq!(snapshot(fx.game("DlssGame")), before);
        fs::remove_file(dlss.join(file)).unwrap();
    }
}

#[test]
fn helixsr_setup_dropin_in_our_folder_is_taken_out() {
    let fx = fx();
    let layout = fx.layout("DlssGame");
    fx.apply("DlssGame", EXACT);
    let with_fsr4 = snapshot(fx.game("DlssGame"));
    let sc = fx.game("DlssGame/bin/ScalerAssistant");
    let upscaler = sc.join(UPSCALER);
    // What HelixSR's own setup (FSR way) does with a game's FSR 3.1 DLL.
    fs::rename(
        &upscaler,
        sc.join("amd_fidelityfx_upscaler_dx12.original.dll"),
    )
    .unwrap();
    write(&upscaler, helixsr_dll("1.8.1", true, b""));
    write(
        sc.join("helixsr-install.json"),
        r#"{"helixsr": "1.8.1", "files": ["amd_fidelityfx_upscaler_dx12.dll"], "route": "direct", "ini_made": null}"#,
    );
    write(sc.join("helixsr.log"), "log");
    assert!(matches!(state(&layout), InstallState::Scaler { .. }));
    assert_eq!(
        issues(&state(&layout), &layout, None),
        [Issue::FilesReplaced]
    );
    let outcome = fx.apply("DlssGame", EXACT);
    assert!(outcome.helixsr_dropin_cleared);
    assert_eq!(outcome.kind, InstallKind::Repair);
    assert_eq!(snapshot(fx.game("DlssGame")), with_fsr4);
}

// ---- repair, update, rename -------------------------------------------------------------------

#[test]
fn renaming_optiscaler_moves_it_and_reports_the_overrides() {
    let fx = fx();
    let before = snapshot(fx.game("DlssGame"));
    let layout = fx.layout("DlssGame");
    let bin = fx.game("DlssGame/bin");
    fx.apply("DlssGame", EXACT);
    let rename_inputs = PlanInputs {
        chosen_name: Some("version.dll"),
        ..inputs()
    };
    let plan = plan_scaler(&layout, EXACT, &rename_inputs).unwrap();
    assert_eq!(plan.name_reason, NameReason::User);
    assert_eq!(plan.override_remove.as_deref(), Some("winmm.dll"));
    let outcome = install_scaler(&plan, &fx.store).unwrap();
    assert_eq!(outcome.renamed_from.as_deref(), Some("winmm.dll"));
    assert_eq!(outcome.override_add.as_deref(), Some("version.dll"));
    assert_eq!(outcome.override_remove.as_deref(), Some("winmm.dll"));
    assert!(!bin.join("winmm.dll").exists());
    assert_eq!(read(bin.join("version.dll")), b"MZ OptiScaler 0.9.4");
    // Without a choice by hand the installed name is kept.
    assert_eq!(fx.plan("DlssGame", EXACT).optiscaler_name, "version.dll");
    // Back to dxgi.dll by hand: the game's dxgi.dll goes aside and needs no override.
    let dxgi_inputs = PlanInputs {
        chosen_name: Some("dxgi.dll"),
        ..inputs()
    };
    let outcome = install_scaler(
        &plan_scaler(&layout, EXACT, &dxgi_inputs).unwrap(),
        &fx.store,
    )
    .unwrap();
    assert_eq!(outcome.moved_aside, ["dxgi.dll"]);
    assert_eq!(outcome.override_add, None);
    assert_eq!(outcome.override_remove.as_deref(), Some("version.dll"));
    assert!(!bin.join("version.dll").exists());
    let removed = remove_scaler(&layout).unwrap();
    assert_eq!(removed.override_remove, None);
    assert_eq!(snapshot(fx.game("DlssGame")), before);
}

#[test]
fn hand_installed_optiscaler_is_kept_and_put_back() {
    let fx = fx();
    let win64 = fx.game("FsrGame/Game/Binaries/Win64");
    write(win64.join("dxgi.dll"), b"MZ OptiScaler 0.7 set up by hand");
    write(
        win64.join("OptiScaler.ini"),
        "[Upscalers]\nDx12Upscaler=xess\n",
    );
    let before = snapshot(fx.game("FsrGame"));
    let layout = fx.layout("FsrGame");
    let plan = fx.plan("FsrGame", FSR3);
    assert_eq!(plan.name_reason, NameReason::Installed);
    assert_eq!(plan.optiscaler_name, "dxgi.dll");
    let outcome = install_scaler(&plan, &fx.store).unwrap();
    assert_eq!(outcome.moved_aside, ["dxgi.dll"]);
    assert_eq!(
        read(win64.join("ScalerAssistant/backup/dxgi.dll")),
        b"MZ OptiScaler 0.7 set up by hand"
    );
    remove_scaler(&layout).unwrap();
    assert_eq!(snapshot(fx.game("FsrGame")), before);
}

#[test]
fn repair_after_a_game_update_put_its_own_file_back() {
    let fx = fx();
    let layout = fx.layout("FsrGame");
    let win64 = fx.game("FsrGame/Game/Binaries/Win64");
    let before = snapshot(fx.game("FsrGame"));
    fx.apply("FsrGame", EXACT);
    // The game update brings a dxgi.dll of its own where OptiScaler was.
    write(win64.join("dxgi.dll"), fake_dll(&["new game dxgi"]));
    assert_eq!(issues(&state(&layout), &layout, None), [Issue::GameUpdated]);
    let outcome = fx.apply("FsrGame", EXACT);
    assert!(outcome.game_file_repaired);
    assert_eq!(outcome.moved_aside, ["dxgi.dll"]);
    assert_eq!(read(win64.join("dxgi.dll")), b"MZ OptiScaler 0.9.4");
    assert_eq!(issues(&state(&layout), &layout, None), []);
    // The backup is lost: removal cannot put it back.
    let saved = win64.join("ScalerAssistant/backup/dxgi.dll");
    let kept = read(&saved);
    fs::remove_file(&saved).unwrap();
    assert_eq!(issues(&state(&layout), &layout, None), [Issue::NoBackup]);
    write(&saved, kept);
    let removed = remove_scaler(&layout).unwrap();
    assert_eq!(removed.restored, ["dxgi.dll"]);
    let mut expected = before;
    expected.insert(
        PathBuf::from("Game/Binaries/Win64/dxgi.dll"),
        sha256_file(win64.join("dxgi.dll")),
    );
    assert_eq!(snapshot(fx.game("FsrGame")), expected);
    assert_eq!(read(win64.join("dxgi.dll")), fake_dll(&["new game dxgi"]));
}

#[test]
fn a_damaged_install_is_reported_repaired_and_removed() {
    let fx = fx();
    let layout = fx.layout("VkGame");
    let bin = fx.game("VkGame/bin");
    let before = snapshot(fx.game("VkGame"));
    fx.apply("VkGame", FSR3);
    fs::remove_file(bin.join("ScalerAssistant/amd_fidelityfx_vk.dll")).unwrap();
    assert_eq!(
        issues(&state(&layout), &layout, None),
        [Issue::FilesReplaced]
    );
    fs::remove_file(bin.join("OptiScaler.ini")).unwrap();
    let outcome = fx.apply("VkGame", FSR3);
    assert!(outcome.ini_recreated);
    assert_eq!(outcome.ini, IniOrigin::Created);
    assert_eq!(issues(&state(&layout), &layout, None), []);
    // Files missing again, OptiScaler too: removal still finishes.
    fs::remove_file(bin.join("winmm.dll")).unwrap();
    fs::remove_file(bin.join("ScalerAssistant/README.txt")).unwrap();
    fs::remove_file(bin.join("fakenvapi.ini")).unwrap();
    remove_scaler(&layout).unwrap();
    assert_eq!(snapshot(fx.game("VkGame")), before);
}

#[test]
fn outdated_when_the_build_changes() {
    let fx = fx();
    let layout = fx.layout("DlssGame");
    fx.apply("DlssGame", EXACT);
    let rdna3 = pack_id("igpu-rdna3").source();
    assert_eq!(
        issues(&state(&layout), &layout, Some(&pack_id("rx7000").source())),
        []
    );
    assert_eq!(
        issues(&state(&layout), &layout, Some(&rdna3)),
        [Issue::Outdated]
    );
    let update = PlanInputs {
        fsr4_pack: Some(pack_id("igpu-rdna3")),
        ..inputs()
    };
    let plan = plan_scaler(&layout, EXACT, &update).unwrap();
    assert_eq!(plan.kind, InstallKind::Repair);
    install_scaler(&plan, &fx.store).unwrap();
    assert_eq!(
        read(fx.game("DlssGame/bin/ScalerAssistant").join(UPSCALER)),
        pack_dll("igpu-rdna3", "exact")
    );
    assert_eq!(issues(&state(&layout), &layout, Some(&rdna3)), []);
}

#[test]
fn rdna4_gets_amds_own_fsr4() {
    let fx = fx();
    let rdna4 = PlanInputs {
        fsr4_pack: None,
        force_int8: false,
        ..inputs()
    };
    let layout = fx.layout("FsrGame");
    let plan = plan_scaler(&layout, NATIVE, &rdna4).unwrap();
    assert_eq!(plan.source(), "optiscaler-0.9.4");
    install_scaler(&plan, &fx.store).unwrap();
    let win64 = fx.game("FsrGame/Game/Binaries/Win64");
    let ini = String::from_utf8(read(win64.join("OptiScaler.ini"))).unwrap();
    assert!(ini.contains("Fsr4ForceEnableInt8=auto\r\n"));
    assert!(ini.contains("UpscalerIndex=0\r\n"));
    assert_eq!(
        read(win64.join("ScalerAssistant").join(UPSCALER)),
        opti_dll(UPSCALER)
    );
    assert_eq!(record_json(&win64)["variant"], json!("native"));
}

/// An OptiScaler component of another version, with different bytes in every file.
fn optiscaler_095(root: &Path) -> ComponentId {
    let spec = ComponentSpec {
        version: "0.9.5".into(),
        ..optiscaler_component()
    };
    let base = write_component(root, &spec);
    for member in &spec.members {
        if member == "OptiScaler.dll" {
            write(base.join(member), b"MZ OptiScaler 0.9.5");
        } else if member.ends_with(".dll") {
            write(
                base.join(member),
                fake_dll(&["ffxCreateContext", "optiscaler 0.9.5", member]),
            );
        }
    }
    register(root, &spec);
    ComponentId::new("optiscaler", "0.9.5")
}

#[test]
fn files_replaced_by_hand_survive_an_update() {
    let fx = fx();
    let layout = fx.layout("DlssGame");
    let bin = fx.game("DlssGame/bin");
    let sc = bin.join("ScalerAssistant");
    let before = snapshot(fx.game("DlssGame"));
    fx.apply("DlssGame", EXACT);
    write(
        sc.join("amd_fidelityfx_vk.dll"),
        b"MZ my own Vulkan FidelityFX",
    );
    write(
        bin.join("winmm.dll"),
        b"MZ OptiScaler nightly put in by hand",
    );
    let recorded = record_json(&bin)["files"].clone();

    let newer = optiscaler_095(&fx.components);
    let update = PlanInputs {
        optiscaler: newer.clone(),
        ..inputs()
    };
    let plan = plan_scaler(&layout, EXACT, &update).unwrap();
    assert!(plan.actions.iter().any(
        |a| matches!(a, Action::KeepUserFile { record_as, .. } if record_as == "amd_fidelityfx_vk.dll")
    ));
    let outcome = install_scaler(&plan, &fx.store).unwrap();
    assert_eq!(outcome.kind, InstallKind::Repair);
    assert_eq!(outcome.kept, ["winmm.dll", "amd_fidelityfx_vk.dll"]);
    assert_eq!(
        read(sc.join("amd_fidelityfx_vk.dll")),
        b"MZ my own Vulkan FidelityFX"
    );
    assert_eq!(
        read(bin.join("winmm.dll")),
        b"MZ OptiScaler nightly put in by hand"
    );
    assert_eq!(
        read(sc.join("amd_fidelityfx_dx12.dll")),
        fake_dll(&[
            "ffxCreateContext",
            "optiscaler 0.9.5",
            "amd_fidelityfx_dx12.dll"
        ])
    );
    let data = record_json(&bin);
    assert_eq!(data["optiscaler_version"], json!("0.9.5"));
    // The kept files keep their recorded hash, so the next update keeps them too.
    assert_eq!(
        data["files"]["amd_fidelityfx_vk.dll"],
        recorded["amd_fidelityfx_vk.dll"]
    );
    assert_eq!(data["files"]["OptiScaler.dll"], recorded["OptiScaler.dll"]);
    let again = install_scaler(&plan_scaler(&layout, EXACT, &update).unwrap(), &fx.store).unwrap();
    assert_eq!(again.kept, ["winmm.dll", "amd_fidelityfx_vk.dll"]);

    // A switch replaces the upscaler DLL even when it was replaced by hand.
    write(sc.join(UPSCALER), b"MZ my own FSR");
    fx.apply("DlssGame", LOSSY);
    assert_eq!(read(sc.join(UPSCALER)), pack_dll("rx7000", "lossy"));
    remove_scaler(&layout).unwrap();
    assert_eq!(snapshot(fx.game("DlssGame")), before);
}

// ---- Scaler Assistant's records ---------------------------------------------------------------

#[test]
fn an_install_made_by_scaler_assistant_is_read_upgraded_and_removed() {
    let fx = fx();
    let layout = fx.layout("FsrGame");
    let win64 = fx.game("FsrGame/Game/Binaries/Win64");
    let sc = win64.join("ScalerAssistant");
    let before = snapshot(fx.game("FsrGame"));

    // The game as Scaler Assistant 1.x left it with FSR 4.1 Lossy2 of dll-2026-10-22.
    let opti = fx.components.join("optiscaler-0.9.4");
    let mut files = serde_json::Map::new();
    fs::copy(opti.join("OptiScaler.dll"), win64.join("dxgi.dll")).unwrap();
    files.insert(
        "OptiScaler.dll".into(),
        json!(sha256_file(win64.join("dxgi.dll"))),
    );
    for extra in ["fakenvapi.dll", "fakenvapi.ini"] {
        fs::copy(opti.join(extra), win64.join(extra)).unwrap();
    }
    write(
        win64.join("OptiScaler.ini"),
        "[Upscalers]\r\nDx12Upscaler=fsr31\r\n[FSR]\r\nUpscalerIndex=0\r\n",
    );
    for (name, bytes) in [
        (
            "amd_fidelityfx_dx12.dll",
            opti_dll("amd_fidelityfx_dx12.dll"),
        ),
        (
            UPSCALER,
            fake_dll(&["ffxCreateContext", "old lossy2 build"]),
        ),
        (
            "amd_fidelityfx_framegeneration_dx12.dll",
            opti_dll("amd_fidelityfx_framegeneration_dx12.dll"),
        ),
        ("amd_fidelityfx_vk.dll", opti_dll("amd_fidelityfx_vk.dll")),
    ] {
        write(sc.join(name), &bytes);
        files.insert(name.into(), json!(sha256_file(sc.join(name))));
    }
    write(
        sc.join("README.txt"),
        "Scaler Assistant made this folder.\r\n",
    );
    let old = json!({
        "moved": [],
        "created": ["fakenvapi.dll", "fakenvapi.ini"],
        "ini": "created",
        "optiscaler": "dxgi.dll",
        "tool": "Scaler Assistant",
        "installed_by": "Scaler Assistant 1.6.0",
        "upscaler": "fsr4",
        "variant": "lossy2",
        "optiscaler_version": "0.9.4",
        "source": "fsr4-rx7000-dll-2026-10-22",
        "files": files,
        "future_field": {"kept": [1, 2]}
    });
    write(
        sc.join("scaler-install.json"),
        serde_json::to_string_pretty(&old).unwrap() + "\n",
    );

    let current = state(&layout);
    match &current {
        InstallState::Scaler {
            variant,
            legacy_variant,
            installed_by,
            optiscaler_name,
            ..
        } => {
            assert_eq!(*variant, Some(Fsr4Variant::Lossy));
            assert!(*legacy_variant);
            assert_eq!(installed_by, "Scaler Assistant 1.6.0");
            assert_eq!(optiscaler_name, "dxgi.dll");
        }
        other => panic!("{other:?}"),
    }
    let expected = pack_id("rx7000").source();
    assert_eq!(
        issues(&current, &layout, Some(&expected)),
        [Issue::Outdated]
    );

    let plan = fx.plan("FsrGame", current.choice().unwrap());
    assert_eq!(plan.optiscaler_name, "dxgi.dll");
    assert_eq!(plan.name_reason, NameReason::Installed);
    let outcome = install_scaler(&plan, &fx.store).unwrap();
    assert_eq!(outcome.kind, InstallKind::Repair);
    assert_eq!(outcome.kept, Vec::<String>::new());
    assert_eq!(read(sc.join(UPSCALER)), pack_dll("rx7000", "lossy"));
    let data = record_json(&win64);
    assert_eq!(data["variant"], json!("lossy"));
    assert_eq!(data["source"], json!(expected));
    assert_eq!(data["tool"], json!(TOOL));
    assert_eq!(data["installed_by"], json!(INSTALLED_BY));
    assert_eq!(data["ini"], json!("created"));
    assert_eq!(data["created"], json!(["fakenvapi.dll", "fakenvapi.ini"]));
    assert_eq!(data["future_field"], json!({"kept": [1, 2]}));
    assert_eq!(issues(&state(&layout), &layout, Some(&expected)), []);

    remove_scaler(&layout).unwrap();
    assert_eq!(snapshot(fx.game("FsrGame")), before);
}

#[test]
fn the_record_keeps_scaler_assistants_format() {
    let text = r#"{
 "moved": ["dxgi.dll", 7],
 "created": ["fakenvapi.dll"],
 "ini": "edited",
 "optiscaler": "winmm.dll",
 "tool": "Scaler Assistant",
 "installed_by": "Scaler Assistant 1.6.0",
 "upscaler": "fsr3",
 "variant": null,
 "optiscaler_version": "0.9.4",
 "source": "optiscaler-0.9.4",
 "files": {"OptiScaler.dll": "ab"},
 "chosen": "optiscaler"
}"#;
    let value: Value = serde_json::from_str(text).unwrap();
    let record = ScalerRecord::from_value(&value);
    assert_eq!(record.moved, ["dxgi.dll"]);
    assert_eq!(record.ini, Some(IniOrigin::Edited));
    assert_eq!(record.optiscaler_name(), "winmm.dll");
    assert_eq!(record.choice(), (FSR3, false));
    assert_eq!(record.extra.get("chosen"), Some(&json!("optiscaler")));
    let back: Value = serde_json::from_slice(&record.to_bytes()).unwrap();
    assert_eq!(back["variant"], Value::Null);
    assert_eq!(back["chosen"], json!("optiscaler"));
    assert_eq!(back["files"], json!({"OptiScaler.dll": "ab"}));
    let bytes = record.to_bytes();
    assert!(
        bytes.starts_with(b"{\n \""),
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert!(bytes.ends_with(b"}\n"));

    // Damaged or legacy records read leniently.
    assert_eq!(
        ScalerRecord::from_value(&json!([1])),
        ScalerRecord::default()
    );
    let legacy = ScalerRecord::from_value(&json!({"upscaler": "fsr4", "variant": "lossy2"}));
    assert_eq!(legacy.choice(), (LOSSY, true));
    let unknown = ScalerRecord::from_value(&json!({"upscaler": "fsr4", "variant": "turbo"}));
    assert_eq!(unknown.choice(), (EXACT, true));
    let plain = ScalerRecord::from_value(&json!({"upscaler": "fsr4"}));
    assert_eq!(plain.choice(), (EXACT, false));
    assert_eq!(ScalerRecord::default().optiscaler_name(), "dxgi.dll");
    assert_eq!(ScalerRecord::default().ini, None);
    assert_eq!(ScalerChoice::parse("fsr4:lossy2"), Some((LOSSY, true)));
    for choice in ScalerChoice::ALL {
        assert_eq!(ScalerChoice::parse(choice.as_str()), Some((choice, false)));
    }
}

#[test]
fn a_record_that_cannot_be_parsed_still_counts_as_an_install_and_is_removed() {
    let fx = fx();
    let layout = fx.layout("FsrGame");
    let win64 = fx.game("FsrGame/Game/Binaries/Win64");
    let before = snapshot(fx.game("FsrGame"));
    fx.apply("FsrGame", FSR3);
    write(records::record_path(&win64), "{ not json");
    assert_eq!(choice_of(&layout), Some(FSR3));
    remove_scaler(&layout).unwrap();
    // OptiScaler (dxgi.dll, the default name) and the folder's files go; what the damaged
    // record no longer lists (fakenvapi, the created ini) stays.
    assert!(!win64.join("dxgi.dll").exists());
    assert!(!win64.join("ScalerAssistant").exists());
    for name in ["fakenvapi.dll", "fakenvapi.ini", "OptiScaler.ini"] {
        fs::remove_file(win64.join(name)).unwrap();
    }
    assert_eq!(snapshot(fx.game("FsrGame")), before);
}

#[test]
fn files_outside_the_install_keep_the_scaler_folder() {
    let fx = fx();
    let layout = fx.layout("FsrGame");
    let sc = fx.game("FsrGame/Game/Binaries/Win64/ScalerAssistant");
    fx.apply("FsrGame", EXACT);
    write(sc.join("my-notes.txt"), "mine");
    let removed = remove_scaler(&layout).unwrap();
    assert!(removed.folder_kept);
    assert_eq!(read(sc.join("my-notes.txt")), b"mine");
    assert_eq!(fs::read_dir(&sc).unwrap().count(), 1);
}
