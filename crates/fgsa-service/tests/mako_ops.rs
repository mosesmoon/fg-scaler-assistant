#![allow(clippy::unwrap_used)]
//! The MAKO operations of the service: status, Renderer refusals, enable / disable / import,
//! path sync, per-game settings, the live state of running games and starting games. Ports the
//! install / uninstall / sync / settings cases of MAKO Assistant's `test_core.py`,
//! `test_mako46.py` and `test_mako50.py`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fgsa_core::fsx::sha256_file;
use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_mako::config::{GameKey, MakoConfig, PowerSet as ConfPowerSet};
use fgsa_mako::install::{CommandSpec, MakoInstallError};
use fgsa_mako::inventory::{self, Group, INVENTORY};
use fgsa_mako::runtime::RuntimeSummary;
use fgsa_mako::settings::{self, PowerSet, SettingError, SettingValue, Values};
use fgsa_mako::update::UpdateError;
use fgsa_service::dto::FgSlot;
use fgsa_service::games::{GameId, LaunchKind};
use fgsa_service::launch_apply::{ApplyOutcome, ApplyRoute, LaunchError, SystemActions};
use fgsa_service::mako_ops::{
    MakoBackends, MakoConfigState, MakoError, MakoFgShaderStart, MakoFgShaderState, MakoGeneration,
    MakoInstallKind, MakoPolicy, MakoUpdate, MakoWarning,
};
use fgsa_service::{Service, ServiceEnv};
use fgsa_steam::cef::CefError;
use fgsa_steam::client::ClientError;
use fgsa_testkit::launchers::{
    FakeHeroic, FakeLutris, HeroicGame, HeroicStore, LutrisGame, LutrisLayout, heroic_native_root,
};
use fgsa_testkit::steam::{AppInfoEntry, FakeSteam, GameSpec, Shortcut};
use fgsa_testkit::{TestDir, mkdir, write};
use fgsa_updater::fetch::FetchError;
use fgsa_updater::manifest::{ArchiveKind, Asset, ComponentEntry};

const USER: u32 = 42;
const WITCHER: u32 = 292030;
const BASIC_CONF: &str = "version = 2\n\n[global]\nallow_fp16 = true\n\n[[profile]]\nname = \"mako\"\nmultiplier = 2\nflow_scale = 0.75\n";
const POWER_CONF: &str = "version = 2\ncurrent_profile = \"mako\"\n\n[global]\nallow_fp16 = true\n\n\
    [[profile]]\nname = \"mako\"\nmultiplier = 2\nadaptive = true\ntarget_fps = 90\nflow_scale = 0.75\n\n\
    [profile.handheld]\ntarget_fps = 60\ngpu = \"\"\n\n\
    [profile.docked]\ntarget_fps = 144\ngpu_headroom_percent = 10\ngpu = \"\"\n";

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

struct Fx {
    _dir: TestDir,
    env: ServiceEnv,
    validations: Arc<Mutex<Vec<Vec<String>>>>,
    reject: Arc<AtomicBool>,
    downloads: Arc<AtomicUsize>,
}

impl Fx {
    fn new() -> Self {
        let dir = TestDir::new();
        let env = ServiceEnv::under(dir.path());
        mkdir(&env.home);
        Self {
            _dir: dir,
            env,
            validations: Arc::default(),
            reject: Arc::default(),
            downloads: Arc::default(),
        }
    }

    fn home(&self) -> &Path {
        &self.env.home
    }

    fn steam_root(&self) -> PathBuf {
        self.home().join(".local/share/Steam")
    }

    fn mako_dir(&self) -> PathBuf {
        self.home().join(".config/mako-render")
    }

    fn conf(&self) -> PathBuf {
        self.mako_dir().join("conf.toml")
    }

    fn launcher(&self) -> PathBuf {
        self.home().join(".local/bin/mako-launch")
    }

    fn localconfig(&self) -> PathBuf {
        self.steam_root()
            .join(format!("userdata/{USER}/config/localconfig.vdf"))
    }

    fn game_dir(&self) -> PathBuf {
        self.steam_root().join("steamapps/common/Witcher")
    }

    fn executable(&self, path: &Path) {
        write(path, "#!/bin/sh\n");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// MAKO installed: `mako-launch` and `mako-cli` in `~/.local/bin`, `conf.toml` as given.
    fn mako(&self, conf: &str) {
        self.executable(&self.launcher());
        self.executable(&self.home().join(".local/bin/mako-cli"));
        write(self.conf(), conf);
    }

    /// The Python tests' Witcher: a launcher exe and a large game exe, `FOO=1 %command%`.
    fn witcher(&self) {
        let mut steam = FakeSteam::new(self.steam_root());
        steam.add_game(
            GameSpec::new(WITCHER, "Witcher")
                .exe("bin/x64_dx12/witcher3.exe")
                .padding(9_000_000)
                .file("redprelauncher.exe", b"MZ".to_vec()),
        );
        steam.appinfo(
            AppInfoEntry::new(WITCHER, "The Witcher 3", "Game")
                .install_dir("Witcher")
                .launch("redprelauncher.exe", Some("windows")),
        );
        steam.launch_option(USER, WITCHER, "FOO=1 %command%");
        steam.build();
    }

    fn heroic(&self, games: Vec<HeroicGame>) {
        let mut fake = FakeHeroic::new(heroic_native_root(self.home()));
        for game in games {
            fake.add_game(game);
        }
        fake.build();
    }

    fn heroic_game(&self, app: &str) -> HeroicGame {
        HeroicGame::new(
            HeroicStore::Epic,
            app,
            &format!("Heroic {app}"),
            &self.home().join("Games/Heroic").join(app),
        )
        .exe("bin/game.exe")
    }

    fn lutris(&self, games: Vec<LutrisGame>) {
        let mut fake = FakeLutris::native(self.home(), LutrisLayout::ConfigDir);
        for game in games {
            fake.add_game(game);
        }
        fake.build();
    }

    fn backends(&self) -> MakoBackends {
        let validations = self.validations.clone();
        let reject = self.reject.clone();
        let downloads = self.downloads.clone();
        MakoBackends {
            installer: Arc::new(|_: &CommandSpec| {
                Ok(CommandOutput {
                    code: Some(1),
                    stdout: String::new(),
                    stderr: "no such package".into(),
                })
            }),
            validator: Arc::new(move |argv: &[String]| -> Result<CommandOutput, HostError> {
                validations.lock().unwrap().push(argv.to_vec());
                let failed = reject.load(Ordering::SeqCst);
                Ok(CommandOutput {
                    code: Some(i32::from(failed)),
                    stdout: String::new(),
                    stderr: if failed {
                        "unsupported".into()
                    } else {
                        String::new()
                    },
                })
            }),
            opener: Arc::new(move |_: &str| -> Result<Box<dyn Read>, FetchError> {
                downloads.fetch_add(1, Ordering::SeqCst);
                Err(FetchError::Http("offline".into()))
            }),
        }
    }

    fn service(&self) -> (Service, Arc<Fake>) {
        let fake = Arc::new(Fake::default());
        let mut service = Service::open(self.env.clone()).unwrap();
        service.set_actions(fake.clone());
        service.set_mako_backends(self.backends());
        service.scan().unwrap();
        (service, fake)
    }

    fn steam_process(&self) {
        let dir = self.env.proc_root.join("100");
        write(dir.join("comm"), "steam\n");
        symlink(
            "/home/u/.local/share/Steam/ubuntu12_32/steam",
            dir.join("exe"),
        )
        .unwrap();
    }

    fn validation_count(&self) -> usize {
        self.validations.lock().unwrap().len()
    }
}

#[derive(Default)]
struct Fake {
    inner: Mutex<FakeInner>,
}

#[derive(Default)]
struct FakeInner {
    cef: bool,
    options: BTreeMap<u32, String>,
    reject_set: bool,
    spawn_fails: bool,
    calls: Vec<String>,
}

impl Fake {
    fn with_cef(&self, options: &[(u32, &str)]) {
        let mut inner = self.inner.lock().unwrap();
        inner.cef = true;
        inner.options = options.iter().map(|(a, o)| (*a, o.to_string())).collect();
    }

    fn reject_set(&self) {
        self.inner.lock().unwrap().reject_set = true;
    }

    fn fail_spawn(&self) {
        self.inner.lock().unwrap().spawn_fails = true;
    }

    fn calls(&self) -> Vec<String> {
        self.inner.lock().unwrap().calls.clone()
    }
}

impl SystemActions for Fake {
    fn cef_available(&self) -> bool {
        self.inner.lock().unwrap().cef
    }

    fn cef_get_launch_options(&self, ids: &[u32]) -> Result<BTreeMap<u32, String>, CefError> {
        let inner = self.inner.lock().unwrap();
        Ok(ids
            .iter()
            .filter_map(|id| inner.options.get(id).map(|o| (*id, o.clone())))
            .collect())
    }

    fn cef_set_launch_options(&self, app_id: u32, options: &str) -> Result<(), CefError> {
        let mut inner = self.inner.lock().unwrap();
        if inner.reject_set {
            return Err(CefError::Mismatch { app_id });
        }
        inner.options.insert(app_id, options.to_owned());
        Ok(())
    }

    fn shutdown_steam(&self) -> Result<bool, ClientError> {
        Ok(false)
    }

    fn start_steam(&self) -> Result<(), ClientError> {
        Ok(())
    }

    fn launch_steam_game(&self, game_id: u64) -> Result<(), ClientError> {
        self.inner
            .lock()
            .unwrap()
            .calls
            .push(format!("steam {game_id}"));
        Ok(())
    }

    fn spawn(&self, argv: &[String]) -> Result<(), HostError> {
        let mut inner = self.inner.lock().unwrap();
        if inner.spawn_fails {
            return Err(HostError::Timeout);
        }
        inner.calls.push(format!("spawn {}", argv.join(" ")));
        Ok(())
    }

    fn recent_launch_options(&self) -> BTreeMap<u32, String> {
        self.inner.lock().unwrap().options.clone()
    }
}

fn gid(text: &str) -> GameId {
    GameId::parse(text).unwrap()
}

fn witcher() -> GameId {
    GameId::steam(WITCHER)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn options(service: &Service, id: &GameId) -> String {
    service.launch_view(id).unwrap().raw.unwrap()
}

fn config(fx: &Fx) -> MakoConfig {
    MakoConfig::open(fx.mako_dir()).unwrap()
}

fn profile_names(fx: &Fx) -> Vec<String> {
    config(fx).profiles().into_iter().map(|p| p.name).collect()
}

fn processes_of(fx: &Fx, name: &str) -> Vec<String> {
    config(fx)
        .profiles()
        .into_iter()
        .find(|p| p.name == name)
        .unwrap()
        .processes
}

fn metadata(fx: &Fx) -> serde_json::Value {
    serde_json::from_str(&read(&fx.mako_dir().join("profile-metadata.json"))).unwrap()
}

fn values(items: &[(&str, SettingValue)]) -> Values {
    items
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

/// Everything the MAKO files and the launch settings hold, to prove a refusal changed nothing.
fn files(fx: &Fx) -> (Option<String>, Option<String>, String) {
    let text = |p: PathBuf| fs::read_to_string(p).ok();
    (
        text(fx.conf()),
        text(fx.mako_dir().join("profile-metadata.json")),
        text(fx.localconfig()).unwrap_or_default(),
    )
}

// ---------------------------------------------------------------------------------------------
// Enable and disable (install_and_uninstall)
// ---------------------------------------------------------------------------------------------

#[test]
fn enable_and_disable_a_steam_game() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let id = witcher();
    assert_eq!(service.game_dto(&id).unwrap().frame_generation, FgSlot::Off);

    let report = service.mako_enable(&id).unwrap();
    assert_eq!(report.launch.outcome, ApplyOutcome::Added);
    assert_eq!(report.launch.route, Some(ApplyRoute::File));
    assert!(report.profile_created);
    assert_eq!(report.processes, ["witcher3.exe"]);
    assert!(report.executables[0].ends_with("bin/x64_dx12/witcher3.exe"));
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    // The launcher MAKO's installer put in ~/.local/bin is spelled like MAKO's own UI does.
    assert_eq!(
        options(&service, &id),
        "FOO=1 ~/.local/bin/mako-launch %command%"
    );
    let profile = report.profile.clone().unwrap();
    let meta = metadata(&fx);
    assert_eq!(meta["profiles"][&profile]["steam_app_id"], "292030");
    assert_eq!(meta["profiles"][&profile]["kind"], "game");
    // The new profile is a copy of the default profile.
    let conf = config(&fx);
    assert_eq!(
        conf.get_value(&profile, ConfPowerSet::Base, "multiplier")
            .unwrap()
            .as_integer(),
        Some(2)
    );
    // The configuration was validated with mako-cli.
    let validations = fx.validations.lock().unwrap().clone();
    assert_eq!(validations.len(), 1);
    assert_eq!(validations[0][1..3], ["validate", "-c"]);
    assert!(validations[0][0].ends_with(".local/bin/mako-cli"));

    let card = service.game_dto(&id).unwrap();
    assert!(card.mako_managed);
    assert!(matches!(card.frame_generation, FgSlot::Mako { profile: ref p, .. } if *p == profile));
    let managed = service.state().record(&id).unwrap().mako.clone().unwrap();
    assert_eq!(managed.profile.as_deref(), Some(profile.as_str()));
    assert_eq!(managed.executables, report.executables);

    // Disable keeps the profile and the management.
    let report = service.mako_disable(&id, false).unwrap();
    assert_eq!(report.launch[0].outcome, ApplyOutcome::Restored);
    assert_eq!(report.profile_removed, None);
    assert_eq!(options(&service, &id), "FOO=1 %command%");
    assert!(profile_names(&fx).contains(&profile));
    let card = service.game_dto(&id).unwrap();
    assert_eq!(
        card.frame_generation,
        FgSlot::ProfileOnly {
            profile: profile.clone()
        }
    );
    assert!(card.mako_managed);

    // Enabling again reuses the profile.
    let again = service.mako_enable(&id).unwrap();
    assert!(!again.profile_created);
    assert_eq!(again.profile.as_deref(), Some(profile.as_str()));
    assert_eq!(profile_names(&fx).len(), 2);

    // Disable and remove the profile.
    let report = service.mako_disable(&id, true).unwrap();
    assert_eq!(report.profile_removed.as_deref(), Some(profile.as_str()));
    assert_eq!(profile_names(&fx), ["mako"]);
    assert_eq!(options(&service, &id), "FOO=1 %command%");
    let card = service.game_dto(&id).unwrap();
    assert_eq!(card.frame_generation, FgSlot::Off);
    assert!(!card.mako_managed);
    assert!(service.state().games.is_empty());
}

#[test]
fn the_wrapper_is_spelled_like_the_launcher_was_found() {
    for (dir, expected) in [
        ("usr/bin", "{dir}/mako-launch"),
        ("opt/My Games", "\"{dir}/mako-launch\""),
    ] {
        let mut fx = Fx::new();
        fx.witcher();
        fx.mako(BASIC_CONF);
        // A package puts it on PATH, not in ~/.local/bin.
        fs::remove_file(fx.launcher()).unwrap();
        let path_dir = fx.home().join(dir);
        fx.executable(&path_dir.join("mako-launch"));
        fx.env
            .host
            .vars
            .insert("PATH".into(), path_dir.to_string_lossy().into_owned());
        let (mut service, _) = fx.service();
        service.mako_enable(&witcher()).unwrap();
        let spelled = expected.replace("{dir}", &path_dir.to_string_lossy());
        assert_eq!(
            options(&service, &witcher()),
            format!("FOO=1 {spelled} %command%")
        );
        service.mako_disable(&witcher(), false).unwrap();
        assert_eq!(options(&service, &witcher()), "FOO=1 %command%");
    }
}

#[test]
fn enable_without_an_executable_sets_the_wrapper_but_makes_no_profile() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(GameSpec::new(5, "Tiny").exe("t.exe"));
    steam.launch_option(USER, 5, "%command%");
    steam.build();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let conf_before = read(&fx.conf());
    let report = service.mako_enable(&GameId::steam(5)).unwrap();
    assert_eq!(report.profile, None);
    assert_eq!(report.warnings, [MakoWarning::NoExecutable]);
    assert_eq!(read(&fx.conf()), conf_before);
    assert_eq!(fx.validation_count(), 0);
    assert!(options(&service, &GameId::steam(5)).contains("mako-launch"));
    let managed = service
        .state()
        .record(&GameId::steam(5))
        .unwrap()
        .mako
        .clone()
        .unwrap();
    assert_eq!(managed.profile, None);
}

#[test]
fn a_new_profile_follows_the_template_when_the_default_profile_is_missing() {
    let fx = Fx::new();
    fx.witcher();
    // Written by MAKO's own UI: no profile named `mako`.
    fx.mako(
        "version = 2\ncurrent_profile = \"Deck\"\n\n[[profile]]\nname = \"Other\"\nmultiplier = 3\n\n\
         [[profile]]\nname = \"Deck\"\nmultiplier = 4\n",
    );
    let (mut service, _) = fx.service();
    let report = service.mako_enable(&witcher()).unwrap();
    let profile = report.profile.unwrap();
    assert_eq!(
        config(&fx)
            .get_value(&profile, ConfPowerSet::Base, "multiplier")
            .unwrap()
            .as_integer(),
        Some(4)
    );
}

#[test]
fn enable_hands_executables_over_from_the_default_profile() {
    let fx = Fx::new();
    fx.witcher();
    // The default profile already claims the game's executable (set in MAKO's UI).
    fx.mako(&BASIC_CONF.replace(
        "name = \"mako\"\n",
        "name = \"mako\"\nactive_in = [\"witcher3.exe\", \"other.exe\"]\n",
    ));
    let (mut service, _) = fx.service();
    let report = service.mako_enable(&witcher()).unwrap();
    let profile = report.profile.clone().unwrap();
    assert_eq!(processes_of(&fx, "mako"), ["other.exe"]);
    assert_eq!(
        report.warnings,
        [MakoWarning::ReleasedFromDefault {
            processes: vec!["witcher3.exe".into()],
            default_profile: "mako".into(),
            profile,
        }]
    );
    assert_eq!(report.processes, ["witcher3.exe"]);
}

#[test]
fn enable_warns_when_another_games_profile_matches() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let mut other = config(&fx);
    other
        .upsert_game(
            &GameKey::Steam(999),
            "Other Game",
            &["witcher3.exe".to_string()],
            None,
        )
        .unwrap();
    other.save().unwrap();
    let (mut service, _) = fx.service();
    let report = service.mako_enable(&witcher()).unwrap();
    assert!(
        report
            .warnings
            .contains(&MakoWarning::SharedWithOtherProfile {
                profile: "Other-Game".into(),
                processes: vec!["witcher3.exe".into()],
            })
    );
    // The other game's profile is left alone.
    let config = config(&fx);
    assert_eq!(
        config
            .profile_for_game(&GameKey::Steam(999))
            .unwrap()
            .processes,
        ["witcher3.exe"]
    );
}

// ---------------------------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------------------------

#[test]
fn enable_refuses_without_mako_launch_and_changes_nothing() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    fs::remove_file(fx.launcher()).unwrap();
    let (mut service, _) = fx.service();
    let before = files(&fx);
    let err = service.mako_enable(&witcher()).unwrap_err();
    assert!(matches!(err, MakoError::LauncherMissing { ref path } if *path == fx.launcher()));
    assert_eq!(files(&fx), before);
    assert!(service.state().games.is_empty());
    assert_eq!(fx.validation_count(), 0);
}

#[test]
fn enable_refuses_without_the_mako_configuration_and_changes_nothing() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    fs::remove_file(fx.conf()).unwrap(); // MAKO is installed but its UI was never opened
    let (mut service, _) = fx.service();
    let before = files(&fx);
    let err = service.mako_enable(&witcher()).unwrap_err();
    assert!(matches!(err, MakoError::ConfigMissing { .. }), "{err}");
    assert_eq!(files(&fx), before);
    assert!(service.state().games.is_empty());
}

#[test]
fn enable_refuses_before_changing_anything_when_steam_must_close() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    fx.steam_process();
    let (mut service, _) = fx.service();
    let before = files(&fx);
    let err = service.mako_enable(&witcher()).unwrap_err();
    assert!(
        matches!(err, MakoError::Launch(LaunchError::SteamMustClose)),
        "{err}"
    );
    assert_eq!(files(&fx), before);
    assert_eq!(fx.validation_count(), 0);
    assert!(service.state().games.is_empty());
    // Disable is refused the same way.
    assert!(matches!(
        service.mako_disable(&witcher(), false),
        Err(MakoError::Launch(LaunchError::SteamMustClose))
    ));
}

#[test]
fn enable_rolls_back_the_configuration_when_the_launch_step_fails() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    fx.steam_process();
    let (mut service, fake) = fx.service();
    // The client looks reachable, so the check passes, but it refuses the write.
    fake.with_cef(&[(WITCHER, "FOO=1 %command%")]);
    fake.reject_set();
    let before = files(&fx);
    let err = service.mako_enable(&witcher()).unwrap_err();
    assert!(
        matches!(err, MakoError::Launch(LaunchError::SteamMustClose)),
        "{err}"
    );
    // The profile that was saved first is gone again, files as they were.
    assert_eq!(fx.validation_count(), 1, "the profile had been saved");
    assert_eq!(files(&fx), before);
    assert_eq!(profile_names(&fx), ["mako"]);
    assert!(!fx.mako_dir().join("profile-metadata.json").exists());
    assert!(service.state().games.is_empty());
}

#[test]
fn a_rejected_configuration_is_not_kept_and_the_wrapper_is_not_written() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    fx.reject.store(true, Ordering::SeqCst);
    let before = files(&fx);
    let err = service.mako_enable(&witcher()).unwrap_err();
    assert!(matches!(err, MakoError::Config(_)), "{err}");
    assert_eq!(files(&fx), before);
    assert_eq!(options(&service, &witcher()), "FOO=1 %command%");
}

#[test]
fn unknown_games_are_refused() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    assert!(matches!(
        service.mako_enable(&GameId::steam(1)),
        Err(MakoError::UnknownGame(_))
    ));
    assert!(matches!(
        service.mako_import(&GameId::steam(1)),
        Err(MakoError::UnknownGame(_))
    ));
    assert!(matches!(
        service.launch_game(&GameId::steam(1)),
        Err(MakoError::UnknownGame(_))
    ));
}

// ---------------------------------------------------------------------------------------------
// Heroic and Lutris games
// ---------------------------------------------------------------------------------------------

#[test]
fn enable_on_a_heroic_game_writes_the_launcher_config_and_a_non_steam_key() {
    let fx = Fx::new();
    fx.heroic(vec![fx.heroic_game("Fortnite")]);
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let id = gid("heroic:epic:Fortnite");
    let report = service.mako_enable(&id).unwrap();
    assert_eq!(report.launch.launch, LaunchKind::HeroicConfig);
    assert_eq!(report.launch.route, Some(ApplyRoute::LauncherFile));
    assert_eq!(report.processes, ["game.exe"]);
    let profile = report.profile.unwrap();
    assert_eq!(profile, "Heroic-Fortnite");
    assert_eq!(
        metadata(&fx)["profiles"][&profile]["fgsa_game_key"],
        "heroic:epic:Fortnite"
    );
    assert!(metadata(&fx)["profiles"][&profile]["steam_app_id"].is_null());
    // Heroic does not expand `~`: the wrapper is the absolute path.
    let game = service.game(&id).unwrap();
    let path = game
        .write_target()
        .unwrap()
        .launcher_game()
        .unwrap()
        .config_path
        .clone()
        .unwrap();
    let text = read(&path);
    assert!(
        text.contains(&fx.launcher().to_string_lossy().into_owned()),
        "{text}"
    );
    assert!(service.launch_view(&id).unwrap().has_mako_wrapper);
    assert!(matches!(
        service.game_dto(&id).unwrap().frame_generation,
        FgSlot::Mako { .. }
    ));

    service.mako_disable(&id, false).unwrap();
    assert!(!service.launch_view(&id).unwrap().has_mako_wrapper);
    assert_eq!(
        service.game_dto(&id).unwrap().frame_generation,
        FgSlot::ProfileOnly { profile }
    );
}

#[test]
fn enable_on_a_lutris_game_writes_the_launcher_config_and_a_non_steam_key() {
    let fx = Fx::new();
    fx.lutris(vec![LutrisGame::new(
        7,
        "Seven",
        "wine",
        &fx.home().join("Games/Lutris/Seven"),
    )]);
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let id = gid("lutris:7");
    let report = service.mako_enable(&id).unwrap();
    assert_eq!(report.launch.launch, LaunchKind::LutrisConfig);
    assert_eq!(report.processes, ["game.exe"]);
    let profile = report.profile.unwrap();
    assert_eq!(
        metadata(&fx)["profiles"][&profile]["fgsa_game_key"],
        "lutris:7"
    );
    let view = service.launch_view(&id).unwrap();
    assert!(view.has_mako_wrapper);
    service.mako_disable(&id, true).unwrap();
    assert!(!service.launch_view(&id).unwrap().has_mako_wrapper);
    assert_eq!(profile_names(&fx), ["mako"]);
}

#[test]
fn a_running_launcher_stops_enable_before_the_configuration_is_touched() {
    let fx = Fx::new();
    fx.heroic(vec![fx.heroic_game("Fortnite")]);
    fx.mako(BASIC_CONF);
    write(fx.env.proc_root.join("300/comm"), "heroic\n");
    let (mut service, _) = fx.service();
    let before = files(&fx);
    let err = service
        .mako_enable(&gid("heroic:epic:Fortnite"))
        .unwrap_err();
    assert!(
        matches!(
            err,
            MakoError::Launch(LaunchError::LauncherMustClose { .. })
        ),
        "{err}"
    );
    assert_eq!(files(&fx), before);
    assert_eq!(fx.validation_count(), 0);
}

// ---------------------------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------------------------

#[test]
fn import_makes_a_game_with_the_wrapper_managed_and_creates_its_profile() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    // Set up in MAKO's UI or by the old tool: wrapper present, nothing recorded here.
    let hand_made = format!("FOO=1 {} %command%", fx.launcher().to_string_lossy());
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(
        GameSpec::new(WITCHER, "Witcher")
            .exe("bin/x64_dx12/witcher3.exe")
            .padding(9_000_000),
    );
    steam.launch_option(USER, WITCHER, &hand_made);
    steam.build();
    let (mut service, _) = fx.service();
    let id = witcher();
    let card = service.game_dto(&id).unwrap();
    assert_eq!(card.frame_generation, FgSlot::WrapperWithoutProfile);
    assert!(!card.mako_managed);

    let report = service.mako_import(&id).unwrap();
    assert!(report.profile_created);
    assert_eq!(
        processes_of(&fx, report.profile.as_ref().unwrap()),
        ["witcher3.exe"]
    );
    // The launch settings stay exactly as they were.
    assert_eq!(options(&service, &id), hand_made);
    let card = service.game_dto(&id).unwrap();
    assert!(card.mako_managed);
    assert!(matches!(card.frame_generation, FgSlot::Mako { .. }));
    assert!(service.state().record(&id).unwrap().launch.is_empty());

    assert!(matches!(
        service.mako_import(&id),
        Err(MakoError::AlreadyManaged(_))
    ));
    // Disabling removes the hand-made wrapper by pattern.
    let report = service.mako_disable(&id, false).unwrap();
    assert_eq!(report.launch[0].outcome, ApplyOutcome::Removed);
    assert_eq!(options(&service, &id), "FOO=1 %command%");
}

#[test]
fn import_adopts_an_existing_profile_and_refuses_without_a_wrapper() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let mut by_ui = config(&fx);
    by_ui
        .upsert_game(
            &GameKey::Steam(WITCHER.into()),
            "By UI",
            &["witcher3.exe".to_string()],
            None,
        )
        .unwrap();
    by_ui.save().unwrap();
    let (mut service, _) = fx.service();
    let id = witcher();
    // No wrapper: nothing to import, nothing changed.
    let before = files(&fx);
    assert!(matches!(
        service.mako_import(&id),
        Err(MakoError::NoWrapperToImport(_))
    ));
    assert_eq!(files(&fx), before);

    // With the wrapper, the profile MAKO's UI made is taken over untouched.
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(
        GameSpec::new(WITCHER, "Witcher")
            .exe("bin/x64_dx12/witcher3.exe")
            .padding(9_000_000),
    );
    steam.launch_option(USER, WITCHER, "~/.local/bin/mako-launch %command%");
    steam.build();
    let conf_before = read(&fx.conf());
    let report = service.mako_import(&id).unwrap();
    assert!(!report.profile_created);
    assert_eq!(report.profile.as_deref(), Some("By-UI"));
    assert_eq!(read(&fx.conf()), conf_before);
}

// ---------------------------------------------------------------------------------------------
// Path sync
// ---------------------------------------------------------------------------------------------

/// The game update moves the binary: `witcher3_v2.exe` below `x64_new`.
fn move_the_binary(fx: &Fx) {
    let bin = fx.game_dir().join("bin");
    fs::remove_file(bin.join("x64_dx12/witcher3.exe")).unwrap();
    write(bin.join("x64_new/witcher3_v2.exe"), vec![b'M'; 9_000_000]);
}

#[test]
fn sync_updates_only_managed_games_and_keeps_aliases() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let report = service.mako_enable(&witcher()).unwrap();
    let profile = report.profile.unwrap();
    // The user adds a manual alias in MAKO's UI.
    add_alias(&fx, &profile, &["witcher3.exe", "alias.exe"]);

    move_the_binary(&fx);
    // The scan syncs by itself and says what it changed in its summary.
    service.scan().unwrap();
    let changes = service.summary().mako_sync;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].game, witcher());
    assert_eq!(changes[0].after, ["alias.exe", "witcher3_v2.exe"]);
    assert!(changes[0].new_paths[0].ends_with("x64_new/witcher3_v2.exe"));
    assert!(changes[0].paths_changed());
    assert_eq!(
        processes_of(&fx, &profile),
        ["alias.exe", "witcher3_v2.exe"]
    );
    let managed = service
        .state()
        .record(&witcher())
        .unwrap()
        .mako
        .clone()
        .unwrap();
    assert!(managed.executables[0].ends_with("witcher3_v2.exe"));
    // Nothing changed since: a second sync reports nothing.
    assert!(service.mako_sync_paths().unwrap().is_empty());
    // A scan that finds nothing new has an empty list.
    service.scan().unwrap();
    assert!(service.summary().mako_sync.is_empty());
}

/// Sets the profile's `active_in` the way MAKO's UI writes it.
fn add_alias(fx: &Fx, profile: &str, processes: &[&str]) {
    let text = read(&fx.conf());
    let wanted = format!(
        "active_in = [{}]",
        processes
            .iter()
            .map(|p| format!("\"{p}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let marker = format!("name = \"{profile}\"\n");
    let at = text.find(&marker).unwrap() + marker.len();
    let rest = &text[at..];
    let line_end = rest.find('\n').unwrap();
    let new = if rest.starts_with("active_in") {
        format!("{}{}{}", &text[..at], wanted, &rest[line_end..])
    } else {
        format!("{}{}\n{}", &text[..at], wanted, rest)
    };
    write(fx.conf(), new);
}

#[test]
fn sync_does_not_touch_games_this_tool_does_not_manage() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(
        GameSpec::new(WITCHER, "Witcher")
            .exe("bin/x64_dx12/witcher3.exe")
            .padding(9_000_000),
    );
    steam.add_game(GameSpec::new(7, "Other").exe("o.exe").padding(9_000_000));
    steam.launch_option(USER, WITCHER, "%command%");
    steam.build();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    service.mako_enable(&witcher()).unwrap();
    let before = read(&fx.conf());
    write(
        fx.steam_root().join("steamapps/common/Other/o2.exe"),
        vec![b'M'; 9_000_000],
    );
    service.scan().unwrap();
    assert!(service.mako_sync_paths().unwrap().is_empty());
    assert_eq!(read(&fx.conf()), before);
}

#[test]
fn sync_releases_an_existing_default_profile_conflict_once() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let profile = service.mako_enable(&witcher()).unwrap().profile.unwrap();
    add_alias(&fx, "mako", &["witcher3.exe"]);
    assert_eq!(processes_of(&fx, "mako"), ["witcher3.exe"]);

    let changes = service.mako_sync_paths().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].released, ["witcher3.exe"]);
    assert_eq!(changes[0].profile, profile);
    assert!(!changes[0].paths_changed());
    assert!(processes_of(&fx, "mako").is_empty());
    // Already resolved: a second sync reports nothing.
    assert!(service.mako_sync_paths().unwrap().is_empty());
}

#[test]
fn sync_respects_a_profile_the_user_deleted_in_mako() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    service.mako_enable(&witcher()).unwrap();
    let mut ui = config(&fx);
    ui.remove_game(&GameKey::Steam(WITCHER.into())).unwrap();
    ui.save().unwrap();
    move_the_binary(&fx);
    service.scan().unwrap();
    let before = read(&fx.conf());
    assert!(service.mako_sync_paths().unwrap().is_empty());
    assert_eq!(read(&fx.conf()), before);
    assert_eq!(profile_names(&fx), ["mako"]);
}

#[test]
fn sync_creates_the_profile_once_an_executable_turns_up() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(GameSpec::new(5, "Late").exe("t.exe"));
    steam.launch_option(USER, 5, "%command%");
    steam.build();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let id = GameId::steam(5);
    assert_eq!(service.mako_enable(&id).unwrap().profile, None);
    write(
        fx.steam_root().join("steamapps/common/Late/late.exe"),
        vec![b'M'; 9_000_000],
    );
    service.scan().unwrap();
    let changes = service.summary().mako_sync;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].after, ["late.exe"]);
    assert_eq!(profile_names(&fx).len(), 2);
}

#[test]
fn sync_skips_games_whose_library_is_offline() {
    let fx = Fx::new();
    let library = fx.home().join("mnt/games");
    let mut steam = FakeSteam::new(fx.steam_root());
    let index = steam.add_library(&library);
    steam.add_game(
        GameSpec::new(WITCHER, "Witcher")
            .exe("bin/x64_dx12/witcher3.exe")
            .padding(9_000_000)
            .in_library(index),
    );
    steam.launch_option(USER, WITCHER, "%command%");
    steam.build();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let report = service.mako_enable(&witcher()).unwrap();
    // The drive is unplugged: the game is remembered but cannot be found.
    fs::remove_dir_all(&library).unwrap();
    service.scan().unwrap();
    assert!(!service.game(&witcher()).unwrap().is_available());
    let before = read(&fx.conf());
    assert!(service.mako_sync_paths().unwrap().is_empty());
    assert_eq!(read(&fx.conf()), before);
    let managed = service
        .state()
        .record(&witcher())
        .unwrap()
        .mako
        .clone()
        .unwrap();
    assert_eq!(managed.executables, report.executables);
}

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

fn enabled(fx: &Fx, conf: &str) -> (Service, String) {
    fx.witcher();
    fx.mako(conf);
    let (mut service, _) = fx.service();
    let profile = service.mako_enable(&witcher()).unwrap().profile.unwrap();
    (service, profile)
}

#[test]
fn settings_fall_back_to_the_default_profile_then_to_mako_defaults() {
    let fx = Fx::new();
    let (service, profile) = enabled(&fx, BASIC_CONF);
    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(shown.profile, profile);
    assert_eq!(shown.power_set, PowerSet::Base);
    assert_eq!(shown.power_sets, [PowerSet::Base]);
    assert_eq!(shown.values["multiplier"], SettingValue::Int(2));
    assert_eq!(shown.values["flow_scale"], SettingValue::Float(0.75));
    assert_eq!(
        shown.values["gamescope_vrr_mode"],
        SettingValue::Str("follow-steam".into())
    );
    // The schema is filtered by the installed generation: no version is known here, so the
    // 4.0 baseline (no MAKO FG model picker, no 4.5 GPU headroom).
    let ids: Vec<&str> = shown
        .sections
        .iter()
        .flat_map(|s| s.fields.iter().map(|f| f.id))
        .collect();
    assert!(ids.contains(&"multiplier"));
    assert!(!ids.contains(&"fg_model"), "{ids:?}");
    assert!(!ids.contains(&"gpu_headroom_percent"));
    assert_eq!(shown.generation, settings::Generation::V4_0);
}

#[test]
fn applying_settings_writes_only_the_games_own_profile() {
    let fx = Fx::new();
    let (mut service, profile) = enabled(&fx, BASIC_CONF);
    let edited = values(&[
        ("adaptive", SettingValue::Bool(true)),
        ("adaptive_max_multiplier", SettingValue::Int(4)),
        ("target_fps", SettingValue::Int(120)),
        ("flow_scale", SettingValue::Float(0.6)),
        ("scaling_enabled", SettingValue::Bool(true)),
        (
            "scaling_method",
            SettingValue::Str("ls1-performance".into()),
        ),
        ("gamescope_vrr_mode", SettingValue::Str("off".into())),
    ]);
    let before = fx.validation_count();
    let applied = service
        .mako_apply_settings(&witcher(), PowerSet::Base, &edited)
        .unwrap();
    assert_eq!(applied.profile, profile);
    assert!(applied.changed.contains(&"adaptive".to_string()));
    assert!(applied.needs_restart || !applied.changed.is_empty());
    assert_eq!(
        fx.validation_count(),
        before + 1,
        "saved through the validator"
    );

    let conf = config(&fx);
    let get = |name: &str, key: &str| conf.get_value(name, ConfPowerSet::Base, key);
    assert_eq!(get(&profile, "adaptive").unwrap().as_bool(), Some(true));
    assert_eq!(
        get(&profile, "adaptive_max_multiplier")
            .unwrap()
            .as_integer(),
        Some(4)
    );
    assert_eq!(get(&profile, "target_fps").unwrap().as_integer(), Some(120));
    assert_eq!(get(&profile, "flow_scale").unwrap().as_float(), Some(0.6));
    assert_eq!(
        get(&profile, "scaling_method").unwrap().as_str(),
        Some("ls1-performance")
    );
    assert_eq!(
        get(&profile, "gamescope_vrr_mode").unwrap().as_str(),
        Some("off")
    );
    // The profile's own executables and the default profile are untouched.
    assert_eq!(processes_of(&fx, &profile), ["witcher3.exe"]);
    assert!(get("mako", "adaptive").is_none());
    assert_eq!(get("mako", "flow_scale").unwrap().as_float(), Some(0.75));
    // Read back.
    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(shown.values["target_fps"], SettingValue::Int(120));
}

#[test]
fn ratio_zero_pauses_generation_and_a_non_zero_ratio_resumes_it() {
    let fx = Fx::new();
    let (mut service, _) = enabled(&fx, BASIC_CONF);
    let off = values(&[("multiplier", SettingValue::Int(0))]);
    let applied = service
        .mako_apply_settings(&witcher(), PowerSet::Base, &off)
        .unwrap();
    assert_eq!(applied.changed, ["frame_generation_enabled"]);
    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(settings::ratio_value(&shown.values, "multiplier"), 0);
    let on = values(&[("multiplier", SettingValue::Int(3))]);
    let applied = service
        .mako_apply_settings(&witcher(), PowerSet::Base, &on)
        .unwrap();
    assert!(applied.changed.contains(&"multiplier".to_string()));
    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(settings::ratio_value(&shown.values, "multiplier"), 3);
}

#[test]
fn the_model_picker_writes_the_keys_behind_it() {
    let fx = Fx::new();
    let (mut service, profile) = enabled(&fx, BASIC_CONF);
    let picker = values(&[(
        settings::FG_MODEL_KEY,
        SettingValue::Str("lsfg-performance".into()),
    )]);
    service
        .mako_apply_settings(&witcher(), PowerSet::Base, &picker)
        .unwrap();
    let conf = config(&fx);
    assert_eq!(
        conf.get_value(&profile, ConfPowerSet::Base, "frame_generation_model")
            .unwrap()
            .as_str(),
        Some("lossless-scaling")
    );
    assert_eq!(
        conf.get_value(&profile, ConfPowerSet::Base, "performance_mode")
            .unwrap()
            .as_bool(),
        Some(true)
    );
    assert!(
        conf.get_value(&profile, ConfPowerSet::Base, "fg_model")
            .is_none()
    );
}

#[test]
fn invalid_settings_are_rejected_without_writing_and_equal_values_write_nothing() {
    let fx = Fx::new();
    let (mut service, _) = enabled(&fx, BASIC_CONF);
    let before = read(&fx.conf());
    let writes = fx.validation_count();
    for bad in [
        values(&[("multiplier", SettingValue::Int(6))]),
        values(&[("flow_scale", SettingValue::Float(0.2))]),
        values(&[("scaling_method", SettingValue::Str("fsr".into()))]),
        values(&[("adaptive", SettingValue::Str("yes".into()))]),
        values(&[("target_fps", SettingValue::Int(9))]),
        values(&[("name", SettingValue::Str("x".into()))]),
        values(&[("active_in", SettingValue::Str("a.exe".into()))]),
        values(&[("base_fps_cap", SettingValue::Int(1001))]),
    ] {
        let err = service
            .mako_apply_settings(&witcher(), PowerSet::Base, &bad)
            .unwrap_err();
        assert!(matches!(err, MakoError::Settings(_)), "{bad:?}: {err}");
    }
    assert!(matches!(
        service
            .mako_apply_settings(
                &witcher(),
                PowerSet::Base,
                &values(&[("name", SettingValue::Int(1))])
            )
            .unwrap_err(),
        MakoError::Settings(SettingError::UnknownField(_))
    ));
    assert_eq!(read(&fx.conf()), before);
    // A value the profile already has writes nothing.
    let same = values(&[("multiplier", SettingValue::Int(2))]);
    let applied = service
        .mako_apply_settings(&witcher(), PowerSet::Base, &same)
        .unwrap();
    assert!(applied.changed.is_empty());
    assert_eq!(read(&fx.conf()), before);
    assert_eq!(fx.validation_count(), writes);
}

#[test]
fn settings_need_a_profile_of_the_games_own() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    assert!(matches!(
        service.mako_settings(&witcher(), None),
        Err(MakoError::NoGameProfile(_))
    ));
    let edit = values(&[("multiplier", SettingValue::Int(3))]);
    let before = read(&fx.conf());
    assert!(matches!(
        service.mako_apply_settings(&witcher(), PowerSet::Base, &edit),
        Err(MakoError::NoGameProfile(_))
    ));
    assert_eq!(read(&fx.conf()), before);
}

#[test]
fn each_power_set_shows_and_writes_its_own_values() {
    let fx = Fx::new();
    let (mut service, profile) = enabled(&fx, POWER_CONF);
    // A handheld on mains: the docked set is the one in use.
    let power = fx.env.sys_root.join("class/power_supply");
    write(power.join("BAT0/type"), "Battery\n");
    write(power.join("BAT0/present"), "1\n");
    write(power.join("AC/type"), "Mains\n");
    write(power.join("AC/online"), "1\n");

    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(shown.power_set, PowerSet::Docked);
    assert_eq!(shown.active_power, PowerSet::Docked);
    assert_eq!(
        shown.power_sets,
        [PowerSet::Base, PowerSet::Handheld, PowerSet::Docked]
    );
    assert_eq!(shown.values["target_fps"], SettingValue::Int(144));
    assert_eq!(shown.values["gpu_headroom_percent"], SettingValue::Int(10));
    let battery = service
        .mako_settings(&witcher(), Some(PowerSet::Handheld))
        .unwrap();
    assert_eq!(battery.values["target_fps"], SettingValue::Int(60));
    assert_eq!(battery.values["gpu_headroom_percent"], SettingValue::Int(0));
    let base = service
        .mako_settings(&witcher(), Some(PowerSet::Base))
        .unwrap();
    assert_eq!(base.values["target_fps"], SettingValue::Int(90));

    service
        .mako_apply_settings(
            &witcher(),
            PowerSet::Handheld,
            &values(&[("target_fps", SettingValue::Int(50))]),
        )
        .unwrap();
    service
        .mako_apply_settings(
            &witcher(),
            PowerSet::Docked,
            &values(&[("gpu_headroom_percent", SettingValue::Int(20))]),
        )
        .unwrap();
    let conf = config(&fx);
    let get = |set, key: &str| conf.get_value(&profile, set, key);
    assert_eq!(
        get(ConfPowerSet::Handheld, "target_fps")
            .unwrap()
            .as_integer(),
        Some(50)
    );
    assert_eq!(
        get(ConfPowerSet::Docked, "gpu_headroom_percent")
            .unwrap()
            .as_integer(),
        Some(20)
    );
    assert_eq!(
        get(ConfPowerSet::Base, "target_fps").unwrap().as_integer(),
        Some(90)
    );
    assert!(get(ConfPowerSet::Handheld, "name").is_none());
    // On a desktop (no power supplies) the base set is the one in use.
    fs::remove_dir_all(&power).unwrap();
    assert_eq!(
        service.mako_settings(&witcher(), None).unwrap().power_set,
        PowerSet::Base
    );
}

#[test]
fn a_power_set_needs_the_tables() {
    let fx = Fx::new();
    let (mut service, _) = enabled(&fx, BASIC_CONF);
    let before = read(&fx.conf());
    assert!(matches!(
        service.mako_apply_settings(
            &witcher(),
            PowerSet::Handheld,
            &values(&[("target_fps", SettingValue::Int(50))])
        ),
        Err(MakoError::NoPowerSets)
    ));
    assert_eq!(read(&fx.conf()), before);
    // A requested set the profile does not have falls back to the base set.
    let shown = service
        .mako_settings(&witcher(), Some(PowerSet::Docked))
        .unwrap();
    assert_eq!(shown.power_set, PowerSet::Base);
}

// ---------------------------------------------------------------------------------------------
// Live state
// ---------------------------------------------------------------------------------------------

#[test]
fn runtime_lists_running_games_by_app_id_and_by_folder() {
    let fx = Fx::new();
    fx.witcher();
    fx.heroic(vec![fx.heroic_game("Fortnite")]);
    fx.mako(BASIC_CONF);
    let (service, _) = fx.service();
    assert!(service.mako_runtime().is_empty());

    // A Steam game with the MAKO layer loaded but no state written yet.
    let steam = fx.env.proc_root.join("4242");
    write(steam.join("environ"), b"SteamAppId=292030\0");
    write(steam.join("comm"), "witcher3.exe\n");
    write(
        steam.join("maps"),
        "7f00-7f01 r-xp 00000000 08:01 123 /usr/lib/libmako-render.so\n",
    );
    // A Heroic game: its executable runs from the game folder, MAKO is not loaded.
    let heroic = fx.env.proc_root.join("4300");
    write(heroic.join("comm"), "game.exe\n");
    let exe = fx.home().join("Games/Heroic/Fortnite/bin/game.exe");
    symlink(&exe, heroic.join("exe")).unwrap();

    let list = service.mako_runtime();
    assert_eq!(list.len(), 2, "{list:?}");
    let steam = list.iter().find(|r| r.game == witcher()).unwrap();
    assert_eq!(steam.pids, [4242]);
    assert_eq!(steam.summary, RuntimeSummary::WaitingForState);
    let heroic = list
        .iter()
        .find(|r| r.game == gid("heroic:epic:Fortnite"))
        .unwrap();
    assert_eq!(heroic.pids, [4300]);
    assert_eq!(heroic.summary, RuntimeSummary::NotLoaded);
}

// ---------------------------------------------------------------------------------------------
// Starting games
// ---------------------------------------------------------------------------------------------

#[test]
fn games_start_through_their_own_launcher() {
    let fx = Fx::new();
    fx.witcher();
    fx.heroic(vec![fx.heroic_game("Fortnite")]);
    fx.lutris(vec![LutrisGame::new(
        7,
        "Seven",
        "wine",
        &fx.home().join("Games/Lutris/Seven"),
    )]);
    let (service, fake) = fx.service();
    service.launch_game(&witcher()).unwrap();
    service.launch_game(&gid("heroic:epic:Fortnite")).unwrap();
    service.launch_game(&gid("lutris:7")).unwrap();
    assert_eq!(
        fake.calls(),
        [
            "steam 292030".to_string(),
            "spawn xdg-open heroic://launch?appName=Fortnite&runner=legendary".to_string(),
            "spawn xdg-open lutris:rungameid/7".to_string(),
        ]
    );
}

#[test]
fn a_shortcut_starts_with_its_64_bit_game_id_and_lutris_through_its_binary() {
    let mut fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    let folder = fx.home().join("Games/Sc");
    write(folder.join("sc.exe"), b"MZ");
    steam.shortcuts(
        USER,
        vec![Shortcut {
            app_id: 3_000_000_001,
            app_name: "Sc".into(),
            exe: format!("\"{}\"", folder.join("sc.exe").display()),
            start_dir: format!("\"{}\"", folder.display()),
            ..Shortcut::default()
        }],
    );
    steam.build();
    fx.lutris(vec![LutrisGame::new(
        7,
        "Seven",
        "wine",
        &fx.home().join("Games/Lutris/Seven"),
    )]);
    let bin = fx.home().join("bin");
    fx.executable(&bin.join("lutris"));
    fx.env
        .host
        .vars
        .insert("PATH".into(), bin.to_string_lossy().into_owned());
    let (service, fake) = fx.service();
    service.launch_game(&gid("shortcut:3000000001")).unwrap();
    service.launch_game(&gid("lutris:7")).unwrap();
    assert_eq!(
        fake.calls(),
        [
            format!("steam {}", (3_000_000_001_u64 << 32) | 0x0200_0000),
            "spawn lutris lutris:rungameid/7".to_string(),
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// The Renderer
// ---------------------------------------------------------------------------------------------

fn component(version: &str, native: bool) -> ComponentEntry {
    let assets = if native {
        vec![Asset {
            name: "MAKO-Renderer.tar.xz".into(),
            url: "https://example.invalid/MAKO-Renderer.tar.xz".into(),
            sha256: "0".repeat(64),
            size: 1,
            archive: ArchiveKind::TarXz,
            members: Vec::new(),
            when: Some(BTreeMap::from([("kind".to_string(), "native".to_string())])),
        }]
    } else {
        Vec::new()
    };
    ComponentEntry {
        version: version.into(),
        supported: None,
        notes: None,
        experimental: false,
        assets,
    }
}

/// The Arch package: files below `/usr` and the packaged version file.
fn system_package(fx: &Fx, version: &str) {
    let root = &fx.env.root;
    write(root.join("usr/bin/mako-launch"), "#!/bin/sh\n");
    write(
        root.join("usr/share/doc/mako-renderer-bin/MAKO-Renderer-version.txt"),
        format!("{version}\n"),
    );
}

#[test]
fn status_of_a_machine_without_mako() {
    let fx = Fx::new();
    fx.witcher();
    let (mut service, _) = fx.service();
    // A freshly opened service knows the bundled manifest's MAKO Renderer component.
    assert!(matches!(
        service.mako_status().update,
        MakoUpdate::NotInstalled { .. }
    ));
    service.set_mako_component(None);
    let status = service.mako_status();
    assert!(!status.installed && status.installs.is_empty());
    assert_eq!(status.policy, MakoPolicy::CanInstall);
    assert_eq!(status.version, None);
    assert_eq!(status.generation, None);
    assert!(!status.capabilities.mako_fg && !status.capabilities.power_sets);
    assert_eq!(status.update, MakoUpdate::NotChecked);
    assert_eq!(status.config, MakoConfigState::Missing);
    assert_eq!(status.launcher, None);
    assert_eq!(status.lossless_scaling, None);

    service.set_mako_component(Some(component("5.0.0", true)));
    assert_eq!(
        service.mako_status().update,
        MakoUpdate::NotInstalled { can_install: true }
    );
    service.set_mako_component(Some(component("5.0.0", false)));
    assert_eq!(
        service.mako_status().update,
        MakoUpdate::NotInstalled { can_install: false }
    );
}

#[test]
fn a_decky_plugin_without_its_renderer_leaves_mako_installable() {
    // The MAKO Decky plugin folder exists, but it never installed its Renderer.
    let fx = Fx::new();
    write(fx.home().join("homebrew/plugins/Mako/plugin.json"), b"{}");
    let (mut service, _) = fx.service();
    service.set_mako_component(Some(component("5.5.0", true)));
    let status = service.mako_status();
    assert!(!status.installed);
    assert_eq!(status.policy, MakoPolicy::CanInstall);
    assert_eq!(
        status.update,
        MakoUpdate::NotInstalled { can_install: true }
    );
    // The plugin is still listed, as not complete, so the UI can warn about it.
    assert_eq!(status.installs.len(), 1);
    assert_eq!(status.installs[0].kind, MakoInstallKind::DeckyMako);
    assert!(!status.installs[0].complete);
}

#[test]
fn status_reports_the_installed_version_its_capabilities_and_the_update() {
    let mut fx = Fx::new();
    fx.witcher();
    // The package's launcher is on PATH; nothing is installed in the home folder.
    system_package(&fx, "5.0.0");
    let bin = fx.env.root.join("usr/bin");
    fx.executable(&bin.join("mako-launch"));
    fx.env
        .host
        .vars
        .insert("PATH".into(), bin.to_string_lossy().into_owned());
    write(fx.conf(), BASIC_CONF);
    write(
        fx.steam_root()
            .join("steamapps/common/Lossless Scaling/Lossless.dll"),
        b"MZ",
    );
    let (mut service, _) = fx.service();
    service.set_mako_component(Some(component("5.0.0", true)));
    let status = service.mako_status();
    assert!(status.installed);
    assert_eq!(status.installs.len(), 1);
    assert_eq!(status.installs[0].kind, MakoInstallKind::SystemPackage);
    assert_eq!(status.installs[0].version.as_deref(), Some("5.0.0"));
    assert!(matches!(
        status.policy,
        MakoPolicy::ManagedBySystemPackage { .. }
    ));
    assert_eq!(status.version.as_deref(), Some("5.0.0"));
    assert_eq!(status.generation, Some(MakoGeneration::V5_0));
    assert!(status.capabilities.mako_fg && status.capabilities.power_sets);
    assert!(matches!(status.update, MakoUpdate::ManagedElsewhere { .. }));
    assert_eq!(status.config, MakoConfigState::DefaultProfilePresent);
    assert_eq!(status.launcher, Some(bin.join("mako-launch")));
    assert_eq!(status.cli, None);
    assert!(status.lossless_scaling.unwrap().ends_with("Lossless.dll"));

    // With the version known the settings schema keeps the 5.0 fields.
    let profile = service.mako_enable(&witcher()).unwrap().profile;
    assert!(profile.is_some());
    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(shown.generation, settings::Generation::V5_0);
    let ids: Vec<&str> = shown
        .sections
        .iter()
        .flat_map(|s| s.fields.iter().map(|f| f.id))
        .collect();
    assert!(ids.contains(&"fg_model") && ids.contains(&"gpu_headroom_percent"));
}

#[test]
fn a_fresh_service_knows_the_renderer_component_without_a_refresh() {
    let fx = Fx::new();
    fx.witcher();
    let (mut service, _) = fx.service();
    assert!(matches!(
        service.mako_status().update,
        MakoUpdate::NotInstalled { .. }
    ));
    // The install goes as far as the (offline) download: not "no manifest component".
    let mut progress = |_| {};
    let result = service.mako_install_or_update(&mut progress);
    assert!(
        !matches!(result, Err(MakoError::NoManifestComponent)),
        "{result:?}"
    );
    assert!(
        fx.downloads.load(std::sync::atomic::Ordering::SeqCst) > 0 || result.is_err(),
        "{result:?}"
    );
}

#[test]
fn installing_is_refused_without_a_manifest_entry_and_over_a_system_package() {
    let fx = Fx::new();
    fx.witcher();
    let (mut service, _) = fx.service();
    let mut progress = |_| {};
    service.set_mako_component(None);
    assert!(matches!(
        service.mako_install_or_update(&mut progress),
        Err(MakoError::NoManifestComponent)
    ));

    system_package(&fx, "4.6.0");
    service.set_mako_component(Some(component("5.0.0", true)));
    let err = service.mako_install_or_update(&mut progress).unwrap_err();
    assert!(
        matches!(
            err,
            MakoError::Update(UpdateError::Install(MakoInstallError::Refused(_)))
        ),
        "{err}"
    );
    assert_eq!(
        fx.downloads.load(Ordering::SeqCst),
        0,
        "nothing was downloaded"
    );
    assert!(!fx.home().join(".local/bin/mako-launch").exists());
}

#[test]
fn uninstalling_without_a_standalone_install_is_refused() {
    let fx = Fx::new();
    fx.witcher();
    system_package(&fx, "5.0.0");
    let (mut service, _) = fx.service();
    assert!(matches!(
        service.mako_uninstall(false),
        Err(MakoError::Uninstall(MakoInstallError::NotInstalled))
    ));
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
            assert_eq!(
                actual, expected,
                "{} is out of date: run `cargo test -p fgsa-service` and commit",
                path.display()
            );
        )*
    }};
}

#[test]
fn generated_typescript_of_the_mako_and_launch_types_is_current() {
    use fgsa_service::launch_apply::*;
    use fgsa_service::mako_ops::*;
    assert_bindings_current!(
        ApplyReport,
        ApplyOutcome,
        ApplyRoute,
        LauncherStatusDto,
        WriteMode,
        TargetMigration,
        MakoStatusDto,
        MakoInstallInfo,
        MakoPolicy,
        MakoUpdate,
        MakoManager,
        MakoConfigState,
        MakoGeneration,
        MakoCapabilities,
        MakoInstallReport,
        MakoInitialConfig,
        MakoUninstallReport,
        MakoWarning,
        MakoEnableReport,
        MakoDisableReport,
        MakoImportReport,
        MakoSyncChange,
        MakoSettingsApplied,
        MakoSettingsReset,
        MakoFgShaderState,
        MakoFgShadersDto,
        MakoFgShaderStart,
    );
}

#[test]
fn status_reports_the_download_sizes_of_the_component() {
    let fx = Fx::new();
    fx.witcher();
    let (mut service, _) = fx.service();
    service.set_mako_component(None);
    let status = service.mako_status();
    assert_eq!(
        (status.download_size, status.flatpak_bundle_size),
        (None, None)
    );

    let mut entry = component("5.0.0", true);
    entry.assets[0].size = 12_345;
    entry.assets.push(Asset {
        name: "flatpak.tar.xz".into(),
        url: "https://example.invalid/flatpak.tar.xz".into(),
        sha256: "0".repeat(64),
        size: 678,
        archive: ArchiveKind::TarXz,
        members: Vec::new(),
        when: Some(BTreeMap::from([(
            "kind".to_string(),
            "flatpak".to_string(),
        )])),
    });
    service.set_mako_component(Some(entry));
    let status = service.mako_status();
    assert_eq!(status.download_size, Some(12_345));
    assert_eq!(status.flatpak_bundle_size, Some(678));

    service.set_mako_component(Some(component("5.0.0", false)));
    assert_eq!(service.mako_status().download_size, None);
}

// ---------------------------------------------------------------------------------------------
// MAKO FG shader preparation
// ---------------------------------------------------------------------------------------------

const FG_CACHE: &str = ".cache/mako-render/mako-fg";

/// The standalone install's version file (`~/.local/MAKO-Renderer-version.txt`).
fn native_version(fx: &Fx, version: &str) {
    write(
        fx.home().join(".local/MAKO-Renderer-version.txt"),
        format!("{version}\n"),
    );
}

fn prepare_call(fx: &Fx) -> String {
    format!(
        "spawn env -i PATH=/usr/bin:/bin HOME={home} setsid {home}/.local/bin/mako-cli prepare-mako-fg --background",
        home = fx.home().display()
    )
}

#[test]
fn the_saved_preparation_is_read_from_the_cache_below_home() {
    let fx = Fx::new();
    let (service, _) = fx.service();
    let none = service.mako_fg_shaders();
    assert_eq!(none.state, MakoFgShaderState::NotPrepared);
    assert_eq!((none.completed_steps, none.total_steps), (0, 0));
    assert_eq!(
        (none.seconds, none.finished_at, none.error),
        (None, None, None)
    );

    write(
        fx.home().join(FG_CACHE).join("prepared.json"),
        r#"{"schema":1,"state":"failed","identity":"x","completed_steps":1,"total_steps":2,"started_at":5,"finished_at":9,"seconds":4.5,"error":"device lost"}"#,
    );
    let failed = service.mako_fg_shaders();
    assert_eq!(failed.state, MakoFgShaderState::Failed);
    assert_eq!((failed.completed_steps, failed.total_steps), (1, 2));
    assert_eq!(
        (failed.seconds, failed.finished_at, failed.error.as_deref()),
        (Some(4.5), Some(9), Some("device lost"))
    );
    // Nobody holds the lock: a `preparing` record is an interrupted preparation.
    write(
        fx.home().join(FG_CACHE).join("prepared.json"),
        r#"{"schema":1,"state":"preparing","completed_steps":1,"total_steps":2}"#,
    );
    assert_eq!(
        service.mako_fg_shaders().state,
        MakoFgShaderState::NotPrepared
    );
}

#[test]
fn preparation_starts_the_renderers_cli_detached_only_from_5_5() {
    let fx = Fx::new();
    let (service, fake) = fx.service();
    // No Renderer, no `mako-cli`.
    assert_eq!(
        service.mako_prepare_fg_shaders().unwrap(),
        MakoFgShaderStart::NotInstalled
    );

    fx.mako(BASIC_CONF);
    // The version is unknown, then 5.0: nothing to prepare with.
    assert_eq!(
        service.mako_prepare_fg_shaders().unwrap(),
        MakoFgShaderStart::NeedsNewerRenderer
    );
    native_version(&fx, "5.0.0");
    assert_eq!(
        service.mako_prepare_fg_shaders().unwrap(),
        MakoFgShaderStart::NeedsNewerRenderer
    );
    assert!(fake.calls().is_empty());

    native_version(&fx, "5.5.0");
    assert_eq!(
        service.mako_prepare_fg_shaders().unwrap(),
        MakoFgShaderStart::Started
    );
    assert_eq!(fake.calls(), [prepare_call(&fx)]);
}

#[test]
fn a_preparation_that_cannot_start_is_a_host_error() {
    let fx = Fx::new();
    fx.mako(BASIC_CONF);
    native_version(&fx, "5.5.0");
    let (service, fake) = fx.service();
    fake.fail_spawn();
    assert!(matches!(
        service.mako_prepare_fg_shaders(),
        Err(MakoError::Host(_))
    ));
}

const INSTALLER_BODY: &[u8] = b"#!/usr/bin/env bash\necho fake installer\n";
const LIB_MARKER: &str =
    "MAKO Renderer: render layer active; identity=VK_LAYER_MAKO_render; build=";

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn library_of(version: &str) -> Vec<u8> {
    let mut bytes = b"\x7fELF junk before ".to_vec();
    bytes.extend_from_slice(LIB_MARKER.as_bytes());
    bytes.extend_from_slice(version.as_bytes());
    bytes.extend_from_slice(b"\0trailing bytes");
    bytes
}

/// A tarball of a minimal Renderer `version` the real install code accepts.
fn renderer_tarball(dir: &Path, version: &str) -> PathBuf {
    let payload: Vec<(&str, Vec<u8>, u32)> = vec![
        ("bin/mako-installer", INSTALLER_BODY.to_vec(), 0o755),
        (
            "bin/mako-launch",
            b"#!/bin/sh\nexec \"$@\"\n".to_vec(),
            0o755,
        ),
        ("lib/libmako-render.so", library_of(version), 0o644),
    ];
    let probe = dir.join("sha-probe");
    let mut manifest = String::new();
    for (path, bytes, _) in &payload {
        fs::write(&probe, bytes).unwrap();
        manifest.push_str(&format!("{}  {path}\n", sha256_file(&probe).unwrap()));
    }
    let tarball = dir.join("MAKO-Renderer-linux.tar.xz");
    let encoder = xz2::write::XzEncoder::new(fs::File::create(&tarball).unwrap(), 1);
    let mut builder = tar::Builder::new(encoder);
    let mut add = |name: &str, bytes: &[u8], mode: u32| {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(mode);
        header.set_cksum();
        builder
            .append_data(&mut header, format!("./{name}"), bytes)
            .unwrap();
    };
    add("Install MAKO Renderer", INSTALLER_BODY, 0o644);
    add(
        "MAKO-Renderer-version.txt",
        format!("{version}\n").as_bytes(),
        0o644,
    );
    add(
        "MAKO-Renderer-install-manifest.txt",
        manifest.as_bytes(),
        0o644,
    );
    for (name, bytes, mode) in &payload {
        add(name, bytes, *mode);
    }
    builder
        .into_inner()
        .unwrap()
        .finish()
        .unwrap()
        .flush()
        .unwrap();
    tarball
}

/// A service whose installer lays down a complete standalone `version` and whose download is
/// `tarball`.
fn installing_service(fx: &Fx, version: &str) -> (Service, Arc<Fake>) {
    let tarball = renderer_tarball(fx._dir.path(), version);
    let bytes = fs::read(&tarball).unwrap();
    let mut entry = component(version, true);
    entry.assets[0].sha256 = sha256_file(&tarball).unwrap();
    entry.assets[0].size = bytes.len() as u64;
    let version = version.to_owned();
    let fake = Arc::new(Fake::default());
    let mut service = Service::open(fx.env.clone()).unwrap();
    service.set_actions(fake.clone());
    let mut backends = fx.backends();
    backends.installer = Arc::new(move |spec: &CommandSpec| {
        let done = |code: i32, stderr: &str| {
            Ok(CommandOutput {
                code: Some(code),
                stdout: String::new(),
                stderr: stderr.into(),
            })
        };
        if spec.argv[0] == "pacman" {
            return done(1, "no such package");
        }
        let Some((_, prefix)) = spec.env.iter().find(|(k, _)| k == "MAKO_INSTALL_PREFIX") else {
            return done(1, "no prefix");
        };
        let prefix = PathBuf::from(prefix);
        for item in INVENTORY.iter().filter(|e| e.group != Group::Optional) {
            put(&item.under(&prefix), b"installed");
        }
        for program in ["bin/mako-cli", "bin/mako-launch"] {
            fs::set_permissions(prefix.join(program), fs::Permissions::from_mode(0o755)).unwrap();
        }
        put(
            &prefix.join(inventory::LEDGER),
            b"0000000000000000000000000000000000000000000000000000000000000000  bin/mako-launch\n",
        );
        put(&prefix.join(inventory::LIBRARY), &library_of(&version));
        put(
            &prefix.join(inventory::ACTIVE_RENDERER),
            format!(
                r#"{{"schema_version": 1, "owner": "standalone", "version": "{version}", "payload_sha256hash": "{}"}}"#,
                "a".repeat(64)
            )
            .as_bytes(),
        );
        let layer = r#"{"file_format_version":"1.0.0","layer":{"name":"VK_LAYER_MAKO_render","type":"GLOBAL","library_path":"../../../lib/libmako-render.so","api_version":"1.3.0"}}"#;
        put(
            &prefix.join("share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
            layer.as_bytes(),
        );
        put(
            &prefix.join("share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"),
            layer.replace("../../../lib", "../../../../lib").as_bytes(),
        );
        done(0, "")
    });
    backends.opener = Arc::new(move |_: &str| -> Result<Box<dyn Read>, FetchError> {
        Ok(Box::new(Cursor::new(bytes.clone())))
    });
    service.set_mako_backends(backends);
    service.set_mako_component(Some(entry));
    (service, fake)
}

#[test]
fn installing_5_5_starts_the_shader_preparation_once() {
    let fx = Fx::new();
    fx.witcher();
    let (mut service, fake) = installing_service(&fx, "5.5.0");
    let report = service.mako_install_or_update(&mut |_| {}).unwrap();
    assert_eq!(report.to, "5.5.0");
    assert_eq!(fake.calls(), [prepare_call(&fx)]);
}

#[test]
fn installing_an_older_renderer_starts_no_preparation_and_a_failed_start_is_no_error() {
    let fx = Fx::new();
    fx.witcher();
    let (mut service, fake) = installing_service(&fx, "5.0.0");
    assert_eq!(
        service.mako_install_or_update(&mut |_| {}).unwrap().to,
        "5.0.0"
    );
    assert!(fake.calls().is_empty());

    let other = Fx::new();
    other.witcher();
    let (mut service, fake) = installing_service(&other, "5.5.0");
    fake.fail_spawn();
    assert_eq!(
        service.mako_install_or_update(&mut |_| {}).unwrap().to,
        "5.5.0"
    );
    assert!(fake.calls().is_empty());
}

// ---------------------------------------------------------------------------------------------
// Reset a profile to the defaults
// ---------------------------------------------------------------------------------------------

fn conf_value(fx: &Fx, profile: &str, set: ConfPowerSet, key: &str) -> Option<toml_edit::Value> {
    config(fx).get_value(profile, set, key)
}

fn shader_conf_of_witcher(fx: &Fx) -> PathBuf {
    fx.mako_dir().join("vkbasalt/steam-292030.conf")
}

/// The Witcher's profile with edited, pinned and separate power settings, and a key this tool
/// does not own.
fn edited_witcher(fx: &Fx) -> (Service, String) {
    let (mut service, profile) = enabled(fx, POWER_CONF);
    assert!(config(fx).has_power_sets(&profile));
    add_alias(fx, &profile, &["witcher3.exe", "witcher3_dx11.exe"]);
    let mut conf = config(fx);
    conf.set_values(
        &profile,
        ConfPowerSet::Base,
        [("gpu", fgsa_mako::config::ConfValue::Str("GPU A".into()))],
    )
    .unwrap();
    conf.save().unwrap();
    let edited = values(&[
        ("multiplier", SettingValue::Int(4)),
        ("flow_scale", SettingValue::Float(0.5)),
        ("target_fps", SettingValue::Int(60)),
        ("scaling_enabled", SettingValue::Bool(true)),
    ]);
    service
        .mako_apply_settings(&witcher(), PowerSet::Base, &edited)
        .unwrap();
    (service, profile)
}

#[test]
fn reset_writes_the_defaults_and_keeps_the_games_identity() {
    let fx = Fx::new();
    let (mut service, profile) = edited_witcher(&fx);
    let meta_before = metadata(&fx);
    let default_before = conf_value(&fx, "mako", ConfPowerSet::Base, "flow_scale").unwrap();
    let before = fx.validation_count();

    let report = service.mako_reset_settings(&witcher()).unwrap();
    assert_eq!(report.profile, profile);
    assert!(report.power_sets_removed && !report.shaders_cleared);
    assert!(report.changed.contains(&"multiplier".to_string()));
    assert!(report.changed.contains(&"scaling_enabled".to_string()));
    assert!(report.needs_restart, "scaling_enabled needs a restart");
    assert_eq!(
        fx.validation_count(),
        before + 1,
        "saved through the validator"
    );

    let get = |key: &str| conf_value(&fx, &profile, ConfPowerSet::Base, key).unwrap();
    assert_eq!(get("multiplier").as_integer(), Some(2));
    assert_eq!(get("flow_scale").as_float(), Some(0.8));
    assert_eq!(get("target_fps").as_integer(), Some(120));
    assert_eq!(get("scaling_enabled").as_bool(), Some(false));
    assert_eq!(get("adaptive").as_bool(), Some(false));
    assert_eq!(get("gamescope_vrr_mode").as_str(), Some("follow-steam"));
    assert!(!config(&fx).has_power_sets(&profile));
    assert!(conf_value(&fx, &profile, ConfPowerSet::Handheld, "target_fps").is_none());
    // No renderer version is known here (the 4.0 baseline): nothing newer is written.
    for key in [
        "gpu_headroom_percent",
        "mako_fg_mode",
        "frame_generation_model",
        "overlay",
        "anti_lag",
    ] {
        assert!(
            conf_value(&fx, &profile, ConfPowerSet::Base, key).is_none(),
            "{key}"
        );
    }
    // The name, the process matches, keys outside the schema and the sidecar stay.
    assert_eq!(
        processes_of(&fx, &profile),
        ["witcher3.exe", "witcher3_dx11.exe"]
    );
    assert_eq!(get("gpu").as_str(), Some("GPU A"));
    assert_eq!(metadata(&fx), meta_before);
    // The default profile and the global section are untouched.
    assert_eq!(
        conf_value(&fx, "mako", ConfPowerSet::Base, "flow_scale")
            .unwrap()
            .to_string(),
        default_before.to_string()
    );
    assert!(read(&fx.conf()).contains("allow_fp16 = true"));
    // The panel reads the defaults back, and the model it shows is MAKO FG's.
    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(shown.power_sets, [PowerSet::Base]);
    assert_eq!(shown.values["multiplier"], SettingValue::Int(2));
    assert_eq!(shown.values["flow_scale"], SettingValue::Float(0.8));

    // Resetting again changes nothing and writes nothing.
    let before = fx.validation_count();
    let again = service.mako_reset_settings(&witcher()).unwrap();
    assert!(again.changed.is_empty() && !again.power_sets_removed && !again.needs_restart);
    assert_eq!(fx.validation_count(), before);
}

#[test]
fn reset_writes_the_keys_of_the_installed_generation() {
    let fx = Fx::new();
    native_version(&fx, "5.5.0");
    let (mut service, profile) = edited_witcher(&fx);
    service.mako_reset_settings(&witcher()).unwrap();
    let get = |key: &str| conf_value(&fx, &profile, ConfPowerSet::Base, key);
    assert_eq!(get("mako_fg_mode").unwrap().as_str(), Some("balanced"));
    assert_eq!(
        get("frame_generation_model").unwrap().as_str(),
        Some("mako-fg")
    );
    assert_eq!(get("performance_mode").unwrap().as_bool(), Some(false));
    assert_eq!(get("overlay").unwrap().as_bool(), Some(false));
    assert_eq!(get("overlay_opacity").unwrap().as_integer(), Some(100));
    assert_eq!(get("anti_lag").unwrap().as_bool(), Some(false));
    assert_eq!(get("gpu_headroom_percent").unwrap().as_integer(), Some(0));
    assert!(get("fg_model").is_none(), "the picker is virtual");
    assert_eq!(
        get("frame_generation_enabled").unwrap().as_bool(),
        Some(true)
    );
}

#[test]
fn reset_brings_a_paused_or_lossless_profile_back_to_mako_fg() {
    let fx = Fx::new();
    native_version(&fx, "5.5.0");
    let (mut service, _) = enabled(&fx, BASIC_CONF);
    let off = values(&[
        ("multiplier", SettingValue::Int(0)),
        ("fg_model", SettingValue::Str("lsfg-performance".into())),
    ]);
    service
        .mako_apply_settings(&witcher(), PowerSet::Base, &off)
        .unwrap();
    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(
        shown.values["frame_generation_model"],
        SettingValue::Str("lossless-scaling".into())
    );
    service.mako_reset_settings(&witcher()).unwrap();
    let shown = service.mako_settings(&witcher(), None).unwrap();
    assert_eq!(
        shown.values["frame_generation_model"],
        SettingValue::Str("mako-fg".into())
    );
    assert_eq!(shown.values["performance_mode"], SettingValue::Bool(false));
    assert_eq!(
        shown.values["frame_generation_enabled"],
        SettingValue::Bool(true)
    );
}

#[test]
fn reset_switches_the_shaders_off_and_keeps_their_registrations_and_parameters() {
    let fx = Fx::new();
    let (mut service, _) = edited_witcher(&fx);
    service
        .mako_set_shaders(&witcher(), &["vibrance".to_string()])
        .unwrap();
    let shaders = service.mako_shaders(&witcher()).unwrap();
    let param = shaders
        .catalogue
        .iter()
        .find(|s| s.id == "vibrance")
        .unwrap()
        .parameters[0]
        .key
        .clone();
    let shaders = service
        .mako_set_shader_params(&witcher(), &BTreeMap::from([(param.clone(), Some(0.25))]))
        .unwrap();
    assert_eq!(shaders.enabled, ["vibrance"]);
    let path = shader_conf_of_witcher(&fx);
    assert!(read(&path).contains("makoVibrance"));

    let report = service.mako_reset_settings(&witcher()).unwrap();
    assert!(report.shaders_cleared);
    let shaders = service.mako_shaders(&witcher()).unwrap();
    assert!(shaders.enabled.is_empty());
    assert!(shaders.values.contains_key(&param), "the parameter stays");
    let text = read(&path);
    assert!(
        text.contains("makoVibrance = \""),
        "the registration stays: {text}"
    );
    assert!(
        !text
            .lines()
            .any(|l| l.starts_with("effects") && l.contains("makoVibrance"))
    );
}

#[test]
fn a_rejected_reset_changes_nothing() {
    let fx = Fx::new();
    let (mut service, _) = edited_witcher(&fx);
    service
        .mako_set_shaders(&witcher(), &["vibrance".to_string()])
        .unwrap();
    let before = files(&fx);
    let shader_before = read(&shader_conf_of_witcher(&fx));
    fx.reject.store(true, Ordering::SeqCst);
    assert!(matches!(
        service.mako_reset_settings(&witcher()),
        Err(MakoError::Config(_))
    ));
    assert_eq!(files(&fx), before);
    assert_eq!(read(&shader_conf_of_witcher(&fx)), shader_before);
}

#[test]
fn a_reset_whose_shaders_cannot_be_switched_off_puts_the_profile_back() {
    let fx = Fx::new();
    let (mut service, _) = edited_witcher(&fx);
    let before = files(&fx);
    // A folder where the profile's vkBasalt file should be: it cannot be read as a file.
    mkdir(shader_conf_of_witcher(&fx));
    assert!(matches!(
        service.mako_reset_settings(&witcher()),
        Err(MakoError::Shaders(_))
    ));
    assert_eq!(files(&fx), before);
}

#[test]
fn reset_needs_a_profile_of_the_games_own() {
    let fx = Fx::new();
    fx.witcher();
    fx.mako(BASIC_CONF);
    let (mut service, _) = fx.service();
    let before = files(&fx);
    assert!(matches!(
        service.mako_reset_settings(&witcher()),
        Err(MakoError::NoGameProfile(_))
    ));
    assert!(matches!(
        service.mako_reset_settings(&gid("steam:999")),
        Err(MakoError::UnknownGame(_))
    ));
    assert_eq!(files(&fx), before);
}

#[test]
fn reset_defaults_cover_every_setting_of_the_schema() {
    // The schema fields of the newest generation all have a default to reset to (the model
    // picker is virtual and has the keys behind it instead).
    let defaults = settings::defaults();
    for section in settings::sections() {
        for field in &section.fields {
            assert!(defaults.contains_key(field.id), "{}", field.id);
        }
    }
}
