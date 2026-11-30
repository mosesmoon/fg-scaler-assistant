#![allow(clippy::unwrap_used)]
//! HelixSR 3.4's frame generation through the service: the frame generation view for no, 2.0 and
//! 3.4 installs, switching and configuring it, the typed refusals, the combination with MAKO's
//! frame generation, an update from 3.3, the consent list of a build and the unverified flags.
//! Tests that run HelixSR's installer (the fake bridge) return early without `python3`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fgsa_core::gpu::{Gfx, Gpu, Vendor};
use fgsa_core::hostenv::{CommandOutput, HostEnv, HostError};
use fgsa_mako::install::CommandSpec;
use fgsa_scaler::hx_install::HxWay;
use fgsa_service::combo::{BackendBlock, BackendId, ComboWarning};
use fgsa_service::confirm::Confirmation;
use fgsa_service::games::GameId;
use fgsa_service::mako_ops::MakoBackends;
use fgsa_service::scaler_ops::{
    HX_KNOWN_ISSUES, HxFgBlock, HxFgCarryOver, HxFgConfig, HxFgConfigError, HxFgKind,
    HxFgSettingKind, HxFgState, ScalerBackends, ScalerError, fg_settings_for,
    helixsr_build_downloads,
};
use fgsa_service::{Service, ServiceEnv};
use fgsa_steam::cef::CefError;
use fgsa_steam::client::ClientError;
use fgsa_testkit::helixsr::{HelixModern, HelixNgx, make_helixsr_modern, make_helixsr_ngx};
use fgsa_testkit::steam::{FakeSteam, GameSpec};
use fgsa_testkit::{TestDir, fake_dll, mkdir, write};
use fgsa_updater::fetch::FetchError;

use fgsa_service::launch_apply::SystemActions;

/// A DirectX 12 game with DLSS and Streamline's DLSS Frame Generation.
const FG: u32 = 400;
/// A game with DLSS and no frame generation.
const NO_FG: u32 = 200;
const FG_DLL: &str = "OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll";
const FG_INI: &str = "OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini";

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Actions;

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
        Ok(false)
    }
    fn start_steam(&self) -> Result<(), ClientError> {
        Ok(())
    }
    fn launch_steam_game(&self, _: u64) -> Result<(), ClientError> {
        Ok(())
    }
    fn spawn(&self, _: &[String]) -> Result<(), HostError> {
        Ok(())
    }
}

struct Fx {
    dir: TestDir,
    env: ServiceEnv,
    python: PathBuf,
    validations: Arc<Mutex<usize>>,
}

fn rx7900() -> Gpu {
    Gpu::new(Vendor::Amd, 0x744c, Some(Gfx::new(11, 0, 0)))
}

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

fn id(app: u32) -> GameId {
    GameId::steam(app)
}

impl Fx {
    /// `None` without `python3` (the fake installer is a Python script).
    fn new() -> Option<Self> {
        let python = HostEnv::detect().which("python3")?;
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
        Some(Self {
            dir,
            env,
            python,
            validations: Arc::default(),
        })
    }

    fn bin(&self, app_name: &str) -> PathBuf {
        self.env
            .home
            .join(".local/share/Steam/steamapps/common")
            .join(app_name)
            .join("bin")
    }

    fn fg_bin(&self) -> PathBuf {
        self.bin("FgGame")
    }

    fn ini(&self) -> String {
        fs::read_to_string(self.fg_bin().join("OptiScaler.ini")).unwrap()
    }

    fn fg_ini(&self) -> String {
        fs::read_to_string(self.fg_bin().join(FG_INI)).unwrap()
    }

    fn backends(&self) -> ScalerBackends {
        let mut backends = ScalerBackends::system(&self.env);
        backends.gpus = Some(vec![rx7900()]);
        backends.python = Some(self.python.display().to_string());
        backends.fetcher = Arc::new(|_: &str| Err(FetchError::Http("offline".into())));
        backends.opener = Arc::new(|_: &str| -> Result<Box<dyn Read>, FetchError> {
            Err(FetchError::Http("offline".into()))
        });
        backends
    }

    fn mako_backends(&self) -> MakoBackends {
        let validations = self.validations.clone();
        MakoBackends {
            installer: Arc::new(|_: &CommandSpec| {
                Ok(CommandOutput {
                    code: Some(1),
                    stdout: String::new(),
                    stderr: "no such package".into(),
                })
            }),
            validator: Arc::new(move |_: &[String]| -> Result<CommandOutput, HostError> {
                *validations.lock().unwrap() += 1;
                Ok(CommandOutput {
                    code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                })
            }),
            opener: Arc::new(|_: &str| -> Result<Box<dyn Read>, FetchError> {
                Err(FetchError::Http("offline".into()))
            }),
        }
    }

    /// MAKO installed with a configuration (`mako_enable` works).
    fn mako(&self) {
        for path in [
            self.env.home.join(".local/bin/mako-launch"),
            self.env.home.join(".local/bin/mako-cli"),
        ] {
            write(&path, "#!/bin/sh\n");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        write(
            self.env.home.join(".config/mako-render/conf.toml"),
            "version = 2\n\n[global]\nallow_fp16 = true\n\n[[profile]]\nname = \"mako\"\nmultiplier = 2\nflow_scale = 0.75\n",
        );
    }

    fn release(&self, name: &str, options: &HelixNgx) -> PathBuf {
        make_helixsr_ngx(&self.dir.join(format!("hx/{name}")), options)
    }

    fn service_with(&self, folder: &Path) -> Service {
        let mut service = Service::open(self.env.clone()).unwrap();
        service.set_actions(Arc::new(Actions));
        service.set_scaler_backends(self.backends());
        service.set_mako_backends(self.mako_backends());
        service.set_helixsr_folder(folder).unwrap();
        service.scan().unwrap();
        service
    }

    /// A service with HelixSR 3.4 as the folder in use and HelixSR Scaler 3.4 installed in the
    /// frame generation game.
    fn installed_34(&self) -> Service {
        let folder = self.release("HelixSR-3.4.1", &hx34());
        let mut service = self.service_with(&folder);
        apply_scaler(&mut service, FG);
        service
    }
}

/// Installs (or updates) HelixSR Scaler through the service; returns what it did.
fn apply_scaler(service: &mut Service, app: u32) -> fgsa_service::scaler_ops::ApplyResult {
    let backend = BackendId::HelixSr(HxWay::Scaler);
    let answers = service.plan(&id(app), backend).unwrap().confirmations;
    let result = service
        .apply(&id(app), backend, &answers)
        .unwrap_or_else(|e| panic!("{e:?}"));
    claim_the_record(service, app);
    result
}

/// The release's installer writes `# HelixSR Scaler, installed by <who>` in its record, and the
/// detection of other tools' installs counts a record that does not name this project as
/// another tool's. The stand-in installer names HelixSR Desktop; the record is rewritten the way
/// a record of this project reads, so the game is not taken for a foreign install afterwards
/// (see the report: the real installer's text decides this in practice).
fn claim_the_record(service: &mut Service, app: u32) {
    let game = service.game(&id(app)).unwrap().clone();
    let exe_dir = game.layout.as_ref().unwrap().exe_dir.clone().unwrap();
    let path = exe_dir.join("HelixSR-Scaler.files");
    let text = fs::read_to_string(&path).unwrap();
    let claimed: Vec<String> = text
        .lines()
        .map(|line| {
            if line.starts_with("# HelixSR Scaler, installed by ") {
                "# HelixSR Scaler, installed by FG-Scaler Assistant".to_owned()
            } else {
                line.to_owned()
            }
        })
        .collect();
    fs::write(&path, claimed.join("\n") + "\n").unwrap();
    service.scan().unwrap();
}

fn config() -> HxFgConfig {
    HxFgConfig {
        multiplier: Some(4),
        dynamic: true,
        target_fps: Some(120),
        max_generated_frames: 4,
        scene_change: false,
        latency_pacing: false,
        pause_in_menu: true,
    }
}

fn default_config() -> HxFgConfig {
    HxFgConfig {
        multiplier: None,
        dynamic: false,
        target_fps: None,
        max_generated_frames: 5,
        scene_change: true,
        latency_pacing: true,
        pause_in_menu: false,
    }
}

// ---------------------------------------------------------------------------------------------
// The frame generation view
// ---------------------------------------------------------------------------------------------

#[test]
fn view_for_no_2_0_and_3_4_installs() {
    let Some(fx) = Fx::new() else { return };
    // No frame generation: a 3.3 release and nothing installed.
    let hx3 = fx.release("HelixSR-3.3.0", &hx33());
    let service = fx.service_with(&hx3);
    let none = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!(none.kind, HxFgKind::None);
    assert_eq!(none.state, HxFgState::Off);
    assert_eq!(none.block, Some(HxFgBlock::NoFolder));
    assert!(none.config.is_none() && none.settings.is_empty());
    assert_eq!((none.max_multiplier, none.dynamic_supported), (0, false));
    assert!(none.known_issue_keys.is_empty() && !none.unverified);
    assert!(none.combo_warning.is_none());

    // HelixSR 2.0: NVIDIA's frame generation, built by the setup; 2x only.
    let hx2 = make_helixsr_modern(
        &fx.dir.join("hx/HelixSR-2.0.0"),
        &HelixModern {
            fg: true,
            ..HelixModern::default()
        },
    );
    let mut service = fx.service_with(&hx2);
    let before = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!(before.kind, HxFgKind::Dlssg);
    assert_eq!(before.block, Some(HxFgBlock::NotInstalled));
    apply_scaler(&mut service, FG);
    let two = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!(two.kind, HxFgKind::Dlssg);
    assert_eq!(two.state, HxFgState::Off);
    assert_eq!(two.block, None);
    assert_eq!((two.max_multiplier, two.dynamic_supported), (2, false));
    assert!(two.config.is_none() && two.settings.is_empty() && !two.unverified);
    assert!(two.known_issue_keys.is_empty());
    assert_eq!(
        service.set_hx_frame_generation(&id(FG), true).unwrap(),
        None
    );
    assert_eq!(
        service.helixsr_frame_generation(&id(FG)).unwrap().state,
        HxFgState::On
    );
    let info = service.upscale_info(&id(FG)).unwrap();
    let fg = info.frame_generation.unwrap();
    assert_eq!((fg.kind, fg.on), (HxFgKind::Dlssg, true));
    assert!(!info.unverified);
    service.uninstall(&id(FG), false, &[]).unwrap();

    // HelixSR 3.4: its own frame generation, 2x - 6x, dynamic, unverified.
    let mut service = fx.service_with(&fx.release("HelixSR-3.4.1", &hx34()));
    let nothing_yet = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!(nothing_yet.kind, HxFgKind::Custom);
    assert_eq!(nothing_yet.block, Some(HxFgBlock::NotInstalled));
    assert!(nothing_yet.config.is_none());
    apply_scaler(&mut service, FG);
    let three4 = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!(three4.kind, HxFgKind::Custom);
    assert_eq!(three4.state, HxFgState::Off);
    assert_eq!(three4.block, None);
    assert_eq!((three4.max_multiplier, three4.dynamic_supported), (6, true));
    assert_eq!(three4.config, Some(default_config()));
    assert!(three4.unverified);
    assert_eq!(three4.known_issue_keys, HX_KNOWN_ISSUES);
    assert!(three4.combo_warning.is_none());
    // The settings: the frame generation entries of HX_SETTINGS the installed version reads.
    let ids: Vec<&str> = three4.settings.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "HelixSR.QuickFlow",
            "HelixSR.PauseFGInMenu",
            "DLSSG.OverrideInterpolationCount",
            "DLSSG.OverrideForceDMFG",
            "DLSSG.FramerateTargetDMFG",
            "DlssFrameGeneration.MaxGeneratedFrames",
            "DlssFrameGeneration.SceneChange",
            "DlssFrameGeneration.LatencyPacing",
        ]
    );
    let by_id = |id: &str| three4.settings.iter().find(|s| s.id == id).unwrap();
    let multiplier = by_id("DLSSG.OverrideInterpolationCount");
    assert_eq!(multiplier.kind, HxFgSettingKind::Range);
    assert_eq!((multiplier.min, multiplier.max), (Some(1), Some(5)));
    assert_eq!(multiplier.default, "auto");
    assert!(!multiplier.verified && multiplier.editable);
    assert_eq!(multiplier.label_key, "hx_fg.setting.multiplier.label");
    let scene = by_id("DlssFrameGeneration.SceneChange");
    assert_eq!(scene.kind, HxFgSettingKind::Choice);
    assert_eq!(scene.choices, ["on", "off"]);
    assert!(scene.verified);
    assert!(!by_id("HelixSR.QuickFlow").verified && !by_id("HelixSR.QuickFlow").editable);
    assert!(
        three4
            .settings
            .iter()
            .all(|s| s.label_key.starts_with("hx_fg.setting.") && s.label_key.ends_with(".label"))
    );
    // An older install (3.4.0) does not read PauseFGInMenu.
    let older = fg_settings_for(&[3, 4, 0]);
    assert!(older.iter().all(|s| s.id != "HelixSR.PauseFGInMenu"));
    // upscale_info carries the kind, the state and the unverified flag.
    let info = service.upscale_info(&id(FG)).unwrap();
    let fg = info.frame_generation.unwrap();
    assert_eq!((fg.kind, fg.on, fg.block), (HxFgKind::Custom, false, None));
    assert!(info.unverified);
    // The option flags say so too.
    let options = service.backend_options(&id(FG)).unwrap();
    let scaler = options
        .iter()
        .find(|o| o.id == BackendId::HelixSr(HxWay::Scaler))
        .unwrap();
    assert!(!scaler.verified);
    let status = service.helixsr_status();
    assert_eq!(status.frame_gen, HxFgKind::Custom);
    assert!(status.unverified && status.fg_built);
    // A game without Streamline's frame generation is told so.
    apply_scaler(&mut service, NO_FG);
    assert_eq!(
        service.helixsr_frame_generation(&id(NO_FG)).unwrap().block,
        Some(HxFgBlock::NoDlssFrameGen)
    );
    assert!(
        service
            .upscale_info(&id(NO_FG))
            .unwrap()
            .frame_generation
            .is_none()
    );
}

#[test]
fn a_3_3_folder_has_no_frame_generation_and_is_not_flagged() {
    let Some(fx) = Fx::new() else { return };
    let service = fx.service_with(&fx.release("HelixSR-3.3.0", &hx33()));
    let status = service.helixsr_status();
    assert_eq!(status.frame_gen, HxFgKind::None);
    assert!(!status.unverified);
    assert!(!service.hx_unverified(&[3, 3, 0]));
    assert!(service.hx_unverified(&[3, 4, 1]) && service.hx_unverified(&[3, 4, 0]));
    assert!(service.hx_unverified(&[3, 5, 0]));
    assert!(!service.hx_unverified(&[]));
}

// ---------------------------------------------------------------------------------------------
// Switching and configuring
// ---------------------------------------------------------------------------------------------

#[test]
fn switching_on_and_off_and_the_settings_round_trip_on_3_4() {
    let Some(fx) = Fx::new() else { return };
    let mut service = fx.installed_34();
    assert!(fx.fg_bin().join(FG_DLL).is_file());
    let untouched = fx.ini();
    assert!(untouched.contains("FGInput=auto"));

    assert_eq!(
        service.set_hx_frame_generation(&id(FG), true).unwrap(),
        None
    );
    let ini = fx.ini();
    assert!(ini.contains("FGInput=nvngxfg") && ini.contains("FGNvngxReplacement=HelixSR-FG"));
    let dto = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!(dto.state, HxFgState::On);
    let fg = service
        .upscale_info(&id(FG))
        .unwrap()
        .frame_generation
        .unwrap();
    assert_eq!((fg.kind, fg.on), (HxFgKind::Custom, true));

    // The settings are written and read back; the other lines stay as they are.
    let after = service
        .set_hx_frame_generation_config(&id(FG), &config())
        .unwrap();
    assert_eq!(after.config, Some(config()));
    assert_eq!(after.state, HxFgState::On);
    let ini = fx.ini();
    assert!(ini.contains("OverrideInterpolationCount=3"), "{ini}");
    assert!(ini.contains("OverrideForceDMFG=true") && ini.contains("FramerateTargetDMFG=120"));
    assert!(ini.contains("PauseFGInMenu=true") && ini.contains("QuickFlow=auto"));
    let fg_ini = fx.fg_ini();
    assert!(fg_ini.contains("MaxGeneratedFrames = 4"), "{fg_ini}");
    assert!(fg_ini.contains("SceneChange = off") && fg_ini.contains("LatencyPacing = off"));
    assert_eq!(
        service.helixsr_frame_generation(&id(FG)).unwrap().config,
        Some(config())
    );

    // Off keeps the settings; back to the defaults restores the defaults.
    service.set_hx_frame_generation(&id(FG), false).unwrap();
    let off = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!((off.state, off.config), (HxFgState::Off, Some(config())));
    assert!(fx.ini().contains("FGInput=auto"));
    let back = service
        .set_hx_frame_generation_config(&id(FG), &default_config())
        .unwrap();
    assert_eq!(back.config, Some(default_config()));
    assert!(fx.ini().contains("OverrideInterpolationCount=auto"));
}

#[test]
fn invalid_settings_are_typed_and_write_nothing() {
    let Some(fx) = Fx::new() else { return };
    let mut service = fx.installed_34();
    let before = (fx.ini(), fx.fg_ini());
    let cases = [
        (
            HxFgConfig {
                multiplier: Some(7),
                ..default_config()
            },
            HxFgConfigError::Multiplier { value: 7 },
        ),
        (
            HxFgConfig {
                multiplier: Some(1),
                ..default_config()
            },
            HxFgConfigError::Multiplier { value: 1 },
        ),
        (
            HxFgConfig {
                target_fps: Some(5),
                ..default_config()
            },
            HxFgConfigError::TargetFps { value: 5 },
        ),
        (
            HxFgConfig {
                target_fps: Some(601),
                ..default_config()
            },
            HxFgConfigError::TargetFps { value: 601 },
        ),
        (
            HxFgConfig {
                max_generated_frames: 0,
                ..default_config()
            },
            HxFgConfigError::MaxGeneratedFrames { value: 0 },
        ),
        (
            HxFgConfig {
                max_generated_frames: 6,
                ..default_config()
            },
            HxFgConfigError::MaxGeneratedFrames { value: 6 },
        ),
    ];
    for (config, error) in cases {
        assert_eq!(
            service
                .set_hx_frame_generation_config(&id(FG), &config)
                .unwrap_err(),
            ScalerError::FrameGenConfigInvalid { error }
        );
    }
    assert_eq!((fx.ini(), fx.fg_ini()), before);
    // The error is tagged, without prose.
    let json = serde_json::to_value(ScalerError::FrameGenConfigInvalid {
        error: HxFgConfigError::TargetFps { value: 5 },
    })
    .unwrap();
    assert_eq!(json["kind"], "frame_gen_config_invalid");
    assert_eq!(json["error"]["kind"], "target_fps");
    assert_eq!(json["error"]["value"], 5);
}

#[test]
fn files_missing_has_its_own_reason() {
    let Some(fx) = Fx::new() else { return };
    let mut service = fx.installed_34();
    fs::remove_file(fx.fg_bin().join(FG_DLL)).unwrap();
    let dto = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!(dto.block, Some(HxFgBlock::FilesMissing));
    assert_eq!(dto.state, HxFgState::Off);
    let refused = ScalerError::FrameGenerationUnavailable {
        block: HxFgBlock::FilesMissing,
    };
    assert_eq!(
        service.set_hx_frame_generation(&id(FG), true).unwrap_err(),
        refused
    );
    assert_eq!(
        service
            .set_hx_frame_generation_config(&id(FG), &config())
            .unwrap_err(),
        refused
    );
    // Off is always possible.
    service.set_hx_frame_generation(&id(FG), false).unwrap();
    let info = service.upscale_info(&id(FG)).unwrap();
    assert_eq!(
        info.frame_generation.map(|f| f.block),
        Some(Some(HxFgBlock::FilesMissing))
    );
}

#[test]
fn an_install_from_a_release_without_the_files_must_be_updated() {
    let Some(fx) = Fx::new() else { return };
    // HelixSR Scaler installed from 3.3 (no frame generation files); the folder is 3.4 now.
    let old = fx.release("HelixSR-3.3.0", &hx33());
    let mut service = fx.service_with(&old);
    apply_scaler(&mut service, FG);
    let new = fx.release("HelixSR-3.4.1", &hx34());
    service.set_helixsr_folder(&new).unwrap();
    let dto = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!(dto.kind, HxFgKind::Custom);
    assert_eq!(dto.block, Some(HxFgBlock::FilesMissing));
    assert_eq!(
        service.set_hx_frame_generation(&id(FG), true).unwrap_err(),
        ScalerError::FrameGenerationUnavailable {
            block: HxFgBlock::FilesMissing
        }
    );
    // The update brings the files.
    apply_scaler(&mut service, FG);
    assert_eq!(
        service.helixsr_frame_generation(&id(FG)).unwrap().block,
        None
    );
}

#[test]
fn a_game_without_dlss_frame_generation_cannot_switch_it_on() {
    let Some(fx) = Fx::new() else { return };
    let folder = fx.release("HelixSR-3.4.1", &hx34());
    let mut service = fx.service_with(&folder);
    apply_scaler(&mut service, NO_FG);
    assert_eq!(
        service
            .set_hx_frame_generation(&id(NO_FG), true)
            .unwrap_err(),
        ScalerError::FrameGenerationUnavailable {
            block: HxFgBlock::NoDlssFrameGen
        }
    );
    // Settings can be prepared before.
    let dto = service
        .set_hx_frame_generation_config(&id(NO_FG), &config())
        .unwrap();
    assert_eq!(dto.config, Some(config()));
}

// ---------------------------------------------------------------------------------------------
// MAKO's frame generation beside HelixSR's
// ---------------------------------------------------------------------------------------------

#[test]
fn mako_beside_helixsr_frame_generation_warns_in_both_orders_and_never_blocks() {
    let Some(fx) = Fx::new() else { return };
    fx.mako();
    let mut service = fx.installed_34();
    let hx = BackendId::HelixSr(HxWay::Scaler);
    let warning = Some(ComboWarning::TwoFrameGenerators);
    let option = |service: &Service, backend: BackendId| {
        service
            .backend_options(&id(FG))
            .unwrap()
            .into_iter()
            .find(|o| o.id == backend)
            .unwrap()
    };

    // Order 1: HelixSR's frame generation first, then MAKO.
    assert_eq!(
        service.set_hx_frame_generation(&id(FG), true).unwrap(),
        None
    );
    assert_eq!(option(&service, hx).combo_warning, None);
    let enabled = service.mako_enable(&id(FG)).unwrap();
    assert_eq!(enabled.combo_warning, warning);
    // Both are on now: the options, the plan of the update and the view say so.
    assert_eq!(option(&service, hx).combo_warning, warning);
    assert_eq!(option(&service, BackendId::Mako).combo_warning, warning);
    assert_eq!(service.plan(&id(FG), hx).unwrap().combo_warning, warning);
    assert_eq!(
        service
            .helixsr_frame_generation(&id(FG))
            .unwrap()
            .combo_warning,
        warning
    );
    // Another upscaler does not keep HelixSR's frame generation: no warning.
    assert_eq!(
        service
            .plan(&id(FG), BackendId::parse("fsr3").unwrap())
            .unwrap()
            .combo_warning,
        None
    );

    // Order 2: MAKO first, then HelixSR's frame generation.
    service.mako_disable(&id(FG), false).unwrap();
    service.set_hx_frame_generation(&id(FG), false).unwrap();
    assert_eq!(option(&service, hx).combo_warning, None);
    assert_eq!(service.mako_enable(&id(FG)).unwrap().combo_warning, None);
    assert_eq!(
        service.set_hx_frame_generation(&id(FG), true).unwrap(),
        warning
    );
    assert_eq!(option(&service, hx).combo_warning, warning);
    // Neither call was blocked: both are on.
    assert_eq!(
        service.helixsr_frame_generation(&id(FG)).unwrap().state,
        HxFgState::On
    );
    assert!(service.launch_view(&id(FG)).unwrap().has_mako_wrapper);
    // Switching HelixSR's frame generation off takes the warning away.
    service.set_hx_frame_generation(&id(FG), false).unwrap();
    assert_eq!(option(&service, hx).combo_warning, None);
    assert_eq!(option(&service, BackendId::Mako).combo_warning, None);
}

// ---------------------------------------------------------------------------------------------
// Updates
// ---------------------------------------------------------------------------------------------

/// A 3.3 install wired the way 3.3 wired its frame generation.
fn wire_older_provider(fx: &Fx, provider: &str) {
    let path = fx.fg_bin().join("OptiScaler.ini");
    let text = fs::read_to_string(&path).unwrap();
    let wired = fgsa_scaler::ini::set_value(&text, "FrameGen", "FGInput", "nvngxfg").unwrap();
    let wired =
        fgsa_scaler::ini::set_value(&wired, "FrameGen", "FGNvngxReplacement", provider).unwrap();
    fs::write(path, wired).unwrap();
}

#[test]
fn an_update_from_3_3_keeps_frame_generation_on() {
    let Some(fx) = Fx::new() else { return };
    let old = fx.release("HelixSR-3.3.0", &hx33());
    let mut service = fx.service_with(&old);
    apply_scaler(&mut service, FG);
    wire_older_provider(&fx, "HelixFG");
    let new = fx.release("HelixSR-3.4.1", &hx34());
    service.set_helixsr_folder(&new).unwrap();
    let result = apply_scaler(&mut service, FG);
    // The installer clears the old provider; the update puts the choice back for 3.4.
    assert_eq!(result.frame_generation, Some(HxFgCarryOver::Kept));
    let ini = fx.ini();
    assert!(ini.contains("FGInput=nvngxfg") && ini.contains("FGNvngxReplacement=HelixSR-FG"));
    let dto = service.helixsr_frame_generation(&id(FG)).unwrap();
    assert_eq!((dto.state, dto.block), (HxFgState::On, None));
    assert!(service.upscale_info(&id(FG)).unwrap().unverified);
}

#[test]
fn an_update_that_cannot_keep_frame_generation_on_says_so() {
    let Some(fx) = Fx::new() else { return };
    let old = fx.release("HelixSR-3.3.0", &hx33());
    let mut service = fx.service_with(&old);
    apply_scaler(&mut service, NO_FG);
    wire_older_provider_in(&fx.bin("DlssGame"), "HelixFG");
    service
        .set_helixsr_folder(&fx.release("HelixSR-3.4.1", &hx34()))
        .unwrap();
    let result = apply_scaler(&mut service, NO_FG);
    // The game has no Streamline frame generation: it was on, the update turned it off, and it
    // cannot be switched on again here.
    assert_eq!(
        result.frame_generation,
        Some(HxFgCarryOver::NotReapplied {
            block: HxFgBlock::NoDlssFrameGen
        })
    );
    assert_eq!(
        service.helixsr_frame_generation(&id(NO_FG)).unwrap().state,
        HxFgState::Off
    );
    // A first install says nothing about carrying frame generation over.
    service.uninstall(&id(NO_FG), false, &[]).unwrap();
    assert_eq!(apply_scaler(&mut service, NO_FG).frame_generation, None);
}

#[test]
fn an_update_that_turned_it_off_is_reapplied_when_the_game_qualifies_by_then() {
    let Some(fx) = Fx::new() else { return };
    let old = fx.release("HelixSR-3.3.0", &hx33());
    let mut service = fx.service_with(&old);
    apply_scaler(&mut service, NO_FG);
    wire_older_provider_in(&fx.bin("DlssGame"), "HelixFG");
    // The game had no Streamline frame generation when the update was planned (so the installer
    // is not asked to keep it on, and clears the old provider); a stand-in installer that puts
    // `sl.dlss_g.dll` in the game while it runs makes the game qualify afterwards.
    let new = fx.release("HelixSR-3.4.1", &hx34());
    let script = new.join("setup/helixsr_bridge.py");
    let original = fs::read_to_string(&script).unwrap();
    fs::write(
        &script,
        format!(
            "import atexit, os, sys\nfrom pathlib import Path\n\
             def _post():\n    if sys.argv[2] == 'install':\n\
             \x20       game = dict(zip(sys.argv[3::2], sys.argv[4::2]))['--game']\n\
             \x20       for d, _, files in os.walk(game):\n\
             \x20           if any(n.endswith('.exe') for n in files):\n\
             \x20               (Path(d) / 'sl.dlss_g.dll').write_bytes(b'MZ Streamline DLSS-G'); break\n\
             atexit.register(_post)\n{original}"
        ),
    )
    .unwrap();
    service.set_helixsr_folder(&new).unwrap();
    let result = apply_scaler(&mut service, NO_FG);
    assert_eq!(result.frame_generation, Some(HxFgCarryOver::Reapplied));
    let ini = fs::read_to_string(fx.bin("DlssGame").join("OptiScaler.ini")).unwrap();
    assert!(ini.contains("FGInput=nvngxfg") && ini.contains("FGNvngxReplacement=HelixSR-FG"));
    let dto = service.helixsr_frame_generation(&id(NO_FG)).unwrap();
    assert_eq!((dto.state, dto.block), (HxFgState::On, None));
}

fn wire_older_provider_in(bin: &Path, provider: &str) {
    let path = bin.join("OptiScaler.ini");
    let text = fs::read_to_string(&path).unwrap();
    let wired = fgsa_scaler::ini::set_value(&text, "FrameGen", "FGInput", "nvngxfg").unwrap();
    let wired =
        fgsa_scaler::ini::set_value(&wired, "FrameGen", "FGNvngxReplacement", provider).unwrap();
    fs::write(path, wired).unwrap();
}

// ---------------------------------------------------------------------------------------------
// What a build downloads
// ---------------------------------------------------------------------------------------------

#[test]
fn a_3_4_build_downloads_nvidias_dlss_dll_and_the_compiler_only() {
    let Some(fx) = Fx::new() else { return };
    // 3.4: no frame generation build, no HLX FSR 4 builder, no AMD download.
    let folder = fx.release(
        "HelixSR-3.4.1",
        &HelixNgx {
            built: false,
            ..hx34()
        },
    );
    let downloads = helixsr_build_downloads(&folder, false, false);
    assert!(downloads.nvidia_dlss && downloads.dxc_2607);
    assert!(
        !downloads.nvidia_frame_generation
            && !downloads.dxc_2609
            && !downloads.amd_driver
            && !downloads.dxc_2609_linux_vulkan
    );
    // Options the release cannot build (no Vulkan builder in it) add nothing.
    assert_eq!(helixsr_build_downloads(&folder, true, true), downloads);
    // An older release that builds HLX FSR 4 downloads the AMD package and the second
    // compiler too.
    let old = fx.release(
        "HelixSR-3.0.0",
        &HelixNgx {
            version: "3.0.0".into(),
            built: false,
            ..HelixNgx::default()
        },
    );
    let old = helixsr_build_downloads(&old, false, false);
    assert!(old.amd_driver && old.dxc_2609 && !old.nvidia_frame_generation);

    // The options say what the build downloads for the folder in use.
    let service = fx.service_with(&folder);
    let options = service.backend_options(&id(FG)).unwrap();
    let scaler = options
        .iter()
        .find(|o| o.id == BackendId::HelixSr(HxWay::Scaler))
        .unwrap();
    assert_eq!(
        scaler.availability.block(),
        Some(&BackendBlock::NeedsHelixSrBuild)
    );
    assert!(scaler.needs_helixsr_build);
    let listed = scaler.helixsr_downloads.unwrap();
    assert!(listed.nvidia_dlss && listed.dxc_2607 && !listed.amd_driver);
    assert_eq!(
        service.helixsr_status().downloads,
        Some(fgsa_service::scaler_ops::HxDownloads {
            nvidia_dlss: true,
            dxc_2607: true,
            ..Default::default()
        })
    );
    // A built folder needs no build and lists nothing.
    let built = fx.service_with(&fx.release("HelixSR-3.4.2", &hx34()));
    let option = built
        .backend_options(&id(FG))
        .unwrap()
        .into_iter()
        .find(|o| o.id == BackendId::HelixSr(HxWay::Scaler))
        .unwrap();
    assert!(!option.needs_helixsr_build && option.helixsr_downloads.is_none());
}

#[test]
fn the_consent_answer_needs_no_list() {
    // An answer from a client is `{ "kind": "third_party_downloads" }`.
    let answer: Confirmation = serde_json::from_str(r#"{"kind":"third_party_downloads"}"#).unwrap();
    assert_eq!(
        answer,
        Confirmation::ThirdPartyDownloads { downloads: None }
    );
    assert!(
        Confirmation::ThirdPartyDownloads {
            downloads: Some(helixsr_build_downloads(Path::new("/nope"), false, false))
        }
        .satisfied_by(&[answer])
    );
    let asked = serde_json::to_value(Confirmation::ThirdPartyDownloads {
        downloads: Some(Default::default()),
    })
    .unwrap();
    assert_eq!(asked["downloads"]["nvidia_dlss"], false);
}

#[test]
fn the_consent_for_a_3_4_build_lists_what_it_downloads() {
    let Some(fx) = Fx::new() else { return };
    // A HelixSR 3.4.1 release as the GitHub list and the downloader serve it.
    let release = fx.release(
        "HelixSR-3.4.1",
        &HelixNgx {
            built: false,
            ..hx34()
        },
    );
    write(
        release.join("setup/helixsr_setup.py"),
        "# stand-in for HelixSR's setup\n",
    );
    let zip = zip_of_folder(&release, "HelixSR-3.4.1");
    let zip_path = fx.dir.join("HelixSR-3.4.1.zip");
    fs::write(&zip_path, &zip).unwrap();
    let sha = fgsa_core::fsx::sha256_file(&zip_path).unwrap();
    let listing = serde_json::json!([{
        "tag_name": "v3.4.1", "draft": false, "prerelease": false,
        "assets": [{
            "name": "HelixSR-3.4.1.zip",
            "digest": format!("sha256:{sha}"),
            "size": zip.len(),
            "browser_download_url": "https://example.invalid/HelixSR-3.4.1.zip",
        }],
    }])
    .to_string();
    let mut backends = fx.backends();
    backends.fetcher = Arc::new(move |_: &str| Ok(listing.clone()));
    let body = zip.clone();
    backends.opener = Arc::new(move |_: &str| -> Result<Box<dyn Read>, FetchError> {
        Ok(Box::new(std::io::Cursor::new(body.clone())))
    });
    let mut service = Service::open(fx.env.clone()).unwrap();
    service.set_scaler_backends(backends);
    let status = service.helixsr_status();
    assert_eq!(status.releases.len(), 1);
    // The manifest marks 3.4.x unverified: the release list carries that.
    assert!(status.releases[0].unverified);

    let next = match service.build_helixsr(&Default::default(), &[], &mut |_| {}) {
        Err(ScalerError::NeedsConfirmation { next }) => next,
        other => panic!("{other:?}"),
    };
    let Confirmation::ThirdPartyDownloads {
        downloads: Some(downloads),
    } = next
    else {
        panic!("{next:?}")
    };
    // NVIDIA's DLSS DLL and the compiler; nothing for frame generation, nothing from AMD.
    assert!(downloads.nvidia_dlss && downloads.dxc_2607);
    assert!(!downloads.nvidia_frame_generation && !downloads.amd_driver && !downloads.dxc_2609);
    // The release stays for the next call.
    assert!(
        service
            .data_dir()
            .join("helixsr/HelixSR-3.4.1/setup/helixsr_setup.py")
            .is_file()
    );
}

// ---------------------------------------------------------------------------------------------
// A zip of a folder (stored entries)
// ---------------------------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn files_below(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
    let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        if entry.file_type().unwrap().is_dir() {
            files_below(&entry.path(), &name, out);
        } else {
            out.push((name, fs::read(entry.path()).unwrap()));
        }
    }
}

/// The folder as a zip with `top` as its only top-level folder.
fn zip_of_folder(folder: &Path, top: &str) -> Vec<u8> {
    let mut files = Vec::new();
    files_below(folder, top, &mut files);
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in &files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let (size, len) = (data.len() as u32, name.len() as u16);
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&((3u16 << 8) | 20).to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&[0; 8]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&[0; 8]);
        central.extend_from_slice(&((0o100000u32 | 0o644) << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let start = out.len() as u32;
    let count = files.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
