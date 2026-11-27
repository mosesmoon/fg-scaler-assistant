//! Writing per-game launch settings of Heroic and Lutris games, against testkit trees.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

use fgsa_core::procscan::ProcessInfo;
use fgsa_launchers::heroic;
use fgsa_launchers::heroic_write::{self as hw, RemoveOutcome, WriteError};
use fgsa_launchers::lutris;
use fgsa_launchers::lutris_write as lw;
use fgsa_launchers::model::{LauncherGame, LauncherKind};
use fgsa_testkit::launchers::{
    FakeHeroic, FakeLutris, HeroicGame, HeroicStore, LutrisGame, LutrisLayout, heroic_native_root,
};
use fgsa_testkit::{TestDir, write};
use serde_json::{Value, json};

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn json_of(path: &Path) -> Value {
    serde_json::from_str(&read(path)).unwrap()
}

fn yaml_of(path: &Path) -> serde_norway::Value {
    serde_norway::from_str(&read(path)).unwrap()
}

fn bak_exists(path: &Path) -> bool {
    fgsa_core::fsx::backup_path(path).exists()
}

const MAKO: &str = "/home/user/.local/bin/mako-launch";

// ---- Heroic fixtures ---------------------------------------------------------------------

fn heroic_game_from(home: &Path, builder: HeroicGame) -> LauncherGame {
    let mut fake = FakeHeroic::new(heroic_native_root(home));
    fake.add_game(builder);
    fake.build();
    let found = heroic::discover(home);
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    found.games.into_iter().next().unwrap()
}

fn epic(home: &Path) -> HeroicGame {
    HeroicGame::new(
        HeroicStore::Epic,
        "Fortnite",
        "Fortnite Title",
        &home.join("Games/epic"),
    )
    .exe("Bin/fn.exe")
}

fn heroic_game(home: &Path) -> LauncherGame {
    heroic_game_from(home, epic(home))
}

fn config(game: &LauncherGame) -> &Path {
    game.config_path.as_deref().unwrap()
}

fn entries(doc: &Value, key: &str) -> Vec<Value> {
    doc["Fortnite"][key].as_array().cloned().unwrap_or_default()
}

// ---- Heroic wrappers ---------------------------------------------------------------------

#[test]
fn heroic_add_wrapper_appends_and_keeps_user_wrappers() {
    let home = TestDir::new();
    let game = heroic_game_from(
        home.path(),
        epic(home.path())
            .wrapper("/usr/bin/gamemoderun", "")
            .env("FOO", "1"),
    );
    let before = json_of(config(&game));
    assert!(!hw::has_wrapper(&game, "mako-launch"));

    let record = hw::add_wrapper(&game, Path::new(MAKO), "--fast").unwrap();
    assert!(!record.already_present);
    assert!(!record.created_array);
    assert!(hw::has_wrapper(&game, "MAKO-launch"));

    let after = json_of(config(&game));
    assert_eq!(
        entries(&after, "wrapperOptions"),
        vec![
            json!({"exe": "/usr/bin/gamemoderun", "args": ""}),
            json!({"exe": MAKO, "args": "--fast"}),
        ]
    );
    // Every other key is untouched, in place.
    assert_eq!(
        after["Fortnite"]["enviromentOptions"],
        before["Fortnite"]["enviromentOptions"]
    );
    let keys = |doc: &Value| -> Vec<String> {
        doc["Fortnite"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    };
    assert_eq!(keys(&after), keys(&before));
    let top: Vec<_> = after.as_object().unwrap().keys().cloned().collect();
    assert_eq!(top, ["Fortnite", "version", "explicit"]);
    assert!(bak_exists(config(&game)));

    let settings = hw::read_settings(&game);
    assert_eq!(settings.wrappers.len(), 2);
    assert_eq!(settings.env["FOO"], "1");
}

#[test]
fn heroic_wrapper_add_then_remove_restores_file_bytes() {
    let home = TestDir::new();
    let game = heroic_game_from(
        home.path(),
        epic(home.path()).wrapper("/usr/bin/gamemoderun", "-x"),
    );
    // The testkit writes the shape Heroic writes (two-space JSON, no trailing newline).
    let original = read(config(&game));
    let record = hw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    assert_ne!(read(config(&game)), original);
    assert_eq!(
        hw::remove_wrapper(&game, &record).unwrap(),
        RemoveOutcome::Removed
    );
    assert_eq!(read(config(&game)), original);
}

#[test]
fn heroic_wrapper_hand_written_file_keeps_meaning_and_style() {
    let home = TestDir::new();
    let game = heroic_game(home.path());
    // Four-space indent, trailing newline, foreign top-level key before the game, odd order.
    let text = "{\n    \"other\": {\"x\": [1, 2.5, null]},\n    \"Fortnite\": {\n        \"zeta\": 1,\n        \"wrapperOptions\": [\n            {\"exe\": \"/opt/w\", \"args\": \"a b\", \"extra\": true}\n        ],\n        \"alpha\": \"\\u00e9\"\n    },\n    \"version\": \"v0\",\n    \"explicit\": false\n}\n";
    write(config(&game), text);
    let original = json_of(config(&game));

    let record = hw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    let written = read(config(&game));
    assert!(written.ends_with("}\n"));
    assert!(
        written.contains("\n    \"other\""),
        "indent kept: {written}"
    );
    let order: Vec<_> = json_of(config(&game))["Fortnite"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(order, ["zeta", "wrapperOptions", "alpha"]);

    hw::remove_wrapper(&game, &record).unwrap();
    assert_eq!(json_of(config(&game)), original);
    // Same style: this file round-trips byte for byte except the ASCII escape.
    assert!(read(config(&game)).contains("\"extra\": true"));
}

#[test]
fn heroic_wrapper_already_present_changes_nothing() {
    let home = TestDir::new();
    let game = heroic_game_from(
        home.path(),
        epic(home.path()).wrapper("/somewhere/else/mako-launch", "--mine"),
    );
    let original = read(config(&game));
    let record = hw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    assert!(record.already_present);
    assert_eq!(read(config(&game)), original);
    assert!(!bak_exists(config(&game)));
    // Removing an already_present record must not take the user's entry out.
    assert_eq!(
        hw::remove_wrapper(&game, &record).unwrap(),
        RemoveOutcome::NotFound
    );
    assert_eq!(read(config(&game)), original);
}

#[test]
fn heroic_wrapper_path_with_spaces_is_not_quoted() {
    let home = TestDir::new();
    let game = heroic_game(home.path());
    let exe = Path::new("/home/user/My Tools/mako-launch");
    let record = hw::add_wrapper(&game, exe, "").unwrap();
    assert_eq!(record.exe, "/home/user/My Tools/mako-launch");
    let doc = json_of(config(&game));
    assert_eq!(
        entries(&doc, "wrapperOptions"),
        vec![json!({"exe": "/home/user/My Tools/mako-launch", "args": ""})]
    );
}

#[test]
fn heroic_missing_file_is_created_in_heroics_shape_and_removed_again() {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()).without_config());
    assert!(!config(&game).exists());
    assert!(hw::read_settings(&game).wrappers.is_empty());

    let record = hw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    assert!(record.created_array);
    let text = read(config(&game));
    assert!(!text.ends_with('\n'), "Heroic writes no trailing newline");
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({
            "Fortnite": {"wrapperOptions": [{"exe": MAKO, "args": ""}]},
            "version": "v0",
            "explicit": true,
        })
    );
    let top: Vec<_> = json_of(config(&game))
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(top, ["Fortnite", "version", "explicit"]);

    hw::remove_wrapper(&game, &record).unwrap();
    assert!(!config(&game).exists());
}

#[test]
fn heroic_global_defaults_are_seeded_not_dropped() {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()).without_config());
    let root = heroic_native_root(home.path());
    write(
        root.join("config.json"),
        serde_json::to_string_pretty(&json!({
            "defaultSettings": {
                "wrapperOptions": [{"exe": "/usr/bin/gamemoderun", "args": ""}],
                "enviromentOptions": [{"key": "WINEDLLOVERRIDES", "value": "mscoree=d"}],
            },
            "version": "v0",
        }))
        .unwrap(),
    );
    assert_eq!(hw::read_settings(&game).wrappers.len(), 1);
    assert_eq!(
        hw::read_settings(&game).env["WINEDLLOVERRIDES"],
        "mscoree=d"
    );

    let wrapper = hw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    let env = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    assert!(
        !env.created_var,
        "the variable came from the global default"
    );
    let doc = json_of(config(&game));
    assert_eq!(entries(&doc, "wrapperOptions").len(), 2);
    assert_eq!(
        entries(&doc, "enviromentOptions"),
        vec![json!({"key": "WINEDLLOVERRIDES", "value": "mscoree=d;winmm=n,b"})]
    );

    hw::remove_dll_override(&game, &env).unwrap();
    hw::remove_wrapper(&game, &wrapper).unwrap();
    assert!(!config(&game).exists(), "back to inheriting the defaults");
}

// ---- Heroic DLL override -----------------------------------------------------------------

fn heroic_var(game: &LauncherGame) -> Option<String> {
    let doc = json_of(config(game));
    entries(&doc, "enviromentOptions")
        .iter()
        .find(|e| {
            e["key"]
                .as_str()
                .unwrap()
                .eq_ignore_ascii_case("WINEDLLOVERRIDES")
        })
        .map(|e| e["value"].as_str().unwrap().to_string())
}

#[test]
fn heroic_dll_override_creates_the_variable_and_removal_restores_bytes() {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()).env("FOO", "1"));
    let original = read(config(&game));
    let record = hw::add_dll_override(&game, "winmm.dll").unwrap().unwrap();
    assert!(record.created_var);
    assert!(!record.created_container);
    assert_eq!(record.before, None);
    assert_eq!(record.after, "winmm=n,b");
    assert_eq!(heroic_var(&game).as_deref(), Some("winmm=n,b"));
    assert_eq!(
        hw::remove_dll_override(&game, &record).unwrap(),
        RemoveOutcome::Restored
    );
    assert_eq!(read(config(&game)), original);
}

#[test]
fn heroic_dll_override_appends_to_an_existing_value_in_any_spelling() {
    let home = TestDir::new();
    let game = heroic_game_from(
        home.path(),
        epic(home.path()).env("winedlloverrides", "\"mscoree=d\""),
    );
    let original = read(config(&game));
    let record = hw::add_dll_override(&game, "WinMM").unwrap().unwrap();
    assert_eq!(record.key, "winedlloverrides");
    assert!(!record.created_var);
    assert_eq!(record.text, ";winmm=n,b");
    assert_eq!(
        heroic_var(&game).as_deref(),
        Some("\"mscoree=d;winmm=n,b\"")
    );
    hw::remove_dll_override(&game, &record).unwrap();
    assert_eq!(read(config(&game)), original);
}

#[test]
fn heroic_dll_override_noop_and_conflict() {
    let home = TestDir::new();
    let game = heroic_game_from(
        home.path(),
        epic(home.path()).env("WINEDLLOVERRIDES", "x=d;winmm=n,b"),
    );
    let original = read(config(&game));
    assert_eq!(hw::add_dll_override(&game, "winmm").unwrap(), None);
    assert_eq!(read(config(&game)), original);
    assert!(!bak_exists(config(&game)));

    let home = TestDir::new();
    let game = heroic_game_from(
        home.path(),
        epic(home.path()).env("WINEDLLOVERRIDES", "winmm=b"),
    );
    let original = read(config(&game));
    let error = hw::add_dll_override(&game, "winmm").unwrap_err();
    assert!(matches!(error, WriteError::DllConflict { ref dll } if dll == "winmm"));
    assert_eq!(read(config(&game)), original);
    // A different DLL is fine next to it.
    assert!(hw::add_dll_override(&game, "dxgi").unwrap().is_some());
}

#[test]
fn heroic_dll_override_removal_after_the_user_edited_the_value() {
    let home = TestDir::new();
    let game = heroic_game_from(
        home.path(),
        epic(home.path()).env("WINEDLLOVERRIDES", "mscoree=d"),
    );
    let record = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    let edit = |value: &str| {
        let mut doc = json_of(config(&game));
        doc["Fortnite"]["enviromentOptions"][0]["value"] = json!(value);
        fs::write(config(&game), serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    };
    edit("dxgi=n;mscoree=d;winmm=n,b;ole32=b");
    assert_eq!(
        hw::remove_dll_override(&game, &record).unwrap(),
        RemoveOutcome::Removed
    );
    assert_eq!(
        heroic_var(&game).as_deref(),
        Some("dxgi=n;mscoree=d;ole32=b")
    );
    // Nothing of ours is left now.
    assert_eq!(
        hw::remove_dll_override(&game, &record).unwrap(),
        RemoveOutcome::NotFound
    );

    // A variable we created stays while the user keeps other entries, and goes when empty.
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()));
    let record = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    edit_value(&game, "winmm=n,b;dxgi=n");
    hw::remove_dll_override(&game, &record).unwrap();
    assert_eq!(heroic_var(&game).as_deref(), Some("dxgi=n"));

    let record = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    assert_eq!(heroic_var(&game).as_deref(), Some("dxgi=n;winmm=n,b"));
    edit_value(&game, "winmm=n,b");
    // Now the user's value is just ours; deleting our entry empties it. The variable existed
    // before this second add, so it stays (empty).
    hw::remove_dll_override(&game, &record).unwrap();
    assert_eq!(heroic_var(&game).as_deref(), Some(""));
}

fn edit_value(game: &LauncherGame, value: &str) {
    let mut doc = json_of(config(game));
    doc["Fortnite"]["enviromentOptions"][0]["value"] = json!(value);
    fs::write(config(game), serde_json::to_string_pretty(&doc).unwrap()).unwrap();
}

#[test]
fn heroic_created_variable_is_deleted_when_the_user_edit_empties_it() {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()));
    let record = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    edit_value(&game, "  winmm=n,b ");
    hw::remove_dll_override(&game, &record).unwrap();
    assert_eq!(heroic_var(&game), None);
}

#[test]
fn heroic_dll_override_missing_file_is_created_and_removed() {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()).without_config());
    let record = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    assert!(record.created_var && record.created_container);
    assert_eq!(
        json_of(config(&game)),
        json!({
            "Fortnite": {"enviromentOptions": [{"key": "WINEDLLOVERRIDES", "value": "winmm=n,b"}]},
            "version": "v0",
            "explicit": true,
        })
    );
    hw::remove_dll_override(&game, &record).unwrap();
    assert!(!config(&game).exists());
}

#[test]
fn heroic_records_serialise() {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()).env("A", "b"));
    let wrapper = hw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    let env = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    let wrapper: hw::WrapperRecord =
        serde_json::from_str(&serde_json::to_string(&wrapper).unwrap()).unwrap();
    let env: fgsa_launchers::heroic_write::EnvRecord =
        serde_json::from_str(&serde_json::to_string(&env).unwrap()).unwrap();
    hw::remove_dll_override(&game, &env).unwrap();
    hw::remove_wrapper(&game, &wrapper).unwrap();
    assert_eq!(heroic_var(&game), None);
}

fn heroic_combo(builder: impl Fn(&Path) -> HeroicGame, wrapper_first: bool, remove_first: bool) {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), builder(home.path()));
    let existed = config(&game).exists();
    let original = existed.then(|| read(config(&game)));
    let (wrapper, env);
    if wrapper_first {
        wrapper = hw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
        env = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    } else {
        env = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
        wrapper = hw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    }
    let settings = hw::read_settings(&game);
    assert!(settings.wrappers.iter().any(|w| w.exe == MAKO));
    assert_eq!(
        settings.env["WINEDLLOVERRIDES"]
            .matches("winmm=n,b")
            .count(),
        1
    );
    if remove_first == wrapper_first {
        hw::remove_wrapper(&game, &wrapper).unwrap();
        hw::remove_dll_override(&game, &env).unwrap();
    } else {
        hw::remove_dll_override(&game, &env).unwrap();
        hw::remove_wrapper(&game, &wrapper).unwrap();
    }
    match original {
        Some(original) => assert_eq!(read(config(&game)), original),
        None => assert!(!config(&game).exists()),
    }
}

#[test]
fn heroic_wrapper_and_override_in_every_order_end_with_the_original_settings() {
    for wrapper_first in [true, false] {
        for remove_first in [true, false] {
            heroic_combo(
                |home| {
                    epic(home)
                        .wrapper("/usr/bin/gamemoderun", "")
                        .env("WINEDLLOVERRIDES", "mscoree=d")
                },
                wrapper_first,
                remove_first,
            );
            heroic_combo(epic, wrapper_first, remove_first);
            heroic_combo(
                |home| epic(home).without_config(),
                wrapper_first,
                remove_first,
            );
        }
    }
}

#[test]
fn heroic_file_written_by_us_round_trips_byte_for_byte() {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()).without_config());
    let first = hw::add_wrapper(&game, Path::new("/opt/first"), "").unwrap();
    let snapshot = read(config(&game));
    let wrapper = hw::add_wrapper(&game, Path::new(MAKO), "x").unwrap();
    let env = hw::add_dll_override(&game, "winmm").unwrap().unwrap();
    hw::remove_wrapper(&game, &wrapper).unwrap();
    hw::remove_dll_override(&game, &env).unwrap();
    assert_eq!(read(config(&game)), snapshot);
    hw::remove_wrapper(&game, &first).unwrap();
}

#[test]
fn heroic_errors() {
    let home = TestDir::new();
    let game = heroic_game_from(home.path(), epic(home.path()));
    // Wrong launcher.
    let mut other = game.clone();
    other.launcher = LauncherKind::Lutris;
    assert!(matches!(
        hw::add_wrapper(&other, Path::new(MAKO), ""),
        Err(WriteError::WrongLauncher)
    ));
    // No path.
    let mut nopath = game.clone();
    nopath.config_path = None;
    assert!(matches!(
        hw::add_dll_override(&nopath, "winmm"),
        Err(WriteError::NoConfigPath)
    ));
    // Broken JSON is reported, not overwritten.
    write(config(&game), "{ not json");
    assert!(matches!(
        hw::add_wrapper(&game, Path::new(MAKO), ""),
        Err(WriteError::Json { .. })
    ));
    assert_eq!(read(config(&game)), "{ not json");
    assert!(hw::read_settings(&game).wrappers.is_empty());
    // A wrapperOptions that is not an array is not replaced.
    write(
        config(&game),
        r#"{"Fortnite": {"wrapperOptions": "oops"}, "version": "v0"}"#,
    );
    assert!(matches!(
        hw::add_wrapper(&game, Path::new(MAKO), ""),
        Err(WriteError::Malformed {
            what: "wrapperOptions",
            ..
        })
    ));
}

// ---- Lutris fixtures ---------------------------------------------------------------------

fn lutris_game_from(home: &Path, builder: impl FnOnce(LutrisGame) -> LutrisGame) -> LauncherGame {
    let mut fake = FakeLutris::native(home, LutrisLayout::ConfigDir);
    fake.add_game(builder(LutrisGame::new(
        7,
        "Some Game",
        "wine",
        &home.join("Games/some-game"),
    )));
    fake.build();
    let found = lutris::discover(home);
    assert!(found.warnings.is_empty(), "{:?}", found.warnings);
    found.games.into_iter().next().unwrap()
}

fn system(path: &Path) -> serde_norway::Value {
    yaml_of(path)
        .get("system")
        .cloned()
        .unwrap_or(serde_norway::Value::Null)
}

fn prefix_of(path: &Path) -> Option<String> {
    system(path)
        .get("prefix_command")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

fn var_of(path: &Path) -> Option<String> {
    system(path)
        .get("env")
        .and_then(|env| env.get("WINEDLLOVERRIDES"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

// ---- Lutris wrapper ----------------------------------------------------------------------

#[test]
fn lutris_wrapper_is_prepended_before_the_users_prefix() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.prefix_command("gamemoderun --opt"));
    assert!(lw::has_wrapper(&game, "gamemoderun"));
    assert!(!lw::has_wrapper(&game, "mako-launch"));

    let record = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    assert!(!record.already_present);
    assert_eq!(record.text, format!("{MAKO} "));
    assert_eq!(
        prefix_of(config(&game)).unwrap(),
        format!("{MAKO} gamemoderun --opt")
    );
    assert!(lw::has_wrapper(&game, "mako-launch"));
    assert_eq!(
        lw::read_settings(&game).prefix_command.unwrap(),
        format!("{MAKO} gamemoderun --opt")
    );

    assert_eq!(
        lw::remove_wrapper(&game, &record).unwrap(),
        RemoveOutcome::Restored
    );
    assert_eq!(prefix_of(config(&game)).unwrap(), "gamemoderun --opt");
}

#[test]
fn lutris_wrapper_path_with_spaces_and_quotes_is_quoted() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g);
    let exe = Path::new("/home/user/My Tools/it's/mako-launch");
    let record = lw::add_wrapper(&game, exe, "--profile fast").unwrap();
    let prefix = prefix_of(config(&game)).unwrap();
    assert_eq!(
        prefix,
        r#"'/home/user/My Tools/it'\''s/mako-launch' --profile fast"#
    );
    assert_eq!(record.text, prefix);
    assert!(lw::has_wrapper(&game, "mako-launch"));
    lw::remove_wrapper(&game, &record).unwrap();
    assert_eq!(prefix_of(config(&game)), None);
}

#[test]
fn lutris_wrapper_removal_takes_out_exactly_the_inserted_text() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.prefix_command("gamemoderun"));
    let record = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    // The user prepends and appends their own words afterwards.
    let mut doc = yaml_of(config(&game));
    doc["system"]["prefix_command"] =
        serde_norway::Value::String(format!("taskset -c 0 {MAKO} gamemoderun mangohud"));
    fs::write(config(&game), serde_norway::to_string(&doc).unwrap()).unwrap();
    assert_eq!(
        lw::remove_wrapper(&game, &record).unwrap(),
        RemoveOutcome::Removed
    );
    assert_eq!(
        prefix_of(config(&game)).unwrap(),
        "taskset -c 0 gamemoderun mangohud"
    );
    assert_eq!(
        lw::remove_wrapper(&game, &record).unwrap(),
        RemoveOutcome::NotFound
    );
}

#[test]
fn lutris_wrapper_already_present_changes_nothing() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| {
        g.prefix_command("env A=1 '/other/dir/mako-launch' --x")
    });
    let original = read(config(&game));
    let record = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    assert!(record.already_present);
    assert_eq!(read(config(&game)), original);
    assert!(!bak_exists(config(&game)));
    assert_eq!(
        lw::remove_wrapper(&game, &record).unwrap(),
        RemoveOutcome::NotFound
    );
    assert_eq!(read(config(&game)), original);
}

#[test]
fn lutris_missing_file_is_created_and_deleted_again() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.without_config());
    assert!(!config(&game).exists());
    assert!(lw::read_settings(&game).prefix_command.is_none());
    let record = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    assert_eq!(
        yaml_of(config(&game)),
        serde_norway::from_str::<serde_norway::Value>(&format!(
            "system:\n  prefix_command: {MAKO}\n"
        ))
        .unwrap()
    );
    assert_eq!(
        read(config(&game)),
        format!("system:\n  prefix_command: {MAKO}\n")
    );
    lw::remove_wrapper(&game, &record).unwrap();
    assert!(!config(&game).exists());
}

#[test]
fn lutris_other_keys_and_order_survive_but_comments_do_not() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g);
    let text = "# my notes\nzeta: 1\ngame:\n  exe: /g/game.exe  # inline\n  prefix: ~/pfx\nwine:\n  version: wine-ge-8\nsystem:\n  gamemode: true\n  env:\n    FOO: 'a b'\n    NUM: 5\nalpha: [1, 2]\n";
    write(config(&game), text);
    let original = yaml_of(config(&game));
    let record = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    let env = lw::add_dll_override(&game, "winmm").unwrap().unwrap();
    let written = read(config(&game));
    assert!(!written.contains("my notes"), "comments are not preserved");
    let top: Vec<String> = yaml_of(config(&game))
        .as_mapping()
        .unwrap()
        .keys()
        .map(|k| k.as_str().unwrap().to_string())
        .collect();
    assert_eq!(top, ["zeta", "game", "wine", "system", "alpha"]);
    lw::remove_dll_override(&game, &env).unwrap();
    lw::remove_wrapper(&game, &record).unwrap();
    assert_eq!(yaml_of(config(&game)), original);
}

#[test]
fn lutris_file_written_by_us_round_trips_byte_for_byte() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| {
        g.env("FOO", "bar").prefix_command("gamemoderun")
    });
    // First write normalises the hand-written YAML into the emitter's style.
    let first = lw::add_dll_override(&game, "dxgi").unwrap().unwrap();
    let snapshot = read(config(&game));
    let wrapper = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    let env = lw::add_dll_override(&game, "winmm").unwrap().unwrap();
    lw::remove_wrapper(&game, &wrapper).unwrap();
    lw::remove_dll_override(&game, &env).unwrap();
    assert_eq!(read(config(&game)), snapshot);
    lw::remove_dll_override(&game, &first).unwrap();
}

#[test]
fn lutris_long_prefix_stays_on_one_line() {
    let home = TestDir::new();
    let long = "word ".repeat(60);
    let game = lutris_game_from(home.path(), |g| g.prefix_command(long.trim()));
    let record = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    assert_eq!(
        read(config(&game))
            .lines()
            .filter(|l| l.contains("prefix_command"))
            .count(),
        1
    );
    // `game:` + `exe:` + `system:` + `prefix_command:`, nothing folded onto extra lines.
    assert_eq!(
        read(config(&game)).lines().count(),
        4,
        "{}",
        read(config(&game))
    );
    lw::remove_wrapper(&game, &record).unwrap();
    assert_eq!(prefix_of(config(&game)).unwrap(), long.trim());
}

#[test]
fn lutris_inherited_prefix_is_kept_and_restored() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.without_config());
    let config_dir = home.path().join(".config/lutris");
    write(
        config_dir.join("runners/wine.yml"),
        "system:\n  prefix_command: gamemoderun\n  env:\n    WINEDLLOVERRIDES: mscoree=d\n    KEEP: '1'\n",
    );
    assert_eq!(
        lw::read_settings(&game).prefix_command.unwrap(),
        "gamemoderun"
    );
    assert_eq!(lw::read_settings(&game).env["KEEP"], "1");

    let wrapper = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    let env = lw::add_dll_override(&game, "winmm").unwrap().unwrap();
    assert_eq!(
        prefix_of(config(&game)).unwrap(),
        format!("{MAKO} gamemoderun")
    );
    assert_eq!(var_of(config(&game)).unwrap(), "mscoree=d;winmm=n,b");
    assert!(env.created_var);

    lw::remove_dll_override(&game, &env).unwrap();
    lw::remove_wrapper(&game, &wrapper).unwrap();
    assert!(!config(&game).exists(), "inheriting the runner level again");
}

// ---- Lutris DLL override -----------------------------------------------------------------

#[test]
fn lutris_dll_override_creates_appends_and_restores() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.env("FOO", "1"));
    let first = lw::add_dll_override(&game, "dxgi").unwrap().unwrap();
    assert_eq!(var_of(config(&game)).unwrap(), "dxgi=n,b");
    assert!(first.created_var && !first.created_container);
    let second = lw::add_dll_override(&game, "winmm.dll").unwrap().unwrap();
    assert_eq!(var_of(config(&game)).unwrap(), "dxgi=n,b;winmm=n,b");
    assert!(!second.created_var);
    assert_eq!(second.before.as_deref(), Some("dxgi=n,b"));
    assert_eq!(
        lw::remove_dll_override(&game, &second).unwrap(),
        RemoveOutcome::Restored
    );
    assert_eq!(var_of(config(&game)).unwrap(), "dxgi=n,b");
    lw::remove_dll_override(&game, &first).unwrap();
    assert_eq!(var_of(config(&game)), None);
    assert_eq!(
        system(config(&game))["env"]["FOO"],
        serde_norway::Value::String("1".into())
    );
    assert_eq!(lw::read_settings(&game).env["FOO"], "1");
}

#[test]
fn lutris_dll_override_noop_conflict_and_user_edit() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.env("WINEDLLOVERRIDES", "winmm=n,b"));
    let original = read(config(&game));
    assert_eq!(lw::add_dll_override(&game, "winmm").unwrap(), None);
    assert_eq!(read(config(&game)), original);
    assert!(!bak_exists(config(&game)));

    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.env("WINEDLLOVERRIDES", "winmm=d"));
    assert!(matches!(
        lw::add_dll_override(&game, "winmm"),
        Err(WriteError::DllConflict { .. })
    ));

    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.env("WINEDLLOVERRIDES", "mscoree=d"));
    let record = lw::add_dll_override(&game, "winmm").unwrap().unwrap();
    let mut doc = yaml_of(config(&game));
    doc["system"]["env"]["WINEDLLOVERRIDES"] =
        serde_norway::Value::String("dxgi=n;mscoree=d;winmm=n,b".into());
    fs::write(config(&game), serde_norway::to_string(&doc).unwrap()).unwrap();
    assert_eq!(
        lw::remove_dll_override(&game, &record).unwrap(),
        RemoveOutcome::Removed
    );
    assert_eq!(var_of(config(&game)).unwrap(), "dxgi=n;mscoree=d");
}

#[test]
fn lutris_dll_override_missing_file_is_created_and_deleted() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g.without_config());
    let record = lw::add_dll_override(&game, "winmm").unwrap().unwrap();
    assert!(record.created_var && record.created_container);
    assert_eq!(
        read(config(&game)),
        "system:\n  env:\n    WINEDLLOVERRIDES: winmm=n,b\n"
    );
    lw::remove_dll_override(&game, &record).unwrap();
    assert!(!config(&game).exists());
}

fn lutris_combo(
    builder: impl Fn(LutrisGame) -> LutrisGame,
    wrapper_first: bool,
    remove_first: bool,
) {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), builder);
    let original = config(&game).exists().then(|| yaml_of(config(&game)));
    let (wrapper, env);
    if wrapper_first {
        wrapper = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
        env = lw::add_dll_override(&game, "winmm").unwrap().unwrap();
    } else {
        env = lw::add_dll_override(&game, "winmm").unwrap().unwrap();
        wrapper = lw::add_wrapper(&game, Path::new(MAKO), "").unwrap();
    }
    let settings = lw::read_settings(&game);
    assert!(settings.prefix_command.unwrap().contains("mako-launch"));
    assert_eq!(
        settings.env["WINEDLLOVERRIDES"]
            .matches("winmm=n,b")
            .count(),
        1
    );
    if remove_first == wrapper_first {
        lw::remove_wrapper(&game, &wrapper).unwrap();
        lw::remove_dll_override(&game, &env).unwrap();
    } else {
        lw::remove_dll_override(&game, &env).unwrap();
        lw::remove_wrapper(&game, &wrapper).unwrap();
    }
    match original {
        Some(original) => assert_eq!(yaml_of(config(&game)), original),
        None => assert!(!config(&game).exists()),
    }
}

#[test]
fn lutris_wrapper_and_override_in_every_order_end_with_the_original_settings() {
    for wrapper_first in [true, false] {
        for remove_first in [true, false] {
            lutris_combo(
                |g| {
                    g.env("WINEDLLOVERRIDES", "mscoree=d")
                        .env("FOO", "1")
                        .prefix_command("gamemoderun")
                },
                wrapper_first,
                remove_first,
            );
            lutris_combo(|g| g.env("FOO", "1"), wrapper_first, remove_first);
            lutris_combo(|g| g, wrapper_first, remove_first);
            lutris_combo(|g| g.without_config(), wrapper_first, remove_first);
        }
    }
}

#[test]
fn lutris_errors() {
    let home = TestDir::new();
    let game = lutris_game_from(home.path(), |g| g);
    let mut other = game.clone();
    other.launcher = LauncherKind::Heroic;
    assert!(matches!(
        lw::add_wrapper(&other, Path::new(MAKO), ""),
        Err(WriteError::WrongLauncher)
    ));
    let mut nopath = game.clone();
    nopath.config_path = None;
    assert!(matches!(
        lw::add_dll_override(&nopath, "winmm"),
        Err(WriteError::NoConfigPath)
    ));
    write(config(&game), "game: [unclosed");
    assert!(matches!(
        lw::add_wrapper(&game, Path::new(MAKO), ""),
        Err(WriteError::Yaml { .. })
    ));
    assert_eq!(read(config(&game)), "game: [unclosed");
    write(config(&game), "system:\n  prefix_command: [a, b]\n");
    assert!(matches!(
        lw::add_wrapper(&game, Path::new(MAKO), ""),
        Err(WriteError::Malformed {
            what: "prefix_command",
            ..
        })
    ));
}

// ---- running check -----------------------------------------------------------------------

fn process(comm: &str, exe: Option<&str>, cmdline: &[&str]) -> ProcessInfo {
    ProcessInfo {
        pid: 1,
        comm: comm.to_string(),
        exe: exe.map(PathBuf::from),
        cmdline: cmdline.iter().map(ToString::to_string).collect(),
        ..ProcessInfo::default()
    }
}

#[test]
fn heroic_running_is_recognised_native_appimage_and_flatpak() {
    let running = |p: ProcessInfo| hw::launcher_running(LauncherKind::Heroic, &[p]);
    assert!(running(process(
        "heroic",
        Some("/opt/Heroic/heroic"),
        &["/opt/Heroic/heroic"]
    )));
    assert!(running(process(
        "heroic",
        Some("/tmp/.mount_HeroicABC/heroic"),
        &["/tmp/.mount_HeroicABC/heroic", "--no-sandbox"]
    )));
    // Flatpak: the host cannot read the exe link.
    assert!(running(process(
        "heroic",
        None,
        &["/app/bin/heroic/heroic"]
    )));
    assert!(running(process(
        "flatpak",
        Some("/usr/bin/flatpak"),
        &["flatpak", "run", "com.heroicgameslauncher.hgl"]
    )));
    // Distribution package using the system Electron.
    assert!(running(process(
        "electron",
        Some("/usr/lib/electron33/electron"),
        &[
            "/usr/lib/electron33/electron",
            "--type=zygote",
            "/usr/lib/heroic/app.asar"
        ]
    )));
    // Not Heroic.
    assert!(!running(process(
        "electron",
        Some("/usr/bin/electron"),
        &["electron", "/opt/discord/app.asar"]
    )));
    assert!(!running(process(
        "bash",
        Some("/usr/bin/bash"),
        &["bash", "heroic-notes.sh"]
    )));
    assert!(!running(process(
        "wine64",
        None,
        &["wine64", "/home/u/Games/Heroic/game/game.exe"]
    )));
    assert!(!running(process(
        "flatpak",
        Some("/usr/bin/flatpak"),
        &["flatpak", "info", "com.heroicgameslauncher.hgl"]
    )));
    assert!(!hw::launcher_running(LauncherKind::Heroic, &[]));
    assert!(!hw::launcher_running(
        LauncherKind::Heroic,
        &[process("lutris", None, &["python3", "/usr/bin/lutris"])]
    ));
}

#[test]
fn lutris_running_is_recognised_native_and_flatpak() {
    let running = |p: ProcessInfo| lw::launcher_running(LauncherKind::Lutris, &[p]);
    assert!(running(process(
        "lutris",
        Some("/usr/bin/python3.12"),
        &["/usr/bin/python3", "/usr/bin/lutris"]
    )));
    assert!(running(process(
        "python3",
        None,
        &["python3", "-u", "/app/bin/lutris", "-d"]
    )));
    assert!(running(process("lutris", None, &["/usr/bin/lutris"])));
    // Game runner and unrelated Python programs are not the launcher.
    assert!(!running(process(
        "lutris-wrapper",
        Some("/usr/bin/python3"),
        &["python3", "/usr/lib/lutris/lutris-wrapper", "Game"]
    )));
    assert!(!running(process(
        "python3",
        None,
        &["python3", "other.py", "lutris"]
    )));
    assert!(!lw::launcher_running(LauncherKind::Lutris, &[]));
    assert!(!lw::launcher_running(
        LauncherKind::Lutris,
        &[process("heroic", None, &["/opt/Heroic/heroic"])]
    ));
}
