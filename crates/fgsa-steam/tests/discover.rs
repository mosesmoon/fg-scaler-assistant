#![allow(clippy::unwrap_used)]
use std::fs;
use std::path::PathBuf;

use fgsa_core::fsx::backup_path;
use fgsa_steam::discover::{
    CompatToolKind, DiscoverError, STEAM_ID64_BASE, SteamInstallation, find_root,
    steam_language_keys,
};
use fgsa_steam::localconfig::{
    LocalConfigError, read_launch_options, write_launch_options_offline,
};
use fgsa_steam::shortcuts::{
    Kv, ShortcutError, ShortcutsFile, read_shortcuts, rungameid_url, set_launch_options,
    shortcut_game_id,
};
use fgsa_testkit::steam::{
    AppInfoEntry, FakeSteam, GameSpec, LoginUser, Shortcut, shortcuts_bytes, write_loginusers,
};
use fgsa_testkit::{TestDir, mkdir, write};

const DLSS: u32 = 200;
const USER: u32 = 12345;

fn standard() -> (TestDir, SteamInstallation) {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    FakeSteam::standard(&root).build();
    (dir, SteamInstallation::at(root))
}

fn login(steam_id64: u64, most_recent: bool) -> LoginUser {
    LoginUser {
        steam_id64,
        account_name: "acct".into(),
        persona_name: "Persona".into(),
        most_recent,
    }
}

// ---- discovery -----------------------------------------------------------------------

#[test]
fn root_candidates_follow_python_order() {
    let home = TestDir::new();
    assert!(matches!(
        SteamInstallation::discover(home.path()),
        Err(DiscoverError::NotFound)
    ));
    mkdir(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps"));
    mkdir(home.join(".steam/root/steamapps"));
    // `.steam/root` comes before the Flatpak path.
    assert_eq!(
        find_root(home.path()).unwrap(),
        home.join(".steam/root").canonicalize().unwrap()
    );
    mkdir(home.join(".local/share/Steam/steamapps"));
    assert_eq!(
        SteamInstallation::discover(home.path()).unwrap().root(),
        home.join(".local/share/Steam").canonicalize().unwrap()
    );
}

#[test]
fn snap_path_is_the_last_candidate() {
    let home = TestDir::new();
    mkdir(home.join(".steam/steam")); // no steamapps: not a candidate
    mkdir(home.join("snap/steam/common/.local/share/Steam/steamapps"));
    assert!(
        find_root(home.path())
            .unwrap()
            .ends_with("snap/steam/common/.local/share/Steam")
    );
}

#[test]
fn scan_games_lists_installed_games_sorted() {
    let (_dir, steam) = standard();
    let games = steam.scan_games();
    let names: Vec<_> = games.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["DlssGame", "FsrGame", "PlainGame"]);
    let dlss = &games[0];
    assert_eq!(dlss.app_id, DLSS);
    assert_eq!(dlss.library, steam.root());
    assert_eq!(
        dlss.install_dir,
        steam.root().join("steamapps/common/DlssGame")
    );
    assert!(dlss.installed());
}

#[test]
fn uninstalled_and_broken_manifests_are_skipped() {
    let (_dir, steam) = standard();
    write(
        steam.root().join("steamapps/appmanifest_900.acf"),
        "\"AppState\"\n{\n\"appid\" \"900\"\n\"name\" \"Gone\"\n\"installdir\" \"Gone\"\n}\n",
    );
    write(
        steam.root().join("steamapps/appmanifest_901.acf"),
        "\"AppState\" {",
    );
    write(
        steam.root().join("steamapps/appmanifest_902.acf"),
        "\"AppState\"\n{\n\"appid\" \"x\"\n\"installdir\" \"Plain\"\n}\n",
    );
    assert_eq!(steam.scan_games().len(), 3);
}

#[test]
fn offline_library_is_skipped_without_error() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    let lib = dir.join("mnt/lib");
    let mut fake = FakeSteam::new(&root);
    let index = fake.add_library(&lib);
    fake.add_game(GameSpec::new(10, "OnRoot"))
        .add_game(GameSpec::new(20, "OnLib").in_library(index));
    fake.build();
    let steam = SteamInstallation::at(&root);
    assert_eq!(steam.library_folders(), [root.clone(), lib.clone()]);
    let games = steam.scan_games();
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].library, lib);

    fs::remove_dir_all(&lib).unwrap(); // the drive is unplugged
    assert_eq!(steam.library_folders(), [root]);
    let games = steam.scan_games();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "OnRoot");
}

#[test]
fn duplicate_libraries_are_listed_once() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    let mut fake = FakeSteam::new(&root);
    fake.add_library(&root);
    fake.build();
    assert_eq!(SteamInstallation::at(&root).library_folders(), [root]);
}

#[test]
fn tools_are_excluded_by_appinfo_type() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    let mut fake = FakeSteam::new(&root);
    fake.add_game(GameSpec::new(10, "RealGame"))
        .add_game(GameSpec::new(11, "Odd Utility")) // no tool-like name, only the type says so
        .add_game(GameSpec::new(12, "DemoThing"))
        .add_game(GameSpec::new(13, "SomeMod"))
        .official_proton(1, "Proton 9.0")
        .appinfo(AppInfoEntry::new(10, "Real Game", "Game"))
        .appinfo(AppInfoEntry::new(11, "Odd Utility", "Tool"))
        .appinfo(AppInfoEntry::new(12, "DemoThing", "Demo"))
        .appinfo(AppInfoEntry::new(13, "SomeMod", "Mod"))
        .appinfo(AppInfoEntry::new(1, "Proton 9.0", "Tool"));
    fake.build();
    let games = SteamInstallation::at(&root).scan_games();
    let mut ids: Vec<_> = games.iter().map(|g| g.app_id).collect();
    ids.sort();
    assert_eq!(ids, [10, 12, 13]);
    let real = games.iter().find(|g| g.app_id == 10).unwrap();
    assert_eq!(real.name, "Real Game"); // appinfo name wins over the manifest
    assert_eq!(real.app_type, "game");
}

#[test]
fn tools_without_appinfo_are_excluded_by_name() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    let mut fake = FakeSteam::new(&root);
    fake.add_game(GameSpec::new(10, "RealGame"))
        .add_game(GameSpec::new(11, "Steam Linux Runtime 3.0 (sniper)"))
        .add_game(GameSpec::new(12, "Steamworks Common Redistributables"))
        .add_game(GameSpec::new(13, "SteamVR"))
        .add_game(GameSpec::new(14, "Steam Audio"))
        .official_proton(1, "Proton 9.0");
    fake.build();
    let games = SteamInstallation::at(&root).scan_games();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "RealGame");
}

#[test]
fn missing_appinfo_file_is_not_an_error() {
    let (_dir, steam) = standard();
    assert!(!steam.root().join("appcache/appinfo.vdf").exists());
    assert_eq!(steam.scan_games().len(), 3);
}

#[test]
fn localized_names_follow_the_ui_language() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    let mut fake = FakeSteam::new(&root);
    fake.add_game(GameSpec::new(292030, "Witcher")).appinfo(
        AppInfoEntry::new(292030, "The Witcher 3", "Game")
            .localized("tchinese", "巫師3：狂獵")
            .localized("japanese", "ウィッチャー３")
            .localized("latam", "  El Brujo  ")
            .localized("french", "   "),
    );
    fake.build();
    let game = SteamInstallation::at(&root).scan_games().remove(0);
    for (code, expected) in [
        ("zh_TW", "巫師3：狂獵"),
        ("ja", "ウィッチャー３"),
        ("es", "El Brujo"),      // spanish missing: falls to latam, trimmed
        ("fr", "The Witcher 3"), // blank names are dropped
        ("de", "The Witcher 3"),
        ("hi", "The Witcher 3"),
        ("xx", "The Witcher 3"),
    ] {
        assert_eq!(game.localized_name(code), expected, "{code}");
    }
    assert_eq!(game.names.len(), 3);
    assert_eq!(steam_language_keys("es"), ["spanish", "latam"]);
    assert!(steam_language_keys("ms").is_empty());
}

#[test]
fn launch_entries_are_ordered_by_key_as_strings() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    let mut entry = AppInfoEntry::new(5, "Many", "Game");
    for i in 0..12 {
        entry = entry.launch(&format!("e{i}.exe"), (i == 3).then_some("windows"));
    }
    let mut fake = FakeSteam::new(&root);
    fake.add_game(GameSpec::new(5, "Many")).appinfo(entry);
    fake.build();
    let game = SteamInstallation::at(&root).scan_games().remove(0);
    let exes: Vec<_> = game
        .launch_entries
        .iter()
        .map(|e| e.executable.as_str())
        .collect();
    // keys "0","1","10","11","2",...: string order, as the Python sorts by str(key)
    assert_eq!(
        exes,
        [
            "e0.exe", "e1.exe", "e10.exe", "e11.exe", "e2.exe", "e3.exe", "e4.exe", "e5.exe",
            "e6.exe", "e7.exe", "e8.exe", "e9.exe"
        ]
    );
    let e3 = game
        .launch_entries
        .iter()
        .find(|e| e.executable == "e3.exe")
        .unwrap();
    assert_eq!(e3.oslist.as_deref(), Some("windows"));
    assert_eq!(e3.launch_type, None);
}

#[test]
fn active_user_prefers_most_recent_login() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    for id in ["0", "7", "42", "notanumber"] {
        mkdir(root.join("userdata").join(id).join("config"));
    }
    mkdir(root.join("steamapps"));
    let steam = SteamInstallation::at(&root);
    // No loginusers.vdf: every numeric folder except 0.
    assert_eq!(
        steam.active_user_dirs(),
        [root.join("userdata/7"), root.join("userdata/42")]
    );
    write_loginusers(
        &root,
        &[
            login(STEAM_ID64_BASE + 7, false),
            login(STEAM_ID64_BASE + 42, true),
        ],
    );
    assert_eq!(steam.active_user_dirs(), [root.join("userdata/42")]);
    // The login names a user without a folder: fall back to all.
    write_loginusers(&root, &[login(STEAM_ID64_BASE + 99, true)]);
    assert_eq!(steam.active_user_dirs().len(), 2);
}

#[test]
fn active_user_breaks_ties_by_timestamp() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    mkdir(root.join("userdata/1/config"));
    mkdir(root.join("userdata/2/config"));
    write(
        root.join("config/loginusers.vdf"),
        format!(
            "\"users\"\n{{\n\"{a}\"\n{{\n\"MostRecent\" \"0\"\n\"Timestamp\" \"100\"\n}}\n\
             \"{b}\"\n{{\n\"MostRecent\" \"0\"\n\"Timestamp\" \"200\"\n}}\n}}\n",
            a = STEAM_ID64_BASE + 1,
            b = STEAM_ID64_BASE + 2
        ),
    );
    assert_eq!(
        SteamInstallation::at(&root).active_user_dirs(),
        [root.join("userdata/2")]
    );
}

#[test]
fn header_image_lookup() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    mkdir(root.join("steamapps"));
    let steam = SteamInstallation::at(&root);
    let cache = root.join("appcache/librarycache");
    assert_eq!(steam.header_image(5), None);

    write(cache.join("5_header.jpg"), "legacy");
    assert_eq!(steam.header_image(5), Some(cache.join("5_header.jpg")));

    write(cache.join("5/library_capsule.jpg"), "c");
    assert_eq!(
        steam.header_image(5),
        Some(cache.join("5/library_capsule.jpg"))
    );

    write(cache.join("5/header.jpg"), "h");
    assert_eq!(steam.header_image(5), Some(cache.join("5/header.jpg")));

    write(cache.join("5/abcdef/library_header.jpg"), "lh");
    assert_eq!(
        steam.header_image(5),
        Some(cache.join("5/abcdef/library_header.jpg"))
    );
}

#[test]
fn compat_tools_official_and_custom() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    let mut fake = FakeSteam::new(&root);
    fake.official_proton(1, "Proton 9.0")
        .official_proton(2, "Proton - Experimental")
        .custom_proton("GE-Proton9-1");
    fake.build();
    mkdir(root.join("steamapps/common/Proton Empty")); // no proton script
    mkdir(root.join("steamapps/common/Other"));
    write(root.join("steamapps/common/Other/proton"), "x"); // not named Proton*
    let tools = SteamInstallation::at(&root).compat_tools();
    let summary: Vec<_> = tools.iter().map(|t| (t.name.as_str(), t.kind)).collect();
    assert_eq!(
        summary,
        [
            ("Proton - Experimental", CompatToolKind::Official),
            ("Proton 9.0", CompatToolKind::Official),
            ("GE-Proton9-1", CompatToolKind::Custom),
        ]
    );
    assert_eq!(
        tools[2].path,
        root.join("compatibilitytools.d/GE-Proton9-1")
    );
}

// ---- localconfig ---------------------------------------------------------------------

fn localconfig_path(steam: &SteamInstallation) -> PathBuf {
    steam
        .root()
        .join(format!("userdata/{USER}/config/localconfig.vdf"))
}

#[test]
fn reads_launch_options() {
    let (_dir, steam) = standard();
    assert_eq!(
        read_launch_options(&steam, DLSS).as_deref(),
        Some("-dx12 %command% -skipintro")
    );
    assert_eq!(read_launch_options(&steam, 100), None);
}

#[test]
fn replaces_only_the_launch_options_value() {
    let (_dir, steam) = standard();
    let path = localconfig_path(&steam);
    let before = fs::read_to_string(&path).unwrap();
    write_launch_options_offline(&steam, DLSS, "WINEDLLOVERRIDES=\"winmm=n,b\" %command%").unwrap();
    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(
        after,
        before.replace(
            "\"-dx12 %command% -skipintro\"",
            "\"WINEDLLOVERRIDES=\\\"winmm=n,b\\\" %command%\""
        )
    );
    assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), before);
    assert_eq!(
        read_launch_options(&steam, DLSS).as_deref(),
        Some("WINEDLLOVERRIDES=\"winmm=n,b\" %command%")
    );
}

#[test]
fn adds_a_missing_app_node_keeping_other_bytes() {
    let (_dir, steam) = standard();
    let path = localconfig_path(&steam);
    let before = fs::read_to_string(&path).unwrap();
    write_launch_options_offline(&steam, 100, "FOO=1 %command%").unwrap();
    let after = fs::read_to_string(&path).unwrap();
    let added = "\t\t\t\t\t\"100\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"FOO=1 %command%\"\n\t\t\t\t\t}\n";
    assert_eq!(after.replace(added, ""), before);
    assert!(after.contains(added));
    assert_eq!(
        read_launch_options(&steam, 100).as_deref(),
        Some("FOO=1 %command%")
    );
    assert_eq!(
        read_launch_options(&steam, DLSS).as_deref(),
        Some("-dx12 %command% -skipintro")
    );
}

#[test]
fn adds_a_launch_options_key_to_an_existing_app() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    mkdir(root.join("steamapps"));
    let text = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"7\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"playtime\"\t\t\"5\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";
    let path = root.join("userdata/1/config/localconfig.vdf");
    write(&path, text);
    let steam = SteamInstallation::at(&root);
    write_launch_options_offline(&steam, 7, "-x").unwrap();
    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(
        after.replace("\t\t\t\t\t\t\"LaunchOptions\"\t\t\"-x\"\n", ""),
        text
    );
    assert_eq!(read_launch_options(&steam, 7).as_deref(), Some("-x"));
}

#[test]
fn creates_missing_nodes_and_matches_keys_case_insensitively() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    mkdir(root.join("steamapps"));
    let empty = root.join("userdata/1/config/localconfig.vdf");
    write(&empty, "\"UserLocalConfigStore\"\n{\n}\n");
    let steam = SteamInstallation::at(&root);
    write_launch_options_offline(&steam, 9, "-a").unwrap();
    assert_eq!(read_launch_options(&steam, 9).as_deref(), Some("-a"));
    let created = fs::read_to_string(&empty).unwrap();
    assert!(created.starts_with("\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n"));
    assert!(created.ends_with(
        "\t\t\t\t\t\t\"LaunchOptions\"\t\t\"-a\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n"
    ));

    // Lower-case spellings are edited in place, not duplicated.
    let mixed = "\"userlocalconfigstore\"\n{\n\"SOFTWARE\"\n{\n\"valve\"\n{\n\"steam\"\n{\n\"Apps\"\n{\n\"9\"\n{\n\"launchoptions\"\t\t\"old\"\n}\n}\n}\n}\n}\n}\n";
    write(&empty, mixed);
    assert_eq!(read_launch_options(&steam, 9).as_deref(), Some("old"));
    write_launch_options_offline(&steam, 9, "new").unwrap();
    assert_eq!(
        fs::read_to_string(&empty).unwrap(),
        mixed.replace("\"old\"", "\"new\"")
    );
}

#[test]
fn non_utf8_bytes_elsewhere_survive_an_edit() {
    let dir = TestDir::new();
    let root = dir.join("Steam");
    mkdir(root.join("steamapps"));
    let path = root.join("userdata/1/config/localconfig.vdf");
    let text = b"\"UserLocalConfigStore\"\r\n{\r\n\t\"name\"\t\t\"caf\xe9\"\r\n\t\"Software\"\r\n\t{\r\n\t\t\"Valve\"\r\n\t\t{\r\n\t\t\t\"Steam\"\r\n\t\t\t{\r\n\t\t\t\t\"apps\"\r\n\t\t\t\t{\r\n\t\t\t\t}\r\n\t\t\t}\r\n\t\t}\r\n\t}\r\n}\r\n".to_vec();
    write(&path, &text);
    let steam = SteamInstallation::at(&root);
    write_launch_options_offline(&steam, 3, "-z").unwrap();
    let after = fs::read(&path).unwrap();
    assert!(after.windows(5).any(|w| w == b"caf\xe9\""));
    assert!(after.contains(&b'\r'));
    assert!(!after.windows(2).any(|w| w[0] != b'\r' && w[1] == b'\n'));
    // Removing what was inserted gives the original.
    let marker = b"\t\t\t\t\t\"3\"\r\n";
    let start = after
        .windows(marker.len())
        .position(|w| w == marker)
        .unwrap();
    let inserted = "\t\t\t\t\t\"3\"\r\n\t\t\t\t\t{\r\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"-z\"\r\n\t\t\t\t\t}\r\n";
    let mut rebuilt = after[..start].to_vec();
    rebuilt.extend_from_slice(&after[start + inserted.len()..]);
    assert_eq!(rebuilt, text);
}

#[test]
fn missing_localconfig_is_an_error() {
    let (_dir, steam) = standard();
    fs::remove_file(localconfig_path(&steam)).unwrap();
    assert!(matches!(
        write_launch_options_offline(&steam, DLSS, "x"),
        Err(LocalConfigError::NotFound)
    ));
    assert_eq!(read_launch_options(&steam, DLSS), None);
}

#[test]
fn malformed_localconfig_is_left_alone() {
    let (_dir, steam) = standard();
    let path = localconfig_path(&steam);
    write(&path, "\"UserLocalConfigStore\"\n{\n\"Software\"\n{\n");
    assert!(matches!(
        write_launch_options_offline(&steam, DLSS, "x"),
        Err(LocalConfigError::Malformed)
    ));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "\"UserLocalConfigStore\"\n{\n\"Software\"\n{\n"
    );
    assert!(!backup_path(&path).exists());
}

// ---- shortcuts -----------------------------------------------------------------------

fn sample_shortcuts() -> Vec<Shortcut> {
    vec![
        Shortcut {
            app_id: 0xC0DE_1234,
            app_name: "  Heroic Game ".into(),
            exe: "\"/usr/bin/flatpak\"".into(),
            start_dir: "\"/usr/bin/\"".into(),
            launch_options: "run com.heroicgameslauncher.hgl heroic://launch/legendary/abc".into(),
            icon: "/icons/a.png".into(),
            tags: vec!["Favorites".into(), "Deck".into()],
        },
        Shortcut {
            app_id: 0x8000_0001,
            app_name: "Second".into(),
            exe: "\"/games/second.exe\"".into(),
            start_dir: "\"/games\"".into(),
            launch_options: String::new(),
            icon: String::new(),
            tags: vec![],
        },
    ]
}

fn shortcuts_file(dir: &TestDir) -> PathBuf {
    let path = dir.join("Steam/userdata/42/config/shortcuts.vdf");
    write(&path, shortcuts_bytes(&sample_shortcuts()));
    path
}

#[test]
fn reads_shortcuts() {
    let dir = TestDir::new();
    let path = shortcuts_file(&dir);
    let list = read_shortcuts(&path).unwrap();
    assert_eq!(list.len(), 2);
    let first = &list[0];
    assert_eq!(first.index, "0");
    assert_eq!(first.app_id, 0xC0DE_1234);
    assert_eq!(first.name, "Heroic Game");
    assert_eq!(first.exe, "/usr/bin/flatpak"); // quotes stripped
    assert_eq!(first.start_dir, "/usr/bin/");
    assert_eq!(
        first.launch_options,
        "run com.heroicgameslauncher.hgl heroic://launch/legendary/abc"
    );
    assert_eq!(first.icon, "/icons/a.png");
    assert_eq!(first.tags, ["Favorites", "Deck"]);
    assert_eq!(list[1].index, "1");
    assert_eq!(list[1].app_id, 0x8000_0001); // negative int32 kept as unsigned
    assert!(list[1].tags.is_empty());
}

#[test]
fn game_id_of_a_shortcut() {
    assert_eq!(
        shortcut_game_id(0x8000_0001),
        (0x8000_0001u64 << 32) | 0x0200_0000
    );
    assert_eq!(shortcut_game_id(0x8000_0001), 0x8000_0001_0200_0000);
    assert_eq!(
        rungameid_url(0x8000_0001),
        format!("steam://rungameid/{}", 0x8000_0001_0200_0000u64)
    );
    let dir = TestDir::new();
    let list = read_shortcuts(&shortcuts_file(&dir)).unwrap();
    assert_eq!(list[1].game_id(), 0x8000_0001_0200_0000);
}

#[test]
fn missing_shortcuts_file_is_empty() {
    let dir = TestDir::new();
    assert!(
        read_shortcuts(&dir.join("nope/shortcuts.vdf"))
            .unwrap()
            .is_empty()
    );
    let path = dir.join("shortcuts.vdf");
    assert!(matches!(
        set_launch_options(&path, 1, "x"),
        Err(ShortcutError::NotFound(1))
    ));
    assert!(!path.exists());
}

#[test]
fn damaged_shortcuts_file_is_an_error() {
    let dir = TestDir::new();
    let path = dir.join("shortcuts.vdf");
    let bytes = shortcuts_bytes(&sample_shortcuts());
    write(&path, &bytes[..bytes.len() - 5]);
    assert!(matches!(
        read_shortcuts(&path),
        Err(ShortcutError::Truncated)
    ));
    write(&path, [0x09u8, b'x', 0]);
    assert!(matches!(
        read_shortcuts(&path),
        Err(ShortcutError::UnknownType(9))
    ));
}

#[test]
fn unchanged_file_round_trips_byte_identically() {
    let plain = shortcuts_bytes(&sample_shortcuts());
    let parsed = ShortcutsFile::parse(&plain).unwrap();
    assert_eq!(parsed.to_bytes(), plain);

    // Unknown value types, a duplicate key and trailing bytes all survive.
    let mut odd = Vec::new();
    odd.extend_from_slice(b"\x00shortcuts\x00\x000\x00");
    odd.extend_from_slice(b"\x02appid\x00\x01\x00\x00\x80");
    odd.extend_from_slice(b"\x01AppName\x00caf\xe9\x00");
    odd.extend_from_slice(b"\x07LastPlayed\x00\x01\x02\x03\x04\x05\x06\x07\x08");
    odd.extend_from_slice(b"\x03Ratio\x00\x00\x00\x80\x3f");
    odd.extend_from_slice(b"\x05Wide\x00h\x00i\x00\x00\x00");
    odd.extend_from_slice(b"\x01AppName\x00dup\x00");
    odd.extend_from_slice(b"\x08\x08\x08tail");
    let parsed = ShortcutsFile::parse(&odd).unwrap();
    assert_eq!(parsed.trailer, b"tail");
    assert_eq!(parsed.to_bytes(), odd);
}

#[test]
fn setting_the_same_value_leaves_the_file_identical() {
    let dir = TestDir::new();
    let path = shortcuts_file(&dir);
    let before = fs::read(&path).unwrap();
    let current = read_shortcuts(&path).unwrap()[1].launch_options.clone();
    set_launch_options(&path, 0x8000_0001, &current).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn set_launch_options_changes_one_field_only() {
    let dir = TestDir::new();
    let path = shortcuts_file(&dir);
    let before_bytes = fs::read(&path).unwrap();
    let before = ShortcutsFile::parse(&before_bytes).unwrap();

    set_launch_options(&path, 0xC0DE_1234, "mako-run %command% \"quoted\"").unwrap();

    let after_bytes = fs::read(&path).unwrap();
    let after = ShortcutsFile::parse(&after_bytes).unwrap();
    assert_eq!(fs::read(backup_path(&path)).unwrap(), before_bytes);

    // Same tree except the one string.
    let mut expected = before.clone();
    let Kv::Map(top) = &mut expected.root[0].1 else {
        panic!()
    };
    let Kv::Map(entry) = &mut top[0].1 else {
        panic!()
    };
    let slot = entry
        .iter_mut()
        .find(|(k, _)| k == b"LaunchOptions")
        .unwrap();
    slot.1 = Kv::Str(b"mako-run %command% \"quoted\"".to_vec());
    assert_eq!(after, expected);

    // Byte-level: the difference is exactly the replaced string.
    let old = b"run com.heroicgameslauncher.hgl heroic://launch/legendary/abc";
    let new = b"mako-run %command% \"quoted\"";
    let at = before_bytes
        .windows(old.len())
        .position(|w| w == old)
        .unwrap();
    let mut rebuilt = before_bytes[..at].to_vec();
    rebuilt.extend_from_slice(new);
    rebuilt.extend_from_slice(&before_bytes[at + old.len()..]);
    assert_eq!(after_bytes, rebuilt);

    let list = read_shortcuts(&path).unwrap();
    assert_eq!(list[0].launch_options, "mako-run %command% \"quoted\"");
    assert_eq!(list[1], read_shortcuts_before(&before_bytes)[1]);
}

fn read_shortcuts_before(bytes: &[u8]) -> Vec<fgsa_steam::shortcuts::Shortcut> {
    fgsa_steam::shortcuts::shortcuts_of(&ShortcutsFile::parse(bytes).unwrap())
}

#[test]
fn unknown_shortcut_is_not_found() {
    let dir = TestDir::new();
    let path = shortcuts_file(&dir);
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        set_launch_options(&path, 5, "x"),
        Err(ShortcutError::NotFound(5))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(!backup_path(&path).exists());
}

#[test]
fn launch_options_field_is_added_when_absent() {
    let dir = TestDir::new();
    let path = dir.join("shortcuts.vdf");
    write(
        &path,
        b"\x00shortcuts\x00\x000\x00\x02appid\x00\x07\x00\x00\x80\x01AppName\x00A\x00\x08\x08\x08",
    );
    set_launch_options(&path, 0x8000_0007, "-x").unwrap();
    let list = read_shortcuts(&path).unwrap();
    assert_eq!(list[0].launch_options, "-x");
    assert_eq!(list[0].name, "A");
}
