#![allow(clippy::unwrap_used)]
//! Install, update, repair and remove HelixSR in a game, for every HelixSR generation: the
//! 1.x ways (done here), HelixSR 2.0 / 3.x through the release's installer (the fake bridge).
//! Ported from scaler-assistant's `tests/test_core.py` plus byte-identity, rollback and
//! interoperability cases. Tests that run the bridge return early without `python3`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fgsa_core::hostenv::HostEnv;
use fgsa_scaler::bridge::{Bridge, BridgeError};
use fgsa_scaler::helixsr::{self, HelixSrFolder, Problem, inspect};
use fgsa_scaler::hx_install::{
    FgBlock, FgConfigWriteError, HxInputs, HxInstallError, HxInstallKind, HxIssue, HxOutcome,
    HxPlan, HxRemoveOutcome, HxState, HxWay, custom_frame_generation_config,
    frame_generation_block, frame_generation_state, hscaler_record, hx_state, install_helixsr,
    install_helixsr_failing_at, plan_helixsr, remove_helixsr, remove_helixsr_failing_at,
    set_custom_frame_generation_config, set_frame_generation,
};
use fgsa_scaler::hxscaler;
use fgsa_scaler::hxsettings;
use fgsa_scaler::ini::win_path;
use fgsa_scaler::layout::{GameLayout, Platform, detect_layout};
use fgsa_testkit::helixsr::{
    HelixModern, HelixNgx, helixsr_dll, make_helixsr, make_helixsr_modern, make_helixsr_ngx,
};
use fgsa_testkit::steam::FakeSteam;
use fgsa_testkit::{TestDir, snapshot, write};
use serde_json::{Value, json};

const FSR_GAME: &str = "FsrGame";
const DLSS_GAME: &str = "DlssGame";
const UPSCALER: &str = "amd_fidelityfx_upscaler_dx12.dll";

struct Fx {
    tmp: TestDir,
    common: PathBuf,
    host: HostEnv,
}

fn fx() -> Fx {
    let tmp = TestDir::new();
    let steam = tmp.join("Steam");
    FakeSteam::standard(steam.clone()).build();
    Fx {
        common: steam.join("steamapps/common"),
        tmp,
        host: HostEnv::detect(),
    }
}

fn python3(host: &HostEnv) -> bool {
    host.which("python3").is_some()
}

fn original(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
    path.with_file_name(format!("{stem}.original.dll"))
}

fn read(path: impl AsRef<Path>) -> Vec<u8> {
    fs::read(path).unwrap()
}

fn text(path: impl AsRef<Path>) -> String {
    String::from_utf8_lossy(&read(path)).into_owned()
}

fn json_of(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&read(path)).unwrap()
}

impl Fx {
    fn game(&self, name: &str) -> PathBuf {
        self.common.join(name)
    }

    fn win64(&self) -> PathBuf {
        self.game(FSR_GAME).join("Game/Binaries/Win64")
    }

    fn bin(&self) -> PathBuf {
        self.game(DLSS_GAME).join("bin")
    }

    fn layout(&self, game: &str) -> GameLayout {
        detect_layout(&self.game(game), &[])
    }

    /// A 1.x release (HelixSR 1.9.0 in the Python tests' base fixture).
    fn legacy(&self, version: &str) -> HelixSrFolder {
        inspect(&make_helixsr(
            &self.tmp.join(format!("HelixSR-{version}")),
            version,
            true,
        ))
        .unwrap()
    }

    fn modern(&self, options: &HelixModern) -> HelixSrFolder {
        inspect(&make_helixsr_modern(
            &self.tmp.join(format!("HelixSR-{}", options.version)),
            options,
        ))
        .unwrap()
    }

    fn ngx(&self, options: &HelixNgx) -> HelixSrFolder {
        inspect(&make_helixsr_ngx(
            &self.tmp.join(format!("HelixSR-{}", options.version)),
            options,
        ))
        .unwrap()
    }

    fn try_plan_with(
        &self,
        game: &str,
        folder: &HelixSrFolder,
        way: HxWay,
        tweak: impl FnOnce(&mut HxInputs<'_>),
    ) -> Result<HxPlan, HxInstallError> {
        let dir = self.game(game);
        let mut inputs = HxInputs::new(&dir);
        inputs.nvidia_gpu = true;
        inputs.anticheat_ok = true;
        tweak(&mut inputs);
        plan_helixsr(&self.layout(game), folder, way, &inputs)
    }

    fn try_plan(
        &self,
        game: &str,
        folder: &HelixSrFolder,
        way: HxWay,
    ) -> Result<HxPlan, HxInstallError> {
        self.try_plan_with(game, folder, way, |_| {})
    }

    fn plan(&self, game: &str, folder: &HelixSrFolder, way: HxWay) -> HxPlan {
        self.try_plan(game, folder, way).unwrap()
    }

    fn try_apply(
        &self,
        game: &str,
        folder: &HelixSrFolder,
        way: HxWay,
    ) -> Result<HxOutcome, HxInstallError> {
        let plan = self.try_plan(game, folder, way)?;
        install_helixsr(&plan, folder, &Bridge::new(&self.host))
    }

    fn apply(&self, game: &str, folder: &HelixSrFolder, way: HxWay) -> HxOutcome {
        self.try_apply(game, folder, way).unwrap()
    }

    fn state(&self, game: &str, folder: &HelixSrFolder) -> HxState {
        hx_state(&self.layout(game), Some(folder))
    }

    fn remove(
        &self,
        game: &str,
        folder: Option<&HelixSrFolder>,
        remove_settings: bool,
    ) -> HxRemoveOutcome {
        remove_helixsr(
            &self.layout(game),
            folder,
            &Bridge::new(&self.host),
            remove_settings,
        )
        .unwrap()
    }
}

fn calls(folder: &HelixSrFolder) -> String {
    fs::read_to_string(folder.path.join("bridge-calls.txt")).unwrap_or_default()
}

fn settings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// Every step the install or removal takes fails once, in turn: each failure leaves the tree
/// as it was, and the first step number that no longer fails ends the loop.
fn rolls_back_everywhere<T>(
    root: &Path,
    mut attempt: impl FnMut(usize) -> Result<T, HxInstallError>,
) -> usize {
    let before = snapshot(root);
    for step in 0..400 {
        match attempt(step) {
            Err(error) => {
                assert!(
                    matches!(error, HxInstallError::Io { .. }),
                    "step {step}: {error}"
                );
                assert_eq!(
                    snapshot(root),
                    before,
                    "tree changed after a failure at step {step}"
                );
            }
            Ok(_) => return step,
        }
    }
    panic!("the operation never succeeded");
}

// ---- HelixSR 1.x: the FSR way ----------------------------------------------------------------

#[test]
fn fsr_way_install_and_remove() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let before = snapshot(fx.game(FSR_GAME));
    let target = fx.win64().join(UPSCALER);
    let outcome = fx.apply(FSR_GAME, &folder, HxWay::Direct);
    assert_eq!(outcome.kind, HxInstallKind::Install);
    assert_eq!(outcome.moved_aside, [UPSCALER]);
    assert!(outcome.override_add.is_none() && outcome.override_remove.is_none());
    assert_eq!(helixsr::dll_version(&target).as_deref(), Some("1.9.0"));
    assert_eq!(read(original(&target)), b"MZ ffxCreateContext game FSR");
    // The combined DLL stays the game's: HelixSR replaces only the upscaler DLL.
    assert!(!helixsr::is_helixsr(
        &fx.win64().join("amd_fidelityfx_dx12.dll")
    ));
    let record = json_of(fx.win64().join("helixsr-install.json"));
    assert_eq!(record["route"], "direct");
    assert_eq!(record["helixsr"], "1.9.0");
    assert_eq!(record["files"], json!([UPSCALER]));
    assert_eq!(record["installed_by"], fgsa_scaler::records::INSTALLED_BY);
    assert!(record["ini_made"].is_null());
    let state = fx.state(FSR_GAME, &folder);
    assert_eq!(state.way, Some(HxWay::Direct));
    assert_eq!(state.version.as_deref(), Some("1.9.0"));
    assert!(state.issues.is_empty() && !state.outdated());

    let removed = fx.remove(FSR_GAME, Some(&folder), false);
    assert_eq!(removed.way, Some(HxWay::Direct));
    assert_eq!(removed.restored, [UPSCALER]);
    assert_eq!(snapshot(fx.game(FSR_GAME)), before);
    assert!(!fx.state(FSR_GAME, &folder).installed());
}

#[test]
fn record_is_written_like_helixsr_does() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    let bytes = text(fx.win64().join("helixsr-install.json"));
    // json.dumps(record, indent=1) + "\n"
    assert!(bytes.starts_with("{\n \""), "{bytes}");
    assert!(bytes.contains("\n \"files\": [\n  \"amd_fidelityfx_upscaler_dx12.dll\"\n ]"));
    assert!(bytes.ends_with("}\n"));
}

#[test]
fn repair_after_game_update() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    let target = fx.win64().join(UPSCALER);
    fs::write(&target, b"MZ ffxCreateContext game FSR v2").unwrap(); // Steam updated the game
    assert_eq!(fx.state(FSR_GAME, &folder).issues, [HxIssue::GameUpdated]);
    let outcome = fx.apply(FSR_GAME, &folder, HxWay::Direct);
    assert_eq!(outcome.kind, HxInstallKind::Update);
    assert!(outcome.game_file_repaired);
    assert!(helixsr::is_helixsr(&target));
    assert_eq!(read(original(&target)), b"MZ ffxCreateContext game FSR v2");
    assert!(fx.state(FSR_GAME, &folder).issues.is_empty());
    fx.remove(FSR_GAME, None, false);
    assert_eq!(read(&target), b"MZ ffxCreateContext game FSR v2");
}

#[test]
fn drop_in_without_backup_is_reported_and_kept_on_removal() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    let target = fx.win64().join(UPSCALER);
    fs::remove_file(original(&target)).unwrap();
    assert_eq!(fx.state(FSR_GAME, &folder).issues, [HxIssue::NoBackup]);
    let outcome = fx.apply(FSR_GAME, &folder, HxWay::Direct);
    assert_eq!(outcome.no_backup, std::slice::from_ref(&target));
    let removed = fx.remove(FSR_GAME, None, false);
    assert_eq!(removed.no_backup, std::slice::from_ref(&target));
    assert!(helixsr::is_helixsr(&target), "nothing to put back");
}

#[test]
fn removal_leaves_the_games_updated_file_in_place() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    let target = fx.win64().join(UPSCALER);
    fs::write(&target, b"MZ ffxCreateContext game FSR v2").unwrap();
    let removed = fx.remove(FSR_GAME, None, false);
    assert_eq!(removed.left_in_place, std::slice::from_ref(&target));
    assert_eq!(read(&target), b"MZ ffxCreateContext game FSR v2");
    assert!(!fx.win64().join("helixsr-install.json").exists());
}

#[test]
fn helixsr_template_ini_removed_user_ini_kept() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let before = snapshot(fx.game(FSR_GAME));
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    let template = fx.win64().join("helixsr.ini");
    fs::write(&template, ";Sharpener = nvidia\n").unwrap();
    // made by HelixSR's setup, untouched: the record has its hash
    let path = fx.win64().join("helixsr-install.json");
    let mut record = json_of(&path);
    record["ini_made"] = json!(fgsa_testkit::sha256_file(&template));
    fs::write(&path, record.to_string()).unwrap();
    fx.remove(FSR_GAME, None, false);
    assert_eq!(snapshot(fx.game(FSR_GAME)), before);

    // a settings file the user edited stays unless they ask for it to go
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    hxsettings::write(&template, &settings(&[("Sharpener", "rcas")])).unwrap();
    let removed = fx.remove(FSR_GAME, None, false);
    assert!(removed.settings_kept && template.is_file());
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    let removed = fx.remove(FSR_GAME, None, true);
    assert!(!removed.settings_kept);
    assert_eq!(snapshot(fx.game(FSR_GAME)), before);
}

// ---- HelixSR 1.x: the OptiScaler way ---------------------------------------------------------

#[test]
fn optiscaler_way_backs_up_and_restores() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let before = snapshot(fx.game(FSR_GAME));
    let outcome = fx.apply(FSR_GAME, &folder, HxWay::OptiScaler);
    let hx = fx.win64().join("HelixSR");
    assert_eq!(outcome.optiscaler_name.as_deref(), Some("dxgi.dll"));
    assert!(outcome.override_add.is_none());
    assert_eq!(outcome.ini, Some(fgsa_scaler::records::IniOrigin::Created));
    assert!(helixsr::is_optiscaler(&fx.win64().join("dxgi.dll")));
    for name in ["helixsr.dll", "helixsr_upscaler.dll"] {
        assert_eq!(
            helixsr::dll_version(&hx.join(name)).as_deref(),
            Some("1.9.0")
        );
    }
    assert!(hx.join("amd_fidelityfx_upscaler_dx12.amd.dll").is_file());
    assert!(hx.join("amd_fidelityfx_framegeneration_dx12.dll").is_file());
    assert!(hx.join("my-fsr").is_dir());
    let ini = text(fx.win64().join("OptiScaler.ini"));
    let win = win_path(&fs::canonicalize(&hx).unwrap());
    assert!(ini.contains("Dx12Upscaler=fsr31\r\n"), "{ini}");
    assert!(
        ini.contains(&format!("FfxDx12Path={win}\\helixsr.dll\r\n")),
        "{ini}"
    );
    assert!(ini.contains(&format!("FfxDx12SRPath={win}\\helixsr_upscaler.dll\r\n")));
    assert!(ini.contains(&format!(
        "FfxDx12FGPath={win}\\amd_fidelityfx_framegeneration_dx12.dll\r\n"
    )));
    let record = json_of(hx.join("helixsr-install.json"));
    assert_eq!(record["route"], "optiscaler");
    assert_eq!(record["optiscaler"], "dxgi.dll");
    assert_eq!(record["moved"], json!([]));
    assert_eq!(record["ini"], "created");
    assert_eq!(record["created"], json!(["fakenvapi.dll", "fakenvapi.ini"]));
    assert_eq!(record["chosen"], "optiscaler"); // the game has FSR 3.1 too
    let state = fx.state(FSR_GAME, &folder);
    assert_eq!(state.way, Some(HxWay::OptiScaler));
    assert!(state.chosen && state.issues.is_empty());

    let removed = fx.remove(FSR_GAME, Some(&folder), false);
    assert!(removed.override_remove.is_none());
    assert_eq!(snapshot(fx.game(FSR_GAME)), before);
    assert!(!hx.exists());
}

#[test]
fn optiscaler_way_leaves_the_games_own_dxgi_alone() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let before = snapshot(fx.game(DLSS_GAME));
    let outcome = fx.apply(DLSS_GAME, &folder, HxWay::OptiScaler);
    assert_eq!(read(fx.bin().join("dxgi.dll")), b"MZ the game's own dxgi");
    assert!(helixsr::is_optiscaler(&fx.bin().join("winmm.dll")));
    assert_eq!(outcome.optiscaler_name.as_deref(), Some("winmm.dll"));
    assert_eq!(outcome.override_add.as_deref(), Some("winmm.dll"));
    assert!(outcome.moved_aside.is_empty());
    assert_eq!(
        fx.state(DLSS_GAME, &folder).optiscaler_name.as_deref(),
        Some("winmm.dll")
    );
    let removed = fx.remove(DLSS_GAME, Some(&folder), false);
    assert_eq!(removed.override_remove.as_deref(), Some("winmm.dll"));
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn repair_optiscaler_after_game_restores_its_dxgi() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(FSR_GAME, &folder, HxWay::OptiScaler);
    fs::write(fx.win64().join("dxgi.dll"), b"MZ the game's own dxgi v2").unwrap(); // a game update
    assert_eq!(fx.state(FSR_GAME, &folder).issues, [HxIssue::FilesReplaced]);
    let outcome = fx.apply(FSR_GAME, &folder, HxWay::OptiScaler);
    assert_eq!(outcome.kind, HxInstallKind::Update);
    assert!(outcome.game_file_repaired);
    assert!(helixsr::is_optiscaler(&fx.win64().join("dxgi.dll")));
    assert_eq!(
        read(fx.win64().join("HelixSR/backup/dxgi.dll")),
        b"MZ the game's own dxgi v2"
    );
    let state = fx.state(FSR_GAME, &folder);
    assert!(state.over_game_file && state.issues.is_empty());
    fx.remove(FSR_GAME, None, false);
    assert_eq!(
        read(fx.win64().join("dxgi.dll")),
        b"MZ the game's own dxgi v2"
    );
}

#[test]
fn existing_optiscaler_ini_is_edited_and_restored() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let own = "[Upscalers]\nDx12Upscaler=xess\n[Libraries]\nFfxDx12Path=auto\n[Menu]\nScale=1.5\n";
    fs::write(fx.bin().join("OptiScaler.ini"), own).unwrap();
    let before = snapshot(fx.game(DLSS_GAME));
    let outcome = fx.apply(DLSS_GAME, &folder, HxWay::OptiScaler);
    assert_eq!(outcome.ini, Some(fgsa_scaler::records::IniOrigin::Edited));
    let edited = text(fx.bin().join("OptiScaler.ini"));
    assert!(edited.contains("Dx12Upscaler=fsr31\n"), "{edited}");
    assert!(edited.contains("Scale=1.5\n"));
    assert!(edited.contains("FfxDx12SRPath=Z:"));
    fx.remove(DLSS_GAME, None, false);
    assert_eq!(text(fx.bin().join("OptiScaler.ini")), own);
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn hand_replaced_amd_fsr_is_kept_on_update() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(DLSS_GAME, &folder, HxWay::OptiScaler);
    let mine = fx
        .bin()
        .join("HelixSR/amd_fidelityfx_upscaler_dx12.amd.dll");
    fs::write(&mine, b"MZ ffxCreateContext FSR 4 by hand").unwrap();
    let outcome = fx.apply(DLSS_GAME, &folder, HxWay::OptiScaler);
    assert_eq!(read(&mine), b"MZ ffxCreateContext FSR 4 by hand");
    assert_eq!(outcome.kept, [mine.file_name().unwrap().to_string_lossy()]);
}

#[test]
fn my_fsr_folder_with_the_users_files_stays() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(DLSS_GAME, &folder, HxWay::OptiScaler);
    let mine = fx.bin().join("HelixSR/my-fsr/amd_fsr4.dll");
    fs::write(&mine, b"MZ").unwrap();
    let removed = fx.remove(DLSS_GAME, None, false);
    assert!(removed.my_fsr_kept);
    assert!(mine.is_file());
}

#[test]
fn old_helixsr_1_5_record_is_refused() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let hx = fx.bin().join("HelixSR");
    write(
        hx.join("helixsr-install.json"),
        r#"{"helixsr": "1.5.0", "previous": {"Dx12Upscaler": null}}"#,
    );
    let before = snapshot(fx.game(DLSS_GAME));
    let error = fx
        .try_apply(DLSS_GAME, &folder, HxWay::OptiScaler)
        .unwrap_err();
    assert!(matches!(error, HxInstallError::OldRecord(_)), "{error}");
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

// ---- HelixSR 1.x: the DLSS way ---------------------------------------------------------------

#[test]
fn dlss_way_backs_up_the_games_dxgi_and_restores_it() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let before = snapshot(fx.game(DLSS_GAME));
    let outcome = fx.apply(DLSS_GAME, &folder, HxWay::Dlss);
    assert_eq!(outcome.moved_aside, ["dxgi.dll"]);
    assert!(outcome.override_add.is_none());
    assert!(!outcome.foreign_optiscaler);
    assert!(helixsr::is_loader(&fx.bin().join("dxgi.dll")));
    assert_eq!(
        helixsr::dll_version(&fx.bin().join("nvngx.dll")).as_deref(),
        Some("1.9.0")
    );
    assert_eq!(
        read(fx.bin().join("HelixSR/backup/dxgi.dll")),
        b"MZ the game's own dxgi"
    );
    let record = json_of(fx.bin().join("HelixSR/helixsr-install.json"));
    assert_eq!(record["route"], "dlss");
    assert_eq!(record["files"], json!(["dxgi.dll", "nvngx.dll"]));
    assert_eq!(record["moved"], json!(["dxgi.dll"]));
    let state = fx.state(DLSS_GAME, &folder);
    assert_eq!(state.way, Some(HxWay::Dlss));
    assert_eq!(state.version.as_deref(), Some("1.9.0"));
    assert!(state.issues.is_empty());
    fx.remove(DLSS_GAME, None, false);
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn dlss_way_next_to_a_foreign_optiscaler_ini_says_so() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fs::write(fx.bin().join("OptiScaler.ini"), "[Menu]\n").unwrap();
    let outcome = fx.apply(DLSS_GAME, &folder, HxWay::Dlss);
    assert!(outcome.foreign_optiscaler);
}

// ---- switching, updating -----------------------------------------------------------------------

#[test]
fn switching_ways_carries_settings_and_puts_everything_back() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let before = snapshot(fx.game(FSR_GAME));
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    let ini = fx.win64().join("helixsr.ini");
    hxsettings::write(
        &ini,
        &settings(&[("Sharpener", "rcas"), ("Sharpness", "0.4")]),
    )
    .unwrap();
    let carried = settings(&[("Sharpener", "rcas"), ("Sharpness", "0.40")]);

    let outcome = fx.apply(FSR_GAME, &folder, HxWay::OptiScaler);
    assert_eq!(outcome.kind, HxInstallKind::Switch);
    assert_eq!(outcome.switched_from, Some(HxWay::Direct));
    assert!(outcome.settings_carried);
    let state = fx.state(FSR_GAME, &folder);
    assert_eq!(state.way, Some(HxWay::OptiScaler));
    assert!(state.chosen);
    assert!(!original(&fx.win64().join(UPSCALER)).exists());
    assert!(!ini.exists());
    assert_eq!(
        hxsettings::read(&fx.win64().join("HelixSR/helixsr.ini")).unwrap(),
        carried
    );

    fx.apply(FSR_GAME, &folder, HxWay::Dlss);
    assert_eq!(fx.state(FSR_GAME, &folder).way, Some(HxWay::Dlss));
    assert!(helixsr::is_loader(&fx.win64().join("dxgi.dll")));
    assert_eq!(
        helixsr::dll_version(&fx.win64().join("nvngx.dll")).as_deref(),
        Some("1.9.0")
    );
    assert!(!fx.win64().join("OptiScaler.ini").exists());
    assert_eq!(hxsettings::read(&ini).unwrap(), carried);

    fx.remove(FSR_GAME, None, false);
    let left: Vec<PathBuf> = snapshot(fx.game(FSR_GAME))
        .into_keys()
        .filter(|p| !before.contains_key(p))
        .collect();
    assert_eq!(left, [PathBuf::from("Game/Binaries/Win64/helixsr.ini")]);
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    fx.remove(FSR_GAME, None, true);
    assert_eq!(snapshot(fx.game(FSR_GAME)), before);
}

#[test]
fn renaming_optiscaler_installs_it_afresh() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let before = snapshot(fx.game(DLSS_GAME));
    fx.apply(DLSS_GAME, &folder, HxWay::OptiScaler);
    let plan = fx
        .try_plan_with(DLSS_GAME, &folder, HxWay::OptiScaler, |i| {
            i.chosen_name = Some("version.dll");
        })
        .unwrap();
    assert_eq!(plan.renamed_from.as_deref(), Some("winmm.dll"));
    assert_eq!(plan.override_add.as_deref(), Some("version.dll"));
    assert_eq!(plan.override_remove.as_deref(), Some("winmm.dll"));
    let outcome = install_helixsr(&plan, &folder, &Bridge::new(&fx.host)).unwrap();
    assert_eq!(outcome.renamed_from.as_deref(), Some("winmm.dll"));
    assert!(helixsr::is_optiscaler(&fx.bin().join("version.dll")));
    assert!(!fx.bin().join("winmm.dll").exists());
    fx.remove(DLSS_GAME, None, false);
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn update_all() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    fx.apply(DLSS_GAME, &folder, HxWay::OptiScaler);
    let newer = fx.legacy("1.9.1");
    assert!(fx.state(FSR_GAME, &newer).outdated());
    assert!(fx.state(DLSS_GAME, &newer).outdated());
    assert!(!fx.state(FSR_GAME, &folder).outdated());
    for (game, way) in [(FSR_GAME, HxWay::Direct), (DLSS_GAME, HxWay::OptiScaler)] {
        let outcome = fx.apply(game, &newer, way);
        assert_eq!(outcome.kind, HxInstallKind::Update);
        let state = fx.state(game, &newer);
        assert_eq!(state.version.as_deref(), Some("1.9.1"));
        assert!(!state.outdated());
        assert_eq!(state.way, Some(way));
    }
}

#[test]
fn rebuilt_network_counts_as_update() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    fs::write(
        &folder.dll,
        helixsr_dll("1.9.0", true, &b"wave64".repeat(10)),
    )
    .unwrap();
    assert!(
        fx.state(FSR_GAME, &inspect(&folder.path).unwrap())
            .outdated()
    );
}

#[test]
fn an_install_of_another_helixsr_generation_is_outdated() {
    // 1.9.0's FSR way, then the folder moves to a HelixSR 3.0 release.
    let fx = fx();
    let old = fx.legacy("1.9.0");
    fx.apply(FSR_GAME, &old, HxWay::Direct);
    let new = fx.ngx(&HelixNgx::default());
    assert!(fx.state(FSR_GAME, &new).outdated());
}

// ---- refusals --------------------------------------------------------------------------------

#[test]
fn refuses_without_built_network() {
    let fx = fx();
    let raw = inspect(&make_helixsr(&fx.tmp.join("raw"), "1.9.0", false)).unwrap();
    let before = snapshot(&fx.common);
    let error = fx.try_plan(FSR_GAME, &raw, HxWay::Direct).unwrap_err();
    assert!(matches!(error, HxInstallError::NotBuilt), "{error}");
    assert_eq!(snapshot(&fx.common), before);
}

#[test]
fn unusable_folders_are_refused() {
    let fx = fx();
    let old = inspect(&make_helixsr(&fx.tmp.join("old"), "1.7.0", true)).unwrap();
    let error = fx.try_plan(FSR_GAME, &old, HxWay::Direct).unwrap_err();
    assert!(
        matches!(error, HxInstallError::FolderUnusable(Problem::TooOld)),
        "{error}"
    );
    let not_helixsr = tmp_folder_without_version(&fx);
    let error = fx
        .try_plan(FSR_GAME, &not_helixsr, HxWay::Direct)
        .unwrap_err();
    assert!(
        matches!(error, HxInstallError::FolderUnusable(Problem::NotHelixSr)),
        "{error}"
    );
}

fn tmp_folder_without_version(fx: &Fx) -> HelixSrFolder {
    let path = fx.tmp.join("plain");
    write(path.join("amd_fidelityfx_dx12.dll"), b"MZ plain");
    inspect(&path).unwrap()
}

#[test]
fn unavailable_ways() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    // no FSR 3.1 DLL in the game
    let error = fx.try_plan(DLSS_GAME, &folder, HxWay::Direct).unwrap_err();
    assert!(
        matches!(error, HxInstallError::WayUnavailable(HxWay::Direct)),
        "{error}"
    );
    // a game without any upscaler, and HelixSR Scaler needs 2.0
    let error = fx
        .try_plan("PlainGame", &folder, HxWay::Direct)
        .unwrap_err();
    assert!(
        matches!(error, HxInstallError::WayUnavailable(_)),
        "{error}"
    );
    let error = fx.try_plan(DLSS_GAME, &folder, HxWay::Scaler).unwrap_err();
    assert!(
        matches!(error, HxInstallError::WayUnavailable(HxWay::Scaler)),
        "{error}"
    );
    // the DLSS way needs a GeForce
    let error = fx
        .try_plan_with(DLSS_GAME, &folder, HxWay::Dlss, |i| i.nvidia_gpu = false)
        .unwrap_err();
    assert!(matches!(error, HxInstallError::DlssNeedsNvidia), "{error}");
    assert!(fx.try_plan(DLSS_GAME, &folder, HxWay::Dlss).is_ok());
    // ... and the loader
    fs::remove_file(folder.path.join("dlss-loader/dxgi.dll")).unwrap();
    let folder = inspect(&folder.path).unwrap();
    let error = fx.try_plan(DLSS_GAME, &folder, HxWay::Dlss).unwrap_err();
    assert!(
        matches!(error, HxInstallError::WayUnavailable(HxWay::Dlss)),
        "{error}"
    );
    // HelixSR 2.0 has neither the OptiScaler nor the DLSS way
    let modern = fx.modern(&HelixModern::default());
    let error = fx
        .try_plan(DLSS_GAME, &modern, HxWay::OptiScaler)
        .unwrap_err();
    assert!(
        matches!(error, HxInstallError::WayUnavailable(HxWay::OptiScaler)),
        "{error}"
    );
}

#[test]
fn ways_without_their_files_are_refused() {
    // HelixSR 1.9 releases carry neither optiscaler/ nor dlss-loader/: only the FSR way.
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    fs::remove_dir_all(folder.path.join("optiscaler")).unwrap();
    fs::remove_dir_all(folder.path.join("dlss-loader")).unwrap();
    let folder = inspect(&folder.path).unwrap();
    let error = fx
        .try_plan(DLSS_GAME, &folder, HxWay::OptiScaler)
        .unwrap_err();
    let HxInstallError::MissingFiles(missing) = error else {
        panic!("{error:?}");
    };
    assert!(
        missing
            .iter()
            .any(|p| p.ends_with("optiscaler/OptiScaler.dll"))
    );
    fx.apply(FSR_GAME, &folder, HxWay::Direct);
    assert_eq!(fx.state(FSR_GAME, &folder).way, Some(HxWay::Direct));
}

#[test]
fn only_dx12_games_and_never_over_this_tools_fsr_install_or_on_native_linux() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    // a game this tool's FSR path occupies
    write(
        fx.win64().join("ScalerAssistant/scaler-install.json"),
        r#"{"tool": "Scaler Assistant", "optiscaler": "dxgi.dll", "upscaler": "fsr3"}"#,
    );
    let error = fx.try_plan(FSR_GAME, &folder, HxWay::Direct).unwrap_err();
    assert!(
        matches!(error, HxInstallError::ScalerInstallPresent),
        "{error}"
    );
    // native Linux
    let layout = GameLayout {
        platform: Platform::NativeLinux,
        ..GameLayout::default()
    };
    let dir = fx.game(FSR_GAME);
    let error = plan_helixsr(&layout, &folder, HxWay::Direct, &HxInputs::new(&dir)).unwrap_err();
    assert!(matches!(error, HxInstallError::NativeLinux), "{error}");
    // Direct3D 11 / Vulkan games: nothing
    let mut vulkan = fx.layout(DLSS_GAME);
    vulkan.api = Some(fgsa_scaler::layout::Api::Vulkan);
    let dir = fx.game(DLSS_GAME);
    let error =
        plan_helixsr(&vulkan, &folder, HxWay::OptiScaler, &HxInputs::new(&dir)).unwrap_err();
    assert!(
        matches!(error, HxInstallError::WayUnavailable(_)),
        "{error}"
    );
}

#[test]
fn a_plan_belongs_to_its_folder() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let other = fx.legacy("1.9.1");
    let plan = fx.plan(FSR_GAME, &folder, HxWay::Direct);
    let before = snapshot(fx.game(FSR_GAME));
    let error = install_helixsr(&plan, &other, &Bridge::new(&fx.host)).unwrap_err();
    assert!(matches!(error, HxInstallError::FolderChanged), "{error}");
    assert_eq!(snapshot(fx.game(FSR_GAME)), before);
}

#[test]
fn plan_describes_what_will_be_placed_and_moved() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let target = fx.win64().join(UPSCALER);
    let plan = fx.plan(FSR_GAME, &folder, HxWay::Direct);
    assert_eq!(plan.kind, HxInstallKind::Install);
    assert!(!plan.via_bridge && plan.current.is_none());
    assert_eq!(plan.targets, std::slice::from_ref(&target));
    assert_eq!(plan.moved_aside, [(target.clone(), original(&target))]);
    assert_eq!(plan.placed, std::slice::from_ref(&target));
    let plan = fx.plan(DLSS_GAME, &folder, HxWay::Dlss);
    assert_eq!(
        plan.moved_aside,
        [(
            fx.bin().join("dxgi.dll"),
            fx.bin().join("HelixSR/backup/dxgi.dll")
        )]
    );
    assert!(plan.placed.contains(&fx.bin().join("nvngx.dll")));
    let plan = fx.plan(DLSS_GAME, &folder, HxWay::OptiScaler);
    assert_eq!(plan.optiscaler_name.as_deref(), Some("winmm.dll"));
    assert_eq!(
        plan.name_reason,
        Some(fgsa_scaler::naming::NameReason::Taken)
    );
    assert_eq!(plan.override_add.as_deref(), Some("winmm.dll"));
    assert!(plan.placed.contains(&fx.bin().join("winmm.dll")));
}

// ---- byte identity and rollback ---------------------------------------------------------------

#[test]
fn install_then_remove_is_byte_identical_for_every_1x_way_and_game() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let cases = [
        (FSR_GAME, HxWay::Direct),
        (FSR_GAME, HxWay::OptiScaler),
        (FSR_GAME, HxWay::Dlss),
        (DLSS_GAME, HxWay::OptiScaler),
        (DLSS_GAME, HxWay::Dlss),
    ];
    for (game, way) in cases {
        let before = snapshot(fx.game(game));
        fx.apply(game, &folder, way);
        assert_ne!(snapshot(fx.game(game)), before, "{game} {way:?}");
        fx.remove(game, Some(&folder), false);
        assert_eq!(snapshot(fx.game(game)), before, "{game} {way:?}");
    }
}

#[test]
fn a_failure_at_any_step_leaves_the_tree_as_it_was() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let bridge = Bridge::new(&fx.host);
    for (game, way) in [
        (FSR_GAME, HxWay::Direct),
        (FSR_GAME, HxWay::OptiScaler),
        (DLSS_GAME, HxWay::OptiScaler),
        (DLSS_GAME, HxWay::Dlss),
    ] {
        let plan = fx.plan(game, &folder, way);
        let steps = rolls_back_everywhere(&fx.game(game), |step| {
            install_helixsr_failing_at(&plan, &folder, &bridge, step)
        });
        assert!(steps >= 3, "{game} {way:?}: only {steps} steps");
        fx.remove(game, None, false);
    }
}

#[test]
fn a_failure_while_switching_ways_restores_the_earlier_install() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let bridge = Bridge::new(&fx.host);
    for way in [HxWay::OptiScaler, HxWay::Dlss] {
        fx.apply(FSR_GAME, &folder, HxWay::Direct);
        hxsettings::write(
            &fx.win64().join("helixsr.ini"),
            &settings(&[("Sharpener", "rcas")]),
        )
        .unwrap();
        let plan = fx.plan(FSR_GAME, &folder, way);
        let steps = rolls_back_everywhere(&fx.game(FSR_GAME), |step| {
            install_helixsr_failing_at(&plan, &folder, &bridge, step)
        });
        assert!(steps > 5, "{way:?}: only {steps} steps");
        // the last attempt went through, with the settings carried along
        assert_eq!(fx.state(FSR_GAME, &folder).way, Some(way));
        fx.remove(FSR_GAME, None, true);
    }
}

#[test]
fn a_failure_while_removing_leaves_the_install_in_place() {
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let bridge = Bridge::new(&fx.host);
    for (game, way) in [
        (FSR_GAME, HxWay::Direct),
        (DLSS_GAME, HxWay::OptiScaler),
        (DLSS_GAME, HxWay::Dlss),
    ] {
        let before = snapshot(fx.game(game));
        fx.apply(game, &folder, way);
        let layout = fx.layout(game);
        let installed = snapshot(fx.game(game));
        let steps = rolls_back_everywhere(&fx.game(game), |step| {
            remove_helixsr_failing_at(&layout, None, &bridge, false, step)
        });
        assert!(steps >= 3, "{game} {way:?}: only {steps} steps");
        assert_ne!(installed, before);
        // the last attempt went through
        assert!(!fx.state(game, &folder).installed());
        assert_eq!(snapshot(fx.game(game)), before);
    }
}

#[test]
fn a_vanished_source_file_leaves_nothing_behind() {
    // the HelixSR folder's DLL vanishes between plan and install
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let before = snapshot(fx.game(FSR_GAME));
    let plan = fx.plan(FSR_GAME, &folder, HxWay::Direct);
    fs::remove_file(&folder.dll).unwrap();
    let error = install_helixsr(&plan, &folder, &Bridge::new(&fx.host)).unwrap_err();
    assert!(matches!(error, HxInstallError::Fs(_)), "{error}");
    assert_eq!(snapshot(fx.game(FSR_GAME)), before);
}

// ---- interoperability -----------------------------------------------------------------------

#[test]
fn removal_ignores_paths_that_leave_the_game_folder() {
    let fx = fx();
    let outside = fx.common.parent().unwrap().join("precious.txt"); // bin/../../../precious.txt
    fs::write(&outside, "keep").unwrap();
    let bin = fx.bin();
    write(
        bin.join("HelixSR-Scaler.files"),
        "# HelixSR Scaler, installed by Someone\nname=dxgi.dll\n../../../precious.txt\n/etc/hostname\nHelixSR-fsrfg/x.dll\n",
    );
    write(bin.join("HelixSR-fsrfg/x.dll"), b"x");
    let host = HostEnv::detect();
    let layout = fx.layout(DLSS_GAME);
    assert_eq!(
        hx_state(&layout, None).way,
        Some(HxWay::Scaler),
        "the record alone makes it an install"
    );
    let removed = remove_helixsr(&layout, None, &Bridge::new(&host), false).unwrap();
    assert_eq!(removed.way, Some(HxWay::Scaler));
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
    assert!(!bin.join("HelixSR-fsrfg").exists());
    assert!(!bin.join("HelixSR-Scaler.files").exists());
}

#[test]
fn scaler_record_is_read_like_helixsr_writes_it() {
    let fx = fx();
    let bin = fx.bin();
    write(
        bin.join("HelixSR-Scaler.files"),
        "# HelixSR Scaler, installed by HelixSR Desktop\n# version=2.0.0\n# layout=ngx\nname=winmm.dll\nwinmm.dll\nHelixSR/helixsr.dll\n",
    );
    let record = hscaler_record(&bin).unwrap();
    assert_eq!(record.name, "winmm.dll");
    assert_eq!(record.version.as_deref(), Some("2.0.0"));
    assert_eq!(record.by, "HelixSR Desktop");
    assert!(record.ngx);
    assert_eq!(record.helix_dir(), "HelixSR");
    assert_eq!(record.dll(), "HelixSR/helixsr.dll");
    // the layout line only counts when the DLL is listed
    write(
        bin.join("HelixSR-Scaler.files"),
        "# layout=ngx\nname=\nwinmm.dll\n",
    );
    let record = hscaler_record(&bin).unwrap();
    assert!(!record.ngx);
    assert_eq!(record.name, "dxgi.dll");
    assert_eq!(record.helix_dir(), "HelixSR-fsrfg");
    assert!(hscaler_record(&fx.win64()).is_none());
}

#[test]
fn helixsr_setup_dropin_in_this_tools_folder_is_reported() {
    let fx = fx();
    let sc = fx.bin().join("ScalerAssistant");
    write(
        sc.join("scaler-install.json"),
        r#"{"tool": "Scaler Assistant", "optiscaler": "dxgi.dll", "upscaler": "fsr3"}"#,
    );
    write(sc.join(UPSCALER), b"MZ ffxCreateContext fsr");
    let layout = fx.layout(DLSS_GAME);
    let state = hx_state(&layout, None);
    assert!(state.way.is_none() && state.issues.is_empty());
    // What HelixSR's own setup (FSR way) does with a game's FSR 3.1 DLL.
    let upscaler = sc.join(UPSCALER);
    fs::rename(&upscaler, original(&upscaler)).unwrap();
    fs::write(&upscaler, helixsr_dll("1.8.1", true, b"")).unwrap();
    write(
        sc.join("helixsr-install.json"),
        json!({"helixsr": "1.8.1", "files": [UPSCALER], "route": "direct", "ini_made": null})
            .to_string(),
    );
    let state = hx_state(&layout, None);
    assert!(state.way.is_none());
    assert_eq!(state.issues, [HxIssue::TakenOver]);
    assert_eq!(
        HxIssue::TakenOver.to_issue(),
        fgsa_scaler::issues::Issue::FilesReplaced
    );
    // ... and this tool's FSR path is what installing HelixSR runs into
    let folder = fx.legacy("1.9.0");
    let error = fx
        .try_plan(DLSS_GAME, &folder, HxWay::OptiScaler)
        .unwrap_err();
    assert!(
        matches!(error, HxInstallError::ScalerInstallPresent),
        "{error}"
    );
}

#[test]
fn helixsrs_own_1x_installs_are_recognised_and_removed() {
    // HelixSR's own setup wrote the OptiScaler way's record by itself (no `moved` list at all)
    let fx = fx();
    let folder = fx.legacy("1.9.0");
    let hx = fx.bin().join("HelixSR");
    write(hx.join("helixsr.dll"), helixsr_dll("1.9.0", true, b""));
    write(fx.bin().join("winmm.dll"), b"MZ OptiScaler 0.9.4");
    write(
        hx.join("helixsr-install.json"),
        json!({"helixsr": "1.9.0", "route": "optiscaler", "optiscaler": "winmm.dll",
               "installed_by": "HelixSR setup"})
        .to_string(),
    );
    let state = fx.state(DLSS_GAME, &folder);
    assert_eq!(state.way, Some(HxWay::OptiScaler));
    assert_eq!(state.installed_by, "HelixSR setup");
    let removed = fx.remove(DLSS_GAME, None, false);
    assert_eq!(removed.override_remove.as_deref(), Some("winmm.dll"));
    assert!(!fx.bin().join("winmm.dll").exists() && !hx.exists());
}

// ---- HelixSR 2.0 and newer (the bridge) ------------------------------------------------------

#[test]
fn modern_hscaler_install_switch_and_remove() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let legacy = fx.legacy("1.9.0");
    let hx2 = fx.modern(&HelixModern::default());
    assert!(hx2.modern() && hx2.ready());
    fs::write(fx.bin().join("dxgi.dll"), b"MZ ReShade").unwrap();
    let before = snapshot(fx.game(DLSS_GAME));

    let plan = fx.plan(DLSS_GAME, &hx2, HxWay::Scaler);
    assert!(plan.via_bridge && plan.anticheat_required);
    assert_ne!(plan.optiscaler_name.as_deref(), Some("dxgi.dll")); // ReShade's file stays
    let outcome = install_helixsr(&plan, &hx2, &Bridge::new(&fx.host)).unwrap();
    assert_eq!(outcome.messages, ["fake bridge"]);
    let name = outcome.optiscaler_name.clone().unwrap();
    let state = fx.state(DLSS_GAME, &hx2);
    assert_eq!(state.way, Some(HxWay::Scaler));
    assert_eq!(state.version.as_deref(), Some("2.0.0"));
    assert_eq!(state.optiscaler_name.as_ref(), Some(&name));
    assert!(state.issues.is_empty());
    assert!(
        fx.bin()
            .join("HelixSR-fsrfg/amd_fidelityfx_dx12.dll")
            .is_file()
    );
    let log = calls(&hx2);
    assert!(log.contains(&format!("--scaler-name {name}")), "{log}");
    assert!(log.contains("--scaler-version 1.1.0"), "{log}");
    assert!(log.contains("--anticheat-ok yes"), "{log}"); // DlssGame has Easy Anti-Cheat
    assert_eq!(outcome.override_add.as_deref(), Some(name.as_str())); // not dxgi.dll
    let record = hscaler_record(&fx.bin()).unwrap();
    assert_eq!(record.name, name);
    assert_eq!(record.version.as_deref(), Some("1.1.0"));
    assert_eq!(record.by, "HelixSR Desktop");

    // a game with a 1.x install of HelixSR is updated to HelixSR Scaler
    let removed = fx.remove(DLSS_GAME, Some(&hx2), false);
    assert!(removed.via_bridge);
    assert_eq!(removed.override_remove.as_deref(), Some(name.as_str()));
    assert!(calls(&hx2).lines().any(|l| l.starts_with("remove --game ")));
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);

    fx.apply(DLSS_GAME, &legacy, HxWay::OptiScaler);
    let plan = fx.plan(DLSS_GAME, &hx2, HxWay::Scaler);
    assert_eq!(
        (plan.kind, plan.current),
        (HxInstallKind::Switch, Some(HxWay::OptiScaler))
    );
    let outcome = install_helixsr(&plan, &hx2, &Bridge::new(&fx.host)).unwrap();
    assert_eq!(outcome.switched_from, Some(HxWay::OptiScaler));
    assert!(!fx.bin().join("HelixSR").exists(), "the 1.x install is out");
    assert_eq!(fx.state(DLSS_GAME, &hx2).way, Some(HxWay::Scaler));
    // removal without the release folder works from the record alone
    let removed = fx.remove(DLSS_GAME, None, false);
    assert!(!removed.via_bridge);
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn modern_anticheat_risk_must_be_confirmed() {
    let fx = fx();
    let hx2 = fx.modern(&HelixModern::default());
    let before = snapshot(fx.game(DLSS_GAME));
    let plan = fx
        .try_plan_with(DLSS_GAME, &hx2, HxWay::Scaler, |i| i.anticheat_ok = false)
        .unwrap();
    assert!(plan.anticheat_required && !plan.anticheat_ok);
    let error = install_helixsr(&plan, &hx2, &Bridge::new(&fx.host)).unwrap_err();
    assert!(
        matches!(error, HxInstallError::AntiCheatNotConfirmed),
        "{error}"
    );
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
    assert!(calls(&hx2).is_empty(), "the installer was not run");
    // a game without an anti-cheat has nothing to confirm
    let layout = fx.layout(FSR_GAME);
    assert!(layout.anti_cheat.is_empty());
    let plan = fx.plan(FSR_GAME, &hx2, HxWay::Scaler);
    assert!(!plan.anticheat_required);
}

#[test]
fn ngx_hscaler_install_and_remove() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx3 = fx.ngx(&HelixNgx::default());
    let before = snapshot(fx.game(DLSS_GAME));
    let outcome = fx.apply(DLSS_GAME, &hx3, HxWay::Scaler);
    assert_eq!(outcome.way, HxWay::Scaler);
    let state = fx.state(DLSS_GAME, &hx3);
    assert_eq!(
        (state.way, state.version.as_deref()),
        (Some(HxWay::Scaler), Some("3.0.0"))
    );
    assert_eq!(state.dll_files, [fx.bin().join("HelixSR/helixsr.dll")]);
    assert!(state.issues.is_empty() && !state.outdated());
    assert!(calls(&hx3).contains("--scaler-version 2.0.0"));
    // the HelixSR folder in the game is not taken for a game folder, and has no frame generation
    assert_eq!(fx.layout(DLSS_GAME).fsr_targets, Vec::<PathBuf>::new());
    assert!(frame_generation_state(&fx.layout(DLSS_GAME)).is_none());
    remove_and_compare(&fx, DLSS_GAME, Some(&hx3), &before);
}

fn remove_and_compare(
    fx: &Fx,
    game: &str,
    folder: Option<&HelixSrFolder>,
    before: &BTreeMap<PathBuf, String>,
) {
    fx.remove(game, folder, false);
    assert_eq!(&snapshot(fx.game(game)), before);
}

#[test]
fn ngx_fsr_way_is_hlx_fsr4() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx3 = fx.ngx(&HelixNgx::default());
    let before = snapshot(fx.game(FSR_GAME));
    let outcome = fx.apply(FSR_GAME, &hx3, HxWay::Direct);
    assert_eq!(outcome.kind, HxInstallKind::Install);
    let state = fx.state(FSR_GAME, &hx3);
    assert_eq!(
        (state.way, state.version.as_deref()),
        (Some(HxWay::Direct), Some("3.0.0"))
    );
    assert!(state.issues.is_empty() && !state.outdated());
    assert!(helixsr::is_hlx(&fx.win64().join(UPSCALER)));
    remove_and_compare(&fx, FSR_GAME, Some(&hx3), &before);
}

#[test]
fn ngx_fsr_way_needs_only_hlx_fsr4_built_but_hscaler_needs_the_network() {
    let fx = fx();
    let raw = fx.ngx(&HelixNgx {
        built: false,
        ..HelixNgx::default()
    });
    assert!(raw.ready());
    assert!(fx.try_plan(FSR_GAME, &raw, HxWay::Direct).is_ok());
    let error = fx.try_plan(DLSS_GAME, &raw, HxWay::Scaler).unwrap_err();
    assert!(matches!(error, HxInstallError::NotBuilt), "{error}");
    let unbuilt_hlx = fx.tmp.join("hx3-unbuilt");
    make_helixsr_ngx(
        &unbuilt_hlx,
        &HelixNgx {
            built: false,
            hlx: false,
            ..HelixNgx::default()
        },
    );
    let unbuilt = inspect(&unbuilt_hlx).unwrap();
    assert_eq!(unbuilt.problem(), Some(Problem::NotBuilt));
    let error = fx.try_plan(FSR_GAME, &unbuilt, HxWay::Direct).unwrap_err();
    assert!(matches!(error, HxInstallError::NotBuilt), "{error}");
}

#[test]
fn update_from_helixsr_2_to_3() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx2 = fx.modern(&HelixModern::default());
    let hx3 = fx.ngx(&HelixNgx::default());
    let before = snapshot(fx.game(DLSS_GAME));
    fx.apply(DLSS_GAME, &hx2, HxWay::Scaler);
    let old = fx.state(DLSS_GAME, &hx3);
    assert!(old.outdated());
    assert_eq!(old.version.as_deref(), Some("2.0.0"));
    let plan = fx.plan(DLSS_GAME, &hx3, HxWay::Scaler);
    assert_eq!(plan.kind, HxInstallKind::Update);
    assert_eq!(
        plan.optiscaler_name, old.optiscaler_name,
        "the installed name is kept"
    );
    install_helixsr(&plan, &hx3, &Bridge::new(&fx.host)).unwrap();
    let state = fx.state(DLSS_GAME, &hx3);
    assert_eq!(state.version.as_deref(), Some("3.0.0"));
    assert!(!state.outdated());
    assert!(!fx.bin().join("HelixSR-fsrfg").exists());
    remove_and_compare(&fx, DLSS_GAME, None, &before);
}

#[test]
fn update_to_helixsr_3_1_asks_for_the_anticheat_risk_and_updates_both_ways() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx3 = fx.ngx(&HelixNgx::default());
    let hx31 = fx.ngx(&HelixNgx {
        version: "3.1.0".into(),
        scaler: "2.1.0".into(),
        ..HelixNgx::default()
    });
    let before: Vec<_> = [DLSS_GAME, FSR_GAME]
        .iter()
        .map(|g| snapshot(fx.game(g)))
        .collect();
    fx.apply(DLSS_GAME, &hx3, HxWay::Scaler);
    fx.apply(FSR_GAME, &hx3, HxWay::Direct);
    for (game, way) in [(DLSS_GAME, HxWay::Scaler), (FSR_GAME, HxWay::Direct)] {
        assert!(fx.state(game, &hx31).outdated(), "{game}");
        fx.apply(game, &hx31, way);
        let state = fx.state(game, &hx31);
        assert_eq!(state.version.as_deref(), Some("3.1.0"), "{game}");
        assert!(!state.outdated() && state.issues.is_empty(), "{game}");
    }
    let log = calls(&hx31);
    assert!(log.contains("--scaler-version 2.1.0"), "{log}");
    assert!(log.contains("--anticheat-ok yes"), "{log}");
    for (i, game) in [DLSS_GAME, FSR_GAME].iter().enumerate() {
        fx.remove(game, Some(&hx31), false);
        assert_eq!(snapshot(fx.game(game)), before[i], "{game}");
    }
}

#[test]
fn helixsr_3_2_1_preset_k_goes_in_and_out_with_its_log() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx = fx.ngx(&HelixNgx {
        version: "3.2.1".into(),
        scaler: "2.2.0".into(),
        preset_k: true,
        ..HelixNgx::default()
    });
    let before = snapshot(fx.game(DLSS_GAME));
    fx.apply(DLSS_GAME, &hx, HxWay::Scaler);
    let k = fx.bin().join("HelixSR/k");
    assert!(k.join("helixsr_modelk_weights.bin").is_file());
    fs::write(k.join("helixsr.log"), "Preset K ran").unwrap();
    fs::write(fx.bin().join("HelixSR/helixsr.log"), "ran").unwrap();
    assert!(fx.state(DLSS_GAME, &hx).issues.is_empty());
    remove_and_compare(&fx, DLSS_GAME, None, &before);
}

#[test]
fn helixsr_3_3_updates_a_3_2_1_game() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let old = fx.ngx(&HelixNgx {
        version: "3.2.1".into(),
        scaler: "2.2.0".into(),
        ..HelixNgx::default()
    });
    let new = fx.ngx(&HelixNgx {
        version: "3.3.0".into(),
        scaler: "2.3.0".into(),
        hlx_builder: false,
        ..HelixNgx::default()
    });
    let before: Vec<_> = [FSR_GAME, DLSS_GAME]
        .iter()
        .map(|g| snapshot(fx.game(g)))
        .collect();
    fx.apply(FSR_GAME, &old, HxWay::Direct);
    fx.apply(DLSS_GAME, &old, HxWay::Scaler);
    for (game, way) in [(FSR_GAME, HxWay::Direct), (DLSS_GAME, HxWay::Scaler)] {
        assert!(fx.state(game, &new).outdated(), "{game}");
        fx.apply(game, &new, way);
        let state = fx.state(game, &new);
        assert_eq!(state.version.as_deref(), Some("3.3.0"), "{game}");
        assert!(!state.outdated() && state.issues.is_empty(), "{game}");
    }
    for (i, game) in [FSR_GAME, DLSS_GAME].iter().enumerate() {
        fx.remove(game, None, false);
        assert_eq!(snapshot(fx.game(game)), before[i], "{game}");
    }
}

// ---- the bridge fails ------------------------------------------------------------------------

fn replace_bridge(folder: &HelixSrFolder, script: &str) {
    fs::write(&folder.bridge, script).unwrap();
}

#[test]
fn a_failing_installer_surfaces_its_message_and_leaves_the_tree_unchanged() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx2 = fx.modern(&HelixModern::default());
    replace_bridge(
        &hx2,
        "import json\nprint('progress')\nprint(json.dumps({'ok': False, 'error': 'disk full', 'messages': ['copying']}))\n",
    );
    let before = snapshot(fx.game(DLSS_GAME));
    let error = fx.try_apply(DLSS_GAME, &hx2, HxWay::Scaler).unwrap_err();
    match error {
        HxInstallError::Bridge(BridgeError::Failed { error, messages }) => {
            assert_eq!(error, "disk full");
            assert_eq!(messages, ["copying"]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn a_failing_installer_puts_the_earlier_install_back() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let legacy = fx.legacy("1.9.0");
    let hx2 = fx.modern(&HelixModern::default());
    fx.apply(DLSS_GAME, &legacy, HxWay::OptiScaler);
    replace_bridge(
        &hx2,
        "import json\nprint(json.dumps({'ok': False, 'error': 'nope', 'messages': []}))\n",
    );
    let before = snapshot(fx.game(DLSS_GAME));
    let error = fx.try_apply(DLSS_GAME, &hx2, HxWay::Scaler).unwrap_err();
    assert!(
        matches!(error, HxInstallError::Bridge(BridgeError::Failed { .. })),
        "{error}"
    );
    assert_eq!(
        snapshot(fx.game(DLSS_GAME)),
        before,
        "the 1.x install is back"
    );
    assert_eq!(fx.state(DLSS_GAME, &legacy).way, Some(HxWay::OptiScaler));
}

#[test]
fn an_installer_that_cannot_run_is_a_typed_error() {
    let fx = fx();
    let hx2 = fx.modern(&HelixModern::default());
    let before = snapshot(fx.game(DLSS_GAME));
    let plan = fx.plan(DLSS_GAME, &hx2, HxWay::Scaler);
    let bridge = Bridge::new(&fx.host).with_python("python-that-is-not-installed-anywhere");
    let error = install_helixsr(&plan, &hx2, &bridge).unwrap_err();
    assert!(
        matches!(error, HxInstallError::Bridge(BridgeError::NotRunnable(_))),
        "{error}"
    );
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn an_installer_that_installs_nothing_is_caught() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx2 = fx.modern(&HelixModern::default());
    replace_bridge(
        &hx2,
        "import json\nprint(json.dumps({'ok': True, 'messages': ['did nothing']}))\n",
    );
    let before = snapshot(fx.game(DLSS_GAME));
    let error = fx.try_apply(DLSS_GAME, &hx2, HxWay::Scaler).unwrap_err();
    assert!(
        matches!(error, HxInstallError::NotInstalledByBridge(HxWay::Scaler)),
        "{error}"
    );
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
    // the FSR drop-in of HelixSR 2.0: the fake installer only does the 3.x one
    let hx2b = fx.modern(&HelixModern {
        version: "2.0.1".into(),
        ..HelixModern::default()
    });
    let error = fx.try_apply(FSR_GAME, &hx2b, HxWay::Direct).unwrap_err();
    assert!(
        matches!(error, HxInstallError::NotInstalledByBridge(HxWay::Direct)),
        "{error}"
    );
}

#[test]
fn a_failing_installer_removal_is_an_error_and_a_missing_one_falls_back_to_the_record() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx2 = fx.modern(&HelixModern::default());
    let before = snapshot(fx.game(DLSS_GAME));
    fx.apply(DLSS_GAME, &hx2, HxWay::Scaler);
    let installed = snapshot(fx.game(DLSS_GAME));
    let layout = fx.layout(DLSS_GAME);
    // the installer fails: nothing is removed behind its back
    let good = fs::read_to_string(&hx2.bridge).unwrap();
    replace_bridge(
        &hx2,
        "import json\nprint(json.dumps({'ok': False, 'error': 'locked', 'messages': []}))\n",
    );
    let error = remove_helixsr(&layout, Some(&hx2), &Bridge::new(&fx.host), false).unwrap_err();
    assert!(
        matches!(error, HxInstallError::Bridge(BridgeError::Failed { .. })),
        "{error}"
    );
    assert_eq!(snapshot(fx.game(DLSS_GAME)), installed);
    // no Python to run it with: the record says what to remove
    replace_bridge(&hx2, &good);
    let bridge = Bridge::new(&fx.host).with_python("python-that-is-not-installed-anywhere");
    let removed = remove_helixsr(&layout, Some(&hx2), &bridge, false).unwrap();
    assert!(!removed.via_bridge);
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
    let error = remove_helixsr(&layout, Some(&hx2), &bridge, false).unwrap_err();
    assert!(matches!(error, HxInstallError::NotInstalled), "{error}");
}

// ---- frame generation (HelixSR 2.0) ----------------------------------------------------------

fn fg_fixture() -> (Fx, HelixSrFolder) {
    let fx = fx();
    let hx2 = fx.modern(&HelixModern {
        fg: true,
        ..HelixModern::default()
    });
    write(fx.bin().join("sl.dlss_g.dll"), b"MZ Streamline DLSS-G");
    (fx, hx2)
}

#[test]
fn frame_generation_is_offered_only_with_helixsr_scaler_and_dlss_fg() {
    let (fx, hx2) = fg_fixture();
    if !python3(&fx.host) {
        return;
    }
    assert!(fx.layout(DLSS_GAME).dlss_fg && !fx.layout(FSR_GAME).dlss_fg);
    // nothing installed yet
    assert!(frame_generation_state(&fx.layout(DLSS_GAME)).is_none());
    assert_eq!(
        frame_generation_block(&fx.layout(DLSS_GAME), &hx2),
        Some(FgBlock::NotInstalled)
    );
    fx.apply(DLSS_GAME, &hx2, HxWay::Scaler);
    let state = frame_generation_state(&fx.layout(DLSS_GAME)).unwrap();
    assert!(!state.on && !state.files);
    assert_eq!(frame_generation_block(&fx.layout(DLSS_GAME), &hx2), None);
    assert!(!calls(&hx2).contains("--fg"), "a new install leaves it off");
    // a game without DLSS Frame Generation (here: it is gone after an update of the game)
    fs::remove_file(fx.bin().join("sl.dlss_g.dll")).unwrap();
    let layout = fx.layout(DLSS_GAME);
    assert!(!layout.dlss_fg);
    assert_eq!(
        frame_generation_block(&layout, &hx2),
        Some(FgBlock::NoDlssFrameGen)
    );
    let error = set_frame_generation(&layout, &hx2, true, &Bridge::new(&fx.host)).unwrap_err();
    assert!(
        matches!(
            error,
            HxInstallError::FrameGenerationUnavailable(FgBlock::NoDlssFrameGen)
        ),
        "{error}"
    );
}

#[test]
fn frame_generation_switch_on_and_off() {
    let (fx, hx2) = fg_fixture();
    if !python3(&fx.host) {
        return;
    }
    let before = snapshot(fx.game(DLSS_GAME));
    fx.apply(DLSS_GAME, &hx2, HxWay::Scaler);
    let calls_before = calls(&hx2);
    let bridge = Bridge::new(&fx.host);
    let messages = set_frame_generation(&fx.layout(DLSS_GAME), &hx2, true, &bridge).unwrap();
    assert_eq!(messages, ["fake bridge"]);
    assert!(calls(&hx2)[calls_before.len()..].contains("scaler-fg --game"));
    assert!(calls(&hx2).contains("--on true"));
    let state = frame_generation_state(&fx.layout(DLSS_GAME)).unwrap();
    assert!(state.on && state.files);
    assert_eq!(fx.state(DLSS_GAME, &hx2).fg, Some(true));

    // a new OptiScaler file name means a fresh install: frame generation stays on
    let plan = fx
        .try_plan_with(DLSS_GAME, &hx2, HxWay::Scaler, |i| {
            i.chosen_name = Some("version.dll")
        })
        .unwrap();
    assert_eq!(plan.fg, Some(true));
    assert_eq!(
        plan.renamed_from.as_deref(),
        fx.state(DLSS_GAME, &hx2).optiscaler_name.as_deref()
    );
    install_helixsr(&plan, &hx2, &bridge).unwrap();
    assert!(calls(&hx2).contains("--scaler-name version.dll"));
    assert!(calls(&hx2).contains("--fg on"));
    assert_eq!(fx.state(DLSS_GAME, &hx2).fg, Some(true));

    set_frame_generation(&fx.layout(DLSS_GAME), &hx2, false, &bridge).unwrap();
    assert!(calls(&hx2).contains("--on false"));
    assert_eq!(fx.state(DLSS_GAME, &hx2).fg, Some(false));
    fx.remove(DLSS_GAME, Some(&hx2), false);
    assert!(!fx.bin().join("HelixSR-fsrfg").exists());
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn frame_generation_is_gated() {
    let (fx, hx2) = fg_fixture();
    let bridge = Bridge::new(&fx.host);
    // not built: greyed out, and the installer is never asked
    for name in ["_nvngx.dll", "nvngx_dlssg.dll", "hxfg_data.bin"] {
        fs::remove_file(hx2.path.join("HelixSR-fsrfg/helixsr-fg").join(name)).unwrap();
    }
    let hx2 = inspect(&hx2.path).unwrap();
    assert!(!hx2.fg_ready());
    if !python3(&fx.host) {
        return;
    }
    fx.apply(DLSS_GAME, &hx2, HxWay::Scaler);
    let layout = fx.layout(DLSS_GAME);
    assert_eq!(
        frame_generation_block(&layout, &hx2),
        Some(FgBlock::NotBuilt)
    );
    let error = set_frame_generation(&layout, &hx2, true, &bridge).unwrap_err();
    assert!(
        matches!(
            error,
            HxInstallError::FrameGenerationUnavailable(FgBlock::NotBuilt)
        ),
        "{error}"
    );
    assert!(!calls(&hx2).contains("scaler-fg"));
    // switching it off is always possible
    set_frame_generation(&layout, &hx2, false, &bridge).unwrap();
    // asking for it at install time is gated the same way
    let error = fx
        .try_plan_with(DLSS_GAME, &hx2, HxWay::Scaler, |i| i.fg = Some(true))
        .unwrap_err();
    assert!(matches!(
        error,
        HxInstallError::FrameGenerationUnavailable(FgBlock::NotBuilt)
    ));
}

#[test]
fn ngx_has_no_frame_generation() {
    let fx = fx();
    let hx3 = fx.ngx(&HelixNgx::default());
    write(fx.bin().join("sl.dlss_g.dll"), b"MZ Streamline DLSS-G");
    let layout = fx.layout(DLSS_GAME);
    assert_eq!(
        frame_generation_block(&layout, &hx3),
        Some(FgBlock::NoFolder)
    );
    let error = set_frame_generation(&layout, &hx3, true, &Bridge::new(&fx.host)).unwrap_err();
    assert!(
        matches!(
            error,
            HxInstallError::FrameGenerationUnavailable(FgBlock::NoFolder)
        ),
        "{error}"
    );
}

// ---- frame generation (HelixSR 3.4) ----------------------------------------------------------

fn hx34() -> HelixNgx {
    HelixNgx {
        version: "3.4.1".into(),
        scaler: "2.3.1".into(),
        hlx_builder: false,
        custom: true,
        frame_gen: true,
        ..HelixNgx::default()
    }
}

fn hx33() -> HelixNgx {
    HelixNgx {
        version: "3.3.0".into(),
        scaler: "2.3.0".into(),
        hlx_builder: false,
        custom: true,
        ..HelixNgx::default()
    }
}

const FG_DLL: &str = "OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll";

fn dlss_g(fx: &Fx) {
    write(fx.bin().join("sl.dlss_g.dll"), b"MZ Streamline DLSS-G");
}

fn opti_ini(fx: &Fx) -> String {
    text(fx.bin().join("OptiScaler.ini"))
}

fn wire_older_provider(fx: &Fx, provider: &str) {
    let ini = fx.bin().join("OptiScaler.ini");
    let wired = fgsa_scaler::ini::set_value(&text(&ini), "FrameGen", "FGInput", "nvngxfg").unwrap();
    let wired =
        fgsa_scaler::ini::set_value(&wired, "FrameGen", "FGNvngxReplacement", provider).unwrap();
    fs::write(ini, wired).unwrap();
}

#[test]
fn helixsr_3_4_install_switch_and_remove() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    dlss_g(&fx);
    let hx = fx.ngx(&hx34());
    let before = snapshot(fx.game(DLSS_GAME));
    let bridge = Bridge::new(&fx.host);
    assert_eq!(
        frame_generation_block(&fx.layout(DLSS_GAME), &hx),
        Some(FgBlock::NotInstalled)
    );
    assert!(frame_generation_state(&fx.layout(DLSS_GAME)).is_none());
    fx.apply(DLSS_GAME, &hx, HxWay::Scaler);
    let state = fx.state(DLSS_GAME, &hx);
    assert_eq!(state.version.as_deref(), Some("3.4.1"));
    assert!(state.issues.is_empty() && !state.outdated());
    assert_eq!((state.fg, state.fg_files), (Some(false), true));
    assert!(fx.bin().join(FG_DLL).is_file());
    let fg = frame_generation_state(&fx.layout(DLSS_GAME)).unwrap();
    assert!(!fg.on && fg.files);
    assert_eq!(frame_generation_block(&fx.layout(DLSS_GAME), &hx), None);
    assert_eq!(
        custom_frame_generation_config(&fx.layout(DLSS_GAME)),
        Some(hxscaler::FgConfig::default())
    );

    // on: written into OptiScaler.ini, never through the installer
    let template = opti_ini(&fx);
    let messages = set_frame_generation(&fx.layout(DLSS_GAME), &hx, true, &bridge).unwrap();
    assert!(messages.is_empty());
    assert_eq!(fx.state(DLSS_GAME, &hx).fg, Some(true));
    assert!(frame_generation_state(&fx.layout(DLSS_GAME)).unwrap().on);
    let config = hxscaler::FgConfig {
        multiplier: Some(4),
        dynamic: true,
        target_fps: Some(120),
        ..hxscaler::FgConfig::default()
    };
    set_custom_frame_generation_config(&fx.layout(DLSS_GAME), &hx, &config).unwrap();
    assert_eq!(
        custom_frame_generation_config(&fx.layout(DLSS_GAME)),
        Some(config)
    );
    let invalid = hxscaler::FgConfig {
        multiplier: Some(7),
        ..config
    };
    assert!(matches!(
        set_custom_frame_generation_config(&fx.layout(DLSS_GAME), &hx, &invalid),
        Err(FgConfigWriteError::Settings(_))
    ));
    set_custom_frame_generation_config(&fx.layout(DLSS_GAME), &hx, &hxscaler::FgConfig::default())
        .unwrap();
    // off restores the template
    set_frame_generation(&fx.layout(DLSS_GAME), &hx, false, &bridge).unwrap();
    assert_eq!(fx.state(DLSS_GAME, &hx).fg, Some(false));
    assert_eq!(opti_ini(&fx), template);
    let log = calls(&hx);
    assert!(!log.contains("scaler-fg") && !log.contains("--fg"), "{log}");
    // removal puts everything back, also with frame generation on and settings changed
    set_frame_generation(&fx.layout(DLSS_GAME), &hx, true, &bridge).unwrap();
    set_custom_frame_generation_config(&fx.layout(DLSS_GAME), &hx, &config).unwrap();
    fx.remove(DLSS_GAME, Some(&hx), false);
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn helixsr_3_4_frame_generation_is_gated() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    dlss_g(&fx);
    let hx = fx.ngx(&hx34());
    let bridge = Bridge::new(&fx.host);
    let refused =
        |layout: &GameLayout, on: bool| match set_frame_generation(layout, &hx, on, &bridge) {
            Err(HxInstallError::FrameGenerationUnavailable(block)) => Some(block),
            Ok(_) => None,
            Err(other) => panic!("{other}"),
        };
    // not installed: neither on nor off
    assert_eq!(
        refused(&fx.layout(DLSS_GAME), true),
        Some(FgBlock::NotInstalled)
    );
    assert_eq!(
        refused(&fx.layout(DLSS_GAME), false),
        Some(FgBlock::NotInstalled)
    );
    fx.apply(DLSS_GAME, &hx, HxWay::Scaler);
    // the game has no DLSS Frame Generation (any more)
    fs::remove_file(fx.bin().join("sl.dlss_g.dll")).unwrap();
    let layout = fx.layout(DLSS_GAME);
    assert_eq!(
        frame_generation_block(&layout, &hx),
        Some(FgBlock::NoDlssFrameGen)
    );
    assert_eq!(refused(&layout, true), Some(FgBlock::NoDlssFrameGen));
    assert_eq!(refused(&layout, false), None, "off is always possible");
    dlss_g(&fx);
    // its files are not in the game: the install is older, or they were deleted
    fs::remove_file(fx.bin().join(FG_DLL)).unwrap();
    let layout = fx.layout(DLSS_GAME);
    assert_eq!(
        frame_generation_block(&layout, &hx),
        Some(FgBlock::FilesMissing)
    );
    assert_eq!(refused(&layout, true), Some(FgBlock::FilesMissing));
    assert_eq!(refused(&layout, false), None);
    assert!(matches!(
        set_custom_frame_generation_config(&layout, &hx, &hxscaler::FgConfig::default()),
        Err(FgConfigWriteError::Unavailable(FgBlock::FilesMissing))
    ));
    assert!(!calls(&hx).contains("scaler-fg"));
    // a release without frame generation (3.3) and the 2.0 kind
    let hx33 = fx.ngx(&hx33());
    assert_eq!(
        frame_generation_block(&layout, &hx33),
        Some(FgBlock::NoFolder)
    );
    // an install of 3.0 has no 3.4 files: update first
    let hx30 = fx.ngx(&HelixNgx::default());
    fx.apply(DLSS_GAME, &hx30, HxWay::Scaler);
    let layout = fx.layout(DLSS_GAME);
    assert!(frame_generation_state(&layout).is_none());
    assert_eq!(
        frame_generation_block(&layout, &hx),
        Some(FgBlock::FilesMissing)
    );
}

#[test]
fn helixsr_3_4_install_can_switch_frame_generation_on() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let hx = fx.ngx(&hx34());
    // the game has no DLSS Frame Generation: refused when asked for
    let error = fx
        .try_plan_with(DLSS_GAME, &hx, HxWay::Scaler, |i| i.fg = Some(true))
        .unwrap_err();
    assert!(matches!(
        error,
        HxInstallError::FrameGenerationUnavailable(FgBlock::NoDlssFrameGen)
    ));
    dlss_g(&fx);
    let before = snapshot(fx.game(DLSS_GAME));
    let plan = fx
        .try_plan_with(DLSS_GAME, &hx, HxWay::Scaler, |i| i.fg = Some(true))
        .unwrap();
    assert_eq!(plan.fg, Some(true));
    let outcome = install_helixsr(&plan, &hx, &Bridge::new(&fx.host)).unwrap();
    assert_eq!((outcome.fg_before, outcome.fg_after), (None, Some(true)));
    assert_eq!(fx.state(DLSS_GAME, &hx).fg, Some(true));
    assert!(!calls(&hx).contains("--fg"), "{}", calls(&hx));
    fx.remove(DLSS_GAME, Some(&hx), false);
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn update_from_3_3_to_3_4_returns_the_previous_frame_generation_state() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    dlss_g(&fx);
    let old = fx.ngx(&hx33());
    let hx = fx.ngx(&hx34());
    let before = snapshot(fx.game(DLSS_GAME));
    fx.apply(DLSS_GAME, &old, HxWay::Scaler);
    assert!(frame_generation_state(&fx.layout(DLSS_GAME)).is_none());
    // 3.3 wired its frame generation as nvngxfg with the provider HelixFG
    wire_older_provider(&fx, "HelixFG");
    assert!(fx.state(DLSS_GAME, &hx).outdated());
    let plan = fx.plan(DLSS_GAME, &hx, HxWay::Scaler);
    assert_eq!(plan.kind, HxInstallKind::Update);
    assert_eq!(
        plan.fg,
        Some(true),
        "an update keeps it on where the game has DLSS FG"
    );
    let outcome = install_helixsr(&plan, &hx, &Bridge::new(&fx.host)).unwrap();
    assert_eq!(
        (outcome.fg_before, outcome.fg_after),
        (Some(true), Some(true))
    );
    let ini = opti_ini(&fx);
    assert!(ini.contains("FGInput=nvngxfg") && ini.contains("FGNvngxReplacement=HelixSR-FG"));
    let state = fx.state(DLSS_GAME, &hx);
    assert_eq!(
        (state.version.as_deref(), state.fg, state.fg_files),
        (Some("3.4.1"), Some(true), true)
    );
    assert!(!state.outdated() && state.issues.is_empty());
    assert!(!calls(&hx).contains("--fg"));
    fx.remove(DLSS_GAME, None, false);
    assert_eq!(snapshot(fx.game(DLSS_GAME)), before);
}

#[test]
fn update_to_3_4_where_the_installer_turns_frame_generation_off() {
    let fx = fx();
    if !python3(&fx.host) {
        return;
    }
    let old = fx.ngx(&hx33());
    let hx = fx.ngx(&hx34());
    fx.apply(DLSS_GAME, &old, HxWay::Scaler);
    wire_older_provider(&fx, "HelixFG");
    // the game has no DLSS Frame Generation: nothing is kept on; the installer cleared the old
    // choice (as the real one does) and the outcome says what it was, for the caller to re-apply
    let outcome = fx.apply(DLSS_GAME, &hx, HxWay::Scaler);
    assert_eq!(
        (outcome.fg_before, outcome.fg_after),
        (Some(true), Some(false))
    );
    let ini = opti_ini(&fx);
    assert!(ini.contains("FGInput=auto") && ini.contains("FGNvngxReplacement=auto"));
    let layout = fx.layout(DLSS_GAME);
    assert!(matches!(
        set_frame_generation(&layout, &hx, true, &Bridge::new(&fx.host)),
        Err(HxInstallError::FrameGenerationUnavailable(
            FgBlock::NoDlssFrameGen
        ))
    ));
    dlss_g(&fx);
    set_frame_generation(&fx.layout(DLSS_GAME), &hx, true, &Bridge::new(&fx.host)).unwrap();
    assert_eq!(fx.state(DLSS_GAME, &hx).fg, Some(true));
}

#[test]
fn helixsr_2_frame_generation_reads_the_other_provider_names() {
    let (fx, hx2) = fg_fixture();
    if !python3(&fx.host) {
        return;
    }
    fx.apply(DLSS_GAME, &hx2, HxWay::Scaler);
    set_frame_generation(&fx.layout(DLSS_GAME), &hx2, true, &Bridge::new(&fx.host)).unwrap();
    assert!(frame_generation_state(&fx.layout(DLSS_GAME)).unwrap().on);
    for provider in ["HelixFG", "HelixSR-FG", "HELIXSR"] {
        wire_older_provider(&fx, provider);
        assert!(
            frame_generation_state(&fx.layout(DLSS_GAME)).unwrap().on,
            "{provider}"
        );
    }
    wire_older_provider(&fx, "Nukems");
    assert!(!frame_generation_state(&fx.layout(DLSS_GAME)).unwrap().on);
}
