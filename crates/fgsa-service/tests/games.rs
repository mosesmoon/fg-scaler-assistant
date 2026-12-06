#![allow(clippy::unwrap_used)]
//! Scan, merge rule, manual folder, layout cache, compat lookup, DTO assembly, search / filter /
//! sort and the state file.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use fgsa_scaler::dlloverride::{self, OverrideRecord};
use fgsa_scaler::foreign::DETECTION_VERSION;
use fgsa_scaler::layout::{LAYOUT_VERSION, Upscaler};
use fgsa_service::dto::{
    BadgeKind, BuiltinUpscaler, CardStatus, FgSlot, FgSummary, FolderOrigin, FrameGenModel,
    GameDto, GameFilter, GamePlatform, IssueKind, LauncherBadge, LauncherGroup, StatusFilter,
    UnavailableReason, UpscaleBlock, UpscaleSlot, WarningCode,
};
use fgsa_service::games::{
    self, Availability, DirectMatch, GameId, LaunchKind, ShortcutLink, SourceKind,
};
use fgsa_service::{AppState, RecordKind, Service, ServiceEnv, ServiceError, StoredRecord};
use fgsa_testkit::launchers::{
    FakeHeroic, FakeLutris, HeroicGame, HeroicStore, LutrisGame, LutrisLayout, heroic_native_root,
};
use fgsa_testkit::steam::{AppInfoEntry, FakeSteam, GameSpec, Shortcut};
use fgsa_testkit::{TestDir, mkdir, write};
use fgsa_updater::manifest::CompatDb;
use serde_json::json;

const USER: u32 = 12345;

struct Fixture {
    _dir: TestDir,
    env: ServiceEnv,
}

impl Fixture {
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

    fn games_dir(&self) -> PathBuf {
        self.home().join("Games")
    }

    fn service(&self) -> Service {
        Service::open(self.env.clone()).unwrap()
    }
}

fn ids(games: &[games::Game]) -> Vec<String> {
    games.iter().map(|g| g.id.to_string()).collect()
}

fn find<'a>(games: &'a [games::Game], id: &str) -> &'a games::Game {
    games
        .iter()
        .find(|g| g.id.as_str() == id)
        .unwrap_or_else(|| panic!("{id} not found in {:?}", ids(games)))
}

fn dto<'a>(list: &'a [GameDto], id: &str) -> &'a GameDto {
    list.iter().find(|g| g.id.as_str() == id).unwrap()
}

/// A Heroic Epic game with DLSS in `bin/`.
fn heroic_game(fx: &Fixture, app: &str, title: &str) -> (HeroicGame, PathBuf) {
    let dir = fx.games_dir().join("Heroic").join(title);
    write(dir.join("bin/nvngx_dlss.dll"), b"MZ NVIDIA DLSS");
    (
        HeroicGame::new(HeroicStore::Epic, app, title, &dir).exe("bin/game.exe"),
        dir,
    )
}

fn shortcut(app_id: u32, name: &str, exe: &str, start_dir: &str, options: &str) -> Shortcut {
    Shortcut {
        app_id,
        app_name: name.into(),
        exe: format!("\"{exe}\""),
        start_dir: format!("\"{start_dir}\""),
        launch_options: options.into(),
        ..Shortcut::default()
    }
}

fn steam_with_shortcuts(fx: &Fixture, shortcuts: Vec<Shortcut>) {
    let mut steam = FakeSteam::new(fx.steam_root());
    steam.shortcuts(USER, shortcuts);
    steam.build();
}

fn source_kinds(game: &games::Game) -> Vec<SourceKind> {
    game.sources.iter().map(|s| s.kind).collect()
}

// ---------------------------------------------------------------------------------------------
// Libraries
// ---------------------------------------------------------------------------------------------

#[test]
fn steam_only_library() {
    let fx = Fixture::new();
    let mut steam = FakeSteam::standard(fx.steam_root());
    steam.appinfo(AppInfoEntry::new(100, "FsrGame", "Game").localized("tchinese", "超解析遊戲"));
    steam.appinfo(AppInfoEntry::new(200, "DlssGame", "Game"));
    steam.appinfo(AppInfoEntry::new(300, "PlainGame", "Game"));
    steam.build();
    let mut service = fx.service();
    let scan = service.scan().unwrap();
    assert_eq!(ids(&scan.games), ["steam:200", "steam:100", "steam:300"]);
    assert!(scan.launchers.steam && !scan.launchers.heroic && !scan.launchers.lutris);
    assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);

    let fsr = find(&scan.games, "steam:100");
    assert_eq!(fsr.sources.len(), 1);
    assert_eq!(fsr.sources[0].launch, LaunchKind::SteamLaunchOptions);
    assert!(fsr.sources[0].write_target);
    assert_eq!(fsr.folder_origin, FolderOrigin::Launcher);
    assert_eq!(fsr.platform, GamePlatform::Windows);
    assert_eq!(fsr.availability, Availability::Available);
    let layout = fsr.layout.as_ref().unwrap();
    assert!(layout.has_fsr31() && layout.inputs.contains(&Upscaler::Dlss));
    assert_eq!(fsr.localized_title(Some("zh_TW")), "超解析遊戲");
    assert_eq!(fsr.localized_title(Some("ja")), "FsrGame");

    service
        .update_state(|s| s.settings.language = Some("zh_TW".into()))
        .unwrap();
    let list = service.games();
    let fsr = dto(&list, "steam:100");
    assert_eq!(fsr.display_title, "超解析遊戲");
    assert_eq!(fsr.badges.len(), 1);
    assert_eq!(fsr.badges[0].kind, BadgeKind::Steam);
    assert!(fsr.badges[0].write_target);
    assert_eq!(fsr.status, CardStatus::NotConfigured);
    assert_eq!(fsr.frame_generation, FgSlot::Off);
    assert_eq!(fsr.upscaling, UpscaleSlot::None);
    assert!(fsr.can_upscale);
    assert!(fsr.builtin_upscalers.contains(&BuiltinUpscaler::Fsr31));
    let wt = fsr.write_target.as_ref().unwrap();
    assert_eq!(wt.launch, LaunchKind::SteamLaunchOptions);
    assert!(!wt.user_chosen);

    let dlss = dto(&list, "steam:200");
    assert_eq!(
        dlss.anti_cheat,
        [fgsa_service::dto::AntiCheatVendor::EasyAntiCheat]
    );
    let plain = dto(&list, "steam:300");
    assert!(!plain.can_upscale);
    assert!(matches!(plain.upscaling, UpscaleSlot::Unavailable { .. }));
    // Default order: can be upscaled first, then the rest; by title inside a group.
    let order: Vec<&str> = list.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(order, ["steam:200", "steam:100", "steam:300"]);

    let summary = service.summary();
    assert!(summary.scanned);
    assert_eq!(summary.counts.all, 3);
    assert_eq!(summary.counts.steam, 3);
    assert_eq!(summary.counts.not_configured, 3);
}

#[test]
fn heroic_and_lutris_games() {
    let fx = Fixture::new();
    let (game, heroic_dir) = heroic_game(&fx, "Abc", "Heroic Game");
    FakeHeroic::new(heroic_native_root(fx.home()))
        .add_game(game)
        .build();
    let lutris_dir = fx.games_dir().join("lutris-game");
    let mut lutris = FakeLutris::native(fx.home(), LutrisLayout::ConfigDir);
    lutris.add_game(LutrisGame::new(7, "Lutris Game", "wine", &lutris_dir));
    lutris.build();

    let mut service = fx.service();
    let scan = service.scan().unwrap();
    assert_eq!(ids(&scan.games), ["heroic:epic:Abc", "lutris:7"]);
    assert!(!scan.launchers.steam && scan.launchers.heroic && scan.launchers.lutris);

    let heroic = find(&scan.games, "heroic:epic:Abc");
    assert_eq!(source_kinds(heroic), [SourceKind::Heroic]);
    assert_eq!(heroic.sources[0].launch, LaunchKind::HeroicConfig);
    assert_eq!(heroic.folder.as_deref(), Some(heroic_dir.as_path()));
    assert!(
        heroic
            .layout
            .as_ref()
            .unwrap()
            .inputs
            .contains(&Upscaler::Dlss)
    );
    assert_eq!(heroic.launch_entries.len(), 1);
    assert_eq!(heroic.launch_entries[0].executable, "bin/game.exe");

    let lutris = find(&scan.games, "lutris:7");
    assert_eq!(lutris.sources[0].launch, LaunchKind::LutrisConfig);
    assert_eq!(lutris.title, "Lutris Game");

    let list = service.games();
    assert_eq!(
        dto(&list, "heroic:epic:Abc").badges[0].kind,
        BadgeKind::HeroicEpic
    );
    assert_eq!(dto(&list, "lutris:7").badges[0].kind, BadgeKind::Lutris);
    let summary = service.summary();
    assert_eq!(
        (
            summary.counts.heroic,
            summary.counts.lutris,
            summary.counts.steam
        ),
        (1, 1, 0)
    );
}

// ---------------------------------------------------------------------------------------------
// Merge rule
// ---------------------------------------------------------------------------------------------

#[test]
fn shortcut_starting_heroic_is_merged_and_writes_to_heroic() {
    let fx = Fixture::new();
    let (a, _) = heroic_game(&fx, "Abc", "Game A");
    let (b, _) = heroic_game(&fx, "Def", "Game B");
    let (c, _) = heroic_game(&fx, "Ghi", "Game C");
    FakeHeroic::new(heroic_native_root(fx.home()))
        .add_game(a)
        .add_game(b)
        .add_game(c)
        .build();
    let wrapper = fx
        .home()
        .join(".local/share/applications/heroic-steam-shortcuts/legendary-Ghi.desktop");
    write(&wrapper, "[Desktop Entry]\n");
    steam_with_shortcuts(
        &fx,
        vec![
            // Native Heroic, as "Add to Steam" writes it.
            shortcut(
                3_000_000_001,
                "Game A",
                "/opt/Heroic/heroic",
                "/opt/Heroic",
                "--no-gui --no-sandbox \"heroic://launch?appName=Abc&runner=legendary\"",
            ),
            // Heroic Flatpak.
            shortcut(
                3_000_000_002,
                "Game B",
                "flatpak",
                &fx.home().to_string_lossy(),
                "run com.heroicgameslauncher.hgl --no-gui --no-sandbox \"heroic://launch?appName=Def&runner=legendary\"",
            ),
            // Heroic's URL-handler wrapper.
            shortcut(3_000_000_003, "Game C", &wrapper.to_string_lossy(), "", ""),
            // The Heroic app itself is not a game and is not listed.
            shortcut(
                3_000_000_004,
                "Heroic Games Launcher",
                "/opt/Heroic/heroic",
                "/opt/Heroic",
                "",
            ),
        ],
    );
    let mut service = fx.service();
    let scan = service.scan().unwrap();
    assert_eq!(scan.games.len(), 3, "{:?}", ids(&scan.games));
    for (id, shortcut_id) in [
        ("heroic:epic:Abc", "shortcut:3000000001"),
        ("heroic:epic:Def", "shortcut:3000000002"),
        ("heroic:epic:Ghi", "shortcut:3000000003"),
    ] {
        let game = find(&scan.games, id);
        assert_eq!(
            source_kinds(game),
            [SourceKind::Heroic, SourceKind::Shortcut]
        );
        assert_eq!(game.sources[1].id.as_str(), shortcut_id);
        assert_eq!(game.sources[1].link, Some(ShortcutLink::ViaLauncher));
        let target = game.write_target().unwrap();
        assert_eq!(target.launch, LaunchKind::HeroicConfig, "{id}");
        assert_eq!(game.default_write_target.as_ref(), Some(&target.id));
        assert_eq!(game.folder_origin, FolderOrigin::Launcher);
    }
    let list = service.games();
    let a = dto(&list, "heroic:epic:Abc");
    let badges: Vec<(BadgeKind, bool)> =
        a.badges.iter().map(|b| (b.kind, b.write_target)).collect();
    assert_eq!(
        badges,
        [(BadgeKind::HeroicEpic, true), (BadgeKind::Shortcut, false)]
    );
    // Counted under both launchers.
    let summary = service.summary();
    assert_eq!((summary.counts.steam, summary.counts.heroic), (3, 3));
}

#[test]
fn shortcut_starting_the_game_directly_is_merged_and_writes_to_the_shortcut() {
    let fx = Fixture::new();
    let (a, dir_a) = heroic_game(&fx, "Abc", "Game A");
    let (b, dir_b) = heroic_game(&fx, "Def", "Game B");
    let (c, dir_c) = heroic_game(&fx, "Ghi", "Game C");
    write(dir_b.join("bin/other.exe"), b"MZ");
    FakeHeroic::new(heroic_native_root(fx.home()))
        .add_game(a)
        .add_game(b)
        .add_game(c)
        .build();
    let exe_a = dir_a.join("bin/game.exe");
    let exe_b = dir_b.join("bin/other.exe");
    steam_with_shortcuts(
        &fx,
        vec![
            shortcut(
                3_000_000_001,
                "A",
                &exe_a.to_string_lossy(),
                &dir_a.join("bin").to_string_lossy(),
                "",
            ),
            shortcut(
                3_000_000_002,
                "B",
                &exe_b.to_string_lossy(),
                &dir_b.join("bin").to_string_lossy(),
                "",
            ),
            shortcut(
                3_000_000_003,
                "C",
                "/usr/bin/env",
                &dir_c.join("bin").to_string_lossy(),
                "",
            ),
        ],
    );
    let mut service = fx.service();
    let scan = service.scan().unwrap();
    assert_eq!(scan.games.len(), 3, "{:?}", ids(&scan.games));
    for (id, expected) in [
        ("heroic:epic:Abc", DirectMatch::Executable),
        ("heroic:epic:Def", DirectMatch::ExeInFolder),
        ("heroic:epic:Ghi", DirectMatch::StartDirInFolder),
    ] {
        let game = find(&scan.games, id);
        assert_eq!(
            source_kinds(game),
            [SourceKind::Heroic, SourceKind::Shortcut]
        );
        assert_eq!(game.sources[1].link, Some(ShortcutLink::Direct(expected)));
        let target = game.write_target().unwrap();
        assert_eq!(target.launch, LaunchKind::ShortcutLaunchOptions, "{id}");
        assert_eq!(target.kind, SourceKind::Shortcut);
    }
    // The write target's executable guides detection.
    let b = find(&scan.games, "heroic:epic:Def");
    assert_eq!(b.launch_entries[0].executable, "bin/other.exe");

    // The user overrides the write target; it survives a rescan and shows in the DTO.
    let id = GameId::parse("heroic:epic:Abc").unwrap();
    let heroic = GameId::parse("heroic:epic:Abc").unwrap();
    service.set_write_target(&id, Some(heroic.clone())).unwrap();
    let err = service
        .set_write_target(&id, Some(GameId::steam(1)))
        .unwrap_err();
    assert!(matches!(err, ServiceError::InvalidWriteTarget { .. }));
    let scan = service.scan().unwrap();
    let a = find(&scan.games, "heroic:epic:Abc");
    assert_eq!(a.write_target().unwrap().id, heroic);
    assert_eq!(
        a.default_write_target.as_ref().unwrap().as_str(),
        "shortcut:3000000001"
    );
    let list = service.games();
    let wt = dto(&list, "heroic:epic:Abc").write_target.clone().unwrap();
    assert!(wt.user_chosen);
    assert_eq!(wt.launch, LaunchKind::HeroicConfig);
    assert_eq!(wt.default_source.as_str(), "shortcut:3000000001");
    assert_eq!(wt.choices.len(), 2);
    // Back to the default rule.
    service.set_write_target(&id, None).unwrap();
    let scan = service.scan().unwrap();
    let a = find(&scan.games, "heroic:epic:Abc");
    assert_eq!(a.write_target().unwrap().kind, SourceKind::Shortcut);
}

#[test]
fn lutris_shortcuts_are_merged() {
    let fx = Fixture::new();
    let dir7 = fx.games_dir().join("seven");
    let dir8 = fx.games_dir().join("eight");
    let mut lutris = FakeLutris::native(fx.home(), LutrisLayout::ConfigDir);
    lutris.add_game(LutrisGame::new(7, "Seven Game", "wine", &dir7));
    lutris.add_game(LutrisGame::new(8, "Eight Game", "wine", &dir8));
    lutris.build();
    let script = fx
        .home()
        .join(".local/share/applications/lutris-eight-game.sh");
    steam_with_shortcuts(
        &fx,
        vec![
            shortcut(
                3_000_000_007,
                "Seven Game",
                "lutris",
                &fx.home().to_string_lossy(),
                "'lutris:rungameid/7'",
            ),
            shortcut(
                3_000_000_008,
                "Eight Game",
                &script.to_string_lossy(),
                &fx.home()
                    .join(".local/share/applications")
                    .to_string_lossy(),
                "'lutris:rungameid/8'",
            ),
        ],
    );
    let mut service = fx.service();
    let scan = service.scan().unwrap();
    assert_eq!(ids(&scan.games), ["lutris:8", "lutris:7"]);
    let seven = find(&scan.games, "lutris:7");
    assert_eq!(seven.sources[1].link, Some(ShortcutLink::ViaLauncher));
    assert_eq!(
        seven.write_target().unwrap().launch,
        LaunchKind::LutrisConfig
    );
    let eight = find(&scan.games, "lutris:8");
    assert_eq!(eight.sources[1].link, Some(ShortcutLink::LutrisScript));
    assert_eq!(
        eight.write_target().unwrap().launch,
        LaunchKind::ShortcutLaunchOptions
    );
}

#[test]
fn entries_sharing_a_folder_without_a_link_are_not_merged() {
    let fx = Fixture::new();
    let shared = fx.games_dir().join("Shared");
    write(shared.join("game.exe"), b"MZ");
    FakeHeroic::new(heroic_native_root(fx.home()))
        .add_game(HeroicGame::new(HeroicStore::Gog, "1234", "Shared Game", &shared).exe("game.exe"))
        .build();
    let mut lutris = FakeLutris::native(fx.home(), LutrisLayout::ConfigDir);
    lutris
        .add_game(LutrisGame::new(3, "Shared Game", "wine", &shared).exe(&shared.join("game.exe")));
    lutris.build();
    steam_with_shortcuts(
        &fx,
        vec![
            // Start folder is the parent of the game folder: no relation.
            shortcut(
                3_000_000_010,
                "Games folder tool",
                "/usr/bin/true",
                &fx.games_dir().to_string_lossy(),
                "",
            ),
            // Inside the folder both launcher games share: ambiguous, not merged.
            shortcut(
                3_000_000_011,
                "Shared Game",
                &shared.join("game.exe").to_string_lossy(),
                &shared.to_string_lossy(),
                "",
            ),
        ],
    );
    let mut service = fx.service();
    let scan = service.scan().unwrap();
    let mut found = ids(&scan.games);
    found.sort();
    assert_eq!(
        found,
        ["heroic:gog:1234", "lutris:3", "shortcut:3000000011"]
    );
    for game in &scan.games {
        assert_eq!(game.sources.len(), 1, "{}", game.id);
    }
    let ambiguous: Vec<_> = scan
        .warnings
        .iter()
        .filter(|w| w.code == WarningCode::AmbiguousShortcut)
        .collect();
    assert_eq!(ambiguous.len(), 1);
    assert_eq!(
        ambiguous[0].game.as_ref().unwrap().as_str(),
        "shortcut:3000000011"
    );
    // The shortcut keeps its own folder.
    let own = find(&scan.games, "shortcut:3000000011");
    assert_eq!(own.folder.as_deref(), Some(shared.as_path()));
    assert_eq!(own.folder_origin, FolderOrigin::ShortcutExe);
}

// ---------------------------------------------------------------------------------------------
// Manual folder
// ---------------------------------------------------------------------------------------------

#[test]
fn manual_folder_for_a_store_client_shortcut() {
    let fx = Fixture::new();
    let client = fx.home().join("Prefix/drive_c/EA/EADesktop.exe");
    write(&client, b"MZ");
    steam_with_shortcuts(
        &fx,
        vec![shortcut(
            3_000_000_020,
            "EA Game",
            &client.to_string_lossy(),
            &client.parent().unwrap().to_string_lossy(),
            "",
        )],
    );
    let mut service = fx.service();
    let scan = service.scan().unwrap();
    let game = find(&scan.games, "shortcut:3000000020");
    assert_eq!(game.folder, None);
    assert_eq!(
        game.availability,
        Availability::Unavailable(UnavailableReason::FolderUnknown)
    );
    let list = service.games();
    let card = dto(&list, "shortcut:3000000020");
    assert_eq!(
        card.status,
        CardStatus::Unavailable {
            reason: UnavailableReason::FolderUnknown
        }
    );
    assert_eq!(
        card.upscaling,
        UpscaleSlot::Unavailable {
            reason: UpscaleBlock::FolderUnknown
        }
    );

    let id = GameId::shortcut(3_000_000_020);
    let missing = fx.home().join("nowhere");
    assert!(matches!(
        service.set_manual_folder(&id, Some(missing)),
        Err(ServiceError::FolderMissing(_))
    ));
    let folder = fx.games_dir().join("EA Game");
    write(folder.join("Binaries/game.exe"), b"MZ");
    write(folder.join("Binaries/nvngx_dlss.dll"), b"MZ NVIDIA DLSS");
    service
        .set_manual_folder(&id, Some(folder.clone()))
        .unwrap();
    assert_eq!(
        service
            .state()
            .record(&id)
            .unwrap()
            .manual_folder
            .as_deref(),
        Some(folder.as_path())
    );
    let scan = service.scan().unwrap();
    let game = find(&scan.games, "shortcut:3000000020");
    assert_eq!(game.folder.as_deref(), Some(folder.as_path()));
    assert_eq!(game.folder_origin, FolderOrigin::Manual);
    assert!(
        game.layout
            .as_ref()
            .unwrap()
            .inputs
            .contains(&Upscaler::Dlss)
    );
    let list = service.games();
    let card = dto(&list, "shortcut:3000000020");
    assert_eq!(card.status, CardStatus::NotConfigured);
    assert!(card.can_upscale);

    // A manual folder that disappears is reported and the detected folder is used again.
    std::fs::remove_dir_all(&folder).unwrap();
    let scan = service.scan().unwrap();
    assert!(
        scan.warnings
            .iter()
            .any(|w| w.code == WarningCode::ManualFolderMissing)
    );
    assert_eq!(find(&scan.games, "shortcut:3000000020").folder, None);
    // Clearing it removes the now empty record.
    service.set_manual_folder(&id, None).unwrap();
    assert!(service.state().record(&id).is_none());
}

// ---------------------------------------------------------------------------------------------
// Layout cache
// ---------------------------------------------------------------------------------------------

fn touch(dir: &Path, when: SystemTime) {
    File::open(dir).unwrap().set_modified(when).unwrap();
}

#[test]
fn layout_cache_hit_and_invalidation() {
    let fx = Fixture::new();
    FakeSteam::standard(fx.steam_root()).build();
    let mut service = fx.service();
    let stats = service.scan().unwrap().stats;
    assert_eq!((stats.layouts_scanned, stats.layouts_cached), (3, 0));
    let entry = service
        .state()
        .layout_cache
        .get(&GameId::steam(100))
        .unwrap();
    assert_eq!(entry.version, LAYOUT_VERSION);

    // Nothing changed: every layout comes from the cache.
    let stats = service.scan().unwrap().stats;
    assert_eq!((stats.layouts_scanned, stats.layouts_cached), (0, 3));

    // A file deep in the tree does not touch any stamped folder: still cached (stale).
    let game = fx.steam_root().join("steamapps/common/FsrGame");
    write(game.join("Engine/Plugins/XeSS/libxess.dll"), b"MZ XeSS");
    let scan = service.scan().unwrap();
    assert_eq!(scan.stats.layouts_cached, 3);
    let layout = find(&scan.games, "steam:100").layout.clone().unwrap();
    assert!(!layout.inputs.contains(&Upscaler::Xess));

    // The game folder's modification time changes: that game is scanned again.
    touch(&game, SystemTime::now() + Duration::from_secs(60));
    let scan = service.scan().unwrap();
    assert_eq!(
        (scan.stats.layouts_scanned, scan.stats.layouts_cached),
        (1, 2)
    );
    let layout = find(&scan.games, "steam:100").layout.clone().unwrap();
    assert!(layout.inputs.contains(&Upscaler::Xess));

    // A cache entry of another layout version is ignored.
    service
        .update_state(|s| {
            s.layout_cache.get_mut(&GameId::steam(300)).unwrap().version = LAYOUT_VERSION + 1;
        })
        .unwrap();
    let stats = service.scan().unwrap().stats;
    assert_eq!((stats.layouts_scanned, stats.layouts_cached), (1, 2));

    // So is one whose installs were detected under other rules (0: written before the field
    // existed), or a changed rule would never reach a game whose folder stays untouched.
    service
        .update_state(|s| {
            s.layout_cache
                .get_mut(&GameId::steam(300))
                .unwrap()
                .foreign_version = 0;
        })
        .unwrap();
    let stats = service.scan().unwrap().stats;
    assert_eq!((stats.layouts_scanned, stats.layouts_cached), (1, 2));
    let entry = &service.state().layout_cache[&GameId::steam(300)];
    assert_eq!(entry.foreign_version, DETECTION_VERSION);

    // The cache survives reopening the service.
    drop(service);
    let mut service = fx.service();
    let stats = service.scan().unwrap().stats;
    assert_eq!((stats.layouts_scanned, stats.layouts_cached), (0, 3));
}

// ---------------------------------------------------------------------------------------------
// Compat
// ---------------------------------------------------------------------------------------------

#[test]
fn compat_lookup_by_app_id_then_title() {
    let fx = Fixture::new();
    FakeSteam::standard(fx.steam_root()).build();
    let (game, _) = heroic_game(&fx, "Abc", "Plain-Game: Remastered");
    FakeHeroic::new(heroic_native_root(fx.home()))
        .add_game(game)
        .build();
    let compat = CompatDb::parse(
        &json!({
            "schema": 1,
            "games": {
                "100": {"optiscaler_name": "winmm.dll"},
                "dlssgame": {"optiscaler_name": "version.dll"},
                "200": {"hide": ["helixsr"]},
                "plaingameremastered": {"notes_key": "compat.note.x"}
            }
        })
        .to_string(),
    )
    .unwrap();
    let mut service = fx.service();
    service.set_compat(compat);
    let scan = service.scan().unwrap();
    let by_id = find(&scan.games, "steam:100").compat.clone().unwrap();
    assert_eq!(by_id.optiscaler_name.as_deref(), Some("winmm.dll"));
    // The app id wins over the title.
    let dlss = find(&scan.games, "steam:200").compat.clone().unwrap();
    assert_eq!(dlss.hide, ["helixsr"]);
    assert_eq!(dlss.optiscaler_name, None);
    // A non-Steam game by normalised title.
    let heroic = find(&scan.games, "heroic:epic:Abc").compat.clone().unwrap();
    assert_eq!(heroic.notes_key.as_deref(), Some("compat.note.x"));
    assert!(find(&scan.games, "steam:300").compat.is_none());
    let list = service.games();
    assert_eq!(
        dto(&list, "steam:100")
            .compat
            .as_ref()
            .unwrap()
            .optiscaler_name
            .as_deref(),
        Some("winmm.dll")
    );
}

// ---------------------------------------------------------------------------------------------
// Slots and status from disk
// ---------------------------------------------------------------------------------------------

#[test]
fn slots_and_status_from_disk() {
    let fx = Fixture::new();
    let mut steam = FakeSteam::new(fx.steam_root());
    steam
        .add_game(
            GameSpec::new(100, "MakoGame")
                .exe("bin/game.exe")
                .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"]),
        )
        .add_game(GameSpec::new(200, "WrapperGame").exe("bin/wrap.exe"))
        .add_game(GameSpec::new(300, "ProfileGame").exe("bin/prof.exe"))
        .add_game(
            GameSpec::new(400, "ScalerGame")
                .exe("bin/scaler.exe")
                .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"]),
        )
        .launch_option(USER, 100, "~/.local/bin/mako-launch %command%")
        .launch_option(USER, 200, "-dx12 ~/.local/bin/mako-launch %command%")
        .launch_option(USER, 400, "%command%");
    steam.build();
    let mako = fx.env.mako_config_dir();
    write(
        mako.join("conf.toml"),
        "[[profile]]\nname = \"mako\"\nactive_in = []\n\n\
         [[profile]]\nname = \"mako-game\"\nactive_in = [\"game.exe\"]\nadaptive = true\ntarget_fps = 90\n\n\
         [[profile]]\nname = \"profile-game\"\nactive_in = [\"prof.exe\"]\n",
    );
    write(
        mako.join("profile-metadata.json"),
        json!({
            "profiles": {
                "mako-game": {"captured_processes": ["game.exe"], "display_name": "MakoGame", "kind": "game", "steam_app_id": "100"},
                "profile-game": {"captured_processes": ["prof.exe"], "display_name": "ProfileGame", "kind": "game", "steam_app_id": "300"}
            },
            "version": 1
        })
        .to_string(),
    );
    // An OptiScaler install record whose files are gone, under a name that needs a
    // WINEDLLOVERRIDES entry the launch options lack.
    let scaler_exe = fx.steam_root().join("steamapps/common/ScalerGame/bin");
    write(
        scaler_exe.join("ScalerAssistant/scaler-install.json"),
        json!({"tool": "Scaler Assistant", "upscaler": "fsr4", "variant": "lossy2",
               "optiscaler": "winmm.dll", "source": "fsr4-rx7000-x", "files": {}, "moved": [], "created": []})
        .to_string(),
    );
    // A running process of WrapperGame.
    let proc = fx.env.proc_root.join("4242");
    write(proc.join("environ"), b"SteamAppId=200\0");
    write(proc.join("comm"), "wrap.exe\n");

    let mut service = fx.service();
    service.scan().unwrap();
    let list = service.games();

    let mako_game = dto(&list, "steam:100");
    assert_eq!(
        mako_game.frame_generation,
        FgSlot::Mako {
            profile: "mako-game".into(),
            summary: FgSummary {
                model: FrameGenModel::MakoFg,
                adaptive: true,
                multiplier: 2,
                max_multiplier: 3,
                target_fps: Some(90),
                paused: false,
            },
        }
    );
    assert_eq!(mako_game.status, CardStatus::Configured);
    assert!(!mako_game.running);

    let wrapper = dto(&list, "steam:200");
    assert_eq!(wrapper.frame_generation, FgSlot::WrapperWithoutProfile);
    assert!(wrapper.running);

    let profile = dto(&list, "steam:300");
    assert_eq!(
        profile.frame_generation,
        FgSlot::ProfileOnly {
            profile: "profile-game".into()
        }
    );

    let scaler = dto(&list, "steam:400");
    assert!(matches!(
        &scaler.upscaling,
        UpscaleSlot::OptiScaler { proxy_dll, legacy_variant: true, .. } if proxy_dll == "winmm.dll"
    ));
    assert!(scaler.issues.contains(&IssueKind::FilesReplaced));
    assert!(scaler.issues.contains(&IssueKind::Outdated));
    assert!(scaler.issues.contains(&IssueKind::LaunchOptionMissing));
    assert_eq!(scaler.status, CardStatus::NeedsRepair);

    // Needs attention first, then running, then configured.
    let order: Vec<&str> = list.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(order, ["steam:400", "steam:200", "steam:100", "steam:300"]);
    let summary = service.summary();
    assert_eq!(summary.counts.needs_attention, 1);
    assert_eq!(summary.counts.running, 1);
    assert!(!summary.mako_installed);
}

#[test]
fn remembered_game_stays_listed_while_its_library_is_offline() {
    let fx = Fixture::new();
    FakeSteam::standard(fx.steam_root()).build();
    let mut service = fx.service();
    let offline = PathBuf::from("/media/offline-drive/steamapps/common/Gone");
    service
        .update_state(|s| {
            let record = s.record_mut(&GameId::steam(999));
            record.title = Some("Gone Game".into());
            record.install_dir = Some(offline.clone());
            record.mako = Some(Default::default());
            // A record with only a preference does not keep a game listed.
            s.record_mut(&GameId::steam(998)).optiscaler_name = Some("dxgi.dll".into());
        })
        .unwrap();
    let scan = service.scan().unwrap();
    let gone = find(&scan.games, "steam:999");
    assert!(gone.sources.is_empty());
    assert_eq!(gone.title, "Gone Game");
    assert_eq!(
        gone.availability,
        Availability::Unavailable(UnavailableReason::LibraryOffline)
    );
    assert!(!scan.games.iter().any(|g| g.id.as_str() == "steam:998"));
    let list = service.games();
    let card = dto(&list, "steam:999");
    assert_eq!(
        card.status,
        CardStatus::Unavailable {
            reason: UnavailableReason::LibraryOffline
        }
    );
    assert!(card.write_target.is_none());
    assert!(card.mako_managed);
}

// ---------------------------------------------------------------------------------------------
// Search, filter, sort
// ---------------------------------------------------------------------------------------------

fn card(id: &str, title: &str) -> GameDto {
    GameDto {
        id: GameId::parse(id).unwrap(),
        title: title.into(),
        display_title: title.into(),
        names: BTreeMap::new(),
        badges: vec![LauncherBadge {
            kind: match GameId::parse(id).unwrap().kind().unwrap() {
                SourceKind::Steam => BadgeKind::Steam,
                SourceKind::Shortcut => BadgeKind::Shortcut,
                SourceKind::Heroic => BadgeKind::HeroicGog,
                SourceKind::Lutris => BadgeKind::Lutris,
            },
            source: GameId::parse(id).unwrap(),
            write_target: true,
            flatpak: false,
        }],
        cover: None,
        folder: None,
        folder_origin: FolderOrigin::Launcher,
        api: None,
        builtin_upscalers: Vec::new(),
        dlss_frame_generation: false,
        anti_cheat: Vec::new(),
        platform: GamePlatform::Windows,
        frame_generation: FgSlot::Off,
        upscaling: UpscaleSlot::None,
        can_upscale: false,
        status: CardStatus::NotConfigured,
        running: false,
        issues: Vec::new(),
        foreign: Vec::new(),
        write_target: None,
        optiscaler_name: None,
        compat: None,
        mako_managed: false,
        launch_command_repeated: false,
    }
}

fn table() -> Vec<GameDto> {
    let mut witcher = card("steam:292030", "The Witcher 3");
    witcher
        .names
        .insert("tchinese".into(), "巫師3：狂獵".into());
    witcher.can_upscale = true;
    let mut repair = card("heroic:gog:1207", "zeta Repair");
    repair.status = CardStatus::NeedsRepair;
    repair.upscaling = UpscaleSlot::Unavailable {
        reason: UpscaleBlock::NoUpscalerInGame,
    };
    let mut running = card("lutris:12", "Running Thing");
    running.running = true;
    let mut configured = card("steam:10", "alpha Configured");
    configured.frame_generation = FgSlot::ProfileOnly {
        profile: "p".into(),
    };
    configured.upscaling = UpscaleSlot::HelixSr {
        install: fgsa_service::dto::HelixSrInstall::Scaler,
    };
    configured.status = CardStatus::Configured;
    let mut offline = card("steam:20", "Beta Offline");
    offline.status = CardStatus::Unavailable {
        reason: UnavailableReason::LibraryOffline,
    };
    let mut merged = card("heroic:epic:Abc", "Ångström Merged");
    merged.badges.push(LauncherBadge {
        kind: BadgeKind::Shortcut,
        source: GameId::shortcut(3_000_000_001),
        write_target: false,
        flatpak: false,
    });
    let mut update = card("steam:30", "gamma Update");
    update.status = CardStatus::UpdateAvailable {
        reason: fgsa_service::dto::UpdateReason::LegacyVariant,
    };
    update.upscaling = UpscaleSlot::OptiScaler {
        upscaler: fgsa_service::dto::FsrUpscaler::Fsr4,
        variant: None,
        proxy_dll: "dxgi.dll".into(),
        legacy_variant: true,
    };
    vec![
        witcher, repair, running, configured, offline, merged, update,
    ]
}

fn filtered(filter: GameFilter) -> Vec<String> {
    games::filter_games(&table(), &filter)
        .iter()
        .map(|g| g.id.to_string())
        .collect()
}

#[test]
fn search_filter_and_sort() {
    let list = table();
    // Search: any localized title, any id, case-insensitive.
    for (query, expected) in [
        ("狂獵", vec!["steam:292030"]),
        ("WITCHER", vec!["steam:292030"]),
        ("292030", vec!["steam:292030"]),
        ("1207", vec!["heroic:gog:1207"]),
        ("3000000001", vec!["heroic:epic:Abc"]),
        ("ångström", vec!["heroic:epic:Abc"]),
        ("lutris:12", vec!["lutris:12"]),
        (
            "  ",
            vec![
                "steam:30",
                "heroic:gog:1207",
                "lutris:12",
                "steam:10",
                "steam:292030",
                "steam:20",
                "heroic:epic:Abc",
            ],
        ),
        ("nothing like this", vec![]),
    ] {
        let found: Vec<String> = filtered(GameFilter {
            query: query.into(),
            ..GameFilter::default()
        });
        assert_eq!(found, expected, "query {query:?}");
    }
    // Status filters.
    for (status, expected) in [
        (StatusFilter::Configured, vec!["steam:30", "steam:10"]),
        (
            StatusFilter::NotConfigured,
            vec![
                "heroic:gog:1207",
                "lutris:12",
                "steam:292030",
                "heroic:epic:Abc",
            ],
        ),
        (
            StatusFilter::NeedsAttention,
            vec!["steam:30", "heroic:gog:1207"],
        ),
        (StatusFilter::Running, vec!["lutris:12"]),
    ] {
        assert_eq!(
            filtered(GameFilter {
                status,
                ..GameFilter::default()
            }),
            expected,
            "{status:?}"
        );
    }
    // Launcher filter: a merged game counts under both launchers; shortcuts count as Steam.
    assert_eq!(
        filtered(GameFilter {
            launchers: vec![LauncherGroup::Heroic],
            ..GameFilter::default()
        }),
        ["heroic:gog:1207", "heroic:epic:Abc"]
    );
    assert_eq!(
        filtered(GameFilter {
            launchers: vec![LauncherGroup::Steam],
            query: "o".into(),
            ..GameFilter::default()
        }),
        ["steam:10", "steam:20", "heroic:epic:Abc"]
    );
    let counts = games::filter_counts(&list);
    assert_eq!(
        (
            counts.all,
            counts.configured,
            counts.not_configured,
            counts.needs_attention,
            counts.running,
            counts.steam,
            counts.heroic,
            counts.lutris
        ),
        (7, 2, 4, 2, 1, 5, 2, 1)
    );
    let mut by_title = list.clone();
    games::sort_by_title(&mut by_title);
    let titles: Vec<&str> = by_title.iter().map(|g| g.display_title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "alpha Configured",
            "Beta Offline",
            "gamma Update",
            "Running Thing",
            "The Witcher 3",
            "zeta Repair",
            "Ångström Merged",
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// State file
// ---------------------------------------------------------------------------------------------

#[test]
fn state_round_trip_keeps_unknown_fields() {
    let text = json!({
        "schema": 1,
        "future_top": {"x": 1},
        "settings": {"language": "en", "theme": "dark", "overlay": false, "fsr4_pack": "igpu",
                     "accepted_warnings": ["fsr4_lossy_r2"], "future_setting": [1, 2]},
        "games": {
            "steam:100": {
                "title": "FsrGame",
                "write_target": "shortcut:3000000001",
                "future_field": "kept",
                "launch": {
                    "steam:100": {
                        "dll_override": {"kind": "steam_override", "value": {"dll": "winmm", "kind": "entry", "text": ";winmm=n,b", "before": "", "after": ""}},
                        "mako_wrapper": {"kind": "future_kind", "value": {"a": 1}},
                        "future_record": true
                    }
                },
                "mako": {"profile": "game-100", "executables": ["/x/game.exe"], "future_mako": 3}
            },
            "itch:42": {"title": "From a newer build"}
        },
        "search_roots": {"components": ["/old/components"], "future_roots": []},
        "layout_cache": {"steam:100": {"broken": true}},
        "legacy_import": {"at": 5, "mako_assistant": true, "future_flag": 1}
    });
    let state: AppState = serde_json::from_value(text.clone()).unwrap();
    assert_eq!(state.settings.theme, fgsa_service::Theme::Dark);
    assert!(!state.settings.overlay);
    assert_eq!(state.settings.fsr4_pack.as_str(), "igpu");
    // An unreadable cache is dropped, never fatal.
    assert!(state.layout_cache.is_empty());
    let record = state.record(&GameId::steam(100)).unwrap();
    let launch = record.launch_for(&GameId::steam(100)).unwrap();
    let stored = launch.dll_override.as_ref().unwrap();
    assert_eq!(stored.kind, RecordKind::SteamOverride);
    let decoded: OverrideRecord = stored.decode().unwrap();
    assert_eq!(decoded.dll, "winmm");
    assert_eq!(
        launch.mako_wrapper.as_ref().unwrap().kind,
        RecordKind::Other("future_kind".into())
    );

    let back = serde_json::to_value(&state).unwrap();
    assert_eq!(back["future_top"], json!({"x": 1}));
    assert_eq!(back["settings"]["future_setting"], json!([1, 2]));
    assert_eq!(back["settings"]["theme"], json!("dark"));
    assert_eq!(back["games"]["steam:100"]["future_field"], json!("kept"));
    assert_eq!(
        back["games"]["steam:100"]["launch"]["steam:100"]["future_record"],
        json!(true)
    );
    assert_eq!(
        back["games"]["steam:100"]["launch"]["steam:100"]["mako_wrapper"]["kind"],
        json!("future_kind")
    );
    assert_eq!(back["games"]["steam:100"]["mako"]["future_mako"], json!(3));
    assert_eq!(
        back["games"]["itch:42"]["title"],
        json!("From a newer build")
    );
    assert_eq!(back["search_roots"]["future_roots"], json!([]));
    assert_eq!(back["legacy_import"]["future_flag"], json!(1));
    let again: AppState = serde_json::from_value(back).unwrap();
    assert_eq!(again, state);

    // Through the service's state file.
    let fx = Fixture::new();
    write(
        fx.env.state_path(),
        serde_json::to_vec_pretty(&text).unwrap(),
    );
    let service = fx.service();
    assert!(
        service.migration_report().is_none(),
        "import already recorded"
    );
    service.save().unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fx.env.state_path()).unwrap()).unwrap();
    assert_eq!(saved["future_top"], json!({"x": 1}));
    assert_eq!(saved["games"]["steam:100"]["future_field"], json!("kept"));
    assert_eq!(saved["schema"], json!(1));

    // Typed helpers of the records.
    let (options, record) = dlloverride::add("%command%", "winmm.dll").unwrap();
    let record = record.unwrap();
    let stored = StoredRecord::steam_override(&record).unwrap();
    assert_eq!(stored.kind, RecordKind::SteamOverride);
    assert_eq!(stored.decode::<OverrideRecord>().unwrap(), record);
    assert!(options.contains("winmm=n,b"));
}

#[test]
fn corrupt_state_is_reset_and_reported() {
    let fx = Fixture::new();
    write(fx.env.state_path(), b"{ not json");
    let service = fx.service();
    assert!(
        service
            .summary()
            .warnings
            .iter()
            .any(|w| w.code == WarningCode::StateWasReset)
    );
    assert!(
        fx.env
            .state_path()
            .with_file_name("state.json.corrupt")
            .is_file()
    );
}

#[test]
fn game_id_shapes() {
    for valid in [
        "steam:292030",
        "shortcut:3000000001",
        "heroic:epic:Fortnite",
        "heroic:gog:1207@flatpak",
        "lutris:12",
        "lutris:12@flatpak",
    ] {
        assert_eq!(GameId::parse(valid).unwrap().as_str(), valid);
    }
    for invalid in [
        "steam:",
        "steam:x",
        "heroic:epic",
        "lutris:abc",
        "itch:1",
        "",
    ] {
        assert!(GameId::parse(invalid).is_none(), "{invalid}");
    }
    assert_eq!(GameId::shortcut(5).app_id(), Some(5));
    assert_eq!(
        GameId::parse("heroic:epic:x").unwrap().kind(),
        Some(SourceKind::Heroic)
    );
    assert_eq!(
        serde_json::to_string(&GameId::steam(7)).unwrap(),
        "\"steam:7\""
    );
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
fn generated_typescript_is_current() {
    use fgsa_service::dto::*;
    use fgsa_service::migrate::*;
    assert_bindings_current!(
        GameId,
        SourceKind,
        LaunchKind,
        GameDto,
        CardStatus,
        FgSlot,
        UpscaleSlot,
        WarningDto,
        ScanSummaryDto,
        SettingsDto,
        GameFilter,
        FilterCounts,
        Working,
        MigrationReport,
    );
}

#[test]
fn scan_with_progress_reports_each_phase_and_matches_scan() {
    let fx = Fixture::new();
    FakeSteam::standard(fx.steam_root()).build();
    let mut service = fx.service();
    let mut stages = Vec::new();
    let with = service
        .scan_with_progress(&mut |stage| stages.push(stage))
        .unwrap()
        .games
        .iter()
        .map(|g| g.id.to_string())
        .collect::<Vec<_>>();
    use games::ScanStage::{Done, Heroic, Layouts, Lutris, Steam};
    assert_eq!(
        stages,
        [
            Steam,
            Heroic,
            Lutris,
            Layouts { done: 0, total: 3 },
            Layouts { done: 1, total: 3 },
            Layouts { done: 2, total: 3 },
            Done
        ]
    );
    let plain = service
        .scan()
        .unwrap()
        .games
        .iter()
        .map(|g| g.id.to_string())
        .collect::<Vec<_>>();
    assert_eq!(with, plain);
}
