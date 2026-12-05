#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fgsa_scaler::dlloverride;
use fgsa_scaler::foreign::{
    Confidence, ForeignInstall, ForeignKind, ForeignTool, FragmentKind, ManualReason,
    TAKEOVER_BACKUP_DIR, TakeoverPlan, TakeoverStep, apply_takeover, detect_foreign,
    launch_fragment_in, strip_fragment, takeover_plan,
};
use fgsa_scaler::leftovers::{
    InstallMarkers, Leftover, LeftoverReason, Trash, XdgTrash, find_leftovers, remove_leftovers,
    trash_leftovers,
};
use fgsa_testkit::helixsr::{helixsr_dll, hlx_dll};
use fgsa_testkit::{TestDir, fake_dll, mkdir, snapshot, write};
use serde_json::json;

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

fn opti_dll() -> Vec<u8> {
    fake_dll(&["OptiScaler", "v0.9.4"])
}

fn scaler_dll() -> Vec<u8> {
    fake_dll(&["OptiScaler", "HelixSR Scaler v3.0.1"])
}

fn tree(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut snap = snapshot(root);
    snap.retain(|p, _| !p.starts_with(TAKEOVER_BACKUP_DIR));
    snap
}

/// A game with files Decky Framegen replaces or backs up.
fn make_game(exe: &Path) {
    write(exe.join("game.exe"), b"MZ game");
    write(exe.join("dxgi.dll"), fake_dll(&["game dxgi"]));
    write(exe.join("amd_fidelityfx_dx12.dll"), fake_dll(&["game ffx"]));
    write(
        exe.join("amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&["game ffx upscaler"]),
    );
    write(
        exe.join("d3dcompiler_47.dll"),
        fake_dll(&["game d3dcompiler"]),
    );
    write(exe.join("data/readme.txt"), "game data");
}

fn marker_json(dll: &str, dmfg: bool, backed_up: &[&str]) -> String {
    let mut value = json!({
        "appid": "1234",
        "game_name": "Game",
        "dll_name": dll,
        "original_launch_options": "-windowed %command%",
        "backed_up_files": backed_up,
        "optiscaler_version": "0.9.4",
    });
    if dmfg {
        value["file_stamps"] = json!({"dxgi.dll": [10, 20]});
    }
    serde_json::to_string_pretty(&value).unwrap()
}

/// What Decky Framegen does to the folder, with its marker.
fn patch_decky(exe: &Path, dll: &str, dmfg: bool) {
    let mut backed_up = Vec::new();
    for name in [
        dll,
        "amd_fidelityfx_dx12.dll",
        "amd_fidelityfx_upscaler_dx12.dll",
        "d3dcompiler_47.dll",
    ] {
        if exe.join(name).is_file() {
            fs::rename(exe.join(name), exe.join(format!("{name}.b"))).unwrap();
            backed_up.push(name);
        }
    }
    write(exe.join(dll), opti_dll());
    write(
        exe.join("amd_fidelityfx_dx12.dll"),
        fake_dll(&["fgmod ffx"]),
    );
    write(
        exe.join("amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&["fgmod fsr4"]),
    );
    write(
        exe.join("amd_fidelityfx_framegeneration_dx12.dll"),
        fake_dll(&["fgmod fg"]),
    );
    write(exe.join("amd_fidelityfx_vk.dll"), fake_dll(&["fgmod vk"]));
    write(exe.join("fakenvapi.dll"), fake_dll(&["fakenvapi"]));
    write(exe.join("fakenvapi.ini"), "[fakenvapi]\n");
    write(
        exe.join("dlssg_to_fsr3_amd_is_better.dll"),
        fake_dll(&["dlssg"]),
    );
    write(
        exe.join("OptiScaler.ini"),
        "[Upscalers]\nDx12Upscaler=auto\n",
    );
    write(exe.join("OptiScaler.log"), "log");
    write(
        exe.join("plugins/OptiPatcher.asi"),
        fake_dll(&["OptiPatcher"]),
    );
    write(exe.join("D3D12_Optiscaler/shader.bin"), b"shader");
    write(
        exe.join("FRAMEGEN_PATCH"),
        marker_json(dll, dmfg, &backed_up),
    );
}

fn only(found: Vec<ForeignInstall>) -> ForeignInstall {
    assert_eq!(found.len(), 1, "{found:#?}");
    found.into_iter().next().unwrap()
}

fn steps(plan: &TakeoverPlan) -> &[TakeoverStep] {
    match plan {
        TakeoverPlan::Steps { steps, .. } => steps,
        TakeoverPlan::Manual { reasons } => panic!("manual: {reasons:?}"),
    }
}

fn manual_reasons(plan: TakeoverPlan) -> Vec<ManualReason> {
    match plan {
        TakeoverPlan::Manual { reasons } => reasons,
        TakeoverPlan::Steps { .. } => panic!("expected a manual plan"),
    }
}

// ---------------------------------------------------------------------------------------------
// Decky Framegen and Decky MultiFrameGen
// ---------------------------------------------------------------------------------------------

#[test]
fn detects_decky_framegen() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);

    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.tool, ForeignTool::DeckyFramegen);
    assert_eq!(install.kind, ForeignKind::OptiScaler);
    assert_eq!(install.proxy_dll.as_deref(), Some("dxgi.dll"));
    assert_eq!(install.confidence, Confidence::High);
    assert!(install.reasons.is_empty());
    assert!(install.markers.contains(&game.join("FRAMEGEN_PATCH")));
    assert!(install.markers.contains(&game.join("dxgi.dll")));
    assert!(
        install
            .backups
            .iter()
            .any(|b| b.backup == game.join("dxgi.dll.b") && b.original == game.join("dxgi.dll"))
    );
    assert_eq!(install.backups.len(), 4);
    assert!(
        install
            .launch_fragments
            .contains(&"WINEDLLOVERRIDES=dxgi=n,b".to_owned())
    );
    assert!(install.launch_fragments.contains(&"SteamDeck=0".to_owned()));
    assert!(
        install
            .launch_fragments
            .contains(&"~/fgmod/fgmod".to_owned())
    );
    assert_eq!(
        install.original_launch_options.as_deref(),
        Some("-windowed %command%")
    );
}

#[test]
fn file_stamps_mean_decky_multiframegen() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "winmm.dll", true);
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.tool, ForeignTool::DeckyMultiFrameGen);
    assert_eq!(install.proxy_dll.as_deref(), Some("winmm.dll"));
    assert_eq!(install.confidence, Confidence::High);
}

#[test]
fn asi_proxy_has_no_override_fragment() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "OptiScaler.asi", false);
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.proxy_dll.as_deref(), Some("OptiScaler.asi"));
    assert!(
        !install
            .launch_fragments
            .iter()
            .any(|f| f.starts_with("WINEDLLOVERRIDES"))
    );
}

#[test]
fn takeover_of_decky_framegen_restores_the_original_tree() {
    let before = TestDir::new();
    make_game(before.path());
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    assert_ne!(tree(&game), tree(before.path()));

    let install = only(detect_foreign(&game, &game));
    let plan = takeover_plan(&install);
    assert!(matches!(
        steps(&plan).first(),
        Some(TakeoverStep::Restore { .. })
    ));
    let moved = apply_takeover(&plan).unwrap();

    assert_eq!(tree(&game), tree(before.path()));
    // Nothing was deleted: everything moved went into the takeover folder, folder layout kept.
    assert!(!moved.is_empty());
    for file in &moved {
        assert!(
            file.to.starts_with(game.join(TAKEOVER_BACKUP_DIR)),
            "{file:?}"
        );
        assert!(file.to.exists());
        assert!(!file.from.exists() || file.from.is_file());
    }
    assert!(
        game.join(TAKEOVER_BACKUP_DIR)
            .join("plugins/OptiPatcher.asi")
            .is_file()
    );
    assert!(
        game.join(TAKEOVER_BACKUP_DIR)
            .join("D3D12_Optiscaler/shader.bin")
            .is_file()
    );
    // The tool's proxy is in the takeover folder, the game's own file is back.
    assert_eq!(
        fs::read(game.join("dxgi.dll")).unwrap(),
        fake_dll(&["game dxgi"])
    );
    // No install of anyone's remains.
    assert!(detect_foreign(&game, &game).is_empty());
    // A second run finds the backups gone: it refuses before touching anything.
    let after = tree(&game);
    assert!(matches!(
        apply_takeover(&plan),
        Err(fgsa_scaler::foreign::ForeignError::MissingBackup(_))
    ));
    assert_eq!(tree(&game), after);
}

#[test]
fn takeover_plan_lists_launch_fragments_and_strips_them() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    let plan = takeover_plan(&only(detect_foreign(&game, &game)));
    assert!(plan.launch_fragments().contains(&"SteamDeck=0"));
    assert_eq!(
        plan.strip_launch_options("WINEDLLOVERRIDES=dxgi=n,b SteamDeck=0 FOO=1 %command% -dx12"),
        "FOO=1 %command% -dx12"
    );
    assert_eq!(
        plan.strip_launch_options("\"$HOME/fgmod/fgmod\" %command%"),
        "%command%"
    );
    // The user's own overrides stay.
    assert_eq!(
        plan.strip_launch_options("WINEDLLOVERRIDES=\"mscoree=d;dxgi=n,b\" %command%"),
        "WINEDLLOVERRIDES=\"mscoree=d;dxgi=n,b\" %command%"
    );
}

#[test]
fn xess_files_without_backup_are_removed_for_dmfg_but_left_for_decky_framegen() {
    for dmfg in [false, true] {
        let tmp = TestDir::new();
        let game = tmp.join("Game");
        make_game(&game);
        patch_decky(&game, "dxgi.dll", dmfg);
        write(game.join("libxess.dll"), fake_dll(&["xess"]));
        let install = only(detect_foreign(&game, &game));
        let plan = takeover_plan(&install);
        let TakeoverPlan::Steps { left_in_place, .. } = &plan else {
            panic!("manual");
        };
        if dmfg {
            assert!(left_in_place.is_empty());
            assert!(steps(&plan).contains(&TakeoverStep::MoveAside {
                path: game.join("libxess.dll")
            }));
        } else {
            assert_eq!(left_in_place, &vec![game.join("libxess.dll")]);
            apply_takeover(&plan).unwrap();
            assert!(game.join("libxess.dll").is_file());
        }
    }
}

#[test]
fn files_a_game_may_ship_are_not_removed_unless_they_are_optiscaler() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    write(game.join("nvngx.dll"), fake_dll(&["game's own nvngx"]));
    write(game.join("version.dll"), fake_dll(&["game's own version"]));
    let install = only(detect_foreign(&game, &game));
    let plan = takeover_plan(&install);
    apply_takeover(&plan).unwrap();
    assert!(game.join("nvngx.dll").is_file());
    assert!(game.join("version.dll").is_file());
}

#[test]
fn decky_marker_with_missing_backup_is_manual() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    fs::remove_file(game.join("amd_fidelityfx_dx12.dll.b")).unwrap();
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.confidence, Confidence::Low);
    assert!(matches!(
        manual_reasons(takeover_plan(&install)).as_slice(),
        [ManualReason::BackupMissing(p)] if p.ends_with("amd_fidelityfx_dx12.dll.b")
    ));
}

#[test]
fn decky_marker_with_missing_or_foreign_proxy_is_manual() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    fs::remove_file(game.join("dxgi.dll")).unwrap();
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.confidence, Confidence::Low);
    assert_eq!(
        manual_reasons(takeover_plan(&install)),
        vec![ManualReason::ProxyMissing]
    );

    // The game put its own dxgi.dll back (an update).
    write(game.join("dxgi.dll"), fake_dll(&["game dxgi, updated"]));
    let install = only(detect_foreign(&game, &game));
    assert_eq!(
        manual_reasons(takeover_plan(&install)),
        vec![ManualReason::FileReplaced]
    );
}

#[test]
fn unreadable_marker_is_low_confidence() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    write(game.join("FRAMEGEN_PATCH"), "{ not json");
    let found = detect_foreign(&game, &game);
    assert!(found.iter().all(|i| i.confidence == Confidence::Low));
    assert!(
        found
            .iter()
            .any(|i| i.reasons.contains(&ManualReason::InvalidRecord))
    );
    for install in &found {
        assert!(matches!(
            takeover_plan(install),
            TakeoverPlan::Manual { .. }
        ));
    }
}

#[test]
fn install_root_search_finds_a_marker_below_the_exe_folder() {
    let tmp = TestDir::new();
    let root = tmp.join("Game");
    let exe = root.join("Binaries/Win64");
    let other = root.join("Tools");
    make_game(&exe);
    mkdir(&other);
    patch_decky(&exe, "dxgi.dll", false);
    let found = detect_foreign(&other, &root);
    let install = only(found);
    assert_eq!(install.dir, exe);
}

// ---------------------------------------------------------------------------------------------
// OptiScaler with no record, our own predecessor
// ---------------------------------------------------------------------------------------------

#[test]
fn optiscaler_without_a_record_is_unknown_and_low() {
    let before = TestDir::new();
    make_game(before.path());
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    fs::rename(game.join("dxgi.dll"), game.join("dxgi.dll.b")).unwrap();
    write(game.join("dxgi.dll"), opti_dll());
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.tool, ForeignTool::Unknown);
    assert_eq!(install.kind, ForeignKind::OptiScaler);
    assert_eq!(install.proxy_dll.as_deref(), Some("dxgi.dll"));
    assert_eq!(install.confidence, Confidence::Low);
    assert_eq!(install.reasons, vec![ManualReason::NoRecord]);
    assert_eq!(install.backups.len(), 1);
    // Without a record the takeover is limited to what the files prove: the `.b` backup goes
    // back over the OptiScaler proxy, and the configuration file is moved aside.
    let plan = takeover_plan(&install);
    assert!(matches!(
        steps(&plan).first(),
        Some(TakeoverStep::Restore { .. })
    ));
    let moved = apply_takeover(&plan).unwrap();
    assert_eq!(tree(&game), tree(before.path()));
    for file in &moved {
        assert!(file.to.starts_with(game.join(TAKEOVER_BACKUP_DIR)));
    }
    assert!(detect_foreign(&game, &game).is_empty());
}

#[test]
fn unrecorded_optiscaler_takeover_moves_only_what_is_provably_its_own() {
    // A hand-made install as found on real machines: the proxy in a game that ships no dxgi.dll,
    // OptiScaler's folder and configuration, and support libraries nobody can attribute.
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("Game.exe"), fake_dll(&["game"]));
    write(
        game.join("libxess.dll"),
        fake_dll(&["xess of the game or not"]),
    );
    write(game.join("amdxc64.dll"), fake_dll(&["shim"]));
    write(game.join("amdxcffx64.dll"), fake_dll(&["fsr4"]));
    write(game.join("nvngx.dll"), fake_dll(&["the game's own nvngx"]));
    write(game.join("nvapi64.dll"), opti_dll());
    write(game.join("dxgi.dll"), opti_dll());
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    write(game.join("OptiScaler.log"), "log");
    write(
        game.join("OptiScaler/fakenvapi.dll"),
        fake_dll(&["fakenvapi"]),
    );
    write(game.join("OptiScaler/plugins/x.asi"), b"x");
    write(
        game.join("plugins/OptiPatcher.asi"),
        fake_dll(&["OptiPatcher"]),
    );

    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.reasons, vec![ManualReason::NoRecord]);
    let left: Vec<&str> = install
        .left_in_place
        .iter()
        .map(|p| p.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(left, ["libxess.dll"]);

    let plan = takeover_plan(&install);
    assert_eq!(
        plan.launch_fragments(),
        vec!["WINEDLLOVERRIDES=dxgi=n,b"],
        "the override the proxy needs is taken out of the launch options"
    );
    let moved = apply_takeover(&plan).unwrap();
    let backup = game.join(TAKEOVER_BACKUP_DIR);
    for name in [
        "dxgi.dll",
        "nvapi64.dll",
        "OptiScaler.ini",
        "OptiScaler.log",
        "OptiScaler/fakenvapi.dll",
        "OptiScaler/plugins/x.asi",
        "plugins/OptiPatcher.asi",
        // The FSR 4 injector pair goes with the build: AMD driver files, never a game's.
        "amdxc64.dll",
        "amdxcffx64.dll",
    ] {
        assert!(!game.join(name).exists(), "{name} is still in the game");
        assert!(backup.join(name).is_file(), "{name} is not in the backup");
    }
    assert!(!game.join("OptiScaler").exists());
    assert!(!game.join("plugins").exists(), "left empty, so removed");
    // What cannot be attributed stays exactly where it was.
    for name in ["Game.exe", "libxess.dll", "nvngx.dll"] {
        assert!(game.join(name).is_file(), "{name} was touched");
    }
    assert!(moved.iter().all(|f| f.to.starts_with(&backup)));
    assert!(detect_foreign(&game, &game).is_empty());
}

#[test]
fn an_unrecorded_build_with_another_doubt_stays_manual() {
    // Only "no record" alone is taken over; a second reason keeps the plan manual.
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("dxgi.dll"), opti_dll());
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    let mut install = only(detect_foreign(&game, &game));
    install.reasons.push(ManualReason::ConflictingMarkers);
    assert_eq!(
        manual_reasons(takeover_plan(&install)),
        vec![ManualReason::NoRecord, ManualReason::ConflictingMarkers]
    );
    // Nor is a configuration file with no build next to it.
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("Game.exe"), fake_dll(&["game"]));
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    let install = only(detect_foreign(&game, &game));
    assert_eq!(
        manual_reasons(takeover_plan(&install)),
        vec![ManualReason::NoRecord]
    );
}

#[test]
fn a_game_with_its_own_dxgi_has_no_foreign_install() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    assert!(detect_foreign(&game, &game).is_empty());
}

fn make_scaler_assistant(exe: &Path, proxy: &str) {
    write(exe.join(proxy), opti_dll());
    write(exe.join("OptiScaler.ini"), "[Upscalers]\n");
    write(
        exe.join("ScalerAssistant/scaler-install.json"),
        serde_json::to_string_pretty(&json!({
            "tool": "Scaler Assistant",
            "installed_by": "Scaler Assistant 1.4",
            "upscaler": "fsr4",
            "optiscaler": proxy,
            "files": {},
            "ini": "created",
        }))
        .unwrap(),
    );
    write(
        exe.join("ScalerAssistant/amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&["fsr4"]),
    );
}

#[test]
fn scaler_assistant_installs_are_not_foreign() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    make_scaler_assistant(&game, "dxgi.dll");
    assert!(detect_foreign(&game, &game).is_empty());

    // Its HelixSR-in-OptiScaler and Scaler records, stamped by it, are excluded too.
    let game2 = tmp.join("Game2");
    make_game(&game2);
    write(game2.join("version.dll"), opti_dll());
    write(
        game2.join("HelixSR/helixsr-install.json"),
        serde_json::to_string(&json!({
            "helixsr": "1.9.3", "route": "optiscaler", "chosen": "optiscaler",
            "optiscaler": "version.dll", "installed_by": "Scaler Assistant 1.4",
        }))
        .unwrap(),
    );
    assert!(detect_foreign(&game2, &game2).is_empty());

    let game3 = tmp.join("Game3");
    make_game(&game3);
    write(game3.join("dxgi.dll"), scaler_dll());
    write(
        game3.join("HelixSR-Scaler.files"),
        "# HelixSR Scaler, installed by Scaler Assistant 1.4\n# version=3.0.1\nname=dxgi.dll\ndxgi.dll\n",
    );
    assert!(detect_foreign(&game3, &game3).is_empty());
}

#[test]
fn a_foreign_install_on_the_proxy_of_ours_is_a_conflict() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    make_scaler_assistant(&game, "dxgi.dll");
    write(
        game.join("FRAMEGEN_PATCH"),
        marker_json("dxgi.dll", false, &[]),
    );
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.tool, ForeignTool::DeckyFramegen);
    assert_eq!(install.confidence, Confidence::Low);
    assert!(install.reasons.contains(&ManualReason::ConflictingMarkers));
}

#[test]
fn two_records_claiming_one_proxy_are_both_low() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    write(
        game.join("OptiScaler/nr_fg_install.json"),
        r#"{"originals": {}, "proxy": "dxgi.dll"}"#,
    );
    let found = detect_foreign(&game, &game);
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|i| i.confidence == Confidence::Low));
    assert!(
        found
            .iter()
            .all(|i| i.reasons.contains(&ManualReason::ConflictingMarkers))
    );
}

// ---------------------------------------------------------------------------------------------
// HelixSR
// ---------------------------------------------------------------------------------------------

fn make_helix_dropin(exe: &Path, by: Option<&str>) {
    write(
        exe.join("amd_fidelityfx_upscaler_dx12.original.dll"),
        fake_dll(&["game ffx upscaler"]),
    );
    write(
        exe.join("amd_fidelityfx_upscaler_dx12.dll"),
        helixsr_dll("1.9.3", true, b""),
    );
    let mut record = json!({"helixsr": "1.9.3", "files": ["amd_fidelityfx_upscaler_dx12.dll"]});
    if let Some(by) = by {
        record["installed_by"] = json!(by);
    }
    write(
        exe.join("helixsr-install.json"),
        serde_json::to_string_pretty(&record).unwrap(),
    );
    write(exe.join("helixsr.log"), "log");
    write(exe.join("HLX_FSR.log"), "log");
}

fn make_plain_game_for_helix(exe: &Path) {
    write(exe.join("game.exe"), b"MZ game");
    write(
        exe.join("amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&["game ffx upscaler"]),
    );
}

/// Every wording of the "installed by" text (and none at all) in HelixSR's own drop-in record.
const INSTALLED_BY_WORDINGS: [Option<&str>; 8] = [
    None,
    Some(""),
    Some("HelixSR setup"),
    Some("HelixSR Desktop"),
    Some("HelixSR Manager"),
    Some("Scaler Assistant"),
    Some("FG-Scaler Assistant 0.3.0"),
    Some("Decky MultiFrameGen"),
];

#[test]
fn helixsr_dropin_in_helixsrs_own_format_is_not_foreign_whoever_installed_it() {
    // Changed by T56: this asserted that such an install was `HelixSrSetup`, High, with a backup.
    for by in INSTALLED_BY_WORDINGS {
        let tmp = TestDir::new();
        let game = tmp.join("Game");
        make_plain_game_for_helix(&game);
        fs::remove_file(game.join("amd_fidelityfx_upscaler_dx12.dll")).unwrap();
        make_helix_dropin(&game, by);
        assert!(detect_foreign(&game, &game).is_empty(), "{by:?}");
    }
}

#[test]
fn helixsr_dropin_is_found_below_the_exe_folder_and_by_manager_marker() {
    let tmp = TestDir::new();
    let root = tmp.join("Game");
    let exe = root.join("bin");
    let sub = root.join("content/fsr");
    mkdir(&exe);
    write(exe.join("game.exe"), b"MZ");
    write(
        sub.join("amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&["game ffx upscaler"]),
    );
    write(
        sub.join("amd_fidelityfx_upscaler_dx12.helixsr-disabled.dll"),
        helixsr_dll("1.9.3", false, b""),
    );
    write(
        sub.join("helixsr-install.json"),
        r#"{"helixsr": "1.9.3", "files": ["amd_fidelityfx_upscaler_dx12.dll"]}"#,
    );
    let install = only(detect_foreign(&exe, &root));
    assert_eq!(install.dir, sub);
    assert_eq!(install.confidence, Confidence::High);
    // Changed by T56: the same folder with a `.original.dll` (HelixSR's own format) is not foreign.
    let own = tmp.join("Own");
    mkdir(&own);
    write(own.join("game.exe"), b"MZ");
    make_helix_dropin(&own.join("content/fsr"), None);
    assert!(detect_foreign(&own, &own).is_empty());

    // A disabled install (HelixSR Manager parks its DLL under another name).
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(
        game.join("amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&["game ffx upscaler"]),
    );
    write(
        game.join("amd_fidelityfx_upscaler_dx12.helixsr-disabled.dll"),
        helixsr_dll("1.9.3", false, b""),
    );
    write(
        game.join("helixsr-install.json"),
        r#"{"helixsr": "1.9.3", "files": ["amd_fidelityfx_upscaler_dx12.dll"]}"#,
    );
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.tool, ForeignTool::HelixSrManager);
    assert_eq!(install.confidence, Confidence::High);
    assert!(install.backups.is_empty());
    apply_takeover(&takeover_plan(&install)).unwrap();
    assert!(
        !game
            .join("amd_fidelityfx_upscaler_dx12.helixsr-disabled.dll")
            .exists()
    );
    assert_eq!(
        fs::read(game.join("amd_fidelityfx_upscaler_dx12.dll")).unwrap(),
        fake_dll(&["game ffx upscaler"])
    );
}

#[test]
fn helixsr_dropin_replaced_by_a_game_update_is_still_helixsrs_own() {
    // Changed by T56: this was a Low foreign install (`FileReplaced`); `hx_install` reports the
    // updated game DLL itself (`GameUpdated`), so it is not foreign.
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    make_helix_dropin(&game, None);
    write(
        game.join("amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&["game ffx, updated"]),
    );
    assert!(detect_foreign(&game, &game).is_empty());
}

#[test]
fn helixsr_dropin_whose_backup_is_gone_is_manual() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    make_helix_dropin(&game, None);
    fs::remove_file(game.join("amd_fidelityfx_upscaler_dx12.original.dll")).unwrap();
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.kind, ForeignKind::HelixSrDropIn);
    assert_eq!(install.confidence, Confidence::Low);
    assert!(matches!(
        manual_reasons(takeover_plan(&install)).as_slice(),
        [ManualReason::BackupMissing(_)]
    ));
}

#[test]
fn hlx_fsr4_drop_in_counts_as_helixsr() {
    // Changed by T56: with its `.original.dll` the HLX FSR 4 drop-in is HelixSR's own format;
    // without it the install is still recognised (as a Low foreign one).
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    make_helix_dropin(&game, None);
    write(game.join("amd_fidelityfx_upscaler_dx12.dll"), hlx_dll(true));
    assert!(detect_foreign(&game, &game).is_empty());
    fs::remove_file(game.join("amd_fidelityfx_upscaler_dx12.original.dll")).unwrap();
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.kind, ForeignKind::HelixSrDropIn);
    assert_eq!(install.confidence, Confidence::Low);
}

#[test]
fn helixsr_dll_without_a_record_is_low() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(
        game.join("amd_fidelityfx_upscaler_dx12.dll"),
        helixsr_dll("1.9.3", true, b""),
    );
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.kind, ForeignKind::HelixSrDropIn);
    assert_eq!(install.confidence, Confidence::Low);
    assert_eq!(
        manual_reasons(takeover_plan(&install)),
        vec![ManualReason::NoRecord]
    );
}

fn make_helix_scaler(exe: &Path, by: &str) {
    write(exe.join("game.exe"), b"MZ game");
    write(exe.join("dxgi.dll"), scaler_dll());
    write(exe.join("OptiScaler.ini"), "[HelixSR]\nDlssModel=auto\n");
    write(exe.join("OptiScaler.log"), "log");
    write(exe.join("HelixSR-fsrfg/helixsr.dll"), b"MZ helix");
    write(exe.join("HelixSR-fsrfg/helixsr.log"), "log");
    write(exe.join("HelixSR-Scaler-remove.sh"), "#!/bin/sh\n");
    write(
        exe.join("HelixSR-Scaler.files"),
        format!(
            "# HelixSR Scaler, installed by {by}\n# version=3.0.1\nname=dxgi.dll\ndxgi.dll\nOptiScaler.ini\nHelixSR-fsrfg/helixsr.dll\n"
        ),
    );
    // The game's own dxgi.dll, kept aside by the installer.
    write(
        exe.join("HelixSR-Scaler-backup/dxgi.dll"),
        fake_dll(&["game dxgi"]),
    );
}

#[test]
fn helixsr_scaler_record_is_not_foreign_whatever_the_installed_by_text_says() {
    // Changed by T56: these were foreign installs (tool by wording, High, taken over).
    for by in [
        "HelixSR setup",
        "HelixSR Desktop",
        "HelixSR Manager",
        "Scaler Assistant",
        "FG-Scaler Assistant 0.3.0",
        "Decky MultiFrameGen",
        "",
    ] {
        let tmp = TestDir::new();
        let game = tmp.join("Game");
        make_helix_scaler(&game, by);
        assert!(detect_foreign(&game, &game).is_empty(), "{by:?}");
    }
}

#[test]
fn helixsr_scaler_with_another_proxy_name_is_accounted_for() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_helix_scaler(&game, "HelixSR Desktop");
    fs::rename(game.join("dxgi.dll"), game.join("winmm.dll")).unwrap();
    let record = fs::read_to_string(game.join("HelixSR-Scaler.files"))
        .unwrap()
        .replace("name=dxgi.dll", "name=winmm.dll")
        .replace("\ndxgi.dll\n", "\nwinmm.dll\n");
    write(game.join("HelixSR-Scaler.files"), record);
    // Neither reported as foreign nor as an unrecorded OptiScaler build.
    assert!(detect_foreign(&game, &game).is_empty());
}

#[test]
fn helixsr_scaler_record_with_an_escaping_path_is_never_acted_on() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_helix_scaler(&game, "HelixSR setup");
    let outside = tmp.join("precious.txt");
    write(&outside, "keep");
    let mut record = fs::read_to_string(game.join("HelixSR-Scaler.files")).unwrap();
    record.push_str("../precious.txt\n");
    write(game.join("HelixSR-Scaler.files"), record);
    assert!(detect_foreign(&game, &game).is_empty());
    assert!(outside.is_file());
}

#[test]
fn proxy_with_scaler_signature_and_no_record_is_low() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), scaler_dll());
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.tool, ForeignTool::HelixSrSetup);
    assert_eq!(install.kind, ForeignKind::HelixSrScaler);
    assert_eq!(install.confidence, Confidence::Low);
}

fn make_manager_optihelix(exe: &Path) {
    write(exe.join("game.exe"), b"MZ");
    write(exe.join("dxgi.dll"), opti_dll());
    write(
        exe.join("OptiScaler.ini"),
        "[Upscalers]\nDx12Upscaler=fsr31\n[Libraries]\nFfxDx12Path=Z:\\x\n",
    );
    write(exe.join("OptiScaler.ini.helixsr-backup"), "[Upscalers]\n");
    write(exe.join("HelixSR/amd_fidelityfx_dx12.dll"), b"MZ helix");
    write(
        exe.join("HelixSR/helixsr-decky-optiscaler.json"),
        serde_json::to_string_pretty(&json!({
            "previous": {"Upscalers/Dx12Upscaler": "auto", "Libraries/FfxDx12Path": null},
            "set": {"Upscalers/Dx12Upscaler": "fsr31", "Libraries/FfxDx12Path": "Z:\\x"},
            "helixsr": "1.9.3",
        }))
        .unwrap(),
    );
}

#[test]
fn helixsr_manager_in_optiscaler_gets_an_ini_restore_step() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_manager_optihelix(&game);
    // OptiScaler itself is a separate install (Decky Framegen's marker).
    write(
        game.join("FRAMEGEN_PATCH"),
        marker_json("dxgi.dll", false, &[]),
    );
    let found = detect_foreign(&game, &game);
    let helix = found
        .iter()
        .find(|i| i.kind == ForeignKind::OptiHelix)
        .unwrap();
    assert_eq!(helix.tool, ForeignTool::HelixSrManager);
    assert_eq!(helix.proxy_dll, None);
    assert_eq!(helix.confidence, Confidence::High);
    let plan = takeover_plan(helix);
    let ini = steps(&plan)
        .iter()
        .find_map(|s| match s {
            TakeoverStep::RestoreIniKeys(r) => Some(r),
            _ => None,
        })
        .unwrap();
    assert_eq!(ini.ini, game.join("OptiScaler.ini"));
    assert_eq!(ini.previous["Libraries/FfxDx12Path"], None);
    assert_eq!(ini.set["Upscalers/Dx12Upscaler"], "fsr31");
    apply_takeover(&plan).unwrap();
    assert!(!game.join("HelixSR").exists());
    assert!(!game.join("OptiScaler.ini.helixsr-backup").exists());
    // OptiScaler itself is untouched by this plan.
    assert!(game.join("dxgi.dll").is_file());
    assert!(game.join("OptiScaler.ini").is_file());
}

#[test]
fn dmfg_helixsr_in_optiscaler_is_detected() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("OptiScaler.ini"), "[FSR]\nFsr4Update=false\n");
    write(game.join("HelixSR-OptiScaler/helixsr.dll"), b"MZ helix");
    write(
        game.join("HelixSR-OptiScaler/multifg-helixsr.json"),
        r#"{"helixsr": "v1.9.3", "previous": {"FSR/Fsr4Update": "true", "Upscalers/Dx12Upscaler": null}}"#,
    );
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.tool, ForeignTool::DeckyMultiFrameGen);
    assert_eq!(install.kind, ForeignKind::OptiHelix);
    assert_eq!(install.confidence, Confidence::High);
    let ini = install.ini_restore.as_ref().unwrap();
    assert_eq!(ini.set["FSR/Fsr4Update"], "false");
    assert!(ini.set["Libraries/FfxDx12Path"].starts_with("Z:\\"));
    assert!(ini.set["Libraries/FfxDx12Path"].ends_with("HelixSR-OptiScaler\\helixsr.dll"));
}

#[test]
fn helixsr_ngx_way_by_manager_and_official_setup_records() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(
        game.join("OptiScaler.ini"),
        "[Upscalers]\nDx12Upscaler=dlss\n",
    );
    write(game.join("HelixSR/nvngx.dll"), b"MZ helix");
    write(
        game.join("HelixSR/helixsr-install.json"),
        r#"{"helixsr": "1.9.3", "previous": {"Dx12Upscaler": "auto", "NvngxPath": null}}"#,
    );
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.tool, ForeignTool::HelixSrManager);
    assert_eq!(install.confidence, Confidence::High);
    assert!(
        install
            .launch_fragments
            .contains(&"PROTON_FORCE_NVAPI=1".to_owned())
    );
    let ini = install.ini_restore.as_ref().unwrap();
    assert!(ini.previous.contains_key("Libraries/NvngxPath"));

    // HelixSR's own setup (1.7+, any "installed by"): HelixSR's own record, not foreign
    // (changed by T56: it was a Low `UnverifiedLayout` install).
    let game = tmp.join("Game2");
    write(game.join("game.exe"), b"MZ");
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    write(
        game.join("HelixSR/helixsr-install.json"),
        r#"{"helixsr": "1.9.3", "route": "optiscaler"}"#,
    );
    assert!(detect_foreign(&game, &game).is_empty());
    write(
        game.join("HelixSR/helixsr-install.json"),
        r#"{"helixsr": "1.9.3", "route": "optiscaler", "installed_by": "HelixSR Desktop"}"#,
    );
    assert!(detect_foreign(&game, &game).is_empty());
}

// ---------------------------------------------------------------------------------------------
// ANR FG and the FSR 4 injector
// ---------------------------------------------------------------------------------------------

#[test]
fn anr_fg_is_recognised_but_never_taken_over() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), opti_dll());
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    write(
        game.join("OptiScaler/nr_fg_install.json"),
        r#"{"originals": {}, "proxy": "dxgi.dll"}"#,
    );
    write(
        game.join("OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini"),
        "model_size = large\n",
    );
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.kind, ForeignKind::AnrFg);
    assert_eq!(install.proxy_dll.as_deref(), Some("dxgi.dll"));
    assert_eq!(install.confidence, Confidence::Low);
    assert!(
        install
            .markers
            .contains(&game.join("OptiScaler/nr_fg_install.json"))
    );
    assert_eq!(
        install.launch_fragments,
        vec!["WINEDLLOVERRIDES=\"dxgi=n,b\""]
    );
    let reasons = manual_reasons(takeover_plan(&install));
    assert!(reasons.contains(&ManualReason::UnverifiedLayout));
    assert!(reasons.contains(&ManualReason::UseToolUninstaller));
}

#[test]
fn fsr4_injector_is_low_confidence() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("amdxc64.dll"), fake_dll(&["shim"]));
    write(game.join("amdxcffx64.dll"), fake_dll(&["amd"]));
    // As found on a real machine: OptiScaler's folder is still there, its proxy was renamed away.
    write(
        game.join("OptiScaler/fakenvapi.dll"),
        fake_dll(&["fakenvapi"]),
    );
    write(game.join("dxgi.dll.old"), opti_dll());
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.kind, ForeignKind::Fsr4Injector);
    // The two files name no tool.
    assert_eq!(install.tool, ForeignTool::Unknown);
    assert_eq!(install.confidence, Confidence::Low);
    assert_eq!(install.reasons, vec![ManualReason::UnverifiedLayout]);
    // The conservative plan moves the pair and the folder aside and nothing else.
    let plan = takeover_plan(&install);
    assert_eq!(
        plan.launch_fragments(),
        vec!["WINEDLLOVERRIDES=amdxc64=n,b"]
    );
    apply_takeover(&plan).unwrap();
    let backup = game.join(TAKEOVER_BACKUP_DIR);
    for name in ["amdxc64.dll", "amdxcffx64.dll", "OptiScaler/fakenvapi.dll"] {
        assert!(!game.join(name).exists(), "{name} is still in the game");
        assert!(backup.join(name).is_file(), "{name} is not in the backup");
    }
    assert!(game.join("game.exe").is_file());
    assert!(
        game.join("dxgi.dll.old").is_file(),
        "not provably part of it"
    );
    assert!(detect_foreign(&game, &game).is_empty());

    // With another doubt on top the plan stays manual.
    let mut doubted = install.clone();
    doubted.reasons.push(ManualReason::ConflictingMarkers);
    assert!(matches!(
        takeover_plan(&doubted),
        TakeoverPlan::Manual { .. }
    ));

    // The same two files next to an OptiScaler install are Decky Framegen's variant files.
    let game = tmp.join("Game2");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    write(game.join("amdxc64.dll"), fake_dll(&["shim"]));
    write(game.join("amdxcffx64.dll"), fake_dll(&["amd"]));
    let install = only(detect_foreign(&game, &game));
    assert_eq!(install.kind, ForeignKind::OptiScaler);
}

// ---------------------------------------------------------------------------------------------
// Apply safety
// ---------------------------------------------------------------------------------------------

#[test]
fn apply_refuses_paths_outside_the_game_and_missing_backups_before_moving_anything() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    mkdir(&game);
    write(game.join("mine.txt"), "x");
    let victim = tmp.join("victim.txt");
    write(&victim, "keep");

    let plan = TakeoverPlan::Steps {
        exe_dir: game.clone(),
        steps: vec![
            TakeoverStep::MoveAside {
                path: game.join("mine.txt"),
            },
            TakeoverStep::MoveAside {
                path: game.join("../victim.txt"),
            },
        ],
        left_in_place: Vec::new(),
    };
    assert!(apply_takeover(&plan).is_err());
    assert!(
        game.join("mine.txt").is_file(),
        "nothing moved before the check"
    );
    assert!(victim.is_file());

    let plan = TakeoverPlan::Steps {
        exe_dir: game.clone(),
        steps: vec![
            TakeoverStep::MoveAside {
                path: game.join("mine.txt"),
            },
            TakeoverStep::Restore {
                backup: game.join("gone.b"),
                original: game.join("gone"),
            },
        ],
        left_in_place: Vec::new(),
    };
    assert!(apply_takeover(&plan).is_err());
    assert!(game.join("mine.txt").is_file());
}

#[test]
fn a_hand_edited_install_with_a_hostile_path_gets_no_plan() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    let mut install = only(detect_foreign(&game, &game));
    install.created.push(tmp.join("elsewhere.txt"));
    assert!(matches!(
        manual_reasons(takeover_plan(&install)).as_slice(),
        [ManualReason::UnsafePath(_)]
    ));
}

// ---------------------------------------------------------------------------------------------
// Launch fragments
// ---------------------------------------------------------------------------------------------

#[test]
fn finds_every_tool_fragment_and_nothing_else() {
    let opts = "MANGOHUD=1 WINEDLLOVERRIDES=dxgi=n,b SteamDeck=0 ~/fgmod/fgmod %command% -dx12 --name=\"a b\"";
    let found = launch_fragment_in(opts);
    let kinds: Vec<_> = found.iter().map(|f| (f.kind, f.text.as_str())).collect();
    assert_eq!(
        kinds,
        vec![
            (FragmentKind::WineDllOverride, "WINEDLLOVERRIDES=dxgi=n,b"),
            (FragmentKind::SteamDeck, "SteamDeck=0"),
            (FragmentKind::FgmodWrapper, "~/fgmod/fgmod"),
        ]
    );
    assert!(found.iter().all(|f| f.tool == ForeignTool::DeckyFramegen));
    for f in &found {
        assert_eq!(&opts[f.start..f.end], f.text);
    }

    // Other users of the same variable, other values, other wrappers: not ours to touch.
    for text in [
        "MANGOHUD=1 %command%",
        "WINEDLLOVERRIDES=\"mscoree=d;dxgi=n,b\" %command%",
        "WINEDLLOVERRIDES=dxgi=n %command%",
        "WINEDLLOVERRIDES=d3d9=n,b %command%",
        "SteamDeck=1 %command%",
        "mangohud %command%",
        "",
    ] {
        assert!(launch_fragment_in(text).is_empty(), "{text}");
    }
}

#[test]
fn recognises_wrapper_path_forms_and_the_uninstaller() {
    for wrapper in [
        "~/fgmod/fgmod",
        "\"$HOME/fgmod/fgmod\"",
        "/home/deck/fgmod/fgmod",
        "'/home/deck/fgmod/fgmod'",
    ] {
        let opts = format!("FrameGen_Enabled=true {wrapper} %command%");
        let found = launch_fragment_in(&opts);
        assert_eq!(found.len(), 1, "{opts}");
        assert_eq!(found[0].kind, FragmentKind::FgmodWrapper);
        assert_eq!(
            strip_fragment(&opts, &found[0]),
            "FrameGen_Enabled=true %command%"
        );
    }
    let found = launch_fragment_in("~/fgmod/fgmod-uninstaller.sh %command%");
    assert_eq!(found[0].kind, FragmentKind::FgmodUninstaller);
}

#[test]
fn quoted_override_is_not_attributed_to_one_tool() {
    let found = launch_fragment_in("WINEDLLOVERRIDES=\"dxgi=n,b\" %command%");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].tool, ForeignTool::Unknown);
    let found = launch_fragment_in("WINEDLLOVERRIDES=amdxc64=n,b %command%");
    assert_eq!(found[0].tool, ForeignTool::DeckyMultiFrameGen);
}

#[test]
fn nvapi_variables_are_recognised_only_as_the_complete_set() {
    let all =
        "PROTON_FORCE_NVAPI=1 DXVK_NVAPI_GPU_ARCH=AD100 DXVK_NVAPI_ALLOW_OTHER_DRIVERS=1 %command%";
    let found = launch_fragment_in(all);
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|f| f.tool == ForeignTool::HelixSrManager));
    let mut opts = all.to_owned();
    // Offsets of the fragments found first go stale after each strip: the text is found again.
    for f in &found {
        opts = strip_fragment(&opts, f);
    }
    assert_eq!(opts, "%command%");
    assert!(launch_fragment_in("PROTON_FORCE_NVAPI=1 %command%").is_empty());
}

#[test]
fn strip_removes_exactly_one_fragment_and_keeps_the_rest_byte_for_byte() {
    let opts = "  FOO=\"x  y\"   WINEDLLOVERRIDES=dxgi=n,b  SteamDeck=0 %command%\t-a   -b ";
    let found = launch_fragment_in(opts);
    assert_eq!(found.len(), 2);
    let stripped = strip_fragment(opts, &found[0]);
    assert_eq!(
        stripped,
        "  FOO=\"x  y\"    SteamDeck=0 %command%\t-a   -b "
    );
    // Stale offsets still strip the same text; a fragment that is gone changes nothing.
    assert_eq!(
        strip_fragment(&stripped, &found[0]),
        stripped,
        "gone fragment"
    );
    // Two identical fragments: one goes.
    let twice = "SteamDeck=0 SteamDeck=0 %command%";
    let found = launch_fragment_in(twice);
    assert_eq!(strip_fragment(twice, &found[1]), "SteamDeck=0 %command%");
    // Last word: the space before it goes.
    let last = "%command% SteamDeck=0";
    let found = launch_fragment_in(last);
    assert_eq!(strip_fragment(last, &found[0]), "%command%");
    // A multi-byte neighbour is fine.
    let utf = "名前=値 SteamDeck=0 %command%";
    let found = launch_fragment_in(utf);
    assert_eq!(strip_fragment(utf, &found[0]), "名前=値 %command%");
}

#[test]
fn add_then_strip_round_trips_the_users_options() {
    for original in [
        "",
        "%command%",
        "-windowed %command% -dx12",
        "MANGOHUD=1 %command%",
        "gamemoderun %command% --arg=\"two words\"",
    ] {
        let (with_override, _) = dlloverride::add(original, "winmm.dll").unwrap();
        let tool_options = format!("SteamDeck=0 {with_override}");
        let mut opts = tool_options.clone();
        // Removing each of the tool's two fragments, one at a time, leaves what `remove` of
        // our own record leaves: nothing but the user's text.
        for _ in 0..2 {
            let found = launch_fragment_in(&opts);
            let Some(first) = found.first() else { break };
            opts = strip_fragment(&opts, first);
        }
        let expected = if original.is_empty() {
            "%command%"
        } else if original.contains("%command%") {
            original
        } else {
            unreachable!()
        };
        assert_eq!(opts, expected, "from {original:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Leftovers
// ---------------------------------------------------------------------------------------------

fn leftovers(game: &Path) -> Vec<Leftover> {
    find_leftovers(game, game, &InstallMarkers::default())
}

fn get<'a>(items: &'a [Leftover], path: &Path) -> Option<&'a Leftover> {
    items.iter().find(|l| l.path == path)
}

#[test]
fn stale_backup_with_an_identical_original_is_safe_a_different_one_is_not() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), fake_dll(&["game dxgi"]));
    write(game.join("dxgi.dll.b"), fake_dll(&["game dxgi"]));
    write(game.join("version.dll"), fake_dll(&["game version v2"]));
    write(game.join("version.dll.b"), fake_dll(&["game version v1"]));
    write(game.join("winmm.dll.b"), fake_dll(&["game winmm"]));

    let found = leftovers(&game);
    let stale = get(&found, &game.join("dxgi.dll.b")).unwrap();
    assert!(stale.safe_to_delete);
    assert_eq!(stale.origin, ForeignTool::DeckyFramegen);
    assert!(
        matches!(&stale.reason, LeftoverReason::StaleBackup { original } if *original == game.join("dxgi.dll"))
    );
    let differs = get(&found, &game.join("version.dll.b")).unwrap();
    assert!(!differs.safe_to_delete);
    assert!(matches!(
        differs.reason,
        LeftoverReason::BackupDiffers { .. }
    ));
    // No original: it has to be restored, never deleted.
    let missing = get(&found, &game.join("winmm.dll.b")).unwrap();
    assert!(!missing.safe_to_delete);
    assert_eq!(missing.reason, LeftoverReason::BackupNeedsRestore);
    // The game's own files are never listed.
    assert!(get(&found, &game.join("dxgi.dll")).is_none());
    assert!(get(&found, &game.join("version.dll")).is_none());
}

#[test]
fn helixsr_original_dll_and_backup_folder_are_classified() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    let sub = game.join("content");
    write(game.join("game.exe"), b"MZ");
    write(
        sub.join("amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&["game fsr"]),
    );
    write(
        sub.join("amd_fidelityfx_upscaler_dx12.original.dll"),
        fake_dll(&["game fsr"]),
    );
    write(game.join("dxgi.dll"), fake_dll(&["game dxgi"]));
    write(
        game.join("HelixSR-Scaler-backup/dxgi.dll"),
        fake_dll(&["game dxgi"]),
    );
    write(
        game.join("HelixSR-Scaler-backup/extra/x.dll"),
        fake_dll(&["x"]),
    );

    let found = leftovers(&game);
    let original = sub.join("amd_fidelityfx_upscaler_dx12.original.dll");
    let item = get(&found, &original).unwrap();
    assert!(item.safe_to_delete);
    assert_eq!(item.origin, ForeignTool::HelixSrSetup);
    assert!(
        get(&found, &game.join("HelixSR-Scaler-backup/dxgi.dll"))
            .unwrap()
            .safe_to_delete
    );
    let orphan = get(&found, &game.join("HelixSR-Scaler-backup/extra/x.dll")).unwrap();
    assert!(!orphan.safe_to_delete);
    assert_eq!(orphan.reason, LeftoverReason::BackupNeedsRestore);

    // With HelixSR still in place the backup is the live install's, not a leftover.
    write(
        sub.join("amd_fidelityfx_upscaler_dx12.dll"),
        helixsr_dll("1.9.3", true, b""),
    );
    write(
        sub.join("helixsr-install.json"),
        r#"{"helixsr": "1.9.3", "files": ["amd_fidelityfx_upscaler_dx12.dll"]}"#,
    );
    let found = leftovers(&game);
    assert!(get(&found, &original).is_none());
}

#[test]
fn live_installs_are_never_leftovers() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    patch_decky(&game, "dxgi.dll", false);
    write(game.join("version.dll.b"), fake_dll(&["x"]));
    let found = leftovers(&game);
    // Everything of the valid Decky Framegen install is left alone ...
    for name in [
        "dxgi.dll.b",
        "dxgi.dll",
        "OptiScaler.ini",
        "OptiScaler.log",
        "FRAMEGEN_PATCH",
        "D3D12_Optiscaler",
        "plugins",
        "amd_fidelityfx_dx12.dll.b",
    ] {
        assert!(get(&found, &game.join(name)).is_none(), "{name}");
    }
    // ... including every backup in its set, which a takeover restores.
    assert!(get(&found, &game.join("version.dll.b")).is_none());
    // A backup in the folder of another tool is listed.
    write(
        game.join("HelixSR-Scaler-backup/winmm.dll"),
        fake_dll(&["w"]),
    );
    let found = leftovers(&game);
    assert!(get(&found, &game.join("HelixSR-Scaler-backup/winmm.dll")).is_some());
}

#[test]
fn the_callers_active_install_is_never_a_leftover() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), opti_dll());
    write(game.join("dxgi.dll.b"), fake_dll(&["game dxgi"]));
    write(game.join("OptiScaler.log"), "log");
    write(game.join("HelixSR-fsrfg/helixsr.log"), "log");
    write(
        game.join("HelixSR-Scaler-backup/winmm.dll"),
        fake_dll(&["w"]),
    );
    mkdir(game.join("D3D12_Optiscaler"));

    let none = leftovers(&game);
    assert!(get(&none, &game.join("dxgi.dll")).is_some());
    assert!(get(&none, &game.join("dxgi.dll.b")).is_some());
    assert!(get(&none, &game.join("D3D12_Optiscaler")).is_some());

    let active = InstallMarkers {
        proxy_dll: Some("dxgi.dll".to_owned()),
        folders: vec![
            PathBuf::from("HelixSR-fsrfg"),
            PathBuf::from("HelixSR-Scaler-backup"),
        ],
        files: vec![game.join("OptiScaler.log")],
    };
    let found = find_leftovers(&game, &game, &active);
    for name in [
        "dxgi.dll",
        "dxgi.dll.b",
        "OptiScaler.log",
        "HelixSR-fsrfg",
        "HelixSR-Scaler-backup/winmm.dll",
    ] {
        assert!(get(&found, &game.join(name)).is_none(), "{name}");
    }
    assert!(get(&found, &game.join("D3D12_Optiscaler")).is_some());
}

#[test]
fn scaler_assistants_install_is_never_a_leftover() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    make_game(&game);
    make_scaler_assistant(&game, "winmm.dll");
    write(game.join("winmm.dll.b"), fake_dll(&["game winmm"]));
    write(game.join("OptiScaler.log"), "log");
    mkdir(game.join("ScalerAssistant/backup"));
    let found = leftovers(&game);
    for name in [
        "winmm.dll",
        "winmm.dll.b",
        "ScalerAssistant",
        "ScalerAssistant/backup",
    ] {
        assert!(get(&found, &game.join(name)).is_none(), "{name}");
    }
}

#[test]
fn empty_tool_folders_are_safe_and_non_empty_ones_are_not_listed() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    mkdir(game.join("HelixSR/backup/deeper"));
    mkdir(game.join("HelixSR-fsrfg"));
    write(game.join("HelixSR-fsrfg/k/helixsr.dll"), b"MZ");
    mkdir(game.join("D3D12_Optiscaler"));
    mkdir(game.join("plugins"));
    mkdir(game.join("Content"));
    let found = leftovers(&game);
    for (name, origin) in [
        ("HelixSR", ForeignTool::HelixSrSetup),
        ("D3D12_Optiscaler", ForeignTool::DeckyFramegen),
    ] {
        let item = get(&found, &game.join(name)).unwrap();
        assert!(item.safe_to_delete);
        assert_eq!(item.origin, origin);
        assert_eq!(item.reason, LeftoverReason::EmptyFolder);
    }
    assert!(get(&found, &game.join("HelixSR-fsrfg")).is_none());
    // A generic folder name is not guessed at.
    assert!(get(&found, &game.join("plugins")).is_none());
    assert!(get(&found, &game.join("Content")).is_none());
}

#[test]
fn logs_are_listed_only_when_no_build_is_around() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("OptiScaler.log"), "log");
    write(game.join("fakenvapi.log"), "log");
    write(game.join("HLX_FSR.log"), "log");
    write(game.join("helixsr.log"), "log");
    let found = leftovers(&game);
    for name in [
        "OptiScaler.log",
        "fakenvapi.log",
        "HLX_FSR.log",
        "helixsr.log",
    ] {
        let item = get(&found, &game.join(name)).unwrap();
        assert!(item.safe_to_delete, "{name}");
        assert_eq!(item.reason, LeftoverReason::Log);
    }

    // An OptiScaler build in the folder: its logs are in use.
    write(game.join("dxgi.dll"), opti_dll());
    let found = leftovers(&game);
    assert!(get(&found, &game.join("OptiScaler.log")).is_none());
    assert!(get(&found, &game.join("HLX_FSR.log")).is_some());

    // A HelixSR DLL in the folder: HelixSR's logs are in use.
    write(
        game.join("amd_fidelityfx_upscaler_dx12.dll"),
        helixsr_dll("1.9.3", true, b""),
    );
    let found = leftovers(&game);
    assert!(get(&found, &game.join("HLX_FSR.log")).is_none());
}

#[test]
fn orphaned_proxies_need_a_signature_and_nothing_else_next_to_them() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), opti_dll());
    write(game.join("winmm.dll"), fake_dll(&["game winmm"]));
    let found = leftovers(&game);
    let orphan = get(&found, &game.join("dxgi.dll")).unwrap();
    assert!(orphan.safe_to_delete);
    assert_eq!(orphan.reason, LeftoverReason::OrphanedProxy);
    assert!(
        get(&found, &game.join("winmm.dll")).is_none(),
        "the game's own file"
    );

    // A configuration next to it: possibly a manual install, listed but kept.
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    let found = leftovers(&game);
    let item = get(&found, &game.join("dxgi.dll")).unwrap();
    assert!(!item.safe_to_delete);
    assert_eq!(item.reason, LeftoverReason::OrphanedProxyWithConfig);
    let ini = get(&found, &game.join("OptiScaler.ini"));
    assert!(ini.is_none(), "the ini belongs to the build that is there");

    // A backup of the game's file: it has to go back first.
    fs::remove_file(game.join("OptiScaler.ini")).unwrap();
    write(game.join("dxgi.dll.b"), fake_dll(&["game dxgi"]));
    let found = leftovers(&game);
    let item = get(&found, &game.join("dxgi.dll")).unwrap();
    assert!(!item.safe_to_delete);
    assert_eq!(item.reason, LeftoverReason::OrphanedProxyWithBackup);
}

#[test]
fn a_configuration_without_a_build_is_listed_but_not_deletable() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    let found = leftovers(&game);
    let item = get(&found, &game.join("OptiScaler.ini")).unwrap();
    assert!(!item.safe_to_delete);
    assert_eq!(item.reason, LeftoverReason::ConfigFile);
}

#[test]
fn remove_leftovers_deletes_only_what_is_safe() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), fake_dll(&["game dxgi"]));
    write(game.join("dxgi.dll.b"), fake_dll(&["game dxgi"]));
    write(game.join("version.dll"), fake_dll(&["v2"]));
    write(game.join("version.dll.b"), fake_dll(&["v1"]));
    write(game.join("OptiScaler.log"), "log");
    write(game.join("OptiScaler.ini"), "[x]\n");
    mkdir(game.join("HelixSR/backup"));

    let found = leftovers(&game);
    let report = remove_leftovers(&found).unwrap();
    assert!(report.skipped.is_empty());
    assert!(!game.join("dxgi.dll.b").exists());
    assert!(!game.join("OptiScaler.log").exists());
    assert!(!game.join("HelixSR").exists());
    // Not safe: kept.
    assert!(game.join("version.dll.b").is_file());
    assert!(game.join("OptiScaler.ini").is_file());
    // The game's own files stay.
    assert!(game.join("dxgi.dll").is_file());
    assert!(game.join("version.dll").is_file());
    // Nothing is left to list but the kept ones.
    let again = leftovers(&game);
    assert!(again.iter().all(|l| !l.safe_to_delete), "{again:#?}");
}

#[test]
fn remove_leftovers_refuses_paths_outside_the_install_folder() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    let outside = tmp.join("Other");
    write(game.join("game.exe"), b"MZ");
    write(game.join("OptiScaler.log"), "log");
    write(outside.join("precious.log"), "keep");
    mkdir(outside.join("folder"));
    let base = Leftover {
        path: game.join("OptiScaler.log"),
        root: game.clone(),
        origin: ForeignTool::Unknown,
        safe_to_delete: true,
        reason: LeftoverReason::Log,
    };

    // A path in another folder.
    let evil = Leftover {
        path: outside.join("precious.log"),
        ..base.clone()
    };
    assert!(remove_leftovers(&[base.clone(), evil]).is_err());
    assert!(
        game.join("OptiScaler.log").is_file(),
        "nothing deleted at all"
    );
    assert!(outside.join("precious.log").is_file());

    // `..` components.
    let evil = Leftover {
        path: game.join("../Other/precious.log"),
        ..base.clone()
    };
    assert!(remove_leftovers(&[evil]).is_err());
    assert!(outside.join("precious.log").is_file());

    // A symbolic link inside the install folder that points out of it.
    std::os::unix::fs::symlink(&outside, game.join("link")).unwrap();
    let evil = Leftover {
        path: game.join("link/precious.log"),
        ..base.clone()
    };
    assert!(remove_leftovers(&[evil]).is_err());
    assert!(outside.join("precious.log").is_file());

    // The install folder itself.
    let evil = Leftover {
        path: game.clone(),
        ..base.clone()
    };
    assert!(remove_leftovers(&[evil]).is_err());
    assert!(game.is_dir());

    // An outside path that is not safe is never touched and does not stop the rest.
    let inert = Leftover {
        path: outside.join("precious.log"),
        safe_to_delete: false,
        ..base.clone()
    };
    let report = remove_leftovers(&[inert, base]).unwrap();
    assert_eq!(report.removed, vec![game.join("OptiScaler.log")]);
    assert!(outside.join("precious.log").is_file());
}

#[test]
fn a_leftover_that_changed_since_the_scan_is_skipped() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), fake_dll(&["game dxgi"]));
    write(game.join("dxgi.dll.b"), fake_dll(&["game dxgi"]));
    mkdir(game.join("HelixSR"));
    let found = leftovers(&game);
    assert_eq!(found.iter().filter(|l| l.safe_to_delete).count(), 2);

    // The game was updated, and a file appeared in the "empty" folder, after the scan.
    write(game.join("dxgi.dll"), fake_dll(&["game dxgi v2"]));
    write(game.join("HelixSR/new.txt"), "x");
    let report = remove_leftovers(&found).unwrap();
    assert!(report.removed.is_empty());
    assert_eq!(report.skipped.len(), 2);
    assert!(game.join("dxgi.dll.b").is_file());
    assert!(game.join("HelixSR/new.txt").is_file());
}

#[test]
fn own_helixsr_dropin_records_are_not_foreign() {
    for by in ["FG-Scaler Assistant 0.3.0", "Scaler Assistant 1.4"] {
        let tmp = TestDir::new();
        let game = tmp.join("Game");
        write(game.join("game.exe"), b"MZ");
        write(
            game.join("amd_fidelityfx_upscaler_dx12.dll"),
            helixsr_dll("1.9.3", true, b""),
        );
        write(
            game.join("amd_fidelityfx_upscaler_dx12.original.dll"),
            fake_dll(&["game ffx upscaler"]),
        );
        write(
            game.join("HelixSR/helixsr-install.json"),
            serde_json::to_string(&json!({
                "helixsr": "1.9.3", "route": "direct",
                "files": ["amd_fidelityfx_upscaler_dx12.dll"], "installed_by": by,
            }))
            .unwrap(),
        );
        assert!(detect_foreign(&game, &game).is_empty(), "{by}");
    }
}

#[test]
fn own_anr_fg_install_is_not_foreign() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), opti_dll());
    write(game.join("OptiScaler.ini"), "[Upscalers]\n");
    write(
        game.join("OptiScaler/nr_fg_install.json"),
        r#"{"originals": {}, "proxy": "dxgi.dll"}"#,
    );
    assert_eq!(detect_foreign(&game, &game).len(), 1);
    write(
        game.join(fgsa_scaler::anrfg::RECORD_FILE),
        r#"{"version": 1, "proxy": "dxgi.dll"}"#,
    );
    assert!(detect_foreign(&game, &game).is_empty());
}

fn trash_fixture(tmp: &TestDir) -> PathBuf {
    let game = tmp.join("Game");
    write(game.join("game.exe"), b"MZ");
    write(game.join("dxgi.dll"), fake_dll(&["game dxgi"]));
    write(game.join("dxgi.dll.b"), fake_dll(&["game dxgi"]));
    write(game.join("OptiScaler.log"), "log");
    mkdir(game.join("HelixSR/backup"));
    game
}

#[test]
fn trash_leftovers_moves_to_the_freedesktop_trash() {
    let tmp = TestDir::new();
    let game = trash_fixture(&tmp);
    let data = tmp.join("data");
    let trash = XdgTrash::new(&data).at(1_700_000_000);
    let found = leftovers(&game);
    let report = trash_leftovers(&found, &trash).unwrap();
    assert!(report.too_large.is_empty() && report.skipped.is_empty());
    assert!(!game.join("dxgi.dll.b").exists());
    assert!(!game.join("OptiScaler.log").exists());
    assert!(!game.join("HelixSR").exists());
    assert!(game.join("dxgi.dll").is_file(), "the game's own file stays");
    assert_eq!(
        fs::read_to_string(data.join("Trash/files/OptiScaler.log")).unwrap(),
        "log"
    );
    assert!(data.join("Trash/files/HelixSR/backup").is_dir());
    let info = fs::read_to_string(data.join("Trash/info/OptiScaler.log.trashinfo")).unwrap();
    assert_eq!(
        info,
        format!(
            "[Trash Info]\nPath={}\nDeletionDate=2023-11-14T22:13:20\n",
            game.join("OptiScaler.log").display()
        )
    );
}

#[test]
fn trashed_names_are_unique_and_paths_are_percent_encoded() {
    let tmp = TestDir::new();
    let data = tmp.join("data");
    let trash = XdgTrash::new(&data).with_utc_offset(3600).at(0);
    write(tmp.join("a b/x%.log"), "one");
    write(tmp.join("c/x%.log"), "two");
    trash.trash(&tmp.join("a b/x%.log")).unwrap();
    trash.trash(&tmp.join("c/x%.log")).unwrap();
    assert_eq!(
        fs::read_to_string(data.join("Trash/files/x%.log")).unwrap(),
        "one"
    );
    assert_eq!(
        fs::read_to_string(data.join("Trash/files/x%.log.1")).unwrap(),
        "two"
    );
    let info = fs::read_to_string(data.join("Trash/info/x%.log.trashinfo")).unwrap();
    assert!(info.contains(&format!(
        "Path={}/a%20b/x%25.log\nDeletionDate=1970-01-01T01:00:00\n",
        tmp.path().display()
    )));
    assert!(data.join("Trash/info/x%.log.1.trashinfo").is_file());
}

#[test]
fn trashing_across_filesystems_copies_up_to_the_limit_and_never_deletes_larger_items() {
    let tmp = TestDir::new();
    let game = trash_fixture(&tmp);
    write(game.join("OptiScaler.log"), vec![b'x'; 100]);
    let data = tmp.join("data");
    let found = leftovers(&game);

    // Over the limit: reported, the files stay (the empty folder is small enough to move).
    let small = XdgTrash::new(&data).copy_only().with_copy_limit(10);
    let report = trash_leftovers(&found, &small).unwrap();
    assert_eq!(report.removed, [game.join("HelixSR")], "{report:?}");
    assert!(report.too_large.contains(&game.join("OptiScaler.log")));
    assert!(game.join("OptiScaler.log").is_file());
    assert!(game.join("dxgi.dll.b").is_file());
    let left = fs::read_dir(data.join("Trash/info")).map_or(0, Iterator::count);
    assert_eq!(left, 1, "a trashinfo only for what was moved");

    // Within the limit: copied, then the original is deleted.
    let trash = XdgTrash::new(&data).copy_only();
    let found = leftovers(&game);
    let report = trash_leftovers(&found, &trash).unwrap();
    assert!(report.too_large.is_empty());
    assert!(!game.join("OptiScaler.log").exists());
    assert_eq!(
        fs::read(data.join("Trash/files/OptiScaler.log")).unwrap(),
        vec![b'x'; 100]
    );
    assert!(data.join("Trash/files/HelixSR/backup").is_dir());
}

#[test]
fn trash_leftovers_has_the_checks_of_remove_leftovers() {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    let outside = tmp.join("Other");
    write(game.join("game.exe"), b"MZ");
    write(game.join("OptiScaler.log"), "log");
    write(outside.join("precious.log"), "keep");
    let base = Leftover {
        path: game.join("OptiScaler.log"),
        root: game.clone(),
        origin: ForeignTool::Unknown,
        safe_to_delete: true,
        reason: LeftoverReason::Log,
    };
    let evil = Leftover {
        path: outside.join("precious.log"),
        ..base.clone()
    };
    let trash = XdgTrash::new(tmp.join("data"));
    assert!(trash_leftovers(&[base.clone(), evil], &trash).is_err());
    assert!(
        game.join("OptiScaler.log").is_file(),
        "nothing at all moved"
    );
    // Not safe entries are left alone.
    let unsafe_item = Leftover {
        safe_to_delete: false,
        ..base
    };
    let report = trash_leftovers(&[unsafe_item], &trash).unwrap();
    assert!(report.removed.is_empty());
    assert!(game.join("OptiScaler.log").is_file());
}
