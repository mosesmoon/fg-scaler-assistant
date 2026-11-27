//! Discovery of Heroic and Lutris games, against trees written by the testkit builders.
#![allow(clippy::unwrap_used)]

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use fgsa_launchers::heroic;
use fgsa_launchers::lutris;
use fgsa_launchers::model::{Discovery, LauncherGame, LauncherKind, Platform, Store, WarningKind};
use fgsa_testkit::launchers::{
    FakeHeroic, FakeLutris, HeroicGame, HeroicStore, LutrisGame, LutrisLayout, heroic_flatpak_root,
    heroic_native_root,
};
use fgsa_testkit::{TestDir, mkdir, write};
use rusqlite::Connection;
use serde_json::{Value, json};

fn find<'a>(discovery: &'a Discovery, key: &str) -> &'a LauncherGame {
    discovery
        .games
        .iter()
        .find(|game| game.key() == key)
        .unwrap_or_else(|| {
            let keys: Vec<String> = discovery.games.iter().map(LauncherGame::key).collect();
            panic!("no game {key}; have {keys:?}")
        })
}

fn edit_json(path: &Path, edit: impl FnOnce(&mut Value)) {
    let mut value: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    edit(&mut value);
    fs::write(path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
}

// ---- Heroic ------------------------------------------------------------------------------

/// A native Heroic tree with one game in every store.
fn heroic_all_stores(home: &Path) -> FakeHeroic {
    let games = home.join("Games");
    let mut fake = FakeHeroic::new(heroic_native_root(home));
    fake.add_game(
        HeroicGame::new(
            HeroicStore::Epic,
            "Fortnite",
            "Fortnite Title",
            &games.join("epic"),
        )
        .exe("Bin/Win64/fn.exe")
        .prefix(&games.join("pfx-epic")),
    );
    fake.add_game(HeroicGame::new(
        HeroicStore::Gog,
        "1207658924",
        "Gog Title",
        &games.join("gog"),
    ));
    fake.add_game(HeroicGame::new(
        HeroicStore::Amazon,
        "amzn1.adg.product.abc",
        "Amazon Title",
        &games.join("amazon"),
    ));
    fake.add_game(
        HeroicGame::new(
            HeroicStore::Sideload,
            "side1",
            "Side Title",
            &games.join("side"),
        )
        .exe("run/side.exe"),
    );
    fake.build();
    write(
        games.join("amazon/fuel.json"),
        r#"{"SchemaVersion": "2", "PostInstall": [], "Main": {"Command": "bin\\amazon.exe", "Args": []}}"#,
    );
    fake
}

#[test]
fn heroic_discovers_every_store() {
    let home = TestDir::new();
    heroic_all_stores(home.path());
    let games = home.join("Games");
    let found = heroic::discover(home.path());
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    assert_eq!(found.games.len(), 4);

    let epic = find(&found, "heroic:epic:Fortnite");
    assert_eq!(epic.launcher, LauncherKind::Heroic);
    assert_eq!(epic.store, Store::Epic);
    assert_eq!(epic.id, "Fortnite");
    assert_eq!(epic.title, "Fortnite Title");
    assert_eq!(epic.install_dir, games.join("epic"));
    assert_eq!(epic.executable, Some(games.join("epic/Bin/Win64/fn.exe")));
    assert_eq!(epic.platform, Platform::Windows);
    assert_eq!(epic.wine_prefix, Some(games.join("pfx-epic")));
    assert!(epic.is_installed);
    assert!(!epic.flatpak);

    let gog = find(&found, "heroic:gog:1207658924");
    assert_eq!(gog.title, "Gog Title");
    assert_eq!(gog.install_dir, games.join("gog"));
    assert_eq!(gog.executable, Some(games.join("gog/game.exe")));
    assert_eq!(gog.platform, Platform::Windows);

    let amazon = find(&found, "heroic:amazon:amzn1.adg.product.abc");
    assert_eq!(amazon.title, "Amazon Title");
    assert_eq!(amazon.install_dir, games.join("amazon"));
    // From the game's own fuel.json, Windows separators converted.
    assert_eq!(amazon.executable, Some(games.join("amazon/bin/amazon.exe")));
    assert_eq!(amazon.platform, Platform::Windows);

    let side = find(&found, "heroic:sideload:side1");
    assert_eq!(side.store, Store::Sideload);
    assert_eq!(side.title, "Side Title");
    assert_eq!(side.install_dir, games.join("side"));
    assert_eq!(side.executable, Some(games.join("side/run/side.exe")));
}

#[test]
fn heroic_per_game_config_is_joined_and_missing_config_is_not_an_error() {
    let home = TestDir::new();
    let games = home.join("Games");
    let mut fake = FakeHeroic::new(heroic_native_root(home.path()));
    fake.add_game(
        HeroicGame::new(HeroicStore::Epic, "WithCfg", "With", &games.join("with"))
            .prefix(&games.join("pfx"))
            .wine(
                "GE-Proton9-20",
                "/opt/proton/GE-Proton9-20/proton",
                "proton",
            )
            .env("DXVK_HUD", "fps")
            .env("WINEDLLOVERRIDES", "dxgi=n,b")
            .wrapper("/home/u/.local/bin/mako-run", "")
            .wrapper("gamemoderun", "--verbose")
            .launcher_args("-windowed -dx12"),
    );
    fake.add_game(
        HeroicGame::new(
            HeroicStore::Epic,
            "NoCfg",
            "Without",
            &games.join("without"),
        )
        .without_config(),
    );
    fake.build();
    let found = heroic::discover(home.path());
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);

    let with = find(&found, "heroic:epic:WithCfg");
    assert_eq!(with.wine_prefix, Some(games.join("pfx")));
    assert_eq!(
        with.wine_binary,
        Some("/opt/proton/GE-Proton9-20/proton".into())
    );
    assert_eq!(with.runner_version.as_deref(), Some("GE-Proton9-20"));
    assert!(with.is_proton);
    assert_eq!(with.env["DXVK_HUD"], "fps");
    assert_eq!(with.env["WINEDLLOVERRIDES"], "dxgi=n,b");
    assert_eq!(with.env.len(), 2);
    assert_eq!(
        with.wrappers,
        ["/home/u/.local/bin/mako-run", "gamemoderun --verbose"]
    );
    assert_eq!(with.launcher_args.as_deref(), Some("-windowed -dx12"));
    assert_eq!(with.config_path, Some(fake.game_config_path("WithCfg")));
    assert!(fake.game_config_path("WithCfg").is_file());

    let without = find(&found, "heroic:epic:NoCfg");
    assert_eq!(without.title, "Without");
    assert_eq!(without.wine_prefix, None);
    assert_eq!(without.wine_binary, None);
    assert_eq!(without.runner_version, None);
    assert!(!without.is_proton);
    assert!(without.env.is_empty());
    assert!(without.wrappers.is_empty());
    assert_eq!(without.launcher_args, None);
    // The path a later task would create the file at.
    assert_eq!(without.config_path, Some(fake.game_config_path("NoCfg")));
    assert!(!fake.game_config_path("NoCfg").exists());
}

#[test]
fn heroic_native_and_flatpak_roots() {
    let home = TestDir::new();
    let games = home.join("Games");
    assert!(heroic::config_roots(home.path()).is_empty());
    assert!(heroic::discover(home.path()).games.is_empty());

    // Only the Flatpak root exists.
    let mut flatpak = FakeHeroic::new(heroic_flatpak_root(home.path()));
    flatpak.add_game(HeroicGame::new(
        HeroicStore::Gog,
        "g1",
        "Flatpak Game",
        &games.join("fp"),
    ));
    flatpak.build();
    let roots = heroic::config_roots(home.path());
    assert_eq!(roots.len(), 1);
    assert!(roots[0].flatpak);
    assert_eq!(roots[0].path, heroic_flatpak_root(home.path()));
    let found = heroic::discover(home.path());
    assert_eq!(found.games.len(), 1);
    assert!(found.games[0].flatpak);
    assert_eq!(found.games[0].key(), "heroic:gog:g1@flatpak");

    // Both roots, one game id installed in each.
    let mut native = FakeHeroic::new(heroic_native_root(home.path()));
    native.add_game(HeroicGame::new(
        HeroicStore::Gog,
        "g1",
        "Native Game",
        &games.join("nat"),
    ));
    native.build();
    let roots = heroic::config_roots(home.path());
    assert_eq!(
        roots.iter().map(|root| root.flatpak).collect::<Vec<_>>(),
        [false, true]
    );
    let found = heroic::discover(home.path());
    assert_eq!(found.games.len(), 2);
    assert_eq!(find(&found, "heroic:gog:g1").title, "Native Game");
    assert_eq!(find(&found, "heroic:gog:g1@flatpak").title, "Flatpak Game");
}

#[test]
fn heroic_malformed_json_warns_and_other_games_load() {
    let home = TestDir::new();
    let fake = heroic_all_stores(home.path());
    let root = fake.root().to_path_buf();
    // Corrupt the Epic installed list, the Amazon library and one game's settings.
    let epic_installed = root.join("legendaryConfig/legendary/installed.json");
    fs::write(&epic_installed, "{ not json").unwrap();
    let nile_library = root.join("nile_config/nile/library.json");
    fs::write(&nile_library, "[1, 2").unwrap();
    let gog_config = fake.game_config_path("1207658924");
    fs::write(&gog_config, "garbage").unwrap();

    let found = heroic::discover(home.path());
    let keys: HashSet<String> = found.games.iter().map(LauncherGame::key).collect();
    assert_eq!(
        keys,
        HashSet::from([
            "heroic:gog:1207658924".to_string(),
            "heroic:amazon:amzn1.adg.product.abc".to_string(),
            "heroic:sideload:side1".to_string(),
        ])
    );
    let warned: HashSet<_> = found.warnings.iter().map(|w| w.path.clone()).collect();
    assert_eq!(
        warned,
        HashSet::from([epic_installed, nile_library, gog_config])
    );
    assert!(
        found
            .warnings
            .iter()
            .all(|w| matches!(w.kind, WarningKind::Malformed { .. }))
    );
    // The game with the broken settings still loads, just without them.
    let gog = find(&found, "heroic:gog:1207658924");
    assert!(gog.env.is_empty());
    // The title falls back to the library cache for Amazon despite its broken library.json.
    assert_eq!(
        find(&found, "heroic:amazon:amzn1.adg.product.abc").title,
        "Amazon Title"
    );
}

#[test]
fn heroic_one_malformed_entry_is_skipped_with_its_id() {
    let home = TestDir::new();
    let games = home.join("Games");
    let mut fake = FakeHeroic::new(heroic_native_root(home.path()));
    fake.add_game(HeroicGame::new(
        HeroicStore::Gog,
        "good",
        "Good",
        &games.join("good"),
    ));
    fake.add_game(HeroicGame::new(
        HeroicStore::Gog,
        "bad",
        "Bad",
        &games.join("bad"),
    ));
    fake.add_game(HeroicGame::new(
        HeroicStore::Gog,
        "nopath",
        "No Path",
        &games.join("np"),
    ));
    fake.build();
    let installed = fake.root().join("gog_store/installed.json");
    edit_json(&installed, |value| {
        let list = value["installed"].as_array_mut().unwrap();
        list[1]["install_path"] = json!(42);
        list[2].as_object_mut().unwrap().remove("install_path");
    });
    let found = heroic::discover(home.path());
    assert_eq!(found.games.len(), 1);
    assert_eq!(found.games[0].id, "good");
    assert_eq!(found.warnings.len(), 2);
    let bad = found
        .warnings
        .iter()
        .find(|w| w.game_id.as_deref() == Some("bad"))
        .unwrap();
    assert!(matches!(bad.kind, WarningKind::Malformed { .. }));
    let nopath = found
        .warnings
        .iter()
        .find(|w| w.game_id.as_deref() == Some("nopath"))
        .unwrap();
    assert_eq!(
        nopath.kind,
        WarningKind::MissingField {
            field: "install_path"
        }
    );
}

#[test]
fn heroic_uninstalled_dlc_and_browser_entries_are_excluded() {
    let home = TestDir::new();
    let games = home.join("Games");
    let mut fake = FakeHeroic::new(heroic_native_root(home.path()));
    fake.add_game(HeroicGame::new(
        HeroicStore::Epic,
        "Main",
        "Main",
        &games.join("main"),
    ));
    fake.add_game(HeroicGame::new(
        HeroicStore::Epic,
        "Dlc",
        "Dlc",
        &games.join("dlc"),
    ));
    fake.add_game(HeroicGame::new(
        HeroicStore::Sideload,
        "kept",
        "Kept",
        &games.join("k"),
    ));
    fake.add_game(HeroicGame::new(
        HeroicStore::Sideload,
        "gone",
        "Gone",
        &games.join("g"),
    ));
    fake.add_game(HeroicGame::new(
        HeroicStore::Sideload,
        "web",
        "Web",
        &games.join("w"),
    ));
    fake.build();
    edit_json(
        &fake.root().join("legendaryConfig/legendary/installed.json"),
        |value| value["Dlc"]["is_dlc"] = json!(true),
    );
    edit_json(&fake.root().join("sideload_apps/library.json"), |value| {
        let list = value["games"].as_array_mut().unwrap();
        list[1]["is_installed"] = json!(false);
        list[2]["browserUrl"] = json!("https://example.invalid");
    });
    let found = heroic::discover(home.path());
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    let mut ids: Vec<&str> = found.games.iter().map(|game| game.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["Main", "kept"]);
}

#[test]
fn heroic_titles_come_from_the_library_caches() {
    let home = TestDir::new();
    let fake = heroic_all_stores(home.path());
    let cache = fake.root().join("store_cache");
    write(
        cache.join("legendary_library.json"),
        r#"{"library": [{"app_name": "Fortnite", "title": "Cached Epic"}, {"app_name": "Other", "title": "x"}]}"#,
    );
    write(
        cache.join("gog_library.json"),
        r#"{"games": [{"app_name": "1207658924", "title": "Cached Gog"}]}"#,
    );
    write(
        cache.join("nile_library.json"),
        r#"{"library": [{"app_name": "amzn1.adg.product.abc", "title": "Cached Amazon"}]}"#,
    );
    let found = heroic::discover(home.path());
    assert_eq!(find(&found, "heroic:epic:Fortnite").title, "Cached Epic");
    assert_eq!(find(&found, "heroic:gog:1207658924").title, "Cached Gog");
    // Nile's own library.json is the source of the cache, so it wins for Amazon.
    assert_eq!(
        find(&found, "heroic:amazon:amzn1.adg.product.abc").title,
        "Amazon Title"
    );
    fs::remove_file(fake.root().join("nile_config/nile/library.json")).unwrap();
    let found = heroic::discover(home.path());
    assert_eq!(
        find(&found, "heroic:amazon:amzn1.adg.product.abc").title,
        "Cached Amazon"
    );

    // Without any cache: Epic uses installed.json, GOG and Amazon have only their ids; a
    // side-loaded app carries its own title.
    fs::remove_dir_all(&cache).unwrap();
    let found = heroic::discover(home.path());
    assert_eq!(find(&found, "heroic:epic:Fortnite").title, "Fortnite Title");
    assert_eq!(find(&found, "heroic:gog:1207658924").title, "1207658924");
    assert_eq!(
        find(&found, "heroic:amazon:amzn1.adg.product.abc").title,
        "amzn1.adg.product.abc"
    );
    assert_eq!(find(&found, "heroic:sideload:side1").title, "Side Title");

    // Epic falls back to legendary's own metadata when installed.json has no title.
    edit_json(
        &fake.root().join("legendaryConfig/legendary/installed.json"),
        |value| {
            value["Fortnite"].as_object_mut().unwrap().remove("title");
        },
    );
    let found = heroic::discover(home.path());
    assert_eq!(find(&found, "heroic:epic:Fortnite").title, "Fortnite Title");
}

#[test]
fn heroic_global_wine_defaults_tilde_and_target_exe() {
    let home = TestDir::new();
    let games = home.join("Games");
    let mut fake = FakeHeroic::new(heroic_native_root(home.path()));
    fake.add_game(
        HeroicGame::new(HeroicStore::Gog, "own", "Own", &games.join("own"))
            .prefix(Path::new("~/Games/Prefixes/own")),
    );
    fake.add_game(
        HeroicGame::new(
            HeroicStore::Gog,
            "inherit",
            "Inherit",
            &games.join("inherit"),
        )
        .without_config(),
    );
    fake.add_game(
        HeroicGame::new(HeroicStore::Gog, "native", "Native", &games.join("nat")).without_config(),
    );
    fake.build();
    write(
        fake.root().join("config.json"),
        r#"{"defaultSettings": {"winePrefix": "~/Games/Heroic/Prefixes/default",
            "wineVersion": {"bin": "/usr/bin/wine", "name": "Wine - System", "type": "wine"}}, "version": "v0"}"#,
    );
    edit_json(&fake.root().join("gog_store/installed.json"), |value| {
        value["installed"][2]["platform"] = json!("linux");
    });
    // `targetExe` replaces the launch executable.
    edit_json(&fake.game_config_path("own"), |value| {
        value["own"]["targetExe"] = json!(games.join("own/launcher/real.exe"));
    });
    let found = heroic::discover(home.path());
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);

    let own = find(&found, "heroic:gog:own");
    assert_eq!(own.wine_prefix, Some(home.join("Games/Prefixes/own")));
    assert_eq!(own.executable, Some(games.join("own/launcher/real.exe")));
    // No wine version of its own: the global one applies.
    assert_eq!(own.runner_version.as_deref(), Some("Wine - System"));
    assert!(!own.is_proton);

    let inherit = find(&found, "heroic:gog:inherit");
    assert_eq!(
        inherit.wine_prefix,
        Some(home.join("Games/Heroic/Prefixes/default"))
    );
    assert_eq!(inherit.wine_binary, Some("/usr/bin/wine".into()));
    assert_eq!(inherit.executable, Some(games.join("inherit/game.exe")));

    // A native Linux game does not get a wine prefix.
    let native = find(&found, "heroic:gog:native");
    assert_eq!(native.platform, Platform::Linux);
    assert_eq!(native.wine_prefix, None);
    assert_eq!(native.runner_version, None);
}

#[test]
fn heroic_platform_names_of_every_store() {
    let home = TestDir::new();
    let games = home.join("Games");
    let mut fake = FakeHeroic::new(heroic_native_root(home.path()));
    for (store, id) in [
        (HeroicStore::Epic, "mac"),
        (HeroicStore::Epic, "win32"),
        (HeroicStore::Gog, "osx"),
        (HeroicStore::Sideload, "noplat"),
        (HeroicStore::Sideload, "linux"),
    ] {
        fake.add_game(HeroicGame::new(store, id, id, &games.join(id)));
    }
    fake.build();
    edit_json(
        &fake.root().join("legendaryConfig/legendary/installed.json"),
        |value| {
            value["mac"]["platform"] = json!("Mac");
            value["win32"]["platform"] = json!("Win32");
        },
    );
    edit_json(&fake.root().join("gog_store/installed.json"), |value| {
        value["installed"][0]["platform"] = json!("osx");
    });
    edit_json(&fake.root().join("sideload_apps/library.json"), |value| {
        value["games"][0]["install"]
            .as_object_mut()
            .unwrap()
            .remove("platform");
        value["games"][1]["install"]["platform"] = json!("linux");
    });
    let found = heroic::discover(home.path());
    assert_eq!(find(&found, "heroic:epic:mac").platform, Platform::Other);
    assert_eq!(
        find(&found, "heroic:epic:win32").platform,
        Platform::Windows
    );
    assert_eq!(find(&found, "heroic:gog:osx").platform, Platform::Other);
    // Heroic runs a side-loaded app without a platform through Wine.
    assert_eq!(
        find(&found, "heroic:sideload:noplat").platform,
        Platform::Windows
    );
    assert_eq!(
        find(&found, "heroic:sideload:linux").platform,
        Platform::Linux
    );
}

#[test]
fn heroic_prefix_dir_finds_the_proton_pfx_folder() {
    let home = TestDir::new();
    let games = home.join("Games");
    let compat = games.join("compat");
    mkdir(compat.join("pfx/drive_c"));
    let mut fake = FakeHeroic::new(heroic_native_root(home.path()));
    fake.add_game(
        HeroicGame::new(HeroicStore::Gog, "p", "P", &games.join("p"))
            .prefix(&compat)
            .wine("GE-Proton9", "/x/proton", "proton"),
    );
    fake.build();
    let found = heroic::discover(home.path());
    let game = find(&found, "heroic:gog:p");
    assert_eq!(game.wine_prefix, Some(compat.clone()));
    assert_eq!(game.prefix_dir(), Some(compat.join("pfx")));
}

// ---- Lutris ------------------------------------------------------------------------------

fn lutris_wine_game(home: &Path, id: i64, name: &str) -> LutrisGame {
    LutrisGame::new(
        id,
        name,
        "wine",
        &home.join("Games").join(name.to_lowercase()),
    )
}

#[test]
fn lutris_games_from_both_yaml_locations() {
    for flatpak in [false, true] {
        for layout in [LutrisLayout::ConfigDir, LutrisLayout::DataDir] {
            let home = TestDir::new();
            let mut fake = if flatpak {
                FakeLutris::flatpak(home.path(), layout)
            } else {
                FakeLutris::native(home.path(), layout)
            };
            let game = lutris_wine_game(home.path(), 5, "Hades")
                .prefix(&home.join("pfx"))
                .env("DXVK_HUD", "fps");
            let configpath = game.configpath.clone();
            fake.add_game(game);
            fake.build();
            assert!(fake.game_yaml_path(&configpath).is_file());

            let roots = lutris::locations(home.path());
            assert_eq!(roots.len(), 1);
            assert_eq!(roots[0].flatpak, flatpak);
            assert_eq!(roots[0].db_path(), Some(fake.db_path()));

            let found = lutris::discover(home.path());
            assert!(found.warnings.is_empty(), "{:?}", found.warnings);
            assert_eq!(found.games.len(), 1, "flatpak={flatpak} layout={layout:?}");
            let hades = &found.games[0];
            assert_eq!(hades.launcher, LauncherKind::Lutris);
            assert_eq!(hades.store, Store::LutrisRunner("wine".into()));
            assert_eq!(hades.flatpak, flatpak);
            assert_eq!(hades.wine_prefix, Some(home.join("pfx")));
            assert_eq!(hades.env["DXVK_HUD"], "fps");
            assert_eq!(hades.config_path, Some(fake.game_yaml_path(&configpath)));
            assert_eq!(hades.executable, Some(home.join("Games/hades/game.exe")));
        }
    }
}

#[test]
fn lutris_config_dir_falls_back_to_data_dir_yaml() {
    // The database is in the data dir, `~/.config/lutris` exists but the YAML is only in the
    // data dir's `games` folder (Lutris moved the config directory).
    let home = TestDir::new();
    let mut data_layout = FakeLutris::native(home.path(), LutrisLayout::DataDir);
    let game = lutris_wine_game(home.path(), 1, "Moved").env("A", "1");
    let configpath = game.configpath.clone();
    data_layout.add_game(game);
    data_layout.build();
    mkdir(home.join(".config/lutris"));
    let found = lutris::discover(home.path());
    assert_eq!(found.games[0].env["A"], "1");
    assert_eq!(
        found.games[0].config_path,
        Some(data_layout.game_yaml_path(&configpath))
    );
}

#[test]
fn lutris_reads_yaml_fields() {
    let home = TestDir::new();
    let games = home.join("Games");
    let prefix_root = home.join("prefixes/found");
    mkdir(prefix_root.join("drive_c"));
    write(prefix_root.join("user.reg"), "WINE REGISTRY");
    let exe_in_prefix = prefix_root.join("drive_c/Games/Foo/foo.exe");
    let mut fake = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    fake.add_game(
        lutris_wine_game(home.path(), 1, "Explicit")
            .prefix(&home.join("pfx/explicit"))
            .runner_option("version", "wine-ge-8-26")
            .env("WINEESYNC", "1")
            .env("MY VAR", "x y")
            .prefix_command("/home/u/.local/bin/mako-run"),
    );
    fake.add_game(LutrisGame::new(2, "Found", "wine", &games.join("found")).exe(&exe_in_prefix));
    fake.add_game(
        lutris_wine_game(home.path(), 3, "Proton")
            .runner_option("version", "GE-Proton9-20")
            .runner_option("custom_wine_path", "/ignored"),
    );
    fake.add_game(
        lutris_wine_game(home.path(), 4, "Custom")
            .runner_option("version", "custom")
            .runner_option("custom_wine_path", "/opt/wine/bin/wine"),
    );
    fake.build();
    // Lutris-managed wine build and numeric/bool env values and game args by hand.
    let managed = home.join(".local/share/lutris/runners/wine/wine-ge-8-26/bin/wine");
    write(&managed, "#!/bin/sh");
    let explicit = lutris_wine_game(home.path(), 1, "Explicit");
    write(
        fake.game_yaml_path(&explicit.configpath),
        format!(
            "game:\n  exe: {exe}\n  prefix: {prefix}\n  args: -nolauncher -dx12\n  working_dir: {wd}\n\
             wine:\n  version: wine-ge-8-26\nsystem:\n  env:\n    WINEESYNC: 1\n    DXVK_ASYNC: true\n    PLAIN: \"two words\"\n    \"\": dropped\n  prefix_command: /home/u/.local/bin/mako-run\n",
            exe = games.join("explicit/game.exe").display(),
            prefix = home.join("pfx/explicit").display(),
            wd = games.join("explicit/bin").display(),
        ),
    );

    let found = lutris::discover(home.path());
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    assert_eq!(found.games.len(), 4);
    let by_id = |id: &str| found.games.iter().find(|game| game.id == id).unwrap();

    let explicit = by_id("1");
    assert_eq!(explicit.key(), "lutris:1");
    assert_eq!(explicit.slug.as_deref(), Some("explicit"));
    assert_eq!(explicit.title, "Explicit");
    assert_eq!(explicit.platform, Platform::Windows);
    assert_eq!(explicit.install_dir, games.join("explicit"));
    assert_eq!(explicit.executable, Some(games.join("explicit/game.exe")));
    assert_eq!(explicit.wine_prefix, Some(home.join("pfx/explicit")));
    assert_eq!(explicit.working_dir, Some(games.join("explicit/bin")));
    assert_eq!(explicit.launcher_args.as_deref(), Some("-nolauncher -dx12"));
    assert_eq!(explicit.runner_version.as_deref(), Some("wine-ge-8-26"));
    assert_eq!(explicit.wine_binary, Some(managed));
    assert!(!explicit.is_proton);
    assert_eq!(explicit.env["WINEESYNC"], "1");
    assert_eq!(explicit.env["DXVK_ASYNC"], "true");
    assert_eq!(explicit.env["PLAIN"], "two words");
    assert_eq!(explicit.env.len(), 3);
    assert_eq!(explicit.wrappers, ["/home/u/.local/bin/mako-run"]);

    // No `game.prefix`: Lutris walks up from the executable to find the prefix.
    let found_prefix = by_id("2");
    assert_eq!(found_prefix.executable, Some(exe_in_prefix));
    assert_eq!(found_prefix.wine_prefix, Some(prefix_root));

    let proton = by_id("3");
    assert!(proton.is_proton);
    assert_eq!(proton.runner_version.as_deref(), Some("GE-Proton9-20"));
    assert_eq!(proton.wine_binary, None);

    let custom = by_id("4");
    assert_eq!(custom.wine_binary, Some("/opt/wine/bin/wine".into()));
}

#[test]
fn lutris_wine_version_falls_back_to_the_runner_level_config() {
    let home = TestDir::new();
    let mut fake = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    fake.add_game(lutris_wine_game(home.path(), 1, "Plain"));
    fake.build();
    write(
        home.join(".config/lutris/runners/wine.yml"),
        "wine:\n  version: lutris-GE-Proton8-26-x86_64\n",
    );
    let found = lutris::discover(home.path());
    assert_eq!(
        found.games[0].runner_version.as_deref(),
        Some("lutris-GE-Proton8-26-x86_64")
    );
    assert!(found.games[0].is_proton);
}

#[test]
fn lutris_relative_exe_resolution() {
    let home = TestDir::new();
    let games = home.join("Games");
    let mut fake = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    let specs = [
        (1, "Plain", "bin/Game.exe"),
        (2, "Backslash", "bin\\GAME.EXE"),
        (3, "InPrefix", "drive_c/Games/X/x.exe"),
        (4, "Missing", "nowhere/none.exe"),
        (5, "Home", "~/Games/home/h.exe"),
    ];
    for (id, name, _) in specs {
        fake.add_game(lutris_wine_game(home.path(), id, name).without_config());
    }
    fake.build();
    // Real files: under the game folder for 1 and 2, under the prefix for 3.
    write(games.join("plain/bin/Game.exe"), "MZ");
    write(games.join("backslash/bin/Game.exe"), "MZ");
    write(home.join("pfx/drive_c/Games/X/x.exe"), "MZ");
    write(games.join("home/h.exe"), "MZ");
    for (id, name, exe) in specs {
        let game = lutris_wine_game(home.path(), id, name);
        let prefix = if id == 3 {
            format!("  prefix: {}\n", home.join("pfx").display())
        } else {
            String::new()
        };
        write(
            fake.game_yaml_path(&game.configpath),
            format!(
                "game:\n  exe: {}\n{prefix}",
                serde_json::to_string(exe).unwrap()
            ),
        );
    }
    let found = lutris::discover(home.path());
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    let exe = |id: &str| {
        found
            .games
            .iter()
            .find(|game| game.id == id)
            .unwrap()
            .executable
            .clone()
    };
    // The way Lutris does: joined to `games.directory`.
    assert_eq!(exe("1"), Some(games.join("plain/bin/Game.exe")));
    // Windows separators and a different letter case still find the real file.
    assert_eq!(exe("2"), Some(games.join("backslash/bin/Game.exe")));
    // Not in the game folder: the prefix is the next base.
    assert_eq!(exe("3"), Some(home.join("pfx/drive_c/Games/X/x.exe")));
    // Nothing exists: Lutris' own answer, joined to the game folder.
    assert_eq!(exe("4"), Some(games.join("missing/nowhere/none.exe")));
    // `~` expands against the injected home, not the real one.
    assert_eq!(exe("5"), Some(games.join("home/h.exe")));
}

#[test]
fn lutris_game_without_any_folder() {
    let home = TestDir::new();
    let mut fake = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    let no_dir = |id, name, runner: &str| {
        LutrisGame::new(id, name, runner, Path::new("")).exe(Path::new(""))
    };
    fake.add_game(no_dir(1, "Lost", "wine").without_config());
    fake.add_game(no_dir(2, "Rom", "dosbox").without_config());
    fake.build();
    write(
        fake.game_yaml_path(&no_dir(1, "Lost", "wine").configpath),
        "game:\n  exe: relative.exe\n",
    );
    let found = lutris::discover(home.path());
    // A Windows game with neither a folder nor an absolute exe cannot be placed.
    assert_eq!(found.games.len(), 1);
    assert_eq!(found.games[0].id, "2");
    assert_eq!(found.games[0].platform, Platform::Other);
    assert!(found.games[0].install_dir.as_os_str().is_empty());
    assert_eq!(found.warnings.len(), 1);
    assert_eq!(found.warnings[0].game_id.as_deref(), Some("1"));
    assert_eq!(
        found.warnings[0].kind,
        WarningKind::MissingField { field: "directory" }
    );
}

#[test]
fn lutris_uninstalled_rows_are_excluded() {
    let home = TestDir::new();
    let mut fake = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    fake.add_game(lutris_wine_game(home.path(), 1, "Here"));
    fake.add_game(lutris_wine_game(home.path(), 2, "Gone").uninstalled());
    fake.build();
    let found = lutris::discover(home.path());
    assert_eq!(found.games.len(), 1);
    assert_eq!(found.games[0].title, "Here");
}

#[test]
fn lutris_steam_runner_is_skipped_and_other_runners_are_classified() {
    let home = TestDir::new();
    let games = home.join("Games");
    let mut fake = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    fake.add_game(lutris_wine_game(home.path(), 1, "Win"));
    fake.add_game(LutrisGame::new(2, "Native", "linux", &games.join("native")));
    fake.add_game(
        LutrisGame::new(3, "Valve", "steam", &games.join("valve")).service("steam", "220"),
    );
    fake.add_game(LutrisGame::new(
        4,
        "Console",
        "dolphin",
        &games.join("console"),
    ));
    fake.add_game(LutrisGame::new(5, "Dos", "dosbox", &games.join("dos")));
    fake.build();
    let found = lutris::discover(home.path());
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    let mut platforms: Vec<(String, Platform)> = found
        .games
        .iter()
        .map(|game| (game.title.clone(), game.platform))
        .collect();
    platforms.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        platforms,
        [
            ("Console".to_string(), Platform::Other),
            ("Dos".to_string(), Platform::Other),
            ("Native".to_string(), Platform::Linux),
            ("Win".to_string(), Platform::Windows),
        ]
    );
    assert!(found.games.iter().all(|game| game.title != "Valve"));
    let dolphin = found.games.iter().find(|game| game.id == "4").unwrap();
    assert_eq!(dolphin.store, Store::LutrisRunner("dolphin".into()));
}

#[test]
fn lutris_missing_and_malformed_yaml_keep_the_game() {
    let home = TestDir::new();
    let mut fake = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    fake.add_game(lutris_wine_game(home.path(), 1, "NoYaml").without_config());
    fake.add_game(lutris_wine_game(home.path(), 2, "BadYaml"));
    fake.add_game(lutris_wine_game(home.path(), 3, "Good").env("K", "v"));
    fake.build();
    let bad = lutris_wine_game(home.path(), 2, "BadYaml");
    write(
        fake.game_yaml_path(&bad.configpath),
        "game: [unclosed\n  : :",
    );
    let found = lutris::discover(home.path());
    assert_eq!(found.games.len(), 3);
    let by_id = |id: &str| found.games.iter().find(|game| game.id == id).unwrap();
    assert_eq!(by_id("3").env["K"], "v");
    // Falls back to the database row: its `executable` column.
    assert_eq!(
        by_id("1").executable,
        Some(home.join("Games/noyaml/game.exe"))
    );
    assert!(by_id("1").env.is_empty());
    assert!(by_id("1").config_path.is_some());
    assert_eq!(found.warnings.len(), 1);
    assert_eq!(found.warnings[0].game_id.as_deref(), Some("2"));
    assert!(matches!(
        found.warnings[0].kind,
        WarningKind::Malformed { .. }
    ));
}

#[test]
fn lutris_database_problems_become_warnings() {
    let home = TestDir::new();
    assert!(lutris::locations(home.path()).is_empty());
    assert_eq!(lutris::discover(home.path()), Discovery::default());

    // A file that is not a database.
    let data = home.join(".local/share/lutris");
    write(
        data.join("pga.db"),
        "this is not a sqlite database at all, just text".repeat(20),
    );
    let found = lutris::discover(home.path());
    assert!(found.games.is_empty());
    assert_eq!(found.warnings.len(), 1);
    assert!(matches!(
        found.warnings[0].kind,
        WarningKind::Database { .. }
    ));
    assert_eq!(found.warnings[0].path, data.join("pga.db"));

    // A database without a `games` table.
    fs::remove_file(data.join("pga.db")).unwrap();
    Connection::open(data.join("pga.db"))
        .unwrap()
        .execute_batch("CREATE TABLE other (id INTEGER);")
        .unwrap();
    let found = lutris::discover(home.path());
    assert_eq!(found.warnings.len(), 1);
    assert!(matches!(
        found.warnings[0].kind,
        WarningKind::Database { .. }
    ));
}

#[test]
fn lutris_database_is_opened_read_only_and_immutable() {
    let home = TestDir::new();
    let mut fake = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    fake.add_game(lutris_wine_game(home.path(), 1, "Busy"));
    fake.build();
    let db = fake.db_path();
    let before = fs::read(&db).unwrap();
    let listing = |dir: &Path| {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let files_before = listing(db.parent().unwrap());

    // A running Lutris holding an exclusive lock does not block discovery.
    let lutris_connection = Connection::open(&db).unwrap();
    lutris_connection.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let found = lutris::discover(home.path());
    lutris_connection.execute_batch("ROLLBACK").unwrap();
    drop(lutris_connection);

    assert_eq!(found.games.len(), 1, "{:?}", found.warnings);
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    assert_eq!(fs::read(&db).unwrap(), before);
    assert_eq!(listing(db.parent().unwrap()), files_before);

    // Discovery itself leaves no journal behind either.
    let found = lutris::discover(home.path());
    assert_eq!(found.games.len(), 1);
    assert_eq!(listing(db.parent().unwrap()), files_before);
}

#[test]
fn lutris_path_with_special_characters_opens() {
    let home = TestDir::new();
    let special = home.join("odd name #1 ?x%");
    mkdir(&special);
    let mut fake = FakeLutris::native(&special, LutrisLayout::ConfigDir);
    fake.add_game(lutris_wine_game(&special, 1, "Odd"));
    fake.build();
    let found = lutris::discover(&special);
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    assert_eq!(found.games.len(), 1);
}

// ---- both ---------------------------------------------------------------------------------

#[test]
fn keys_are_unique_across_launchers() {
    let home = TestDir::new();
    let games = home.join("Games");
    for root in [
        heroic_native_root(home.path()),
        heroic_flatpak_root(home.path()),
    ] {
        let mut fake = FakeHeroic::new(root);
        fake.add_game(HeroicGame::new(
            HeroicStore::Epic,
            "same",
            "Same",
            &games.join("e"),
        ));
        fake.add_game(HeroicGame::new(
            HeroicStore::Gog,
            "same",
            "Same",
            &games.join("g"),
        ));
        fake.add_game(HeroicGame::new(
            HeroicStore::Amazon,
            "same",
            "Same",
            &games.join("a"),
        ));
        fake.add_game(HeroicGame::new(
            HeroicStore::Sideload,
            "same",
            "Same",
            &games.join("s"),
        ));
        fake.build();
    }
    for flatpak in [false, true] {
        let mut fake = if flatpak {
            FakeLutris::flatpak(home.path(), LutrisLayout::ConfigDir)
        } else {
            FakeLutris::native(home.path(), LutrisLayout::ConfigDir)
        };
        // Two installs of the same slug in one database.
        for id in [1, 2] {
            let mut game = lutris_wine_game(home.path(), id, "Same");
            game.configpath = format!("same-{id}");
            fake.add_game(game);
        }
        fake.build();
    }
    let mut all = heroic::discover(home.path());
    all.merge(lutris::discover(home.path()));
    assert_eq!(all.games.len(), 8 + 4);
    let keys: Vec<String> = all.games.iter().map(LauncherGame::key).collect();
    let unique: HashSet<&String> = keys.iter().collect();
    assert_eq!(unique.len(), keys.len(), "{keys:?}");
    for expected in [
        "heroic:epic:same",
        "heroic:gog:same",
        "heroic:amazon:same",
        "heroic:sideload:same",
        "heroic:epic:same@flatpak",
        "heroic:sideload:same@flatpak",
        "lutris:1",
        "lutris:2",
        "lutris:1@flatpak",
        "lutris:2@flatpak",
    ] {
        assert!(
            keys.iter().any(|key| key == expected),
            "{expected} in {keys:?}"
        );
    }
}
