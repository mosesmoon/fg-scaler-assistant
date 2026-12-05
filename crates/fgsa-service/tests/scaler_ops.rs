#![allow(clippy::unwrap_used)]
//! The upscaler operations of the service: the plan → confirm → apply flow, every backend
//! applied and removed on Steam and Heroic games, switching, MAKO combinations, rollbacks,
//! updates, downloads, components, takeover, leftovers and interrupted installs. Ports the
//! service cases of Scaler Assistant's `test_core.py` and `test_deck.py`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fgsa_core::gpu::{Gfx, Gpu, Vendor};
use fgsa_core::hostenv::HostError;
use fgsa_scaler::anrfg::{AnrRunner, ScriptOutput};
use fgsa_scaler::hx_install::HxWay;
use fgsa_scaler::records::Fsr4Variant;
use fgsa_service::combo::{Availability, BackendBlock, BackendId};
use fgsa_service::confirm::{Confirmation, PlanStep};
use fgsa_service::dto::{CardStatus, IssueKind, UpscaleSlot, WarningCode};
use fgsa_service::games::GameId;
use fgsa_service::launch_apply::{LaunchChange, SystemActions};
use fgsa_service::scaler_ops::{
    ApplyKind, ComponentState, EngineCode, LaunchFailure, ScalerBackends, ScalerError,
    UpdateOutcome,
};
use fgsa_service::{Service, ServiceEnv};
use fgsa_steam::cef::CefError;
use fgsa_steam::client::ClientError;
use fgsa_testkit::helixsr::{ComponentSpec, make_components, make_helixsr, write_component};
use fgsa_testkit::launchers::{FakeHeroic, HeroicGame, HeroicStore, heroic_native_root};
use fgsa_testkit::steam::{FakeSteam, GameSpec};
use fgsa_testkit::{TestDir, fake_dll, mkdir, snapshot, write};
use fgsa_updater::fetch::FetchError;
use fgsa_updater::manifest::{ArchiveKind, Asset, ComponentEntry};

const USER: u32 = 12345;
const FSR: u32 = 100;
const DLSS: u32 = 200;
const PLAIN: u32 = 300;
const FG: u32 = 400;

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

/// No Steam client, no program starts.
#[derive(Default)]
struct Actions {
    calls: Mutex<Vec<String>>,
}

impl SystemActions for Actions {
    fn cef_available(&self) -> bool {
        false
    }
    fn cef_get_launch_options(&self, _: &[u32]) -> Result<BTreeMap<u32, String>, CefError> {
        Ok(BTreeMap::new())
    }
    fn cef_set_launch_options(&self, _: u32, _: &str) -> Result<(), CefError> {
        Ok(())
    }
    fn shutdown_steam(&self) -> Result<bool, ClientError> {
        self.calls.lock().unwrap().push("shutdown".into());
        Ok(false)
    }
    fn start_steam(&self) -> Result<(), ClientError> {
        self.calls.lock().unwrap().push("start".into());
        Ok(())
    }
    fn launch_steam_game(&self, _: u64) -> Result<(), ClientError> {
        Ok(())
    }
    fn spawn(&self, _: &[String]) -> Result<(), HostError> {
        Ok(())
    }
}

/// ANR FG's package scripts, simulated: install puts the proxy and the package record in.
#[derive(Default)]
struct FakeAnr {
    runs: Mutex<Vec<String>>,
}

const ANR_INI: &str = "OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini";

impl AnrRunner for FakeAnr {
    fn run(&self, script: &Path, target: &Path) -> Result<ScriptOutput, HostError> {
        let name = script.file_name().unwrap().to_string_lossy().into_owned();
        self.runs.lock().unwrap().push(name.clone());
        if name == "install.sh" {
            write(
                target.join("OptiScaler/nr_fg_install.json"),
                r#"{"proxy": "dxgi.dll"}"#,
            );
            write(target.join("dxgi.dll"), fake_dll(&["OptiScaler", "ANR"]));
            write(target.join(ANR_INI), "[General]\nmodel_size = auto\n");
        } else {
            let _ = fs::remove_dir_all(target.join("OptiScaler"));
            let _ = fs::remove_file(target.join("dxgi.dll"));
        }
        Ok(ScriptOutput {
            code: Some(0),
            output: "done\n".into(),
        })
    }
}

fn rx7900() -> Gpu {
    Gpu::new(Vendor::Amd, 0x744c, Some(Gfx::new(11, 0, 0)))
}

fn deck() -> Gpu {
    let mut gpu = Gpu::new(Vendor::Amd, 0x163f, Some(Gfx::new(10, 3, 3)));
    gpu.apu = true;
    gpu
}

fn rx5700() -> Gpu {
    Gpu::new(Vendor::Amd, 0x731f, Some(Gfx::new(10, 1, 0)))
}

fn rx9070() -> Gpu {
    Gpu::new(Vendor::Amd, 0x7550, Some(Gfx::new(12, 0, 1)))
}

struct Fx {
    dir: TestDir,
    env: ServiceEnv,
    hx: PathBuf,
    actions: Arc<Actions>,
    anr: Arc<FakeAnr>,
}

impl Fx {
    fn new() -> Self {
        let dir = TestDir::new();
        let env = ServiceEnv::under(dir.path());
        mkdir(&env.home);
        let mut steam = FakeSteam::standard(env.home.join(".local/share/Steam"));
        steam.add_game(
            GameSpec::new(FG, "FgGame")
                .exe("bin/game.exe")
                .padding(2000)
                .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"])
                .file("bin/sl.dlss_g.dll", fake_dll(&["sl.dlss_g"])),
        );
        steam.build();
        let hx = make_helixsr(&dir.join("hx/HelixSR-1.8.1"), "1.8.1", true);
        Self {
            dir,
            env,
            hx,
            actions: Arc::default(),
            anr: Arc::default(),
        }
    }

    fn steam_root(&self) -> PathBuf {
        self.env.home.join(".local/share/Steam")
    }

    fn common(&self, name: &str) -> PathBuf {
        self.steam_root().join("steamapps/common").join(name)
    }

    fn localconfig(&self) -> String {
        fs::read_to_string(
            self.steam_root()
                .join(format!("userdata/{USER}/config/localconfig.vdf")),
        )
        .unwrap_or_default()
    }

    fn set_options(&self, app: u32, options: &str) {
        fgsa_testkit::steam::write_launch_options(&self.steam_root(), USER, &[(app, options)]);
    }

    fn backends(&self, gpu: Gpu) -> ScalerBackends {
        let mut backends = ScalerBackends::system(&self.env);
        backends.gpus = Some(vec![gpu]);
        backends.anr = self.anr.clone();
        backends.fetcher = Arc::new(|_: &str| Err(FetchError::Http("offline".into())));
        backends.opener = Arc::new(|_: &str| -> Result<Box<dyn Read>, FetchError> {
            Err(FetchError::Http("offline".into()))
        });
        backends
    }

    fn service(&self, gpu: Gpu) -> Service {
        let mut service = Service::open(self.env.clone()).unwrap();
        service.set_actions(self.actions.clone());
        service.set_scaler_backends(self.backends(gpu));
        service.set_helixsr_folder(&self.hx).unwrap();
        service.scan().unwrap();
        service
    }

    fn components(&self, service: &Service) {
        make_components(service.component_store().root());
    }

    /// ANR FG's package in the store, recorded as complete.
    fn anr_component(&self, service: &Service) {
        let version = service.manifest().components["anr-fg"].version.clone();
        let base = service
            .component_store()
            .root()
            .join(format!("anr-fg-{version}"));
        write(base.join("install.sh"), "#!/bin/sh\n");
        write(base.join("uninstall.sh"), "#!/bin/sh\n");
        write(base.join("game/dxgi.dll"), b"MZ ANR");
        write(
            base.join(".fgsa-component.json"),
            serde_json::json!({
                "key": "anr-fg", "version": version, "url": "https://example.invalid/anr",
                "files": {"install.sh": "x"}, "assets": ["anr-fg-V.B20-full.zip"],
            })
            .to_string(),
        );
    }

    /// Valve's Deck build in the store.
    fn valve_component(&self, service: &Service) {
        let entry = &service.manifest().components["fsr4-valve-deck"];
        write_component(
            service.component_store().root(),
            &ComponentSpec {
                key: "fsr4-valve-deck".into(),
                version: entry.version.clone(),
                members: entry.assets.iter().map(|a| a.name.clone()).collect(),
            },
        );
    }

    /// A process of a Steam game.
    fn running(&self, app: u32) {
        let dir = self.env.proc_root.join("4242");
        write(dir.join("comm"), "game.exe\n");
        write(dir.join("environ"), format!("SteamAppId={app}\0"));
    }
}

fn id(app: u32) -> GameId {
    GameId::steam(app)
}

fn yes(service: &Service, app: u32, backend: BackendId) -> Vec<Confirmation> {
    service.plan(&id(app), backend).unwrap().confirmations
}

fn apply(service: &mut Service, app: u32, backend: BackendId) {
    let answers = yes(service, app, backend);
    service
        .apply(&id(app), backend, &answers)
        .unwrap_or_else(|e| panic!("{backend}: {e:?}"));
}

fn current(service: &Service, app: u32) -> Option<BackendId> {
    service.upscale_info(&id(app)).unwrap().backend
}

fn backend(text: &str) -> BackendId {
    BackendId::parse(text).unwrap()
}

// ---------------------------------------------------------------------------------------------
// The confirmation flow
// ---------------------------------------------------------------------------------------------

#[test]
fn confirmations_are_asked_in_order_and_nothing_changes_before() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    let before = snapshot(fx.common("DlssGame"));
    let options = fx.localconfig();
    let lossy = backend("fsr4:lossy");

    let plan = service.plan(&id(DLSS), lossy).unwrap();
    let kinds: Vec<&str> = plan
        .confirmations
        .iter()
        .map(|c| match c {
            Confirmation::Download { .. } => "download",
            Confirmation::OneTimeWarning { .. } => "warning",
            Confirmation::AntiCheat { .. } => "anti_cheat",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["download", "warning", "anti_cheat"]);
    let Confirmation::Download {
        components,
        total_bytes,
    } = &plan.confirmations[0]
    else {
        panic!()
    };
    assert_eq!(
        components
            .iter()
            .map(|c| c.key.as_str())
            .collect::<Vec<_>>(),
        ["optiscaler", "fsr4-rx7000"]
    );
    assert_eq!(*total_bytes, components.iter().map(|c| c.size).sum::<u64>());
    assert!(plan.steps.iter().any(|s| matches!(
        s,
        PlanStep::OptiScalerName { name } if name.name == "winmm.dll"
    )));
    assert!(plan.steps.contains(&PlanStep::AddLaunchOverride {
        dll: "winmm.dll".into()
    }));

    let mut given = Vec::new();
    for expected in &plan.confirmations {
        match service.apply(&id(DLSS), lossy, &given) {
            Err(ScalerError::NeedsConfirmation { next }) => {
                assert_eq!(
                    std::mem::discriminant(&next),
                    std::mem::discriminant(expected)
                );
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(snapshot(fx.common("DlssGame")), before);
        assert_eq!(fx.localconfig(), options);
        given.push(expected.clone());
    }
    // The download happened meanwhile (the store holds the components now).
    fx.components(&service);
    let result = service.apply(&id(DLSS), lossy, &given).unwrap();
    assert_eq!(result.kind, ApplyKind::Install);
    assert_eq!(result.optiscaler_name.as_deref(), Some("winmm.dll"));
    assert!(fx.localconfig().contains("winmm=n,b"));
    // The warning was stored once: it is not asked again.
    assert!(
        service
            .settings()
            .accepted_warnings
            .contains(&"fsr4_lossy_r2".to_owned())
    );
    let again = service.plan(&id(DLSS), backend("fsr4:lite_lossy")).unwrap();
    assert!(again.confirmations.iter().any(|c| matches!(
        c,
        Confirmation::OneTimeWarning { key, text_source: Some(path) }
            if key == "fsr4_lite_lossy" && path.ends_with("4.1.2l-lossy/WARNING.txt")
    )));
    assert!(
        !service
            .plan(&id(DLSS), lossy)
            .unwrap()
            .confirmations
            .iter()
            .any(|c| matches!(c, Confirmation::OneTimeWarning { .. }))
    );

    service.uninstall(&id(DLSS), false, &[]).unwrap();
    assert_eq!(snapshot(fx.common("DlssGame")), before);
    assert_eq!(fx.localconfig(), options);
}

#[test]
fn needs_downloads_first_and_nothing_changes() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    let before = snapshot(fx.steam_root().join("steamapps/common"));
    let error = service.apply(&id(FSR), backend("fsr3"), &[]).unwrap_err();
    assert!(matches!(
        error,
        ScalerError::NeedsConfirmation {
            next: Confirmation::Download { .. }
        }
    ));
    // The download itself fails (offline): still nothing changed.
    let answers = yes(&service, FSR, backend("fsr3"));
    let error = service
        .apply(&id(FSR), backend("fsr3"), &answers)
        .unwrap_err();
    assert!(matches!(error, ScalerError::Download { .. }), "{error:?}");
    assert_eq!(snapshot(fx.steam_root().join("steamapps/common")), before);
    let json = serde_json::to_value(&error).unwrap();
    assert_eq!(json["kind"], "download");
}

#[test]
fn game_running_refuses_before_anything() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    let before = snapshot(fx.common("FsrGame"));
    fx.running(FSR);
    let error = service.apply(&id(FSR), backend("fsr3"), &[]).unwrap_err();
    assert_eq!(error, ScalerError::GameRunning { game: id(FSR) });
    assert!(service.plan(&id(FSR), backend("fsr3")).unwrap().running);
    assert_eq!(snapshot(fx.common("FsrGame")), before);
}

#[test]
fn steam_must_close_before_anything_changes() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    // A running Steam client without a reachable debugger.
    let dir = fx.env.proc_root.join("100");
    write(dir.join("comm"), "steam\n");
    std::os::unix::fs::symlink(
        "/home/u/.local/share/Steam/ubuntu12_32/steam",
        dir.join("exe"),
    )
    .unwrap();
    let before = snapshot(fx.common("DlssGame"));
    let exact = backend("fsr4:exact");
    let plan = service.plan(&id(DLSS), exact).unwrap();
    assert_eq!(plan.confirmations.last(), Some(&Confirmation::CloseSteam));
    assert_eq!(plan.steps.first(), Some(&PlanStep::CloseSteam));
    let mut answers = plan.confirmations.clone();
    answers.pop();
    let error = service.apply(&id(DLSS), exact, &answers).unwrap_err();
    assert_eq!(
        error,
        ScalerError::NeedsConfirmation {
            next: Confirmation::CloseSteam
        }
    );
    // Agreed, but Steam does not close: refused before any game file changed.
    let error = service
        .apply(&id(DLSS), exact, &plan.confirmations)
        .unwrap_err();
    assert_eq!(
        error,
        ScalerError::Launch {
            error: LaunchFailure::SteamDidNotClose
        }
    );
    assert_eq!(snapshot(fx.common("DlssGame")), before);
    // dxgi.dll needs no launch option: Steam may keep running.
    let answers = yes(&service, FSR, exact);
    assert!(!answers.contains(&Confirmation::CloseSteam));
    service.apply(&id(FSR), exact, &answers).unwrap();
}

// ---------------------------------------------------------------------------------------------
// Every backend on a Steam game
// ---------------------------------------------------------------------------------------------

fn round_trip(fx: &Fx, service: &mut Service, app: u32, folder: &str, id_text: &str) {
    let before = snapshot(fx.common(folder));
    let options = fx.localconfig();
    let raw = service.launch_view(&id(app)).unwrap().raw;
    let chosen = backend(id_text);
    apply(service, app, chosen);
    assert_eq!(current(service, app), Some(chosen), "{id_text}");
    assert_ne!(snapshot(fx.common(folder)), before, "{id_text}");
    let card = service.game_dto(&id(app)).unwrap();
    assert!(card.issues.is_empty(), "{id_text}: {:?}", card.issues);
    assert_eq!(card.status, CardStatus::Configured, "{id_text}");
    service.uninstall(&id(app), false, &[]).unwrap();
    assert_eq!(snapshot(fx.common(folder)), before, "{id_text}");
    assert_eq!(current(service, app), None);
    assert_eq!(service.launch_view(&id(app)).unwrap().raw, raw, "{id_text}");
    // An app that had launch options has the very same file; one that had none keeps an empty
    // `LaunchOptions` entry the launch layer created.
    if options.contains(&format!("\"{app}\"")) {
        assert_eq!(fx.localconfig(), options, "{id_text}");
    }
}

#[test]
fn every_backend_applied_and_removed_on_steam() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    fx.anr_component(&service);
    for variant in [
        "fsr4:exact",
        "fsr4:lossy",
        "fsr4:lite",
        "fsr4:lite_lossy",
        "fsr3",
    ] {
        round_trip(&fx, &mut service, DLSS, "DlssGame", variant);
        round_trip(&fx, &mut service, FSR, "FsrGame", variant);
    }
    round_trip(&fx, &mut service, FSR, "FsrGame", "helixsr:direct");
    round_trip(&fx, &mut service, FSR, "FsrGame", "helixsr:optiscaler");
    round_trip(&fx, &mut service, DLSS, "DlssGame", "helixsr:optiscaler");
    round_trip(&fx, &mut service, FSR, "FsrGame", "opti_helix");
    round_trip(&fx, &mut service, FG, "FgGame", "anr_fg");
    assert_eq!(
        fx.anr.runs.lock().unwrap().as_slice(),
        ["install.sh", "uninstall.sh"]
    );
}

#[test]
fn deck_builds_and_native_fsr4() {
    let fx = Fx::new();
    let mut service = fx.service(deck());
    fx.components(&service);
    fx.valve_component(&service);
    round_trip(&fx, &mut service, DLSS, "DlssGame", "fsr4:valve_deck");
    round_trip(&fx, &mut service, FSR, "FsrGame", "fsr4:lite_lossy");

    let mut service = fx.service(rx9070());
    let options = service.backend_options(&id(FSR)).unwrap();
    let native = options
        .iter()
        .find(|o| o.id.as_str() == "fsr4:native")
        .unwrap();
    assert_eq!(native.availability, Availability::Recommended);
    round_trip(&fx, &mut service, FSR, "FsrGame", "fsr4:native");
    let ini_free = backend("fsr4:exact");
    assert!(matches!(
        service.apply(&id(FSR), ini_free, &[]),
        Err(ScalerError::Unavailable {
            reason: BackendBlock::GpuNotSupported { .. }
        })
    ));
}

#[test]
fn anr_fg_with_mako_warns_and_model_size() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.anr_component(&service);
    service
        .apply_launch(
            &id(FG),
            LaunchChange::AddMakoWrapper {
                launcher_path: fx.env.home.join(".local/bin/mako-launch"),
            },
        )
        .unwrap();
    let plan = service.plan(&id(FG), BackendId::AnrFg).unwrap();
    assert_eq!(
        plan.combo_warning,
        Some(fgsa_service::combo::ComboWarning::TwoFrameGenerators)
    );
    assert!(plan.confirmations.contains(&Confirmation::Experimental {
        backend: BackendId::AnrFg
    }));
    let error = service.apply(&id(FG), BackendId::AnrFg, &[]).unwrap_err();
    assert!(matches!(
        error,
        ScalerError::NeedsConfirmation {
            next: Confirmation::Experimental { .. }
        }
    ));
    apply(&mut service, FG, BackendId::AnrFg);
    let card = service.game_dto(&id(FG)).unwrap();
    assert_eq!(
        card.upscaling,
        UpscaleSlot::AnrFg {
            proxy_dll: "dxgi.dll".into()
        }
    );
    assert!(card.foreign.is_empty(), "{:?}", card.foreign);
    assert!(fx.localconfig().contains("dxgi=n,b"));
    assert!(fx.localconfig().contains("mako-launch"));
    use fgsa_service::scaler_ops::AnrModelSize;
    service
        .set_anr_model_size(&id(FG), AnrModelSize::Small)
        .unwrap();
    assert_eq!(
        service.anr_model_size(&id(FG)).unwrap(),
        Some(AnrModelSize::Small)
    );
    service.uninstall(&id(FG), false, &[]).unwrap();
    assert!(!fx.localconfig().contains("dxgi=n,b"));
    assert!(fx.localconfig().contains("mako-launch"));
}

// ---------------------------------------------------------------------------------------------
// Heroic
// ---------------------------------------------------------------------------------------------

#[test]
fn backends_on_a_heroic_game_use_the_heroic_config() {
    let fx = Fx::new();
    let folder = fx.env.home.join("Games/Heroic/Hero");
    write(
        folder.join("bin/game.exe"),
        fgsa_testkit::pe::pe_exe(&[], &[], 2000),
    );
    write(
        folder.join("bin/nvngx_dlss.dll"),
        fake_dll(&["NVIDIA", "DLSS"]),
    );
    write(folder.join("bin/dxgi.dll"), b"MZ the game's own dxgi");
    let mut heroic = FakeHeroic::new(heroic_native_root(&fx.env.home));
    heroic.add_game(
        HeroicGame::new(HeroicStore::Epic, "Hero", "Heroic Hero", &folder).exe("bin/game.exe"),
    );
    heroic.build();
    let config = heroic.game_config_path("Hero");
    let mut service = fx.service(rx7900());
    fx.components(&service);
    let game = GameId::parse("heroic:epic:Hero").unwrap();
    let before = snapshot(&folder);
    let before_view = service.launch_view(&game).unwrap();
    for variant in ["fsr4:exact", "fsr3", "helixsr:optiscaler"] {
        let chosen = backend(variant);
        let answers = service.plan(&game, chosen).unwrap().confirmations;
        let result = service.apply(&game, chosen, &answers).unwrap();
        assert_eq!(result.optiscaler_name.as_deref(), Some("winmm.dll"));
        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains("winmm=n,b"), "{variant}: {text}");
        assert!(
            service
                .launch_view(&game)
                .unwrap()
                .has_dll_override("winmm.dll")
        );
        service.uninstall(&game, false, &[]).unwrap();
        assert_eq!(snapshot(&folder), before, "{variant}");
        assert_eq!(
            service.launch_view(&game).unwrap(),
            before_view,
            "{variant}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Switching, MAKO, rollbacks
// ---------------------------------------------------------------------------------------------

#[test]
fn switching_scaler_helixsr_scaler_puts_everything_back() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    let before = snapshot(fx.common("FsrGame"));
    let options = fx.localconfig();
    apply(&mut service, FSR, backend("fsr4:exact"));
    let plan = service.plan(&id(FSR), backend("helixsr:direct")).unwrap();
    assert_eq!(plan.kind, ApplyKind::Switch);
    assert!(plan.steps.contains(&PlanStep::RemoveBackend {
        backend: backend("fsr4:exact")
    }));
    apply(&mut service, FSR, backend("helixsr:direct"));
    assert_eq!(current(&service, FSR), Some(backend("helixsr:direct")));
    assert!(
        !fx.common("FsrGame")
            .join("Game/Binaries/Win64/ScalerAssistant")
            .exists()
    );
    let win64 = fx.common("FsrGame").join("Game/Binaries/Win64");
    assert!(
        win64
            .join("amd_fidelityfx_upscaler_dx12.original.dll")
            .is_file()
    );
    apply(&mut service, FSR, backend("fsr4:lossy"));
    assert_eq!(current(&service, FSR), Some(backend("fsr4:lossy")));
    assert!(
        !win64
            .join("amd_fidelityfx_upscaler_dx12.original.dll")
            .exists()
    );
    apply(&mut service, FSR, backend("helixsr:optiscaler"));
    apply(&mut service, FSR, backend("fsr3"));
    service.uninstall(&id(FSR), false, &[]).unwrap();
    assert_eq!(snapshot(fx.common("FsrGame")), before);
    assert_eq!(fx.localconfig(), options);
}

#[test]
fn mako_and_an_upscaler_in_both_orders() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    let before = snapshot(fx.common("DlssGame"));
    let options = fx.localconfig();
    let mako = || LaunchChange::AddMakoWrapper {
        launcher_path: PathBuf::from("/home/u/.local/bin/mako-launch"),
    };
    // MAKO first, upscaler second; the upscaler removed first.
    service.apply_launch(&id(DLSS), mako()).unwrap();
    let with_mako = fx.localconfig();
    apply(&mut service, DLSS, backend("fsr3"));
    let mako_option = service
        .backend_options(&id(DLSS))
        .unwrap()
        .into_iter()
        .find(|o| o.id == BackendId::Mako)
        .unwrap();
    assert!(mako_option.current);
    service.uninstall(&id(DLSS), false, &[]).unwrap();
    assert_eq!(fx.localconfig(), with_mako);
    service
        .apply_launch(&id(DLSS), LaunchChange::RemoveMakoWrapper)
        .unwrap();
    assert_eq!(fx.localconfig(), options);
    assert_eq!(snapshot(fx.common("DlssGame")), before);

    // Upscaler first, MAKO second; MAKO removed first.
    apply(&mut service, DLSS, backend("fsr4:exact"));
    let with_upscaler = fx.localconfig();
    let installed = snapshot(fx.common("DlssGame"));
    service.apply_launch(&id(DLSS), mako()).unwrap();
    service
        .apply_launch(&id(DLSS), LaunchChange::RemoveMakoWrapper)
        .unwrap();
    assert_eq!(fx.localconfig(), with_upscaler);
    assert_eq!(snapshot(fx.common("DlssGame")), installed);
    assert_eq!(current(&service, DLSS), Some(backend("fsr4:exact")));
    service.uninstall(&id(DLSS), false, &[]).unwrap();
    assert_eq!(fx.localconfig(), options);
    assert_eq!(snapshot(fx.common("DlssGame")), before);

    // Upscaler first, MAKO second; the upscaler removed first.
    apply(&mut service, DLSS, backend("fsr3"));
    service.apply_launch(&id(DLSS), mako()).unwrap();
    service.uninstall(&id(DLSS), false, &[]).unwrap();
    assert_eq!(fx.localconfig(), with_mako);
    service
        .apply_launch(&id(DLSS), LaunchChange::RemoveMakoWrapper)
        .unwrap();
    assert_eq!(fx.localconfig(), options);
}

#[test]
fn failing_new_backend_restores_the_old_one() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    apply(&mut service, FSR, backend("helixsr:direct"));
    let win64 = fx.common("FsrGame").join("Game/Binaries/Win64");
    // OptiScaler.ini cannot be written: the OptiScaler install fails after HelixSR was removed.
    mkdir(win64.join("OptiScaler.ini"));
    let with_helixsr = snapshot(fx.common("FsrGame"));
    let answers = yes(&service, FSR, backend("fsr3"));
    let error = service
        .apply(&id(FSR), backend("fsr3"), &answers)
        .unwrap_err();
    let ScalerError::RolledBack { cause, restored } = error else {
        panic!("{error:?}")
    };
    assert!(restored);
    assert!(matches!(*cause, ScalerError::Engine { .. }), "{cause:?}");
    assert_eq!(snapshot(fx.common("FsrGame")), with_helixsr);
    assert_eq!(current(&service, FSR), Some(backend("helixsr:direct")));
    assert!(service.game_dto(&id(FSR)).unwrap().status != CardStatus::NeedsRepair);
}

#[test]
fn launch_failure_removes_the_files_again() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    fx.set_options(DLSS, "WINEDLLOVERRIDES=\"winmm=b\" %command%");
    service.scan().unwrap();
    service
        .set_optiscaler_name(&id(DLSS), Some("winmm.dll"), &[])
        .unwrap();
    let before = snapshot(fx.common("DlssGame"));
    let options = fx.localconfig();
    let answers = yes(&service, DLSS, backend("fsr3"));
    let error = service
        .apply(&id(DLSS), backend("fsr3"), &answers)
        .unwrap_err();
    let ScalerError::RolledBack { cause, restored } = error else {
        panic!("{error:?}")
    };
    assert!(restored);
    assert_eq!(
        *cause,
        ScalerError::Launch {
            error: LaunchFailure::DllConflict {
                dll: "winmm".into()
            }
        }
    );
    assert_eq!(snapshot(fx.common("DlssGame")), before);
    assert_eq!(fx.localconfig(), options);
}

// ---------------------------------------------------------------------------------------------
// Launch options (Python `FsrTest`)
// ---------------------------------------------------------------------------------------------

#[test]
fn users_launch_options_are_never_rewritten() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    let mine =
        "PROTON_LOG=1 WINEDLLOVERRIDES=\"winmm=b;xinput1_3=n,b\" gamemoderun %command% -novid";
    fx.set_options(DLSS, mine);
    service.scan().unwrap();
    apply(&mut service, DLSS, backend("fsr3"));
    let info = service.upscale_info(&id(DLSS)).unwrap();
    assert_eq!(info.proxy_dll.as_deref(), Some("version.dll"));
    let view = service.launch_view(&id(DLSS)).unwrap();
    assert_eq!(
        view.raw.as_deref(),
        Some(
            "PROTON_LOG=1 WINEDLLOVERRIDES=\"winmm=b;xinput1_3=n,b;version=n,b\" gamemoderun %command% -novid"
        )
    );
    // The user edits the options while OptiScaler is installed.
    let edited = view.raw.unwrap().replace("-novid", "-novid -fullscreen");
    fx.set_options(DLSS, &edited);
    service.uninstall(&id(DLSS), false, &[]).unwrap();
    assert_eq!(
        service.launch_view(&id(DLSS)).unwrap().raw.as_deref(),
        Some(
            "PROTON_LOG=1 WINEDLLOVERRIDES=\"winmm=b;xinput1_3=n,b\" gamemoderun %command% -novid -fullscreen"
        )
    );
}

#[test]
fn an_override_the_user_already_has_is_left_to_the_user() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    let mine = "WINEDLLOVERRIDES=\"winmm=n,b\" %command%";
    fx.set_options(DLSS, mine);
    service.scan().unwrap();
    apply(&mut service, DLSS, backend("fsr3"));
    assert_eq!(
        service.launch_view(&id(DLSS)).unwrap().raw.as_deref(),
        Some(mine)
    );
    service.uninstall(&id(DLSS), false, &[]).unwrap();
    assert_eq!(
        service.launch_view(&id(DLSS)).unwrap().raw.as_deref(),
        Some(mine)
    );
}

#[test]
fn repair_puts_a_removed_launch_option_back() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    apply(&mut service, DLSS, backend("fsr3"));
    fx.set_options(DLSS, "-dx12 %command% -skipintro");
    let card = service.game_dto(&id(DLSS)).unwrap();
    assert_eq!(card.issues, vec![IssueKind::LaunchOptionMissing]);
    assert_eq!(card.status, CardStatus::NeedsRepair);
    let result = service.repair(&id(DLSS), &[]).unwrap();
    assert_eq!(result.kind, ApplyKind::Update);
    assert!(service.game_dto(&id(DLSS)).unwrap().issues.is_empty());
    service.uninstall(&id(DLSS), false, &[]).unwrap();
    assert_eq!(
        service.launch_view(&id(DLSS)).unwrap().raw.as_deref(),
        Some("-dx12 %command% -skipintro")
    );
}

#[test]
fn repair_after_a_game_update() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    apply(&mut service, FSR, backend("helixsr:direct"));
    let target = fx
        .common("FsrGame")
        .join("Game/Binaries/Win64/amd_fidelityfx_upscaler_dx12.dll");
    write(&target, fake_dll(&["ffxCreateContext", "game", "FSR v2"]));
    let card = service.game_dto(&id(FSR)).unwrap();
    assert!(
        card.issues.contains(&IssueKind::GameUpdated),
        "{:?}",
        card.issues
    );
    service.repair(&id(FSR), &[]).unwrap();
    assert!(service.game_dto(&id(FSR)).unwrap().issues.is_empty());
    assert_eq!(
        fs::read(target.with_file_name("amd_fidelityfx_upscaler_dx12.original.dll")).unwrap(),
        fake_dll(&["ffxCreateContext", "game", "FSR v2"])
    );
}

#[test]
fn renaming_optiscaler_moves_it_and_its_launch_option() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    let before = snapshot(fx.common("DlssGame"));
    apply(&mut service, DLSS, backend("fsr4:exact"));
    let names = service.optiscaler_names(&id(DLSS)).unwrap();
    assert_eq!(names.current.as_deref(), Some("winmm.dll"));
    assert_eq!(names.chosen, None);
    assert!(names.options.contains(&"version.dll".to_owned()));
    let result = service
        .set_optiscaler_name(&id(DLSS), Some("version.dll"), &[])
        .unwrap()
        .unwrap();
    assert_eq!(result.optiscaler_name.as_deref(), Some("version.dll"));
    let bin = fx.common("DlssGame").join("bin");
    assert!(!bin.join("winmm.dll").exists());
    assert!(bin.join("version.dll").is_file());
    assert_eq!(
        service.launch_view(&id(DLSS)).unwrap().raw.as_deref(),
        Some("WINEDLLOVERRIDES=\"version=n,b\" -dx12 %command% -skipintro")
    );
    assert!(matches!(
        service.set_optiscaler_name(&id(DLSS), Some("nope.dll"), &[]),
        Err(ScalerError::InvalidValue { .. })
    ));
    service.uninstall(&id(DLSS), false, &[]).unwrap();
    assert_eq!(snapshot(fx.common("DlssGame")), before);
    assert_eq!(
        service.launch_view(&id(DLSS)).unwrap().raw.as_deref(),
        Some("-dx12 %command% -skipintro")
    );
}

// ---------------------------------------------------------------------------------------------
// Options
// ---------------------------------------------------------------------------------------------

#[test]
fn one_recommendation_per_gpu_and_rdna1_gets_no_fsr4() {
    let fx = Fx::new();
    for (gpu, expected) in [
        (rx7900(), "fsr4:exact"),
        (deck(), "fsr4:lite_lossy"),
        (rx9070(), "fsr4:native"),
        (rx5700(), "fsr3"),
        (Gpu::new(Vendor::Nvidia, 0x2684, None), "fsr4:exact"),
        (Gpu::new(Vendor::Intel, 0x56a0, None), "fsr4:lite_lossy"),
    ] {
        let service = fx.service(gpu.clone());
        let options = service.backend_options(&id(FSR)).unwrap();
        let recommended: Vec<&str> = options
            .iter()
            .filter(|o| o.availability == Availability::Recommended)
            .map(|o| o.id.as_str())
            .collect();
        assert_eq!(recommended, [expected], "{gpu:?}");
    }
    let mut service = fx.service(rx5700());
    let options = service.backend_options(&id(FSR)).unwrap();
    for option in options.iter().filter(|o| {
        matches!(
            o.id,
            BackendId::Fsr4(
                Fsr4Variant::Exact
                    | Fsr4Variant::Lossy
                    | Fsr4Variant::Lite
                    | Fsr4Variant::LiteLossy
            )
        )
    }) {
        assert!(matches!(
            option.availability,
            Availability::Unavailable(BackendBlock::GpuNotSupported { .. })
        ));
    }
    let before = snapshot(fx.common("FsrGame"));
    assert!(matches!(
        service.apply(&id(FSR), backend("fsr4:exact"), &[]),
        Err(ScalerError::Unavailable { .. })
    ));
    assert_eq!(snapshot(fx.common("FsrGame")), before);
    // A game without anything to take over offers nothing to install.
    let plain = service.backend_options(&id(PLAIN)).unwrap();
    assert!(plain[1..].iter().all(|o| !o.availability.allowed()));
}

#[test]
fn compat_hide_is_a_typed_reason() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    let compat: fgsa_updater::manifest::CompatDb = serde_json::from_value(serde_json::json!({
        "schema": 1,
        "games": {"100": {"hide": ["helixsr-dropin"], "notes_key": "compat.fsr-game.crash"}}
    }))
    .unwrap();
    service.set_compat(compat);
    service.scan().unwrap();
    let options = service.backend_options(&id(FSR)).unwrap();
    let direct = options
        .iter()
        .find(|o| o.id == BackendId::HelixSr(HxWay::Direct))
        .unwrap();
    assert_eq!(
        direct.availability,
        Availability::Unavailable(BackendBlock::HiddenByCompat {
            notes_key: Some("compat.fsr-game.crash".into())
        })
    );
    assert!(matches!(
        service.apply(&id(FSR), BackendId::HelixSr(HxWay::Direct), &[]),
        Err(ScalerError::Unavailable {
            reason: BackendBlock::HiddenByCompat { .. }
        })
    ));
}

#[test]
fn helixsr_choice_without_folder_says_so() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fs::remove_dir_all(&fx.hx).unwrap();
    let error = service
        .apply(&id(FSR), BackendId::HelixSr(HxWay::Direct), &[])
        .unwrap_err();
    assert_eq!(error, ScalerError::NeedsHelixSr);
    let raw = make_helixsr(&fx.dir.join("hx/raw"), "1.8.1", false);
    service.set_helixsr_folder(&raw).unwrap();
    let error = service
        .apply(&id(FSR), BackendId::HelixSr(HxWay::Direct), &[])
        .unwrap_err();
    assert_eq!(error, ScalerError::NeedsHelixSrBuild);
    let plan = service
        .plan(&id(FSR), BackendId::HelixSr(HxWay::Direct))
        .unwrap();
    assert!(plan.steps.contains(&PlanStep::BuildHelixSr));
}

// ---------------------------------------------------------------------------------------------
// Updates
// ---------------------------------------------------------------------------------------------

fn record_source(fx: &Fx, folder: &str, exe_rel: &str, source: &str) {
    let path = fx
        .common(folder)
        .join(exe_rel)
        .join("ScalerAssistant/scaler-install.json");
    let mut data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    data["source"] = serde_json::Value::String(source.into());
    fs::write(&path, data.to_string()).unwrap();
}

#[test]
fn update_all_continues_after_a_failure() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    apply(&mut service, FSR, backend("fsr4:exact"));
    apply(&mut service, DLSS, backend("fsr4:exact"));
    record_source(
        &fx,
        "FsrGame",
        "Game/Binaries/Win64",
        "fsr4-rx7000-dll-2026-10-22",
    );
    record_source(&fx, "DlssGame", "bin", "fsr4-rx7000-dll-2026-10-22");
    let card = service.game_dto(&id(DLSS)).unwrap();
    assert!(matches!(card.status, CardStatus::UpdateAvailable { .. }));
    let info = service.upscale_info(&id(DLSS)).unwrap().update.unwrap();
    assert_eq!(
        (info.from.as_str(), info.to.as_str()),
        ("fsr4-rx7000-dll-2026-10-22", "fsr4-rx7000-dll-2026-11-05")
    );
    // The first game's OptiScaler.ini became a folder: its update fails.
    let ini = fx
        .common("FsrGame")
        .join("Game/Binaries/Win64/OptiScaler.ini");
    fs::remove_file(&ini).unwrap();
    mkdir(&ini);
    let results = service.update_all(&[]).unwrap();
    assert_eq!(results.len(), 2);
    let by_game: BTreeMap<String, &UpdateOutcome> = results
        .iter()
        .map(|r| (r.game.to_string(), &r.outcome))
        .collect();
    assert!(matches!(by_game["steam:100"], UpdateOutcome::Failed { .. }));
    assert!(matches!(
        by_game["steam:200"],
        UpdateOutcome::Updated { .. }
    ));
    assert_eq!(service.upscale_info(&id(DLSS)).unwrap().update, None);
}

#[test]
fn outdated_when_the_build_changes_and_running_games_are_skipped() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    apply(&mut service, DLSS, backend("fsr4:exact"));
    assert_eq!(service.upscale_info(&id(DLSS)).unwrap().update, None);
    service
        .update_state(|s| {
            s.settings.fsr4_pack = fgsa_service::Fsr4PackSetting::parse("igpu_rdna3").unwrap()
        })
        .unwrap();
    assert!(service.upscale_info(&id(DLSS)).unwrap().update.is_some());
    fx.running(DLSS);
    let results = service.update_all(&[]).unwrap();
    assert!(matches!(
        results[0].outcome,
        UpdateOutcome::Skipped {
            error: ScalerError::GameRunning { .. }
        }
    ));
    fs::remove_dir_all(fx.env.proc_root.join("4242")).unwrap();
    let results = service.update_all(&[]).unwrap();
    assert!(matches!(results[0].outcome, UpdateOutcome::Updated { .. }));
    let dll = fx
        .common("DlssGame")
        .join("bin/ScalerAssistant/amd_fidelityfx_upscaler_dx12.dll");
    assert_eq!(
        fs::read(dll).unwrap(),
        fake_dll(&[
            "ffxCreateContext",
            "fsr4-igpu-rdna3",
            "exact/amd_fidelityfx_upscaler_dx12.dll"
        ])
    );
}

#[test]
fn update_all_brings_helixsr_installs_to_the_folder_in_use() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    apply(&mut service, FSR, backend("helixsr:direct"));
    apply(&mut service, DLSS, backend("helixsr:optiscaler"));
    assert_eq!(service.upscale_info(&id(FSR)).unwrap().update, None);
    let newer = make_helixsr(&fx.dir.join("hx/HelixSR-1.8.2"), "1.8.2", true);
    service.set_helixsr_folder(&newer).unwrap();
    for app in [FSR, DLSS] {
        let update = service.upscale_info(&id(app)).unwrap().update.unwrap();
        assert_eq!(
            (update.from.as_str(), update.to.as_str()),
            ("1.8.1", "1.8.2")
        );
        assert!(matches!(
            service.game_dto(&id(app)).unwrap().status,
            CardStatus::UpdateAvailable { .. }
        ));
    }
    let results = service.update_all(&[]).unwrap();
    assert_eq!(results.len(), 2);
    assert!(
        results
            .iter()
            .all(|r| matches!(r.outcome, UpdateOutcome::Updated { .. })),
        "{results:?}"
    );
    for app in [FSR, DLSS] {
        let info = service.upscale_info(&id(app)).unwrap();
        assert_eq!(info.update, None);
        assert_eq!(info.version.as_deref(), Some("1.8.2"));
    }
    assert_eq!(
        current(&service, DLSS),
        Some(BackendId::HelixSr(HxWay::OptiScaler))
    );
    assert!(service.update_all(&[]).unwrap().is_empty());
}

#[test]
fn runtime_status_of_a_running_game() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    assert!(service.scaler_runtime().is_empty());
    apply(&mut service, DLSS, backend("fsr3"));
    assert!(service.scaler_runtime().is_empty());
    fx.running(DLSS);
    let bin = fx.common("DlssGame").join("bin");
    let maps = format!(
        "7f00-7f01 r-xp 00000000 08:01 1 {}\n7f01-7f02 r-xp 00000000 08:01 2 {}\n",
        bin.join("winmm.dll").display(),
        bin.join("ScalerAssistant/amd_fidelityfx_upscaler_dx12.dll")
            .display()
    );
    write(fx.env.proc_root.join("4242/maps"), maps);
    let live = service.scaler_runtime();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].game, id(DLSS));
    assert_eq!(live[0].backend, Some(BackendId::Fsr3));
    let json = serde_json::to_value(&live[0]).unwrap();
    assert_eq!(json["status"]["headline"]["kind"], "loaded");
    assert_eq!(json["status"]["pids"][0], 4242);
}

// ---------------------------------------------------------------------------------------------
// Downloads and components
// ---------------------------------------------------------------------------------------------

fn sha256(bytes: &[u8]) -> String {
    let dir = TestDir::new();
    write(dir.join("f"), bytes);
    fgsa_testkit::sha256_file(dir.join("f"))
}

#[test]
fn download_through_the_opener_and_component_status() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    let body = b"ASI plugin bytes".to_vec();
    let mut manifest = service.manifest().clone();
    manifest.components.insert(
        "optipatcher".into(),
        ComponentEntry {
            version: "0.40".into(),
            supported: None,
            notes: None,
            experimental: false,
            assets: vec![Asset {
                name: "OptiPatcher_rolling.asi".into(),
                url: "https://example.invalid/OptiPatcher_rolling.asi".into(),
                sha256: sha256(&body),
                size: body.len() as u64,
                archive: ArchiveKind::None,
                members: Vec::new(),
                when: None,
            }],
        },
    );
    service.set_manifest(manifest);
    let mut backends = fx.backends(rx7900());
    let served = body.clone();
    let urls = Arc::new(Mutex::new(Vec::new()));
    let seen = urls.clone();
    backends.opener = Arc::new(move |url: &str| -> Result<Box<dyn Read>, FetchError> {
        seen.lock().unwrap().push(url.to_owned());
        Ok(Box::new(std::io::Cursor::new(served.clone())))
    });
    service.set_scaler_backends(backends);
    let status = service.components_status();
    let opti = status.iter().find(|c| c.key == "optipatcher").unwrap();
    assert_eq!(opti.state, ComponentState::NotInstalled);
    let mut progress = Vec::new();
    let report = service
        .download(&["optipatcher".into()], &mut |p| progress.push(p.done))
        .unwrap();
    assert_eq!(report.downloaded.len(), 1);
    assert_eq!(progress.last(), Some(&(body.len() as u64)));
    assert_eq!(urls.lock().unwrap().len(), 1);
    let opti = service
        .components_status()
        .into_iter()
        .find(|c| c.key == "optipatcher")
        .unwrap();
    assert_eq!(
        (opti.state, opti.installed.clone()),
        (ComponentState::Ready, vec!["0.40".to_owned()])
    );
    assert!(matches!(
        service.download(&["nope".into()], &mut |_| {}),
        Err(ScalerError::UnknownComponent { .. })
    ));
    let removed = service.remove_downloads(&["optipatcher".into()]).unwrap();
    assert_eq!(removed.len(), 1);
}

#[test]
fn component_status_used_by_and_pruning() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    let store = service.component_store();
    let status = service.components_status();
    let pack = status.iter().find(|c| c.key == "fsr4-rx7000").unwrap();
    assert_eq!((pack.state, pack.used_by), (ComponentState::Ready, 0));
    assert_eq!(pack.component, "fsr4-dll");
    // Other packs on disk are listed too.
    assert!(status.iter().any(|c| c.key == "fsr4-igpu-rdna2"));

    apply(&mut service, DLSS, backend("fsr4:exact"));
    let pack = service
        .components_status()
        .into_iter()
        .find(|c| c.key == "fsr4-rx7000")
        .unwrap();
    assert_eq!(pack.used_by, 1);

    // An old pack a game still uses stays; an old OptiScaler nobody uses goes.
    let old_pack = write_component(
        store.root(),
        &ComponentSpec {
            key: "fsr4-rx7000".into(),
            version: "dll-2026-10-22".into(),
            members: vec!["exact/amd_fidelityfx_upscaler_dx12.dll".into()],
        },
    );
    let old_opti = write_component(
        store.root(),
        &ComponentSpec {
            key: "optiscaler".into(),
            version: "0.9.3".into(),
            members: vec!["OptiScaler.dll".into()],
        },
    );
    record_source(&fx, "DlssGame", "bin", "fsr4-rx7000-dll-2026-10-22");
    service.scan().unwrap();
    let opti = service
        .components_status()
        .into_iter()
        .find(|c| c.key == "optiscaler")
        .unwrap();
    assert_eq!(opti.installed, vec!["0.9.3".to_owned(), "0.9.4".to_owned()]);
    let pruned = service.prune_components();
    assert_eq!(pruned, vec![old_opti.clone()]);
    assert!(old_pack.is_dir());
    assert!(!old_opti.exists());
}

#[test]
fn old_tool_component_folder_is_used_read_only() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    let old = fx.env.home.join(".local/share/scaler-assistant/components");
    make_components(&old);
    service
        .update_state(|s| s.search_roots.components.push(old.clone()))
        .unwrap();
    let before = snapshot(&old);
    let plan = service.plan(&id(FSR), backend("fsr3")).unwrap();
    assert!(
        !plan
            .confirmations
            .iter()
            .any(|c| matches!(c, Confirmation::Download { .. })),
        "{:?}",
        plan.confirmations
    );
    apply(&mut service, FSR, backend("fsr3"));
    assert_eq!(current(&service, FSR), Some(backend("fsr3")));
    assert_eq!(snapshot(&old), before);
    service.prune_components();
    service.remove_downloads(&["optiscaler".into()]).unwrap();
    assert_eq!(snapshot(&old), before);
}

// ---------------------------------------------------------------------------------------------
// Interrupted installs, takeover, leftovers, logs, settings
// ---------------------------------------------------------------------------------------------

#[test]
fn interrupted_transaction_is_reported_not_deleted() {
    let fx = Fx::new();
    let staging = fx
        .common("DlssGame")
        .join("bin/ScalerAssistant/.fgsa-txn-999-0");
    write(staging.join("dxgi.dll"), b"MZ moved aside");
    let service = fx.service(rx7900());
    let warning = service
        .summary()
        .warnings
        .into_iter()
        .find(|w| w.code == WarningCode::InterruptedInstall)
        .unwrap();
    assert_eq!(warning.game, Some(id(DLSS)));
    assert_eq!(warning.path.as_deref(), Some(staging.as_path()));
    assert!(staging.join("dxgi.dll").is_file());
}

#[test]
fn takeover_of_an_optiscaler_build_nobody_recorded() {
    let fx = Fx::new();
    let bin = fx.common("DlssGame").join("bin");
    // Put there by hand: no marker of any tool, only the build itself and its launch option.
    write(bin.join("winmm.dll"), fake_dll(&["OptiScaler", "0.9"]));
    write(bin.join("OptiScaler.ini"), "[Upscalers]\n");
    write(
        bin.join("OptiScaler/fakenvapi.dll"),
        fake_dll(&["fakenvapi"]),
    );
    write(bin.join("amdxc64.dll"), fake_dll(&["shim"]));
    write(bin.join("amdxcffx64.dll"), fake_dll(&["fsr4"]));
    write(bin.join("libxess.dll"), fake_dll(&["xess"]));
    fx.set_options(DLSS, "WINEDLLOVERRIDES=\"winmm=n,b\" %command% -skipintro");
    let mut service = fx.service(rx7900());
    let card = service.game_dto(&id(DLSS)).unwrap();
    assert!(
        matches!(card.status, CardStatus::ForeignInstall { .. }),
        "{:?}",
        card.status
    );

    let result = service.takeover(&id(DLSS)).unwrap();
    assert_eq!(result.tool, fgsa_service::dto::ForeignToolKind::Unknown);
    let backup = bin.join("fgsa-takeover-backup");
    for name in [
        "winmm.dll",
        "OptiScaler.ini",
        "OptiScaler/fakenvapi.dll",
        "amdxc64.dll",
        "amdxcffx64.dll",
    ] {
        assert!(!bin.join(name).exists(), "{name} is still in the game");
        assert!(backup.join(name).is_file(), "{name} is not in the backup");
    }
    // What cannot be attributed stays, and is reported.
    assert!(bin.join("libxess.dll").is_file());
    assert_eq!(result.left_in_place, vec![bin.join("libxess.dll")]);
    let raw = service.launch_view(&id(DLSS)).unwrap().raw.unwrap();
    if result.launch_removed.is_empty() {
        assert!(!result.manual_steps.is_empty());
    } else {
        assert_eq!(raw, "%command% -skipintro");
    }
    // The game is free for this tool now.
    service.scan().unwrap();
    let card = service.game_dto(&id(DLSS)).unwrap();
    assert!(card.foreign.is_empty(), "{:?}", card.foreign);
    fx.components(&service);
    apply(&mut service, DLSS, backend("fsr3"));
}

#[test]
fn takeover_of_decky_framegen_and_leftovers() {
    let fx = Fx::new();
    let bin = fx.common("DlssGame").join("bin");
    // Decky Framegen: OptiScaler as winmm.dll with its launch option and its marker.
    write(bin.join("winmm.dll"), fake_dll(&["OptiScaler", "0.7"]));
    write(
        bin.join("OptiScaler.ini"),
        "[Upscalers]\nDx12Upscaler=fsr31\n",
    );
    write(
        bin.join("FRAMEGEN_PATCH"),
        r#"{"dll_name": "winmm.dll", "original_launch_options": "-dx12 %command% -skipintro"}"#,
    );
    fx.set_options(
        DLSS,
        "WINEDLLOVERRIDES=\"winmm=n,b\" -dx12 %command% -skipintro",
    );
    let mut service = fx.service(rx7900());
    let card = service.game_dto(&id(DLSS)).unwrap();
    assert!(
        matches!(card.status, CardStatus::ForeignInstall { .. }),
        "{:?}",
        card.status
    );
    let options = service.backend_options(&id(DLSS)).unwrap();
    let fsr3 = options.iter().find(|o| o.id == BackendId::Fsr3).unwrap();
    assert!(matches!(
        fsr3.availability,
        Availability::Unavailable(BackendBlock::ForeignInstall { .. })
    ));
    let result = service.takeover(&id(DLSS)).unwrap();
    assert_eq!(
        result.tool,
        fgsa_service::dto::ForeignToolKind::DeckyFramegen
    );
    assert!(!result.moved.is_empty());
    assert!(!bin.join("winmm.dll").exists());
    assert!(bin.join("fgsa-takeover-backup").is_dir());
    assert_eq!(result.suggested, Some(BackendId::Fsr4(Fsr4Variant::Exact)));
    // The `WINEDLLOVERRIDES` entry went through the launch layer, or is left as a manual step.
    let raw = service.launch_view(&id(DLSS)).unwrap().raw.unwrap();
    if result.launch_removed.is_empty() {
        assert!(!result.manual_steps.is_empty());
    } else {
        assert_eq!(raw, "-dx12 %command% -skipintro");
    }
    let card = service.game_dto(&id(DLSS)).unwrap();
    assert!(card.foreign.is_empty(), "{:?}", card.foreign);
    service.scan().unwrap();
    let card = service.game_dto(&id(DLSS)).unwrap();
    assert!(card.foreign.is_empty(), "{:?}", card.foreign);
    assert_eq!(
        card.folder.as_deref(),
        Some(fx.common("DlssGame").as_path())
    );
    assert!(matches!(
        service.takeover(&id(DLSS)),
        Err(ScalerError::NothingToTakeOver)
    ));
    // Now this tool can install.
    fx.components(&service);
    apply(&mut service, DLSS, backend("fsr3"));
    let _ = service.leftovers(&id(DLSS)).unwrap();
}

#[test]
fn leftover_logs_are_listed_and_removed() {
    let fx = Fx::new();
    let bin = fx.common("FsrGame").join("Game/Binaries/Win64");
    write(bin.join("OptiScaler.log"), "old log\n");
    let mut service = fx.service(rx7900());
    let items = service.leftovers(&id(FSR)).unwrap();
    let log = items
        .iter()
        .find(|i| i.path == bin.join("OptiScaler.log"))
        .unwrap();
    assert!(log.safe_to_delete);
    let report = service
        .remove_leftovers(&id(FSR), &[log.path.clone(), bin.join("missing.dll")])
        .unwrap();
    assert_eq!(report.removed, vec![bin.join("OptiScaler.log")]);
    assert_eq!(report.skipped, vec![bin.join("missing.dll")]);
    assert!(report.too_large.is_empty());
    assert!(!bin.join("OptiScaler.log").exists());
    // Moved to the trash, not deleted.
    let trash = fx.env.dirs.data_home.join("Trash");
    assert_eq!(
        fs::read_to_string(trash.join("files/OptiScaler.log")).unwrap(),
        "old log\n"
    );
    assert!(trash.join("info/OptiScaler.log.trashinfo").is_file());
}

#[test]
fn logs_and_helixsr_settings() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    apply(&mut service, FSR, backend("helixsr:direct"));
    assert!(matches!(
        service.hx_settings(&id(DLSS)),
        Err(ScalerError::NotInstalled)
    ));
    let mut values = BTreeMap::new();
    values.insert("Sharpener".to_owned(), Some("rcas".to_owned()));
    values.insert("Sharpness".to_owned(), Some("0.4".to_owned()));
    let settings = service.set_hx_settings(&id(FSR), &values).unwrap();
    let sharpness = settings
        .fields
        .iter()
        .find(|f| f.key == "Sharpness")
        .unwrap();
    assert_eq!(sharpness.value.as_deref(), Some("0.40"));
    let win64 = fx.common("FsrGame").join("Game/Binaries/Win64");
    let big = "x".repeat(70 * 1024) + "\nlast line\n";
    write(win64.join("helixsr.log"), &big);
    let log = service
        .log_text(&id(FSR), fgsa_service::scaler_ops::LogKind::HelixSr)
        .unwrap()
        .unwrap();
    assert!(log.truncated);
    assert!(log.text.ends_with("last line\n"));
    assert_eq!(log.text.len() as u64, fgsa_service::scaler_ops::LOG_CAP);
    // A log without the known lines has an empty summary, not none.
    let summary = log.summary.unwrap();
    assert_eq!((summary.version, summary.wave_size), (None, None));
    write(
        win64.join("helixsr.log"),
        "HelixSR 3.4.1 loaded\nwave size: network kernels wave32\nbuild failed here\nthe network is not running\n",
    );
    let log = service
        .log_text(&id(FSR), fgsa_service::scaler_ops::LogKind::HelixSr)
        .unwrap()
        .unwrap();
    let summary = log.summary.unwrap();
    assert_eq!(summary.version.as_deref(), Some("3.4.1"));
    assert_eq!(summary.wave_size, Some(32));
    assert_eq!(summary.wave_line, "wave size: network kernels wave32");
    assert_eq!(
        summary
            .problems
            .iter()
            .map(|p| (p.kind, p.line.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                fgsa_service::scaler_ops::LogProblemKind::Failed,
                "build failed here"
            ),
            (
                fgsa_service::scaler_ops::LogProblemKind::NotRunning,
                "the network is not running"
            ),
        ]
    );
    assert_eq!(
        service
            .log_text(&id(FSR), fgsa_service::scaler_ops::LogKind::OptiScaler)
            .unwrap(),
        None
    );
    service.uninstall(&id(FSR), true, &[]).unwrap();
    assert!(!win64.join("helixsr.ini").exists());
}

#[test]
fn errors_are_tagged_without_prose() {
    let error = ScalerError::RolledBack {
        cause: Box::new(ScalerError::Launch {
            error: LaunchFailure::LauncherMustClose {
                launcher: fgsa_service::dto::LauncherGroup::Heroic,
            },
        }),
        restored: true,
    };
    let json = serde_json::to_value(&error).unwrap();
    assert_eq!(json["kind"], "rolled_back");
    assert_eq!(json["cause"]["kind"], "launch");
    assert_eq!(json["cause"]["error"]["kind"], "launcher_must_close");
    assert_eq!(json["cause"]["error"]["launcher"], "heroic");
    let back: ScalerError = serde_json::from_value(json).unwrap();
    assert_eq!(back, error);
    let engine = serde_json::to_value(ScalerError::Engine {
        error: fgsa_service::scaler_ops::EngineFailure {
            engine: fgsa_service::scaler_ops::Engine::Scaler,
            code: EngineCode::FilesMissing,
            paths: vec![PathBuf::from("/x")],
            detail: "diag".into(),
        },
    })
    .unwrap();
    assert_eq!(engine["error"]["code"], "files_missing");
}

#[test]
fn helixsr_build_needs_the_third_party_consent() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    // The question is asked once the release is on this PC (its downloads depend on what is in
    // it), so offline the release list cannot be fetched first.
    let error = service
        .build_helixsr(&Default::default(), &[], &mut |_| {})
        .unwrap_err();
    assert!(matches!(error, ScalerError::Engine { .. }), "{error:?}");
    let status = service.helixsr_status();
    assert!(status.releases_unavailable);
    assert_eq!(status.version.as_deref(), Some("1.8.1"));
    assert!(status.ready);
    let error = service
        .build_helixsr(
            &Default::default(),
            &[Confirmation::ThirdPartyDownloads { downloads: None }],
            &mut |_| {},
        )
        .unwrap_err();
    assert!(matches!(error, ScalerError::Engine { .. }), "{error:?}");
}

// ---------------------------------------------------------------------------------------------
// Generated TypeScript
// ---------------------------------------------------------------------------------------------

macro_rules! assert_bindings_current {
    ($($ty:ty),* $(,)?) => {{
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/ui/src/generated");
        let cfg = ts_rs::Config::default();
        $(
            let name = <$ty as ts_rs::TS>::ident(&cfg);
            let expected = <$ty as ts_rs::TS>::export_to_string(&cfg).unwrap();
            let path = dir.join(format!("{name}.ts"));
            let actual = std::fs::read_to_string(&path).unwrap_or_default();
            assert_eq!(actual, expected, "{} is out of date: run `cargo test -p fgsa-service` and commit", path.display());
        )*
    }};
}

#[test]
fn generated_typescript_of_the_upscaler_types_is_current() {
    use fgsa_service::combo::*;
    use fgsa_service::confirm::*;
    use fgsa_service::scaler_ops::*;
    assert_bindings_current!(
        BackendId,
        BackendOption,
        Availability,
        BackendBlock,
        Combination,
        ComponentNeed,
        Confirmation,
        ChoicePlan,
        PlanStep,
        ScalerError,
        ApplyResult,
        UninstallResult,
        GameUpdate,
        UpscaleInfo,
        ComponentDto,
        DownloadReport,
        HelixSrStatus,
        HelixSrBuildResult,
        TakeoverResult,
        LeftoverDto,
        HxSettings,
        LogText,
        OptiNames,
        ManifestStatus,
        UpscaleSlot,
        WarningCode,
        HxFrameGenDto,
        HxFgConfig,
        HxFgConfigError,
        HxFgCarryOver,
        HxFgSetting,
        HxFgKind,
        HxFgState,
        HxFgBlock,
        HxDownloads,
        HxFrameGeneration,
    );
    assert_bindings_current!(fgsa_service::TargetChange);
}

#[test]
fn takeover_strips_the_other_tools_wrapper_and_variables_from_steam_options() {
    let fx = Fx::new();
    let bin = fx.common("DlssGame").join("bin");
    write(bin.join("winmm.dll"), fake_dll(&["OptiScaler", "0.7"]));
    write(
        bin.join("OptiScaler.ini"),
        "[Upscalers]\nDx12Upscaler=fsr31\n",
    );
    write(
        bin.join("FRAMEGEN_PATCH"),
        r#"{"dll_name": "winmm.dll", "original_launch_options": "-dx12 %command% -skipintro"}"#,
    );
    fx.set_options(
        DLSS,
        "SteamDeck=0 WINEDLLOVERRIDES=\"winmm=n,b\" ~/fgmod/fgmod %command% -skipintro",
    );
    let mut service = fx.service(rx7900());
    let result = service.takeover(&id(DLSS)).unwrap();
    assert!(result.manual_steps.is_empty(), "{:?}", result.manual_steps);
    assert!(
        result.launch_removed.iter().any(|f| f.contains("fgmod")),
        "{:?}",
        result.launch_removed
    );
    let raw = service.launch_view(&id(DLSS)).unwrap().raw.unwrap();
    assert_eq!(raw, "%command% -skipintro");
}

#[test]
fn runtime_is_one_snapshot_that_equals_the_two_wrappers() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    assert!(service.runtime().mako.is_empty() && service.runtime().upscaler.is_empty());
    apply(&mut service, DLSS, backend("fsr3"));
    // The upscaler game: OptiScaler and its FSR DLL loaded.
    fx.running(DLSS);
    let bin = fx.common("DlssGame").join("bin");
    let maps = format!(
        "7f00-7f01 r-xp 00000000 08:01 1 {}\n7f01-7f02 r-xp 00000000 08:01 2 {}\n",
        bin.join("winmm.dll").display(),
        bin.join("ScalerAssistant/amd_fidelityfx_upscaler_dx12.dll")
            .display()
    );
    write(fx.env.proc_root.join("4242/maps"), maps);
    // Another game with MAKO's layer loaded.
    let mako = fx.env.proc_root.join("4300");
    write(mako.join("environ"), format!("SteamAppId={FSR}\0"));
    write(mako.join("comm"), "game.exe\n");
    write(
        mako.join("maps"),
        "7f00-7f01 r-xp 00000000 08:01 123 /usr/lib/libmako-render.so\n",
    );
    let snapshot = service.runtime();
    assert_eq!(snapshot.upscaler.len(), 1, "{:?}", snapshot.upscaler);
    assert_eq!(snapshot.upscaler[0].game, id(DLSS));
    // MAKO lists every running game of the scan; the one with its layer loaded is among them.
    assert!(snapshot.mako.iter().any(|m| m.game == id(FSR)));
    assert!(snapshot.mako.iter().any(|m| m.game == id(DLSS)));
    assert_eq!(snapshot.mako, service.mako_runtime());
    assert_eq!(snapshot.upscaler, service.scaler_runtime());
}

#[test]
fn settings_are_patched_by_the_service() {
    use fgsa_service::dto::{Fsr4PackName, SettingsUpdate, ThemeName};
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    let settings = service
        .update_settings(SettingsUpdate {
            language: Some("zh_TW".into()),
            theme: Some(ThemeName::Dark),
            overlay: Some(false),
            fsr4_pack: Some(Fsr4PackName::Rx7000),
            helixsr_folder: None,
            first_run_done: None,
        })
        .unwrap();
    assert_eq!(settings.language.as_deref(), Some("zh_TW"));
    assert_eq!(settings.theme, ThemeName::Dark);
    assert!(!settings.overlay);
    assert_eq!(settings.fsr4_pack, Fsr4PackName::Rx7000);
    assert!(settings.helixsr_folder.is_some());
    // Only what is present changes; an empty language follows the system again.
    let settings = service
        .update_settings(SettingsUpdate {
            language: Some(String::new()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(settings.language, None);
    assert_eq!(settings.theme, ThemeName::Dark);
    // A folder that is not a HelixSR folder is refused before anything else changes.
    let error = service
        .update_settings(SettingsUpdate {
            theme: Some(ThemeName::Light),
            helixsr_folder: Some(fx.dir.join("nothing-here")),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(error, ScalerError::NeedsHelixSr);
    assert_eq!(service.settings().theme, ThemeName::Dark);
    // An empty path forgets the folder; the change is saved.
    let settings = service
        .update_settings(SettingsUpdate {
            helixsr_folder: Some(PathBuf::new()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(settings.helixsr_folder, None);
    let reopened = Service::open(fx.env.clone()).unwrap();
    assert_eq!(reopened.settings().theme, ThemeName::Dark);
    assert_eq!(reopened.settings().helixsr_folder, None);
}

#[test]
fn a_service_starts_with_the_bundled_manifest_and_compatibility_data() {
    let fx = Fx::new();
    let service = Service::open(fx.env.clone()).unwrap();
    assert!(service.manifest().components.contains_key("mako-renderer"));
    assert_eq!(
        service.manifest_status().manifest,
        fgsa_service::scaler_ops::DocumentSource::Bundled
    );
    // The compatibility database is the bundled one before any refresh.
    let bundled =
        fgsa_updater::manifest::CompatDb::parse(fgsa_service::scaler_ops::BUNDLED_COMPAT).unwrap();
    assert_eq!(service.compat(), &bundled);
}

#[test]
fn the_warning_text_is_read_from_the_component_by_key_only() {
    let fx = Fx::new();
    let service = fx.service(rx7900());
    // Not downloaded yet.
    let before = service.warning_text("fsr4_lite_lossy");
    assert_eq!((before.text, before.source), (None, None));

    fx.components(&service);
    let found = service.warning_text("fsr4_lite_lossy");
    let source = found.source.unwrap();
    assert!(source.ends_with("4.1.2l-lossy/WARNING.txt"));
    assert_eq!(
        found.text.unwrap(),
        std::fs::read_to_string(&source).unwrap()
    );

    // A key that names no warning, or a path, reads nothing.
    for key in ["nope", "../../etc/passwd", "/etc/passwd", ""] {
        let none = service.warning_text(key);
        assert_eq!((none.text, none.source), (None, None), "{key}");
    }

    // The text is capped at 64 KiB and read lossily.
    let mut big = vec![b'a'; 70_000];
    big[10] = 0xff;
    std::fs::write(&source, &big).unwrap();
    let capped = service.warning_text("fsr4_lite_lossy").text.unwrap();
    assert_eq!(capped.chars().count(), 65_536);
    assert!(capped.contains('\u{fffd}'));
}

#[test]
fn without_the_ability_to_close_steam_nothing_asks_for_it() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    assert!(service.steam_close_allowed());
    let dir = fx.env.proc_root.join("100");
    write(dir.join("comm"), "steam\n");
    std::os::unix::fs::symlink(
        "/home/u/.local/share/Steam/ubuntu12_32/steam",
        dir.join("exe"),
    )
    .unwrap();
    let before = snapshot(fx.common("DlssGame"));
    let exact = backend("fsr4:exact");

    service.set_steam_close_allowed(false);
    assert!(!service.steam_close_allowed());
    let plan = service.plan(&id(DLSS), exact).unwrap();
    assert!(!plan.confirmations.contains(&Confirmation::CloseSteam));
    assert!(!plan.steps.contains(&PlanStep::CloseSteam));
    assert_eq!(plan.launch_failure, Some(LaunchFailure::SteamMustClose));
    // Applying fails up front with the same error, whatever is confirmed, and changes nothing.
    for answers in [Vec::new(), plan.confirmations.clone()] {
        let error = service.apply(&id(DLSS), exact, &answers).unwrap_err();
        assert!(
            matches!(
                error,
                ScalerError::Launch {
                    error: LaunchFailure::SteamMustClose
                } | ScalerError::NeedsConfirmation { .. }
            ),
            "{error:?}"
        );
        assert!(!matches!(
            error,
            ScalerError::NeedsConfirmation {
                next: Confirmation::CloseSteam
            }
        ));
    }
    let mut all = plan.confirmations.clone();
    all.extend(yes(&service, DLSS, exact));
    let error = service.apply(&id(DLSS), exact, &all).unwrap_err();
    assert_eq!(
        error,
        ScalerError::Launch {
            error: LaunchFailure::SteamMustClose
        }
    );
    assert_eq!(snapshot(fx.common("DlssGame")), before);
    // The shutdown calls are refused with their own error.
    assert!(matches!(
        service.shutdown_steam(),
        Err(fgsa_service::launch_apply::LaunchError::SteamCloseUnsupported)
    ));
    // An install that needs no launch change is unaffected.
    let answers = yes(&service, FSR, exact);
    service.apply(&id(FSR), exact, &answers).unwrap();

    // Back on: the confirmation returns.
    service.set_steam_close_allowed(true);
    let plan = service.plan(&id(DLSS), exact).unwrap();
    assert_eq!(plan.confirmations.last(), Some(&Confirmation::CloseSteam));
}

#[test]
fn the_progress_variants_do_what_the_plain_operations_do() {
    let fx = Fx::new();
    let mut service = fx.service(rx7900());
    fx.components(&service);
    apply(&mut service, DLSS, backend("fsr3"));
    fx.set_options(DLSS, "-dx12 %command% -skipintro");
    let mut calls = 0;
    let repaired = service
        .repair_with_progress(&id(DLSS), &[], &mut |_| calls += 1)
        .unwrap();
    assert_eq!(repaired.kind, ApplyKind::Update);
    assert!(service.game_dto(&id(DLSS)).unwrap().issues.is_empty());
    // Everything was in the store: nothing was downloaded, so nothing was reported.
    assert_eq!(calls, 0);
    let renamed = service
        .set_optiscaler_name_with_progress(&id(DLSS), Some("version.dll"), &[], &mut |_| {})
        .unwrap();
    assert!(renamed.is_some());
    assert!(
        service
            .update_with_progress(&id(DLSS), &[], &mut |_| {})
            .is_ok()
    );
}
