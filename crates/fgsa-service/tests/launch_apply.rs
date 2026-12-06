#![allow(clippy::unwrap_used)]
//! The launch-settings layer on the four write-target kinds: both fragments in every order,
//! Steam running without a client, a running launcher, record-less removal, records, switching
//! the proxy DLL, moving fragments with the write target and closing Steam.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fgsa_core::hostenv::HostError;
use fgsa_launchers::model::LauncherKind;
use fgsa_service::dto::FgSlot;
use fgsa_service::games::{GameId, LaunchKind};
use fgsa_service::launch_apply::{
    ApplyOutcome, ApplyRoute, LaunchChange, LaunchError, SteamWrapperRecord, SystemActions,
};
use fgsa_service::{RecordKind, Service, ServiceEnv};
use fgsa_steam::cef::CefError;
use fgsa_steam::client::ClientError;
use fgsa_testkit::launchers::{
    FakeHeroic, FakeLutris, HeroicGame, HeroicStore, LutrisGame, LutrisLayout, heroic_native_root,
};
use fgsa_testkit::steam::{FakeSteam, GameSpec, Shortcut};
use fgsa_testkit::{TestDir, mkdir, write};

const USER: u32 = 12345;
const SHORTCUT_1: u32 = 3_000_000_001;
const SHORTCUT_2: u32 = 3_000_000_002;

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

struct Fx {
    _dir: TestDir,
    env: ServiceEnv,
}

impl Fx {
    fn new() -> Self {
        let dir = TestDir::new();
        let env = ServiceEnv::under(dir.path());
        mkdir(&env.home);
        Self { _dir: dir, env }
    }

    fn home(&self) -> &Path {
        &self.env.home
    }

    fn steam_root(&self) -> PathBuf {
        self.home().join(".local/share/Steam")
    }

    fn launcher(&self) -> PathBuf {
        self.home().join(".local/bin/mako-launch")
    }

    fn localconfig(&self) -> PathBuf {
        self.steam_root()
            .join(format!("userdata/{USER}/config/localconfig.vdf"))
    }

    fn shortcuts_vdf(&self) -> PathBuf {
        self.steam_root()
            .join(format!("userdata/{USER}/config/shortcuts.vdf"))
    }

    /// Steam apps 200 (`FOO=1 %command%`), 300 (no options) and 400 (arguments only), and two
    /// shortcuts that start their own program.
    fn steam(&self) {
        let mut steam = FakeSteam::new(self.steam_root());
        for (id, name) in [(200, "Two"), (300, "Three"), (400, "Four")] {
            steam.add_game(GameSpec::new(id, name).exe("bin/game.exe"));
        }
        steam.launch_option(USER, 200, "FOO=1 %command%");
        steam.launch_option(USER, 400, "-dx12 -skipintro");
        let games = self.home().join("Games");
        let mut shortcuts = Vec::new();
        for (app_id, name, options) in [
            (SHORTCUT_1, "Sc One", ""),
            (SHORTCUT_2, "Sc Two", "ENV=1 %command% --x"),
        ] {
            let folder = games.join(name);
            let exe = folder.join("sc.exe");
            write(&exe, b"MZ");
            shortcuts.push(Shortcut {
                app_id,
                app_name: name.into(),
                exe: format!("\"{}\"", exe.display()),
                start_dir: format!("\"{}\"", folder.display()),
                launch_options: options.into(),
                ..Shortcut::default()
            });
        }
        steam.shortcuts(USER, shortcuts);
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

    fn lutris_game(&self, id: i64, name: &str) -> LutrisGame {
        LutrisGame::new(
            id,
            name,
            "wine",
            &self.home().join("Games/Lutris").join(name),
        )
    }

    fn service(&self) -> (Service, Arc<Fake>) {
        let fake = Arc::new(Fake::default());
        let mut service = Service::open(self.env.clone()).unwrap();
        service.set_actions(fake.clone());
        service.scan().unwrap();
        (service, fake)
    }

    /// A running Steam client (`comm` steam, executable below `ubuntu12_32`).
    fn steam_process(&self) -> PathBuf {
        let dir = self.env.proc_root.join("100");
        write(dir.join("comm"), "steam\n");
        symlink(
            "/home/u/.local/share/Steam/ubuntu12_32/steam",
            dir.join("exe"),
        )
        .unwrap();
        dir
    }

    fn launcher_process(&self, pid: u32, comm: &str) {
        write(
            self.env.proc_root.join(pid.to_string()).join("comm"),
            format!("{comm}\n"),
        );
    }

    /// An executable `mako-launch` in MAKO's usual place.
    fn install_launcher(&self) {
        use std::os::unix::fs::PermissionsExt;
        write(self.launcher(), "#!/bin/sh\n");
        fs::set_permissions(self.launcher(), fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// Fake Steam client and program starts.
#[derive(Default)]
struct Fake {
    inner: Mutex<FakeInner>,
}

#[derive(Default)]
struct FakeInner {
    cef: bool,
    options: BTreeMap<u32, String>,
    shortcut_options: BTreeMap<u32, String>,
    reject_set: bool,
    /// The proc folder to remove when Steam is asked to shut down; `None` never closes.
    closes: Option<PathBuf>,
    calls: Vec<String>,
}

impl Fake {
    fn with_cef(&self, options: &[(u32, &str)]) {
        let mut inner = self.inner.lock().unwrap();
        inner.cef = true;
        inner.options = options.iter().map(|(a, o)| (*a, o.to_string())).collect();
    }

    fn live_shortcut(&self, app: u32) -> Option<String> {
        self.inner
            .lock()
            .unwrap()
            .shortcut_options
            .get(&app)
            .cloned()
    }

    fn seed_shortcut(&self, app: u32, options: &str) {
        self.inner
            .lock()
            .unwrap()
            .shortcut_options
            .insert(app, options.to_owned());
    }

    fn reject_set(&self) {
        self.inner.lock().unwrap().reject_set = true;
    }

    fn closes(&self, proc_dir: PathBuf) {
        self.inner.lock().unwrap().closes = Some(proc_dir);
    }

    fn calls(&self) -> Vec<String> {
        self.inner.lock().unwrap().calls.clone()
    }

    fn live(&self, app: u32) -> Option<String> {
        self.inner.lock().unwrap().options.get(&app).cloned()
    }
}

impl SystemActions for Fake {
    fn cef_available(&self) -> bool {
        self.inner.lock().unwrap().cef
    }

    fn cef_get_launch_options(&self, app_ids: &[u32]) -> Result<BTreeMap<u32, String>, CefError> {
        let inner = self.inner.lock().unwrap();
        Ok(app_ids
            .iter()
            .filter_map(|id| inner.options.get(id).map(|o| (*id, o.clone())))
            .collect())
    }

    fn cef_set_launch_options(&self, app_id: u32, options: &str) -> Result<(), CefError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(format!("set {app_id} {options}"));
        if inner.reject_set {
            return Err(CefError::Mismatch { app_id });
        }
        inner.options.insert(app_id, options.to_owned());
        Ok(())
    }

    fn cef_get_shortcut_launch_options(
        &self,
        app_ids: &[u32],
    ) -> Result<BTreeMap<u32, String>, CefError> {
        let inner = self.inner.lock().unwrap();
        Ok(app_ids
            .iter()
            .filter_map(|id| inner.shortcut_options.get(id).map(|o| (*id, o.clone())))
            .collect())
    }

    fn cef_set_shortcut_launch_options(&self, app_id: u32, options: &str) -> Result<(), CefError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(format!("set-shortcut {app_id} {options}"));
        inner.shortcut_options.insert(app_id, options.to_owned());
        Ok(())
    }

    fn shutdown_steam(&self) -> Result<bool, ClientError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push("shutdown".into());
        match &inner.closes {
            Some(dir) => {
                fs::remove_dir_all(dir).unwrap();
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn start_steam(&self) -> Result<(), ClientError> {
        self.inner.lock().unwrap().calls.push("start".into());
        Ok(())
    }

    fn launch_steam_game(&self, game_id: u64) -> Result<(), ClientError> {
        self.inner
            .lock()
            .unwrap()
            .calls
            .push(format!("launch {game_id}"));
        Ok(())
    }

    fn spawn(&self, argv: &[String]) -> Result<(), HostError> {
        self.inner
            .lock()
            .unwrap()
            .calls
            .push(format!("spawn {}", argv.join(" ")));
        Ok(())
    }

    fn recent_launch_options(&self) -> BTreeMap<u32, String> {
        self.inner.lock().unwrap().options.clone()
    }
}

fn gid(text: &str) -> GameId {
    GameId::parse(text).unwrap()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn add_mako(fx: &Fx) -> LaunchChange {
    LaunchChange::AddMakoWrapper {
        launcher_path: fx.launcher(),
    }
}

fn add_dll(dll: &str) -> LaunchChange {
    LaunchChange::AddDllOverride { dll: dll.into() }
}

fn remove_dll(dll: &str) -> LaunchChange {
    LaunchChange::RemoveDllOverride { dll: dll.into() }
}

/// What a target's launch settings look like in the file the layer writes: Steam options come
/// from the view, a launcher's from its configuration file (`None`: no file).
fn snapshot(service: &Service, id: &GameId) -> Option<String> {
    let game = service.game(id).unwrap();
    let source = game.write_target().unwrap();
    match source.launch {
        LaunchKind::SteamLaunchOptions | LaunchKind::ShortcutLaunchOptions => {
            service.launch_view(id).unwrap().raw
        }
        LaunchKind::HeroicConfig | LaunchKind::LutrisConfig => {
            let path = source.launcher_game().unwrap().config_path.clone().unwrap();
            path.exists().then(|| read(&path))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Both fragments, in every order
// ---------------------------------------------------------------------------------------------

fn cycle(service: &mut Service, fx: &Fx, id: &GameId, wrapper_first: bool, remove_first: bool) {
    let before = snapshot(service, id);
    let steps = [add_mako(fx), add_dll("winmm.dll")];
    let (first, second) = if wrapper_first { (0, 1) } else { (1, 0) };
    for step in [first, second] {
        let report = service.apply_launch(id, steps[step].clone()).unwrap();
        assert_eq!(report.outcome, ApplyOutcome::Added, "{id} {step}");
    }
    let view = service.launch_view(id).unwrap();
    assert!(
        view.has_mako_wrapper && view.has_dll_override("winmm"),
        "{id}"
    );
    let removals = [LaunchChange::RemoveMakoWrapper, remove_dll("winmm.dll")];
    let (first, second) = if remove_first == wrapper_first {
        (0, 1)
    } else {
        (1, 0)
    };
    for step in [first, second] {
        let report = service.apply_launch(id, removals[step].clone()).unwrap();
        assert!(
            matches!(
                report.outcome,
                ApplyOutcome::Restored | ApplyOutcome::Removed
            ),
            "{id} {step}: {:?}",
            report.outcome
        );
    }
    let view = service.launch_view(id).unwrap();
    assert!(
        !view.has_mako_wrapper && !view.has_dll_override("winmm"),
        "{id}"
    );
    assert_eq!(
        snapshot(service, id),
        before,
        "{id} wf={wrapper_first} rf={remove_first}"
    );
    assert!(
        service.state().games.is_empty(),
        "records left behind for {id}: {:?}",
        service.state().games
    );
}

fn all_orders(service: &mut Service, fx: &Fx, id: &str) {
    let id = gid(id);
    for wrapper_first in [true, false] {
        for remove_first in [true, false] {
            cycle(service, fx, &id, wrapper_first, remove_first);
        }
    }
}

#[test]
fn fragments_commute_on_steam_and_shortcut_options() {
    let fx = Fx::new();
    fx.steam();
    let (mut service, _) = fx.service();
    for id in [
        "steam:200",
        "steam:300",
        "steam:400",
        &format!("shortcut:{SHORTCUT_1}"),
        &format!("shortcut:{SHORTCUT_2}"),
    ] {
        all_orders(&mut service, &fx, id);
    }
    // The text of a game with options the layer never touches stays byte for byte.
    assert!(read(&fx.localconfig()).contains("\"-dx12 -skipintro\""));
}

#[test]
fn fragments_commute_on_heroic_config() {
    let fx = Fx::new();
    fx.heroic(vec![
        fx.heroic_game("Plain"),
        fx.heroic_game("Busy")
            .wrapper("/usr/bin/gamemoderun", "")
            .env("WINEDLLOVERRIDES", "mscoree=d")
            .env("FOO", "1"),
        fx.heroic_game("NoFile").without_config(),
    ]);
    let (mut service, _) = fx.service();
    for id in [
        "heroic:epic:Plain",
        "heroic:epic:Busy",
        "heroic:epic:NoFile",
    ] {
        all_orders(&mut service, &fx, id);
    }
}

#[test]
fn fragments_commute_on_lutris_config() {
    let fx = Fx::new();
    fx.lutris(vec![
        fx.lutris_game(7, "Plain"),
        fx.lutris_game(8, "Busy")
            .env("WINEDLLOVERRIDES", "mscoree=d")
            .env("FOO", "1")
            .prefix_command("gamemoderun"),
        fx.lutris_game(9, "NoFile").without_config(),
    ]);
    let (mut service, _) = fx.service();
    for id in ["lutris:7", "lutris:8", "lutris:9"] {
        // Lutris rewrites a hand-written file in its own form on the first write (comments
        // are lost); one round trip first makes the text comparable.
        let id_ = gid(id);
        if snapshot(&service, &id_).is_some() {
            service.apply_launch(&id_, add_mako(&fx)).unwrap();
            service
                .apply_launch(&id_, LaunchChange::RemoveMakoWrapper)
                .unwrap();
        }
        all_orders(&mut service, &fx, id);
    }
}

// ---------------------------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------------------------

#[test]
fn records_are_kept_per_target_with_their_tags() {
    let fx = Fx::new();
    fx.steam();
    fx.heroic(vec![fx.heroic_game("H")]);
    fx.lutris(vec![fx.lutris_game(7, "L")]);
    let (mut service, _) = fx.service();
    let expected = [
        (
            "steam:200",
            "steam:200",
            RecordKind::SteamWrapper,
            RecordKind::SteamOverride,
        ),
        (
            "heroic:epic:H",
            "heroic:epic:H",
            RecordKind::HeroicWrapper,
            RecordKind::LauncherEnv,
        ),
        (
            "lutris:7",
            "lutris:7",
            RecordKind::LutrisWrapper,
            RecordKind::LauncherEnv,
        ),
    ];
    for (game, target, wrapper, dll) in expected {
        let id = gid(game);
        let report = service.apply_launch(&id, add_mako(&fx)).unwrap();
        assert_eq!(report.target, gid(target));
        service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
        let launch = service
            .state()
            .record(&id)
            .and_then(|r| r.launch_for(&gid(target)))
            .unwrap();
        assert_eq!(launch.mako_wrapper.as_ref().unwrap().kind, wrapper);
        assert_eq!(launch.dll_override.as_ref().unwrap().kind, dll);
    }
    // The Steam wrapper record has the documented shape and the state file keeps it.
    let id = gid("steam:200");
    let stored = service
        .state()
        .record(&id)
        .and_then(|r| r.launch_for(&id))
        .and_then(|l| l.mako_wrapper.clone())
        .unwrap();
    let record: SteamWrapperRecord = stored.decode().unwrap();
    assert_eq!(record.wrapper, "~/.local/bin/mako-launch");
    assert_eq!(record.before, "FOO=1 %command%");
    assert!(record.after.contains("mako-launch"));
    let reopened = Service::open(fx.env.clone()).unwrap();
    assert!(reopened.state().record(&id).is_some());
}

#[test]
fn removal_restores_the_users_text_exactly_even_with_odd_spacing() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(GameSpec::new(200, "Two").exe("bin/game.exe"));
    steam.launch_option(USER, 200, "  FOO=1   %command%   -w  ");
    steam.build();
    let (mut service, _) = fx.service();
    let id = gid("steam:200");
    service.apply_launch(&id, add_mako(&fx)).unwrap();
    let report = service
        .apply_launch(&id, LaunchChange::RemoveMakoWrapper)
        .unwrap();
    assert_eq!(report.outcome, ApplyOutcome::Restored);
    assert_eq!(
        service.launch_view(&id).unwrap().raw.as_deref(),
        Some("  FOO=1   %command%   -w  ")
    );
}

#[test]
fn adding_twice_changes_nothing_and_a_user_override_is_left_alone() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(GameSpec::new(200, "Two").exe("bin/game.exe"));
    steam.launch_option(USER, 200, "WINEDLLOVERRIDES=\"winmm=n,b\" %command%");
    steam.build();
    let (mut service, _) = fx.service();
    let id = gid("steam:200");
    let report = service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
    assert_eq!(report.outcome, ApplyOutcome::AlreadyPresent);
    assert_eq!(report.route, None);
    assert!(service.state().games.is_empty());

    service.apply_launch(&id, add_mako(&fx)).unwrap();
    let again = service.apply_launch(&id, add_mako(&fx)).unwrap();
    assert_eq!(again.outcome, ApplyOutcome::AlreadyPresent);
    assert_eq!(again.route, None);
}

#[test]
fn a_conflicting_user_override_is_refused_without_changes() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(GameSpec::new(200, "Two").exe("bin/game.exe"));
    steam.launch_option(USER, 200, "WINEDLLOVERRIDES=\"winmm=d\" %command%");
    steam.build();
    fx.heroic(vec![fx.heroic_game("H").env("WINEDLLOVERRIDES", "winmm=d")]);
    let (mut service, _) = fx.service();
    let before = read(&fx.localconfig());
    let err = service
        .apply_launch(&gid("steam:200"), add_dll("winmm.dll"))
        .unwrap_err();
    assert!(matches!(err, LaunchError::DllConflict { dll } if dll == "winmm"));
    assert_eq!(read(&fx.localconfig()), before);
    let err = service
        .apply_launch(&gid("heroic:epic:H"), add_dll("winmm.dll"))
        .unwrap_err();
    assert!(matches!(err, LaunchError::DllConflict { .. }));
    assert!(service.state().games.is_empty());
}

#[test]
fn switching_the_proxy_name_replaces_the_old_entry() {
    let fx = Fx::new();
    fx.steam();
    fx.heroic(vec![
        fx.heroic_game("H").env("WINEDLLOVERRIDES", "mscoree=d"),
    ]);
    let (mut service, _) = fx.service();
    for id in ["steam:200", "heroic:epic:H"] {
        let id = gid(id);
        let before = snapshot(&service, &id);
        service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
        service.apply_launch(&id, add_dll("version.dll")).unwrap();
        let view = service.launch_view(&id).unwrap();
        assert!(view.has_dll_override("version"), "{id}");
        assert!(!view.has_dll_override("winmm"), "{id}");
        service
            .apply_launch(&id, remove_dll("version.dll"))
            .unwrap();
        assert_eq!(snapshot(&service, &id), before, "{id}");
    }
}

// ---------------------------------------------------------------------------------------------
// Steam must be closed / launcher must be closed
// ---------------------------------------------------------------------------------------------

#[test]
fn steam_running_without_a_client_is_refused_and_nothing_changes() {
    let fx = Fx::new();
    fx.steam();
    fx.steam_process();
    let (mut service, fake) = fx.service();
    let local = read(&fx.localconfig());
    let shortcuts = fs::read(fx.shortcuts_vdf()).unwrap();

    for id in ["steam:200", &format!("shortcut:{SHORTCUT_1}")] {
        let id = gid(id);
        for change in [add_mako(&fx), add_dll("winmm.dll")] {
            let err = service.apply_launch(&id, change).unwrap_err();
            assert!(matches!(err, LaunchError::SteamMustClose), "{id}: {err}");
        }
        assert!(matches!(
            service.check_launch_writable(&id),
            Err(LaunchError::SteamMustClose)
        ));
    }
    assert_eq!(read(&fx.localconfig()), local);
    assert_eq!(fs::read(fx.shortcuts_vdf()).unwrap(), shortcuts);
    assert!(!fgsa_core::fsx::backup_path(&fx.localconfig()).exists());
    assert!(service.state().games.is_empty());
    assert!(fake.calls().is_empty());

    // Removing what is not there needs no write, so it is not refused.
    let report = service
        .apply_launch(&gid("steam:200"), LaunchChange::RemoveMakoWrapper)
        .unwrap();
    assert_eq!(report.outcome, ApplyOutcome::NotPresent);
}

#[test]
fn steam_with_a_client_takes_the_change_live() {
    let fx = Fx::new();
    fx.steam();
    fx.steam_process();
    let (mut service, fake) = fx.service();
    fake.with_cef(&[(200, "FOO=1 %command%")]);
    let local = read(&fx.localconfig());
    let id = gid("steam:200");
    assert!(service.check_launch_writable(&id).is_ok());

    let report = service.apply_launch(&id, add_mako(&fx)).unwrap();
    assert_eq!(report.route, Some(ApplyRoute::Live));
    assert_eq!(
        fake.live(200).unwrap(),
        "FOO=1 ~/.local/bin/mako-launch %command%"
    );
    assert_eq!(read(&fx.localconfig()), local, "the file is left to Steam");
    // The view asks the client, and so do the cards while Steam runs.
    assert!(service.launch_view(&id).unwrap().has_mako_wrapper);
    assert_eq!(
        service.game_dto(&id).unwrap().frame_generation,
        FgSlot::WrapperWithoutProfile
    );

    let report = service
        .apply_launch(&id, LaunchChange::RemoveMakoWrapper)
        .unwrap();
    assert_eq!(report.outcome, ApplyOutcome::Restored);
    assert_eq!(fake.live(200).unwrap(), "FOO=1 %command%");
    assert!(service.state().games.is_empty());
}

#[test]
fn a_shortcut_takes_the_change_through_the_client_while_steam_runs() {
    let fx = Fx::new();
    fx.steam();
    fx.steam_process();
    let (mut service, fake) = fx.service();
    fake.with_cef(&[]);
    fake.seed_shortcut(SHORTCUT_2, "ENV=1 %command% --x");
    let before = fs::read(fx.shortcuts_vdf()).unwrap();
    for (sid, original) in [(SHORTCUT_1, ""), (SHORTCUT_2, "ENV=1 %command% --x")] {
        let id = gid(&format!("shortcut:{sid}"));
        assert!(service.check_launch_writable(&id).is_ok());
        let report = service.apply_launch(&id, add_mako(&fx)).unwrap();
        assert_eq!(report.route, Some(ApplyRoute::Live));
        let live = fake.live_shortcut(sid).unwrap();
        assert!(live.contains("mako-launch"), "{live}");
        // A second edit sees the first one through the client.
        service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
        let live = fake.live_shortcut(sid).unwrap();
        assert!(
            live.contains("mako-launch") && live.contains("winmm"),
            "{live}"
        );
        assert!(service.launch_view(&id).unwrap().has_mako_wrapper);
        assert!(!service.state().games.is_empty());
        service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
        service
            .apply_launch(&id, LaunchChange::RemoveMakoWrapper)
            .unwrap();
        assert_eq!(fake.live_shortcut(sid).unwrap(), original);
    }
    assert_eq!(
        fs::read(fx.shortcuts_vdf()).unwrap(),
        before,
        "the file is left to Steam"
    );
    assert!(service.state().games.is_empty());
    assert!(fake.calls().iter().all(|c| c.starts_with("set-shortcut ")));
}

#[test]
fn shortcut_fragments_commute_through_the_client() {
    let fx = Fx::new();
    fx.steam();
    fx.steam_process();
    let (mut service, fake) = fx.service();
    fake.with_cef(&[]);
    fake.seed_shortcut(SHORTCUT_2, "ENV=1 %command% --x");
    let before = fs::read(fx.shortcuts_vdf()).unwrap();
    for sid in [SHORTCUT_1, SHORTCUT_2] {
        let original = fake.live_shortcut(sid).unwrap_or_default();
        let id = gid(&format!("shortcut:{sid}"));
        for wrapper_first in [true, false] {
            for remove_first in [true, false] {
                let adds = if wrapper_first {
                    [add_mako(&fx), add_dll("winmm.dll")]
                } else {
                    [add_dll("winmm.dll"), add_mako(&fx)]
                };
                for change in adds {
                    service.apply_launch(&id, change).unwrap();
                }
                let removes = if remove_first {
                    [LaunchChange::RemoveMakoWrapper, remove_dll("winmm.dll")]
                } else {
                    [remove_dll("winmm.dll"), LaunchChange::RemoveMakoWrapper]
                };
                for change in removes {
                    service.apply_launch(&id, change).unwrap();
                }
                assert_eq!(
                    fake.live_shortcut(sid).unwrap_or_default(),
                    original,
                    "{sid} wf={wrapper_first} rf={remove_first}"
                );
                assert!(service.state().games.is_empty());
            }
        }
    }
    assert_eq!(fs::read(fx.shortcuts_vdf()).unwrap(), before);
}

#[test]
fn a_shortcut_without_a_client_while_steam_runs_is_refused_and_nothing_changes() {
    let fx = Fx::new();
    fx.steam();
    fx.steam_process();
    let (mut service, fake) = fx.service();
    let id = gid(&format!("shortcut:{SHORTCUT_1}"));
    let before = fs::read(fx.shortcuts_vdf()).unwrap();
    let err = service.apply_launch(&id, add_mako(&fx)).unwrap_err();
    assert!(matches!(err, LaunchError::SteamMustClose));
    assert_eq!(fs::read(fx.shortcuts_vdf()).unwrap(), before);
    assert!(fake.calls().is_empty());
    assert!(service.state().games.is_empty());
}

#[test]
fn a_shortcut_with_steam_closed_is_written_to_the_file() {
    let fx = Fx::new();
    fx.steam();
    let (mut service, fake) = fx.service();
    fake.with_cef(&[]);
    let id = gid(&format!("shortcut:{SHORTCUT_1}"));
    let report = service.apply_launch(&id, add_mako(&fx)).unwrap();
    assert_eq!(report.route, Some(ApplyRoute::File));
    let shortcuts = fgsa_steam::shortcuts::read_shortcuts(&fx.shortcuts_vdf()).unwrap();
    let written = shortcuts.iter().find(|s| s.app_id == SHORTCUT_1).unwrap();
    assert!(written.launch_options.contains("mako-launch"));
    assert!(fake.calls().is_empty());
}

#[test]
fn a_rejected_live_write_asks_for_steam_to_be_closed_and_changes_nothing() {
    let fx = Fx::new();
    fx.steam();
    fx.steam_process();
    let (mut service, fake) = fx.service();
    fake.with_cef(&[(200, "FOO=1 %command%")]);
    fake.reject_set();
    let err = service
        .apply_launch(&gid("steam:200"), add_mako(&fx))
        .unwrap_err();
    assert!(matches!(err, LaunchError::SteamMustClose));
    assert_eq!(fake.live(200).unwrap(), "FOO=1 %command%");
    assert!(service.state().games.is_empty());
}

#[test]
fn a_running_launcher_is_refused_and_nothing_changes() {
    let fx = Fx::new();
    fx.heroic(vec![fx.heroic_game("H")]);
    fx.lutris(vec![fx.lutris_game(7, "L")]);
    let (mut service, _) = fx.service();
    let heroic = service
        .game(&gid("heroic:epic:H"))
        .unwrap()
        .write_target()
        .unwrap()
        .launcher_game()
        .unwrap()
        .config_path
        .clone()
        .unwrap();
    let lutris = service
        .game(&gid("lutris:7"))
        .unwrap()
        .write_target()
        .unwrap()
        .launcher_game()
        .unwrap()
        .config_path
        .clone()
        .unwrap();
    let (heroic_before, lutris_before) = (read(&heroic), read(&lutris));

    fx.launcher_process(200, "heroic");
    fx.launcher_process(201, "lutris");
    for (id, launcher) in [
        ("heroic:epic:H", LauncherKind::Heroic),
        ("lutris:7", LauncherKind::Lutris),
    ] {
        for change in [add_mako(&fx), add_dll("winmm.dll")] {
            let err = service.apply_launch(&gid(id), change).unwrap_err();
            assert!(
                matches!(err, LaunchError::LauncherMustClose { launcher: l } if l == launcher),
                "{id}: {err}"
            );
        }
        assert!(matches!(
            service.check_launch_writable(&gid(id)),
            Err(LaunchError::LauncherMustClose { .. })
        ));
    }
    assert_eq!(read(&heroic), heroic_before);
    assert_eq!(read(&lutris), lutris_before);
    assert!(service.state().games.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Removal without a record (an install by the old tools or by hand)
// ---------------------------------------------------------------------------------------------

fn steam_with(fx: &Fx, options: &str) -> (Service, Arc<Fake>) {
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(GameSpec::new(200, "Two").exe("bin/game.exe"));
    steam.launch_option(USER, 200, options);
    steam.build();
    fx.service()
}

#[test]
fn record_less_steam_removal_uses_patterns() {
    let fx = Fx::new();
    let (mut service, _) = steam_with(
        &fx,
        "WINEDLLOVERRIDES=\"winmm=n,b\" FOO=1 \"/opt/My Tools/mako-launch\" %command% -w",
    );
    let id = gid("steam:200");
    let view = service.launch_view(&id).unwrap();
    assert!(view.has_mako_wrapper && view.has_dll_override("winmm"));

    let report = service
        .apply_launch(&id, LaunchChange::RemoveMakoWrapper)
        .unwrap();
    assert_eq!(report.outcome, ApplyOutcome::Removed);
    assert_eq!(report.route, Some(ApplyRoute::File));
    let report = service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
    assert_eq!(report.outcome, ApplyOutcome::Removed);
    assert_eq!(
        service.launch_view(&id).unwrap().raw.as_deref(),
        Some("FOO=1 %command% -w")
    );
}

#[test]
fn record_less_dll_removal_takes_only_an_exact_entry() {
    let fx = Fx::new();
    let (mut service, _) = steam_with(&fx, "WINEDLLOVERRIDES=\"mscoree=d;winmm=n,b\" %command%");
    let id = gid("steam:200");
    let report = service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
    assert_eq!(report.outcome, ApplyOutcome::Removed);
    assert_eq!(
        service.launch_view(&id).unwrap().raw.as_deref(),
        Some("WINEDLLOVERRIDES=\"mscoree=d\" %command%")
    );

    for kept in [
        "WINEDLLOVERRIDES=\"winmm=n\" %command%",
        "WINEDLLOVERRIDES=\"winmm=b,n\" %command%",
        "WINEDLLOVERRIDES=\"winmm=d\" %command%",
        "-skipintro",
    ] {
        let fx = Fx::new();
        let (mut service, _) = steam_with(&fx, kept);
        let report = service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
        assert_eq!(report.outcome, ApplyOutcome::NotPresent, "{kept}");
        assert_eq!(service.launch_view(&id).unwrap().raw.as_deref(), Some(kept));
    }
}

#[test]
fn record_less_launcher_removal_uses_the_files_content() {
    let fx = Fx::new();
    let mako = fx.launcher().to_string_lossy().into_owned();
    fx.heroic(vec![
        fx.heroic_game("H")
            .wrapper("/usr/bin/gamemoderun", "")
            .wrapper(&mako, "")
            .env("WINEDLLOVERRIDES", "winmm=n,b")
            .env("FOO", "1"),
    ]);
    fx.lutris(vec![
        fx.lutris_game(7, "L")
            .prefix_command(&format!("{mako} gamemoderun"))
            .env("WINEDLLOVERRIDES", "mscoree=d;winmm=n,b"),
    ]);
    let (mut service, _) = fx.service();
    for id in ["heroic:epic:H", "lutris:7"] {
        let id = gid(id);
        let view = service.launch_view(&id).unwrap();
        assert!(
            view.has_mako_wrapper && view.has_dll_override("winmm"),
            "{id}"
        );
        let report = service
            .apply_launch(&id, LaunchChange::RemoveMakoWrapper)
            .unwrap();
        assert_eq!(report.route, Some(ApplyRoute::LauncherFile), "{id}");
        service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
        let view = service.launch_view(&id).unwrap();
        assert!(!view.has_mako_wrapper, "{id}");
        assert!(!view.has_dll_override("winmm"), "{id}");
    }
    // What the user had around it stays.
    let view = service.launch_view(&gid("lutris:7")).unwrap();
    assert_eq!(
        view.dll_overrides.get("mscoree").map(String::as_str),
        Some("d")
    );
    let game = service.game(&gid("lutris:7")).unwrap();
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
        text.contains("gamemoderun") && !text.contains("mako-launch"),
        "{text}"
    );
    let game = service.game(&gid("heroic:epic:H")).unwrap();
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
        text.contains("gamemoderun") && text.contains("FOO"),
        "{text}"
    );
    assert!(
        !text.contains("mako-launch") && !text.contains("winmm"),
        "{text}"
    );
}

#[test]
fn removing_what_is_not_there_is_reported_not_failed() {
    let fx = Fx::new();
    fx.steam();
    fx.heroic(vec![fx.heroic_game("H")]);
    let (mut service, _) = fx.service();
    for id in ["steam:300", "heroic:epic:H"] {
        for change in [LaunchChange::RemoveMakoWrapper, remove_dll("winmm.dll")] {
            let report = service.apply_launch(&gid(id), change).unwrap();
            assert_eq!(report.outcome, ApplyOutcome::NotPresent, "{id}");
            assert_eq!(report.route, None);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The write target changes
// ---------------------------------------------------------------------------------------------

#[test]
fn migrating_the_write_target_moves_the_fragments() {
    let fx = Fx::new();
    // A Heroic game and the shortcut that starts it through Heroic (the launcher's settings are
    // the default target).
    let game = fx
        .heroic_game("Fortnite")
        .wrapper("/usr/bin/gamemoderun", "");
    fx.heroic(vec![game]);
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.shortcuts(
        USER,
        vec![Shortcut {
            app_id: SHORTCUT_1,
            app_name: "Fortnite".into(),
            exe: "\"heroic\"".into(),
            launch_options: "--no-gui \"heroic://launch?appName=Fortnite&runner=legendary\"".into(),
            ..Shortcut::default()
        }],
    );
    steam.build();
    fx.install_launcher();

    let (mut service, _) = fx.service();
    let heroic_id = gid("heroic:epic:Fortnite");
    let shortcut_id = gid(&format!("shortcut:{SHORTCUT_1}"));
    let game = service.game(&heroic_id).unwrap();
    assert_eq!(game.write_target().unwrap().id, heroic_id);
    assert!(game.source(&shortcut_id).is_some());
    let heroic_path = game
        .write_target()
        .unwrap()
        .launcher_game()
        .unwrap()
        .config_path
        .clone()
        .unwrap();
    let heroic_before = read(&heroic_path);
    service.apply_launch(&heroic_id, add_mako(&fx)).unwrap();
    service
        .apply_launch(&heroic_id, add_dll("winmm.dll"))
        .unwrap();
    assert_ne!(read(&heroic_path), heroic_before);

    // The user picks the shortcut; the next scan makes it the write target.
    service
        .set_write_target(&heroic_id, Some(shortcut_id.clone()))
        .unwrap();
    service.scan().unwrap();
    assert_eq!(
        service.game(&heroic_id).unwrap().write_target().unwrap().id,
        shortcut_id
    );
    let moved = service
        .migrate_write_target(&heroic_id, &heroic_id)
        .unwrap();
    assert!(moved.mako_wrapper);
    assert_eq!(moved.dll_overrides, ["winmm"]);

    // The launcher's file is as it was; the shortcut carries both fragments.
    assert_eq!(read(&heroic_path), heroic_before);
    let view = service.launch_view(&heroic_id).unwrap();
    assert!(view.has_mako_wrapper && view.has_dll_override("winmm"));
    let raw = view.raw.unwrap();
    assert!(raw.contains("heroic://launch?appName=Fortnite"), "{raw}");
    // Records follow the target.
    let record = service.state().record(&heroic_id).unwrap();
    assert!(record.launch_for(&heroic_id).is_none());
    let launch = record.launch_for(&shortcut_id).unwrap();
    assert_eq!(
        launch.mako_wrapper.as_ref().unwrap().kind,
        RecordKind::SteamWrapper
    );
    assert_eq!(
        launch.dll_override.as_ref().unwrap().kind,
        RecordKind::SteamOverride
    );

    // Moving back restores the shortcut's own text.
    service.set_write_target(&heroic_id, None).unwrap();
    service.scan().unwrap();
    service
        .migrate_write_target(&heroic_id, &shortcut_id)
        .unwrap();
    assert_eq!(
        service.launch_view(&heroic_id).unwrap().raw,
        None,
        "write target is Heroic again"
    );
    let shortcuts = fgsa_steam::shortcuts::read_shortcuts(&fx.shortcuts_vdf()).unwrap();
    assert_eq!(
        shortcuts[0].launch_options,
        "--no-gui \"heroic://launch?appName=Fortnite&runner=legendary\""
    );
    assert!(service.launch_view(&heroic_id).unwrap().has_mako_wrapper);
}

// ---------------------------------------------------------------------------------------------
// Closing Steam
// ---------------------------------------------------------------------------------------------

#[test]
fn close_steam_and_retry_closes_applies_and_starts_steam_again() {
    let fx = Fx::new();
    fx.steam();
    let proc_dir = fx.steam_process();
    let (mut service, fake) = fx.service();
    fake.closes(proc_dir);
    let id = gid("steam:200");
    assert!(matches!(
        service.apply_launch(&id, add_mako(&fx)),
        Err(LaunchError::SteamMustClose)
    ));
    let report = service.close_steam_and_retry(&id, add_mako(&fx)).unwrap();
    assert_eq!(report.route, Some(ApplyRoute::File));
    assert_eq!(fake.calls(), ["shutdown", "start"]);
    assert!(read(&fx.localconfig()).contains("mako-launch"));
    assert!(service.state().record(&id).is_some());
}

#[test]
fn close_steam_and_retry_gives_up_when_steam_does_not_exit() {
    let fx = Fx::new();
    fx.steam();
    fx.steam_process();
    let (mut service, fake) = fx.service();
    let before = read(&fx.localconfig());
    let err = service
        .close_steam_and_retry(&gid("steam:200"), add_mako(&fx))
        .unwrap_err();
    assert!(matches!(err, LaunchError::SteamDidNotClose));
    assert_eq!(fake.calls(), ["shutdown"]);
    assert_eq!(read(&fx.localconfig()), before);
}

#[test]
fn close_steam_and_retry_does_not_start_a_steam_that_was_not_running() {
    let fx = Fx::new();
    fx.steam();
    let (mut service, fake) = fx.service();
    service
        .close_steam_and_retry(&gid("steam:200"), add_mako(&fx))
        .unwrap();
    assert!(fake.calls().is_empty());
}

#[test]
fn unknown_and_sourceless_games_are_refused() {
    let fx = Fx::new();
    fx.steam();
    let (mut service, _) = fx.service();
    assert!(matches!(
        service.apply_launch(&gid("steam:999"), add_mako(&fx)),
        Err(LaunchError::UnknownGame(_))
    ));
    assert!(matches!(
        service.launch_view(&gid("steam:999")),
        Err(LaunchError::UnknownGame(_))
    ));
}

/// A `localconfig.vdf` where app 300 has a node without `LaunchOptions` and app 301 has no node.
fn localconfig_without_keys(fx: &Fx) -> String {
    let text = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\
                \t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\
                \t\t\t\t\t\"300\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"Playtime\"\t\t\"12\"\n\t\t\t\t\t}\n\
                \t\t\t\t\t\"999\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"-x\"\n\t\t\t\t\t}\n\
                \t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";
    write(fx.localconfig(), text);
    text.to_owned()
}

#[test]
fn removing_the_last_fragment_leaves_localconfig_byte_identical() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    for (id, name) in [(300, "Three"), (301, "Four")] {
        steam.add_game(GameSpec::new(id, name).exe("bin/game.exe"));
    }
    steam.build();
    let original = localconfig_without_keys(&fx);
    let (mut service, _) = fx.service();
    for app in ["steam:300", "steam:301"] {
        let id = gid(app);
        for wrapper_first in [true, false] {
            let steps = if wrapper_first {
                [add_mako(&fx), add_dll("winmm.dll")]
            } else {
                [add_dll("winmm.dll"), add_mako(&fx)]
            };
            for step in steps {
                service.apply_launch(&id, step).unwrap();
            }
            assert_ne!(read(&fx.localconfig()), original, "{app}");
            service
                .apply_launch(&id, LaunchChange::RemoveMakoWrapper)
                .unwrap();
            // The options are not empty yet: the key stays.
            assert!(read(&fx.localconfig()).contains("LaunchOptions"), "{app}");
            service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
            assert_eq!(
                read(&fx.localconfig()),
                original,
                "{app} wrapper_first={wrapper_first}"
            );
            assert!(service.state().games.is_empty(), "{app}: records left");
        }
    }
}

#[test]
fn a_key_that_was_there_before_stays_as_an_empty_string() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(GameSpec::new(300, "Three").exe("bin/game.exe"));
    steam.launch_option(USER, 300, "");
    steam.build();
    let original = read(&fx.localconfig());
    let (mut service, _) = fx.service();
    let id = gid("steam:300");
    service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
    service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
    assert_eq!(read(&fx.localconfig()), original);
}

#[test]
fn the_live_route_sets_empty_options_instead_of_removing_the_key() {
    let fx = Fx::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.add_game(GameSpec::new(300, "Three").exe("bin/game.exe"));
    steam.build();
    let (mut service, fake) = fx.service();
    fx.steam_process();
    fake.with_cef(&[(300, "")]);
    let id = gid("steam:300");
    service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
    let report = service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
    assert_eq!(report.route, Some(ApplyRoute::Live));
    assert_eq!(report.options.as_deref(), Some(""));
}

fn launch_records(service: &Service, id: &GameId) -> (bool, bool) {
    let game = service.game(id).unwrap();
    let source = game.write_target().unwrap().id.clone();
    service
        .state()
        .record_for(game)
        .and_then(|r| r.launch_for(&source))
        .map(|l| (l.mako_wrapper.is_some(), l.dll_override.is_some()))
        .unwrap_or((false, false))
}

#[test]
fn a_raw_write_rebases_the_records_of_fragments_that_are_still_there() {
    let fx = Fx::new();
    fx.steam();
    fx.install_launcher();
    let (mut service, _) = fx.service();
    for app in ["steam:200", "shortcut:3000000002"] {
        let id = gid(app);
        service.apply_launch(&id, add_mako(&fx)).unwrap();
        service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
        let current = service.launch_view(&id).unwrap().raw.unwrap();
        let report = service
            .set_launch_options_raw(&id, &format!("{current} -windowed"))
            .unwrap();
        assert_eq!(report.outcome, ApplyOutcome::Added, "{app}");
        assert_eq!(report.route, Some(ApplyRoute::File), "{app}");
        assert_eq!(launch_records(&service, &id), (true, true), "{app}");
        service
            .apply_launch(&id, LaunchChange::RemoveMakoWrapper)
            .unwrap();
        service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
        let after = service.launch_view(&id).unwrap();
        assert!(
            !after.has_mako_wrapper && !after.has_dll_override("winmm"),
            "{app}"
        );
        assert!(after.raw.unwrap().ends_with("-windowed"), "{app}");
        assert!(service.state().games.is_empty(), "{app}");
    }
}

#[test]
fn a_raw_write_drops_the_records_of_fragments_that_are_gone() {
    let fx = Fx::new();
    fx.steam();
    fx.install_launcher();
    let (mut service, _) = fx.service();
    let id = gid("steam:200");
    service.apply_launch(&id, add_mako(&fx)).unwrap();
    service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
    // Without the wrapper: its record goes, the DLL record stays and still restores.
    let current = service.launch_view(&id).unwrap().raw.unwrap();
    let dll_only = fgsa_mako::launch::remove_mako(&current);
    service.set_launch_options_raw(&id, &dll_only).unwrap();
    assert_eq!(launch_records(&service, &id), (false, true));
    let report = service.apply_launch(&id, remove_dll("winmm.dll")).unwrap();
    assert_eq!(report.options.as_deref(), Some("FOO=1 %command%"));
    // Without anything of ours: both records go.
    service.apply_launch(&id, add_mako(&fx)).unwrap();
    service.apply_launch(&id, add_dll("winmm.dll")).unwrap();
    service.set_launch_options_raw(&id, "-plain").unwrap();
    assert_eq!(launch_records(&service, &id), (false, false));
    assert!(service.state().games.is_empty());
    assert_eq!(read(&fx.localconfig()).matches("-plain").count(), 1);
}

#[test]
fn a_raw_write_goes_live_while_steam_runs_and_is_refused_without_a_client() {
    let fx = Fx::new();
    fx.steam();
    let (mut service, fake) = fx.service();
    fx.steam_process();
    let id = gid("steam:300");
    let before = read(&fx.localconfig());
    let err = service.set_launch_options_raw(&id, "-x").unwrap_err();
    assert!(matches!(err, LaunchError::SteamMustClose));
    assert_eq!(read(&fx.localconfig()), before);
    fake.with_cef(&[(300, "")]);
    let report = service.set_launch_options_raw(&id, "-x").unwrap();
    assert_eq!(report.route, Some(ApplyRoute::Live));
    assert_eq!(report.options.as_deref(), Some("-x"));
    let again = service.set_launch_options_raw(&id, "-x").unwrap();
    assert_eq!(again.outcome, ApplyOutcome::AlreadyPresent);
}

#[test]
fn launcher_targets_have_no_options_string() {
    let fx = Fx::new();
    fx.heroic(vec![fx.heroic_game("hg1")]);
    fx.lutris(vec![fx.lutris_game(1, "Lu")]);
    let (mut service, _) = fx.service();
    for id in service
        .games()
        .iter()
        .map(|g| g.id.clone())
        .collect::<Vec<_>>()
    {
        let err = service.set_launch_options_raw(&id, "-x").unwrap_err();
        assert!(matches!(err, LaunchError::NoOptionsString), "{id}");
    }
}

// ---------------------------------------------------------------------------------------------
// The write target changes in one operation
// ---------------------------------------------------------------------------------------------

/// A Heroic game and the shortcut that starts it through Heroic, with MAKO's wrapper and a DLL
/// override on Heroic (the launcher's settings are the default target).
fn heroic_with_shortcut(fx: &Fx) -> (Service, GameId, GameId, PathBuf) {
    let game = fx
        .heroic_game("Fortnite")
        .wrapper("/usr/bin/gamemoderun", "");
    fx.heroic(vec![game]);
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.shortcuts(
        USER,
        vec![Shortcut {
            app_id: SHORTCUT_1,
            app_name: "Fortnite".into(),
            exe: "\"heroic\"".into(),
            launch_options: "--no-gui \"heroic://launch?appName=Fortnite&runner=legendary\"".into(),
            ..Shortcut::default()
        }],
    );
    steam.build();
    fx.install_launcher();
    let (mut service, _) = fx.service();
    let heroic_id = gid("heroic:epic:Fortnite");
    let shortcut_id = gid(&format!("shortcut:{SHORTCUT_1}"));
    let heroic_path = service
        .game(&heroic_id)
        .unwrap()
        .write_target()
        .unwrap()
        .launcher_game()
        .unwrap()
        .config_path
        .clone()
        .unwrap();
    service.apply_launch(&heroic_id, add_mako(fx)).unwrap();
    service
        .apply_launch(&heroic_id, add_dll("winmm.dll"))
        .unwrap();
    (service, heroic_id, shortcut_id, heroic_path)
}

#[test]
fn changing_the_write_target_is_one_operation() {
    let fx = Fx::new();
    let (mut service, heroic_id, shortcut_id, heroic_path) = heroic_with_shortcut(&fx);
    let with_fragments = read(&heroic_path);

    let change = service
        .change_write_target(&heroic_id, &shortcut_id)
        .unwrap();
    assert_eq!(
        (&change.game, &change.old, &change.new),
        (&heroic_id, &heroic_id, &shortcut_id)
    );
    assert!(change.migration.mako_wrapper);
    assert_eq!(change.migration.dll_overrides, ["winmm"]);
    // The choice is recorded and the game is scanned again with the new target.
    assert_eq!(
        service
            .state()
            .record(&heroic_id)
            .unwrap()
            .write_target
            .as_ref(),
        Some(&shortcut_id)
    );
    assert_eq!(
        service.game(&heroic_id).unwrap().write_target().unwrap().id,
        shortcut_id
    );
    // The fragments left Heroic and sit on the shortcut now, with their records.
    assert_ne!(read(&heroic_path), with_fragments);
    let view = service.launch_view(&heroic_id).unwrap();
    assert!(view.has_mako_wrapper && view.has_dll_override("winmm"));
    let record = service.state().record(&heroic_id).unwrap();
    assert!(record.launch_for(&heroic_id).is_none());
    assert!(record.launch_for(&shortcut_id).is_some());

    // And back: the fragments move back.
    let back = service.change_write_target(&heroic_id, &heroic_id).unwrap();
    assert_eq!(
        (back.old, back.new),
        (shortcut_id.clone(), heroic_id.clone())
    );
    assert!(back.migration.mako_wrapper);
    assert_eq!(read(&heroic_path), with_fragments);

    // The same target again moves nothing.
    let same = service.change_write_target(&heroic_id, &heroic_id).unwrap();
    assert_eq!(same.migration, Default::default());
    // Not a source of the game, or not a game at all.
    assert!(matches!(
        service.change_write_target(&heroic_id, &gid("steam:999")),
        Err(fgsa_service::TargetChangeError::Service(
            fgsa_service::ServiceError::InvalidWriteTarget { .. }
        ))
    ));
    assert!(matches!(
        service.change_write_target(&gid("steam:999"), &shortcut_id),
        Err(fgsa_service::TargetChangeError::Service(
            fgsa_service::ServiceError::UnknownGame(_)
        ))
    ));
}

#[test]
fn changing_the_write_target_is_refused_up_front_when_a_target_is_not_writable() {
    let fx = Fx::new();
    let (mut service, heroic_id, shortcut_id, heroic_path) = heroic_with_shortcut(&fx);
    // The shortcut is the target now.
    service
        .change_write_target(&heroic_id, &shortcut_id)
        .unwrap();
    // Heroic runs and would overwrite a change: moving back to it is refused, with nothing
    // changed (the choice, the state, Heroic's file and the shortcut).
    fx.launcher_process(200, "heroic");
    let state_before = service.state().clone();
    let heroic_before = read(&heroic_path);
    let shortcuts_before = read(&fx.shortcuts_vdf());
    let error = service
        .change_write_target(&heroic_id, &heroic_id)
        .unwrap_err();
    assert!(
        matches!(
            error,
            fgsa_service::TargetChangeError::Launch(LaunchError::LauncherMustClose {
                launcher: LauncherKind::Heroic
            })
        ),
        "{error:?}"
    );
    assert_eq!(service.state(), &state_before);
    assert_eq!(
        service.game(&heroic_id).unwrap().write_target().unwrap().id,
        shortcut_id
    );
    assert_eq!(read(&heroic_path), heroic_before);
    assert_eq!(read(&fx.shortcuts_vdf()), shortcuts_before);
    // The same from the other side: the old target is not writable.
    service.set_write_target(&heroic_id, None).unwrap();
    service.scan().unwrap();
    let error = service
        .change_write_target(&heroic_id, &shortcut_id)
        .unwrap_err();
    assert!(
        matches!(
            error,
            fgsa_service::TargetChangeError::Launch(LaunchError::LauncherMustClose { .. })
        ),
        "{error:?}"
    );
    assert_eq!(
        service.game(&heroic_id).unwrap().write_target().unwrap().id,
        heroic_id
    );
}

// ---------------------------------------------------------------------------------------------
// Launcher status (the top bar)
// ---------------------------------------------------------------------------------------------

fn status_of(
    list: &[fgsa_service::launch_apply::LauncherStatusDto],
    launcher: fgsa_service::dto::LauncherGroup,
) -> fgsa_service::launch_apply::LauncherStatusDto {
    *list.iter().find(|s| s.launcher == launcher).unwrap()
}

#[test]
fn launchers_status_reports_found_games_and_write_modes() {
    use fgsa_service::dto::LauncherGroup::{Heroic, Lutris, Steam};
    use fgsa_service::launch_apply::WriteMode::{File, Live, MustClose, NotApplicable};

    // Nothing installed.
    let fx = Fx::new();
    let (service, _) = fx.service();
    let list = service.launchers_status();
    assert_eq!(list.len(), 3);
    for status in &list {
        assert!(!status.found && !status.running && status.games == 0);
        assert_eq!(status.write_mode, NotApplicable);
    }

    // Everything installed, nothing running: file writes everywhere.
    let fx = Fx::new();
    fx.steam();
    fx.heroic(vec![fx.heroic_game("h1")]);
    fx.lutris(vec![fx.lutris_game(1, "L1"), fx.lutris_game(2, "L2")]);
    let (service, fake) = fx.service();
    let list = service.launchers_status();
    let steam = status_of(&list, Steam);
    assert!(steam.found && !steam.flatpak && !steam.running);
    assert_eq!((steam.write_mode, steam.games), (File, 5));
    let heroic = status_of(&list, Heroic);
    assert!(heroic.found && !heroic.running);
    assert_eq!((heroic.write_mode, heroic.games), (File, 1));
    let lutris = status_of(&list, Lutris);
    assert!(lutris.found && !lutris.running);
    assert_eq!((lutris.write_mode, lutris.games), (File, 2));

    // Steam running without the client reachable: must close.
    fx.steam_process();
    let steam = status_of(&service.launchers_status(), Steam);
    assert!(steam.running);
    assert_eq!(steam.write_mode, MustClose);

    // With the client reachable: live.
    fake.with_cef(&[]);
    assert_eq!(
        status_of(&service.launchers_status(), Steam).write_mode,
        Live
    );

    // Heroic and Lutris running: must close; Steam is unaffected.
    fx.launcher_process(200, "heroic");
    fx.launcher_process(201, "lutris");
    let list = service.launchers_status();
    for launcher in [Heroic, Lutris] {
        let status = status_of(&list, launcher);
        assert!(status.running);
        assert_eq!(status.write_mode, MustClose);
    }
    assert_eq!(status_of(&list, Steam).write_mode, Live);
}

#[test]
fn launchers_status_marks_flatpak_installs() {
    use fgsa_service::dto::LauncherGroup::Heroic;
    let fx = Fx::new();
    let flatpak = fx
        .home()
        .join(".var/app/com.heroicgameslauncher.hgl/config/heroic");
    fgsa_testkit::mkdir(&flatpak);
    let (service, _) = fx.service();
    let heroic = status_of(&service.launchers_status(), Heroic);
    assert!(heroic.found && heroic.flatpak);
}

// ---------------------------------------------------------------------------------------------
// Game details
// ---------------------------------------------------------------------------------------------

#[test]
fn details_of_a_steam_game_name_its_proton_prefix_and_launch_view() {
    let fx = Fx::new();
    fx.steam();
    mkdir(fx.steam_root().join("steamapps/compatdata/200/pfx/drive_c"));
    let (service, _fake) = fx.service();
    let details = service.game_details(&gid("steam:200")).unwrap();
    assert_eq!(
        details.wine_prefix.as_deref(),
        Some(
            fx.steam_root()
                .join("steamapps/compatdata/200/pfx")
                .as_path()
        )
    );
    assert_eq!(details.sources.len(), 1);
    let source = &details.sources[0];
    assert_eq!(source.id, gid("steam:200"));
    assert_eq!(source.badge, fgsa_service::dto::BadgeKind::Steam);
    assert_eq!(source.launch.raw.as_deref(), Some("FOO=1 %command%"));
    assert!(!source.launch.has_mako_wrapper);
    assert!(
        source
            .folder
            .as_ref()
            .unwrap()
            .ends_with("steamapps/common/Two")
    );
    assert!(details.mako.is_none());
    // No prefix folder: none reported.
    let none = service.game_details(&gid("steam:300")).unwrap();
    assert_eq!(none.wine_prefix, None);
    assert!(matches!(
        service.game_details(&gid("steam:999")),
        Err(LaunchError::UnknownGame(_))
    ));
}

#[test]
fn details_of_a_launcher_game_use_its_prefix_dir() {
    let fx = Fx::new();
    let prefix = fx.home().join("Prefixes/h1");
    mkdir(prefix.join("drive_c"));
    fx.heroic(vec![fx.heroic_game("h1").prefix(&prefix)]);
    let (service, _fake) = fx.service();
    let id = service
        .games()
        .into_iter()
        .find(|g| g.title == "Heroic h1")
        .unwrap()
        .id;
    let details = service.game_details(&id).unwrap();
    assert_eq!(details.wine_prefix.as_deref(), Some(prefix.as_path()));
    assert_eq!(details.sources.len(), 1);
    assert!(details.sources[0].write_target);
    assert_eq!(
        details.sources[0].badge,
        fgsa_service::dto::BadgeKind::HeroicEpic
    );
}

#[test]
fn close_steam_and_retry_is_refused_when_steam_cannot_be_closed() {
    let fx = Fx::new();
    fx.steam();
    let (mut service, fake) = fx.service();
    service.set_steam_close_allowed(false);
    let before = fs::read(fx.localconfig()).unwrap();
    let id = gid("steam:200");
    let err = service
        .close_steam_and_retry(&id, add_mako(&fx))
        .unwrap_err();
    assert!(matches!(err, LaunchError::SteamCloseUnsupported));
    assert!(matches!(
        service.shutdown_steam(),
        Err(LaunchError::SteamCloseUnsupported)
    ));
    assert_eq!(fs::read(fx.localconfig()).unwrap(), before);
    assert!(fake.calls().is_empty());
}

// ---------------------------------------------------------------------------------------------
// Repeated %command%
// ---------------------------------------------------------------------------------------------

#[test]
fn single_command_keeps_wrappers_in_front_and_arguments_behind() {
    use fgsa_service::launch_apply::single_command;
    let cases = [
        // What another tool appended after the user's own `... %command%`.
        (
            r#"WINEDLLOVERRIDES="xinput1_4=n,b" %command% ~/.local/bin/mako-launch %command%"#,
            Some(r#"WINEDLLOVERRIDES="xinput1_4=n,b" ~/.local/bin/mako-launch %command%"#),
        ),
        ("%command% -windowed %command%", Some("%command% -windowed")),
        (
            "FOO=1 %command% mako-launch -- %command% -dx12",
            Some("FOO=1 mako-launch -- %command% -dx12"),
        ),
        ("%command% %command% %command%", Some("%command%")),
        (
            "%command% \"/a b/wrap\" -x %command%",
            Some("\"/a b/wrap\" %command% -x"),
        ),
        // A quoted %command% is a word of its own only when it stands alone.
        ("echo '%command% %command%' %command%", None),
        ("FOO=1 %command% -windowed", None),
        ("-windowed", None),
        ("", None),
    ];
    for (input, expected) in cases {
        assert_eq!(single_command(input).as_deref(), expected, "{input}");
    }
}

#[test]
fn fix_command_writes_the_options_with_one_command() {
    let fx = Fx::new();
    fx.steam();
    fx.install_launcher();
    let (mut service, _) = fx.service();
    let id = gid("steam:200");
    let doubled =
        r#"WINEDLLOVERRIDES="xinput1_4=n,b" %command% ~/.local/bin/mako-launch %command%"#;
    service.set_launch_options_raw(&id, doubled).unwrap();
    let view = service.launch_view(&id).unwrap();
    let fixed = r#"WINEDLLOVERRIDES="xinput1_4=n,b" ~/.local/bin/mako-launch %command%"#;
    assert_eq!(view.command_fix.as_deref(), Some(fixed));

    let report = service.fix_launch_command(&id).unwrap();
    assert_eq!(report.outcome, ApplyOutcome::Added);
    assert_eq!(report.options.as_deref(), Some(fixed));
    let view = service.launch_view(&id).unwrap();
    assert_eq!(view.raw.as_deref(), Some(fixed));
    assert_eq!(view.command_fix, None);
    assert!(view.has_mako_wrapper);

    // Nothing left to fix: nothing is written.
    let again = service.fix_launch_command(&id).unwrap();
    assert_eq!(again.outcome, ApplyOutcome::AlreadyPresent);
}
