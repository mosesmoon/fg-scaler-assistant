#![allow(clippy::unwrap_used)]
//! Tests for the MAKO launch-option wrapper, `conf.toml` store and metadata sidecar.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fgsa_core::fsx;
use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_mako::config::{
    ConfValue, GameKey, MakoConfig, MakoConfigError, PowerSet, default_config_dir,
    safe_profile_name,
};
use fgsa_mako::launch::{
    MAKO_LAUNCH, add_mako, default_mako_launch, find_mako_cli, find_mako_launch, has_mako,
    launch_option_wrapper, remove_mako,
};
use fgsa_mako::metadata::{Metadata, ProfileKind};
use tempfile::TempDir;

const M: &str = "~/.local/bin/mako-launch %command%";
const BASIC_CONF: &str = "version = 2\n\n[global]\nallow_fp16 = true\n\n[[profile]]\nname = \"mako\"\nmultiplier = 2\nflow_scale = 0.75\n";
const POWER_CONF: &str = r#"version = 2
# header comment kept after version
current_profile = "mako"

[global]
allow_fp16 = true

[[profile]]
name = "mako"
multiplier = 2
adaptive = true
target_fps = 90 # trailing note
flow_scale = 0.75
mystery_key = "unknown to us"

[profile.handheld]
target_fps = 60
gpu = ""

[profile.docked]
target_fps = 144
gpu_headroom_percent = 10
gpu = ""
"#;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

// ---------------------------------------------------------------- launch options

#[test]
fn add_table() {
    assert_eq!(add_mako("", MAKO_LAUNCH), M);
    assert_eq!(add_mako("%command%", MAKO_LAUNCH), M);
    assert_eq!(
        add_mako("FOO=1 %command% -dx11", MAKO_LAUNCH),
        format!("FOO=1 {M} -dx11")
    );
    assert_eq!(add_mako("-dx11", MAKO_LAUNCH), format!("{M} -dx11"));
    assert_eq!(add_mako(M, MAKO_LAUNCH), M);
    assert_eq!(
        add_mako("gamemoderun %command% -novid", MAKO_LAUNCH),
        format!("gamemoderun {M} -novid")
    );
}

#[test]
fn remove_table() {
    assert_eq!(remove_mako(M), "");
    assert_eq!(
        remove_mako(&format!("FOO=1 {M} -dx11")),
        "FOO=1 %command% -dx11"
    );
    assert_eq!(remove_mako(&format!("{M} -dx11")), "%command% -dx11");
    assert_eq!(
        remove_mako("/home/a/.local/bin/mako-launch -- %command%"),
        ""
    );
    assert_eq!(remove_mako("mako-launch %command% -x"), "%command% -x");
    assert_eq!(
        remove_mako("gamemoderun %command%"),
        "gamemoderun %command%"
    );
    // A hand-edited wrapper that is not directly in front of %command%.
    assert_eq!(
        remove_mako("mako-launch gamemoderun %command%"),
        "gamemoderun %command%"
    );
    // Only the wrapper goes; a neighbour named like it does not.
    assert_eq!(
        remove_mako("not-mako-launcher %command%"),
        "not-mako-launcher %command%"
    );
}

#[test]
fn roundtrip_preserves_user_options() {
    for original in ["", "FOO=1 %command%", "gamemoderun %command% -novid"] {
        assert_eq!(remove_mako(&add_mako(original, MAKO_LAUNCH)), original);
    }
    assert_eq!(remove_mako(&add_mako("%command%", MAKO_LAUNCH)), "");
}

#[test]
fn has_mako_detects_any_spelling() {
    assert!(has_mako(M));
    assert!(has_mako("FOO=1 /usr/bin/mako-launch %command%"));
    assert!(has_mako("mako-launch -- %command%"));
    assert!(has_mako(r#""/opt/My Games/mako-launch" %command%"#));
    assert!(!has_mako("not-mako-launcher %command%"));
    assert!(!has_mako(""));
}

#[test]
fn paths_with_spaces_are_quoted() {
    let home = Path::new("/home/u");
    assert_eq!(
        launch_option_wrapper(Path::new("/opt/My Games/mako-launch"), home),
        "\"/opt/My Games/mako-launch\""
    );
    assert_eq!(
        add_mako("FOO=1 %command%", "/opt/My Games/mako-launch"),
        "FOO=1 \"/opt/My Games/mako-launch\" %command%"
    );
    let wrapped = add_mako("FOO=1 %command% -x", "/opt/My Games/mako-launch");
    assert!(has_mako(&wrapped));
    assert_eq!(remove_mako(&wrapped), "FOO=1 %command% -x");
    // Quoting is idempotent.
    assert_eq!(
        add_mako("", "\"/opt/My Games/mako-launch\""),
        "\"/opt/My Games/mako-launch\" %command%"
    );
}

#[test]
fn wrapper_spelling_follows_install_location() {
    let home = Path::new("/home/u");
    assert_eq!(
        launch_option_wrapper(&home.join(".local/bin/mako-launch"), home),
        MAKO_LAUNCH
    );
    assert_eq!(
        launch_option_wrapper(Path::new("/usr/bin/mako-launch"), home),
        "/usr/bin/mako-launch"
    );
    assert_eq!(
        add_mako("FOO=1 %command%", "/usr/bin/mako-launch"),
        "FOO=1 /usr/bin/mako-launch %command%"
    );
    assert_eq!(
        remove_mako("FOO=1 /usr/bin/mako-launch %command% -dx11"),
        "FOO=1 %command% -dx11"
    );
}

const ENV: &str = r#"WINEDLLOVERRIDES="winmm=n,b""#;

#[test]
fn wrapper_commutes_with_leading_env_assignment() {
    let with_env = format!("{ENV} %command% -dx12");
    let wrapped = add_mako(&with_env, MAKO_LAUNCH);
    assert_eq!(wrapped, format!("{ENV} {M} -dx12"));
    assert_eq!(remove_mako(&wrapped), with_env);
}

#[test]
fn wrapper_commutes_when_env_is_added_or_removed_in_between() {
    let plain = "%command% -dx12";
    let env_prefix = format!("{ENV} ");

    // add wrapper, then add env  ==  add env, then add wrapper
    let a = format!("{env_prefix}{}", add_mako(plain, MAKO_LAUNCH));
    let b = add_mako(&format!("{env_prefix}{plain}"), MAKO_LAUNCH);
    assert_eq!(a, b);

    // remove env after the wrapper was added, then remove the wrapper
    let stripped_env = a.strip_prefix(&env_prefix).unwrap();
    assert_eq!(remove_mako(stripped_env), plain);
    // remove the wrapper first, then the env
    let no_wrapper = remove_mako(&a);
    assert_eq!(no_wrapper, format!("{env_prefix}{plain}"));
    assert_eq!(no_wrapper.strip_prefix(&env_prefix).unwrap(), plain);

    // env inserted into options that already carry the wrapper
    let wrapped_first = add_mako(plain, MAKO_LAUNCH);
    let with_env = format!("{env_prefix}{wrapped_first}");
    assert!(has_mako(&with_env));
    assert_eq!(add_mako(&with_env, MAKO_LAUNCH), with_env);
    assert_eq!(remove_mako(&with_env), format!("{env_prefix}{plain}"));

    // whitespace inside a quoted env value is not collapsed by removal
    let spaced = r#"FOO="a  b" %command%"#;
    assert_eq!(remove_mako(&add_mako(spaced, MAKO_LAUNCH)), spaced);
}

#[test]
fn wrapper_commutes_without_command_placeholder() {
    // Bare arguments: the wrapper brings %command% along; env goes in front.
    let wrapped = add_mako("-dx12", MAKO_LAUNCH);
    assert_eq!(wrapped, format!("{M} -dx12"));
    let with_env = format!("{ENV} {wrapped}");
    assert_eq!(remove_mako(&with_env), format!("{ENV} %command% -dx12"));
}

fn executable(path: &Path) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    path.to_path_buf()
}

#[test]
fn mako_installer_location_is_preferred() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let usr_bin = tmp.path().join("usr/bin");
    let home_launcher = executable(&home.join(".local/bin/mako-launch"));
    executable(&usr_bin.join("mako-launch"));
    assert_eq!(
        find_mako_launch(&home, &[usr_bin]),
        Some(home_launcher.clone())
    );
    assert_eq!(launch_option_wrapper(&home_launcher, &home), MAKO_LAUNCH);
}

#[test]
fn package_location_on_path_and_missing_everywhere() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let empty = tmp.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let system = executable(&tmp.path().join("usr/bin/mako-launch"));
    let dirs = [empty.clone(), system.parent().unwrap().to_path_buf()];
    assert_eq!(find_mako_launch(&home, &dirs), Some(system));
    assert_eq!(find_mako_launch(&home, &[empty]), None);
    assert_eq!(
        default_mako_launch(&home),
        home.join(".local/bin/mako-launch")
    );
    // A non-executable file is not a launcher.
    let plain = tmp.path().join("plain/mako-launch");
    fs::create_dir_all(plain.parent().unwrap()).unwrap();
    fs::write(&plain, "x").unwrap();
    assert_eq!(
        find_mako_launch(&home, &[plain.parent().unwrap().into()]),
        None
    );
}

#[test]
fn mako_cli_search_order() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let path_dir = tmp.path().join("bin");
    assert_eq!(find_mako_cli(&home, std::slice::from_ref(&path_dir)), None);
    let on_path = executable(&path_dir.join("mako-cli"));
    assert_eq!(
        find_mako_cli(&home, std::slice::from_ref(&path_dir)),
        Some(on_path)
    );
    let decky = executable(&home.join(".local/share/mako-render/bin/mako-cli"));
    assert_eq!(
        find_mako_cli(&home, std::slice::from_ref(&path_dir)),
        Some(decky)
    );
    let local = executable(&home.join(".local/bin/mako-cli"));
    assert_eq!(find_mako_cli(&home, &[path_dir]), Some(local));
}

// ---------------------------------------------------------------- config store

struct Fixture {
    _tmp: TempDir,
    dir: PathBuf,
}

impl Fixture {
    fn new(conf: &str) -> Self {
        let tmp = TempDir::new().unwrap();
        let dir = default_config_dir(tmp.path());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("conf.toml"), conf).unwrap();
        Self { _tmp: tmp, dir }
    }

    fn conf_text(&self) -> String {
        fs::read_to_string(self.dir.join("conf.toml")).unwrap()
    }

    fn conf(&self) -> toml_edit::DocumentMut {
        self.conf_text().parse().unwrap()
    }

    fn profile(&self, name: &str) -> toml_edit::Table {
        let doc = self.conf();
        doc["profile"]
            .as_array_of_tables()
            .unwrap()
            .iter()
            .find(|t| t["name"].as_str() == Some(name))
            .unwrap()
            .clone()
    }

    fn meta_json(&self) -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(self.dir.join("profile-metadata.json")).unwrap())
            .unwrap()
    }

    fn open(&self) -> MakoConfig {
        MakoConfig::open(&self.dir).unwrap()
    }
}

fn witcher() -> GameKey {
    GameKey::Steam(292030)
}

#[test]
fn default_config_dir_is_below_config_home() {
    assert_eq!(
        default_config_dir(Path::new("/home/u/.config")),
        PathBuf::from("/home/u/.config/mako-render")
    );
}

#[test]
fn save_round_trip_keeps_comments_order_and_unknown_keys() {
    let fx = Fixture::new(POWER_CONF);
    let mut config = fx.open();
    config.save().unwrap();
    assert_eq!(fx.conf_text(), POWER_CONF);
    // Header comment directly after `version` is still there.
    assert!(fx.conf_text().starts_with("version = 2\n# header comment"));

    // A change keeps everything else byte for byte.
    config
        .set_values("mako", PowerSet::Base, [("target_fps", 100_i64)])
        .unwrap();
    config.save().unwrap();
    assert_eq!(
        fx.conf_text(),
        POWER_CONF.replace(
            "target_fps = 90 # trailing note",
            "target_fps = 100 # trailing note"
        )
    );
}

#[test]
fn metadata_follows_the_profiles_on_save() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    config.save().unwrap();
    let meta = fx.meta_json();
    assert_eq!(meta["version"], 1);
    let mako = &meta["profiles"]["mako"];
    assert_eq!(mako["display_name"], "Default");
    assert_eq!(mako["kind"], "default");
    assert!(mako["steam_app_id"].is_null());
    assert_eq!(mako["captured_processes"], serde_json::json!([]));
}

#[test]
fn install_creates_profile_copy_and_metadata() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    let (name, created) = config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    assert!(created);
    assert_eq!(name, "Witcher");
    config.save().unwrap();

    let meta = fx.meta_json();
    assert_eq!(meta["profiles"][&name]["steam_app_id"], "292030");
    assert_eq!(meta["profiles"][&name]["kind"], "game");
    assert_eq!(meta["profiles"][&name]["display_name"], "Witcher");
    assert_eq!(
        meta["profiles"][&name]["captured_processes"],
        serde_json::json!(["witcher3.exe"])
    );
    assert!(meta["profiles"][&name].get("fgsa_game_key").is_none());

    let doc = fx.conf();
    let profiles = doc["profile"].as_array_of_tables().unwrap();
    assert_eq!(profiles.len(), 2);
    let game = profiles.get(1).unwrap();
    assert_eq!(game["multiplier"].as_integer(), Some(2));
    assert_eq!(game["flow_scale"].as_float(), Some(0.75));
    // name first, then active_in (a plain string for one process).
    let keys: Vec<&str> = game.iter().map(|(k, _)| k).collect();
    assert_eq!(&keys[..2], ["name", "active_in"]);
    assert_eq!(game["active_in"].as_str(), Some("witcher3.exe"));
    // The default profile was not changed.
    assert_eq!(fx.profile("mako").len(), 3);

    let found = config.profile_for_app(292030).unwrap();
    assert_eq!(found.name, "Witcher");
    assert_eq!(found.processes, ["witcher3.exe"]);
}

#[test]
fn active_in_is_an_array_for_several_processes() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    config
        .upsert_game(&witcher(), "Witcher", &s(&["a.exe", "b.exe"]), None)
        .unwrap();
    config.save().unwrap();
    let text = fx.conf_text();
    assert!(
        text.contains("active_in = [\"a.exe\", \"b.exe\"]"),
        "{text}"
    );
}

#[test]
fn new_profile_is_a_deep_copy_including_power_tables() {
    let fx = Fixture::new(POWER_CONF);
    let mut config = fx.open();
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    config
        .set_values("Witcher", PowerSet::Handheld, [("target_fps", 50_i64)])
        .unwrap();
    config.save().unwrap();

    let game = fx.profile("Witcher");
    assert_eq!(game["handheld"]["target_fps"].as_integer(), Some(50));
    assert_eq!(game["docked"]["target_fps"].as_integer(), Some(144));
    assert_eq!(
        game["docked"]["gpu_headroom_percent"].as_integer(),
        Some(10)
    );
    assert_eq!(game["target_fps"].as_integer(), Some(90));
    assert!(game["handheld"].as_table().unwrap().get("name").is_none());
    // The default's own power tables are untouched, and the header stayed.
    let default = fx.profile("mako");
    assert_eq!(default["handheld"]["target_fps"].as_integer(), Some(60));
    assert_eq!(fx.conf()["current_profile"].as_str(), Some("mako"));
    assert_eq!(fx.conf()["global"]["allow_fp16"].as_bool(), Some(true));
    // Rendered order: power tables follow their own profile, not the first one.
    let text = fx.conf_text();
    let second = text.rfind("[[profile]]").unwrap();
    assert!(text[second..].contains("[profile.handheld]"));
    assert!(text[second..].contains("[profile.docked]"));
    assert_eq!(text.matches("[profile.handheld]").count(), 2);
}

#[test]
fn new_profile_is_copied_from_the_template_when_there_is_no_default_profile() {
    // A configuration written by MAKO's own UI: no profile named `mako`.
    let conf = "version = 2\ncurrent_profile = \"Deck\"\n\n[[profile]]\nname = \"Other\"\nmultiplier = 3\n\n\
                [[profile]]\nname = \"Deck\"\nmultiplier = 4\nflow_scale = 0.5\n";
    let fx = Fixture::new(conf);

    // The template named by the caller (`ensure_default_profile` picks `current_profile`).
    let mut config = fx.open();
    let template = fgsa_mako::update::ensure_default_profile(&config);
    assert_eq!(template.template(), Some("Deck"));
    config
        .upsert_game(
            &witcher(),
            "Witcher",
            &s(&["witcher3.exe"]),
            template.template(),
        )
        .unwrap();
    config.save().unwrap();
    let game = fx.profile("Witcher");
    assert_eq!(game["multiplier"].as_integer(), Some(4));
    assert_eq!(game["flow_scale"].as_float(), Some(0.5));

    // Without a template the first profile is copied, as before.
    let mut config = fx.open();
    config
        .upsert_game(&GameKey::Steam(2), "Second", &s(&["b.exe"]), None)
        .unwrap();
    config.save().unwrap();
    assert_eq!(fx.profile("Second")["multiplier"].as_integer(), Some(3));

    // A template that does not exist falls back to `mako`, then to the first profile.
    let mut config = fx.open();
    config
        .upsert_game(&GameKey::Steam(3), "Third", &s(&["c.exe"]), Some("missing"))
        .unwrap();
    config.save().unwrap();
    assert_eq!(fx.profile("Third")["multiplier"].as_integer(), Some(3));
}

#[test]
fn profile_names_are_unique_and_safe() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    let (a, _) = config
        .upsert_game(&GameKey::Steam(1), "My Game: 2", &s(&["a.exe"]), None)
        .unwrap();
    let (b, _) = config
        .upsert_game(&GameKey::Steam(2), "My Game: 2", &s(&["b.exe"]), None)
        .unwrap();
    assert_eq!(a, "My-Game:-2");
    assert_eq!(b, "My-Game:-2-2");

    let steam = GameKey::Steam(77);
    assert_eq!(safe_profile_name("  Half Life  ", &steam), "Half-Life");
    assert_eq!(safe_profile_name("a/b|c", &steam), "abc");
    assert_eq!(safe_profile_name("", &steam), "game-77");
    assert_eq!(safe_profile_name("///", &steam), "game-77");
    assert_eq!(safe_profile_name("Global", &steam), "game-77");
    assert_eq!(safe_profile_name("MAKO", &steam), "game-77");
    assert_eq!(safe_profile_name("Profile", &steam), "game-77");
    assert_eq!(
        safe_profile_name("", &GameKey::Other("heroic:abc 1".into())),
        "game-heroic-abc-1"
    );
}

#[test]
fn uninstall_effects_on_config() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    config.save().unwrap();

    // Removing the launch option alone leaves the profile (nothing to do here).
    let config = fx.open();
    assert!(config.profile_for_app(292030).is_some());

    let mut config = fx.open();
    assert_eq!(config.remove_game(&witcher()).as_deref(), Some("Witcher"));
    config.save().unwrap();
    let names: Vec<String> = fx.open().profiles().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["mako"]);
    assert!(fx.open().profile_for_app(292030).is_none());
    assert!(fx.meta_json()["profiles"].get("Witcher").is_none());
    // Nothing left to remove; the default profile is never removed.
    let mut config = fx.open();
    assert_eq!(config.remove_game(&witcher()), None);
}

#[test]
fn sync_updates_only_managed_processes_and_keeps_aliases() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    config.save().unwrap();

    // The user adds a manual alias in MAKO UI.
    let text = fx.conf_text().replace(
        "active_in = \"witcher3.exe\"",
        "active_in = [\"witcher3.exe\", \"alias.exe\"]",
    );
    fs::write(fx.dir.join("conf.toml"), text).unwrap();

    // A game update renames the binary.
    let mut config = fx.open();
    assert_eq!(
        config.profile_for_app(292030).unwrap().processes,
        ["witcher3.exe", "alias.exe"]
    );
    let (name, created) = config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3_v2.exe"]), None)
        .unwrap();
    assert!(!created);
    config.save().unwrap();
    let found = fx.open().profile_for_app(292030).unwrap();
    assert_eq!(found.name, name);
    assert_eq!(found.processes, ["alias.exe", "witcher3_v2.exe"]);
    assert_eq!(found.captured, ["witcher3_v2.exe"]);
}

#[test]
fn upsert_adopts_an_unowned_profile_that_matches_the_process() {
    let conf =
        format!("{BASIC_CONF}\n[[profile]]\nname = \"by-hand\"\nactive_in = \"Witcher3.exe\"\n");
    let fx = Fixture::new(&conf);
    let mut config = fx.open();
    let (name, created) = config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    assert_eq!((name.as_str(), created), ("by-hand", false));
    config.save().unwrap();
    assert_eq!(
        fx.meta_json()["profiles"]["by-hand"]["steam_app_id"],
        "292030"
    );
}

#[test]
fn install_releases_default_profile_match() {
    // The default profile already claims the game's executable (set in MAKO UI).
    let conf = BASIC_CONF.replace(
        "name = \"mako\"\n",
        "name = \"mako\"\nactive_in = [\"witcher3.exe\", \"other.exe\"]\n",
    );
    let fx = Fixture::new(&conf);
    let mut config = fx.open();
    let (name, _) = config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    let released = config.release_default_matches(&witcher());
    assert_eq!(released, ["witcher3.exe"]);
    config.save().unwrap();
    assert_eq!(fx.profile("mako")["active_in"].as_str(), Some("other.exe"));
    assert_eq!(
        fx.open().profile_for_app(292030).unwrap().processes,
        ["witcher3.exe"]
    );
    assert_eq!(fx.open().profile_for_app(292030).unwrap().name, name);
}

#[test]
fn sync_releases_existing_default_conflict_and_is_idempotent() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    config.save().unwrap();
    // The user later points the default at the same exe.
    let text = fx.conf_text().replacen(
        "name = \"mako\"\n",
        "name = \"mako\"\nactive_in = \"witcher3.exe\"\n",
        1,
    );
    fs::write(fx.dir.join("conf.toml"), text).unwrap();

    let mut config = fx.open();
    assert_eq!(config.release_default_matches(&witcher()), ["witcher3.exe"]);
    config.save().unwrap();
    assert!(fx.profile("mako").get("active_in").is_none());
    // Already resolved: a second pass releases nothing.
    let mut config = fx.open();
    assert!(config.release_default_matches(&witcher()).is_empty());
    // A game without a profile releases nothing.
    assert!(
        config
            .release_default_matches(&GameKey::Steam(5))
            .is_empty()
    );
}

#[test]
fn install_warns_when_another_game_profile_matches() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    config
        .upsert_game(
            &GameKey::Steam(999),
            "Other Game",
            &s(&["witcher3.exe"]),
            None,
        )
        .unwrap();
    config.save().unwrap();

    let mut config = fx.open();
    // Another game's profile owns the process, so the Witcher gets its own copy
    // that shares the executable name.
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    config.save().unwrap();
    let config = fx.open();
    assert_eq!(
        config.shared_with_other_profiles(&witcher()),
        vec![("Other-Game".to_string(), vec!["witcher3.exe".to_string()])]
    );
    // Another game's profile is left untouched.
    assert_eq!(
        config.profile_for_app(999).unwrap().processes,
        ["witcher3.exe"]
    );
    assert!(
        config
            .shared_with_other_profiles(&GameKey::Steam(5))
            .is_empty()
    );
}

#[test]
fn install_refuses_without_mako_launch() {
    let fx = Fixture::new(BASIC_CONF);
    let missing = fx.dir.join("bin/mako-launch");
    let err = MakoConfig::require_mako(&fx.dir, &missing).err().unwrap();
    assert!(matches!(err, MakoConfigError::LauncherMissing(p) if p == missing));
    assert_eq!(fx.conf_text(), BASIC_CONF);
    assert!(!fx.dir.join("profile-metadata.json").exists());
    assert!(!fsx::backup_path(&fx.dir.join("conf.toml")).exists());
    // Present but not executable counts as missing.
    let plain = fx.dir.join("plain-launch");
    fs::write(&plain, "x").unwrap();
    assert!(matches!(
        MakoConfig::require_mako(&fx.dir, &plain).err().unwrap(),
        MakoConfigError::LauncherMissing(_)
    ));
}

#[test]
fn install_refuses_without_mako_config() {
    let fx = Fixture::new(BASIC_CONF);
    let launcher = executable(&fx.dir.join("bin/mako-launch"));
    fs::remove_file(fx.dir.join("conf.toml")).unwrap(); // MAKO installed, UI never opened
    let err = MakoConfig::require_mako(&fx.dir, &launcher).err().unwrap();
    assert!(matches!(err, MakoConfigError::ConfMissing(_)));
    assert!(!fx.dir.join("conf.toml").exists());
    assert!(!fx.dir.join("profile-metadata.json").exists());
    assert!(MakoConfig::open(&fx.dir).is_err());
    // With both present it opens.
    fs::write(fx.dir.join("conf.toml"), BASIC_CONF).unwrap();
    assert!(MakoConfig::require_mako(&fx.dir, &launcher).is_ok());
}

#[test]
fn config_without_profiles_cannot_get_a_game() {
    let fx = Fixture::new("version = 2\n");
    let mut config = fx.open();
    assert!(matches!(
        config.upsert_game(&witcher(), "W", &s(&["w.exe"]), None),
        Err(MakoConfigError::NoProfiles)
    ));
}

// ---- validator

type Calls = Arc<Mutex<Vec<(Vec<String>, String)>>>;

fn runner(
    code: i32,
    stderr: &str,
) -> (
    impl Fn(&[String]) -> Result<CommandOutput, HostError> + 'static,
    Calls,
) {
    let calls: Calls = Arc::default();
    let seen = calls.clone();
    let stderr = stderr.to_string();
    let run = move |argv: &[String]| {
        let conf = fs::read_to_string(argv.last().unwrap()).unwrap();
        seen.lock().unwrap().push((argv.to_vec(), conf));
        Ok(CommandOutput {
            code: Some(code),
            stdout: String::new(),
            stderr: stderr.clone(),
        })
    };
    (run, calls)
}

#[test]
fn validator_runs_on_the_new_file_and_passes() {
    let fx = Fixture::new(BASIC_CONF);
    let (run, calls) = runner(0, "");
    let mut config = fx.open().with_validator(PathBuf::from("/x/mako-cli"), run);
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    config.save().unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    let conf = fx.dir.join("conf.toml").to_string_lossy().into_owned();
    assert_eq!(calls[0].0, ["/x/mako-cli", "validate", "-c", conf.as_str()]);
    // mako-cli saw the new content, not the old.
    assert!(calls[0].1.contains("witcher3.exe"));
    assert!(fx.dir.join("profile-metadata.json").exists());
}

#[test]
fn validator_failure_restores_the_file_and_keeps_the_backup() {
    let fx = Fixture::new(BASIC_CONF);
    let (run, calls) = runner(1, "unsupported configuration version\n");
    let mut config = fx.open().with_validator(PathBuf::from("/x/mako-cli"), run);
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    let err = config.save().unwrap_err();
    match err {
        MakoConfigError::Rejected { details } => {
            assert_eq!(details, "unsupported configuration version");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert_eq!(fx.conf_text(), BASIC_CONF, "file unchanged");
    let bak = fsx::backup_path(&fx.dir.join("conf.toml"));
    assert_eq!(
        fs::read_to_string(bak).unwrap(),
        BASIC_CONF,
        "backup intact"
    );
    assert!(
        !fx.dir.join("profile-metadata.json").exists(),
        "metadata not written for a rejected config"
    );
}

#[test]
fn validator_that_cannot_run_restores_the_file() {
    let fx = Fixture::new(BASIC_CONF);
    let run = |_: &[String]| -> Result<CommandOutput, HostError> { Err(HostError::Timeout) };
    let mut config = fx.open().with_validator(PathBuf::from("/x/mako-cli"), run);
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    assert!(matches!(
        config.save().unwrap_err(),
        MakoConfigError::ValidatorFailed(HostError::Timeout)
    ));
    assert_eq!(fx.conf_text(), BASIC_CONF);
}

// ---- GameKey

#[test]
fn non_steam_game_key_round_trip() {
    let fx = Fixture::new(BASIC_CONF);
    let key = GameKey::Other("heroic:Fortnite_abc123".to_string());
    let mut config = fx.open();
    let (name, created) = config
        .upsert_game(
            &key,
            "Fortnite",
            &s(&["FortniteClient-Win64-Shipping.exe"]),
            None,
        )
        .unwrap();
    assert!(created);
    config.save().unwrap();

    let entry = &fx.meta_json()["profiles"][&name];
    assert!(entry["steam_app_id"].is_null());
    assert_eq!(entry["fgsa_game_key"], "heroic:Fortnite_abc123");
    assert_eq!(entry["kind"], "game");

    let mut config = fx.open();
    let found = config.profile_for_game(&key).unwrap();
    assert_eq!(found.name, name);
    assert_eq!(found.display_name, "Fortnite");
    assert_eq!(found.processes, ["FortniteClient-Win64-Shipping.exe"]);
    // It is not a Steam game, and other keys do not match it.
    assert!(config.profile_for_app(0).is_none());
    assert!(
        config
            .profile_for_game(&GameKey::Other("heroic:other".into()))
            .is_none()
    );
    assert!(config.profile_for_game(&GameKey::Steam(123)).is_none());
    // Updating finds the same profile again.
    let (again, created) = config
        .upsert_game(&key, "Fortnite", &s(&["Other.exe"]), None)
        .unwrap();
    assert_eq!((again, created), (name.clone(), false));
    assert_eq!(config.remove_game(&key), Some(name));
    config.save().unwrap();
    assert!(fx.open().profile_for_game(&key).is_none());
}

// ---- raw field access

#[test]
fn raw_values_and_power_tables() {
    let fx = Fixture::new(POWER_CONF);
    let mut config = fx.open();
    assert!(config.has_power_sets("mako"));
    assert!(config.profiles()[0].has_power_sets);
    let get = |c: &MakoConfig, set, key| c.get_value("mako", set, key).map(|v| v.to_string());
    assert_eq!(
        get(&config, PowerSet::Base, "target_fps").unwrap().trim(),
        "90"
    );
    assert_eq!(
        get(&config, PowerSet::Handheld, "target_fps")
            .unwrap()
            .trim(),
        "60"
    );
    assert_eq!(
        get(&config, PowerSet::Docked, "gpu_headroom_percent")
            .unwrap()
            .trim(),
        "10"
    );
    assert!(get(&config, PowerSet::Handheld, "gpu_headroom_percent").is_none());
    assert!(
        config
            .get_value("nope", PowerSet::Base, "target_fps")
            .is_none()
    );
    let keys: Vec<String> = config
        .values("mako", PowerSet::Base)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(
        keys,
        [
            "name",
            "multiplier",
            "adaptive",
            "target_fps",
            "flow_scale",
            "mystery_key"
        ]
    );

    let changed = config
        .set_values(
            "mako",
            PowerSet::Docked,
            [
                ("gpu_headroom_percent", ConfValue::Int(20)),
                ("target_fps", ConfValue::Int(144)), // same value: not reported
                ("hdr_quality", ConfValue::Str("quality".into())),
            ],
        )
        .unwrap();
    assert_eq!(changed, ["gpu_headroom_percent", "hdr_quality"]);
    let changed = config
        .set_values(
            "mako",
            PowerSet::Base,
            [
                ("flow_scale", ConfValue::Float(0.6)),
                ("adaptive", ConfValue::Bool(true)), // unchanged
                ("tags", ConfValue::StrList(s(&["a", "b"]))),
            ],
        )
        .unwrap();
    assert_eq!(changed, ["flow_scale", "tags"]);
    // Plain toml_edit values work as well.
    config
        .set_values(
            "mako",
            PowerSet::Base,
            [("multiplier", toml_edit::Value::from(3))],
        )
        .unwrap();
    config.save().unwrap();

    let default = fx.profile("mako");
    assert_eq!(
        default["docked"]["gpu_headroom_percent"].as_integer(),
        Some(20)
    );
    assert_eq!(default["docked"]["hdr_quality"].as_str(), Some("quality"));
    assert_eq!(default["flow_scale"].as_float(), Some(0.6));
    assert_eq!(default["multiplier"].as_integer(), Some(3));
    assert_eq!(default["handheld"]["target_fps"].as_integer(), Some(60));
    assert_eq!(default["mystery_key"].as_str(), Some("unknown to us"));
    assert!(fx.conf_text().contains("target_fps = 90 # trailing note"));
    assert!(fx.conf_text().contains("tags = [\"a\", \"b\"]"));
}

#[test]
fn raw_writes_reject_bad_requests_without_changing_anything() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    let before = config.to_toml();
    assert!(matches!(
        config.set_values("nope", PowerSet::Base, [("a", 1_i64)]),
        Err(MakoConfigError::NoSuchProfile(_))
    ));
    assert!(matches!(
        config.set_values("mako", PowerSet::Handheld, [("a", 1_i64)]),
        Err(MakoConfigError::NoPowerSets { .. })
    ));
    assert!(matches!(
        config.set_values("mako", PowerSet::Base, [("a", 1_i64), ("name", 2_i64)]),
        Err(MakoConfigError::ReservedKey(k)) if k == "name"
    ));
    assert!(matches!(
        config.set_values("mako", PowerSet::Base, [("handheld", 2_i64)]),
        Err(MakoConfigError::ReservedKey(_))
    ));
    assert_eq!(config.to_toml(), before);

    let power = Fixture::new(POWER_CONF);
    let mut config = power.open();
    assert!(matches!(
        config.set_values("mako", PowerSet::Docked, [("active_in", "x.exe")]),
        Err(MakoConfigError::ReservedKey(_))
    ));
}

#[test]
fn reload_discards_unsaved_changes() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    assert_eq!(config.profiles().len(), 2);
    config.reload().unwrap();
    assert_eq!(config.profiles().len(), 1);
    assert!(config.profile_for_app(292030).is_none());
}

#[test]
fn invalid_toml_is_reported_with_its_path() {
    let fx = Fixture::new("version = 2\n[[profile]\n");
    let err = MakoConfig::open(&fx.dir).err().unwrap();
    assert!(matches!(err, MakoConfigError::Parse { .. }));
    let fx = Fixture::new("version = 2\nprofile = [1, 2]\n");
    assert!(matches!(
        MakoConfig::open(&fx.dir).err().unwrap(),
        MakoConfigError::ProfilesNotArray
    ));
}

// ---------------------------------------------------------------- metadata

#[test]
fn metadata_file_format_and_unknown_fields() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("profile-metadata.json");
    let original = r#"{"version": 1, "note": {"z": 1, "a": [1, 2]}, "profiles": {
  "Zed": {"display_name": "Zed Game", "kind": "game", "steam_app_id": 12,
          "captured_processes": ["z.exe"], "future_field": {"b": true, "a": null}},
  "mako": {"captured_processes": [], "display_name": "Default", "kind": "default", "steam_app_id": null}
}}"#;
    fs::write(&path, original).unwrap();

    let meta = Metadata::read(&path).unwrap();
    let zed = &meta.profiles["Zed"];
    assert_eq!(zed.steam_app_id.as_deref(), Some("12"));
    assert_eq!(zed.kind, Some(ProfileKind::Game));
    assert_eq!(meta.profiles["mako"].kind, Some(ProfileKind::Default));

    meta.write(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let expected = r#"{
  "note": {
    "a": [
      1,
      2
    ],
    "z": 1
  },
  "profiles": {
    "Zed": {
      "captured_processes": [
        "z.exe"
      ],
      "display_name": "Zed Game",
      "future_field": {
        "a": null,
        "b": true
      },
      "kind": "game",
      "steam_app_id": "12"
    },
    "mako": {
      "captured_processes": [],
      "display_name": "Default",
      "kind": "default",
      "steam_app_id": null
    }
  },
  "version": 1
}
"#;
    assert_eq!(text, expected);
    // Writing keeps a backup of the previous file, and reading back is stable.
    assert_eq!(
        fs::read_to_string(fsx::backup_path(&path)).unwrap(),
        original
    );
    assert_eq!(Metadata::read(&path).unwrap(), meta);
}

#[test]
fn metadata_missing_file_is_empty_and_bad_files_are_errors() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("profile-metadata.json");
    assert_eq!(Metadata::read(&path).unwrap(), Metadata::default());
    fs::write(&path, "{\"version\": 2, \"profiles\": {}}").unwrap();
    assert!(Metadata::read(&path).is_err());
    fs::write(&path, "not json").unwrap();
    assert!(Metadata::read(&path).is_err());
    // A missing version is accepted; entries that are not objects are dropped.
    fs::write(&path, "{\"profiles\": {\"a\": 5, \"b\": {}}}").unwrap();
    let meta = Metadata::read(&path).unwrap();
    assert_eq!(meta.profiles.keys().collect::<Vec<_>>(), ["b"]);
}

#[test]
fn saving_preserves_unknown_metadata_fields_of_known_profiles() {
    let fx = Fixture::new(BASIC_CONF);
    fs::write(
        fx.dir.join("profile-metadata.json"),
        r#"{"version":1,"profiles":{"mako":{"display_name":"Mine","kind":"default","steam_app_id":null,"captured_processes":[],"decky_extra":7}}}"#,
    )
    .unwrap();
    let mut config = fx.open();
    config
        .upsert_game(&witcher(), "Witcher", &s(&["witcher3.exe"]), None)
        .unwrap();
    config.save().unwrap();
    let meta = fx.meta_json();
    assert_eq!(meta["profiles"]["mako"]["decky_extra"], 7);
    assert_eq!(meta["profiles"]["mako"]["display_name"], "Mine");
}

// ---- [global]

#[test]
fn get_global_reads_values_and_misses() {
    let fx = Fixture::new(BASIC_CONF);
    let config = fx.open();
    assert_eq!(
        config.get_global("allow_fp16").unwrap().as_bool(),
        Some(true)
    );
    assert!(config.get_global("dll").is_none());
    let bare = Fixture::new("version = 2\n\n[[profile]]\nname = \"mako\"\n");
    assert!(bare.open().get_global("allow_fp16").is_none());
}

#[test]
fn set_global_adds_and_replaces_keeping_comments_and_order() {
    let text = "version = 2\n\n[global]\n# keep me\nallow_fp16 = true # note\n\n[[profile]]\nname = \"mako\"\n";
    let fx = Fixture::new(text);
    let mut config = fx.open();
    config.set_global("dll", ConfValue::Str("/x/Lossless.dll".into()));
    config.set_global("allow_fp16", ConfValue::Bool(false));
    config.save().unwrap();
    assert_eq!(
        fx.conf_text(),
        "version = 2\n\n[global]\n# keep me\nallow_fp16 = false # note\ndll = \"/x/Lossless.dll\"\n\n[[profile]]\nname = \"mako\"\n"
    );
    assert_eq!(
        fx.open().get_global("dll").unwrap().as_str(),
        Some("/x/Lossless.dll")
    );
}

#[test]
fn set_global_creates_the_table_when_missing() {
    let fx = Fixture::new("version = 2\n\n[[profile]]\nname = \"mako\"\n");
    let mut config = fx.open();
    config.set_global("dll", ConfValue::Str("/x/Lossless.dll".into()));
    config.save().unwrap();
    let doc = fx.conf();
    assert_eq!(doc["global"]["dll"].as_str(), Some("/x/Lossless.dll"));
    assert_eq!(doc["profile"].as_array_of_tables().unwrap().len(), 1);
    assert_eq!(doc["version"].as_integer(), Some(2));
}

#[test]
fn set_global_goes_through_the_validator() {
    let fx = Fixture::new(BASIC_CONF);
    let (run, calls) = runner(1, "bad dll\n");
    let mut config = fx.open().with_validator(PathBuf::from("/x/mako-cli"), run);
    config.set_global("dll", ConfValue::Str("/nope".into()));
    assert!(matches!(
        config.save(),
        Err(MakoConfigError::Rejected { .. })
    ));
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert_eq!(fx.conf_text(), BASIC_CONF);
}

// ---- reset a profile

const RESET_CONF: &str = r#"version = 2

[global]
allow_fp16 = true

[[profile]]
name = "mako"
multiplier = 2

[[profile]]
name = "Racing Game"
active_in = ["Racer.exe", "Racer-Win64-Shipping.exe"]
multiplier = 4
target_fps = 60 # my cap
flow_scale = 0.5
gpu = "GPU A"
mystery_key = "unknown to us"

[profile.handheld]
target_fps = 30

[profile.docked]
target_fps = 144
"#;

#[test]
fn reset_writes_the_defaults_drops_the_power_tables_and_keeps_the_rest() {
    let fx = Fixture::new(RESET_CONF);
    let mut config = fx.open();
    let reset = config
        .reset_profile(
            "Racing Game",
            [
                ("multiplier", ConfValue::Int(2)),
                ("target_fps", ConfValue::Int(120)),
                ("flow_scale", ConfValue::Float(0.8)),
                ("adaptive", ConfValue::Bool(false)),
            ],
        )
        .unwrap();
    assert_eq!(
        reset.changed,
        ["multiplier", "target_fps", "flow_scale", "adaptive"]
    );
    assert!(reset.removed_power_sets);
    config.save().unwrap();

    let profile = fx.profile("Racing Game");
    assert_eq!(profile["multiplier"].as_integer(), Some(2));
    assert_eq!(profile["target_fps"].as_integer(), Some(120));
    assert_eq!(profile["flow_scale"].as_float(), Some(0.8));
    assert_eq!(profile["adaptive"].as_bool(), Some(false));
    assert!(profile.get("handheld").is_none() && profile.get("docked").is_none());
    // Identity, matches and keys outside the defaults stay.
    assert_eq!(profile["name"].as_str(), Some("Racing Game"));
    assert_eq!(profile["active_in"].as_array().unwrap().len(), 2);
    assert_eq!(profile["gpu"].as_str(), Some("GPU A"));
    assert_eq!(profile["mystery_key"].as_str(), Some("unknown to us"));
    // The default profile and the global section are untouched.
    assert_eq!(fx.profile("mako")["multiplier"].as_integer(), Some(2));
    assert_eq!(fx.conf()["global"]["allow_fp16"].as_bool(), Some(true));
    assert!(!config.has_power_sets("Racing Game"));
}

#[test]
fn reset_of_a_profile_that_already_has_the_defaults_changes_nothing() {
    let fx = Fixture::new(BASIC_CONF);
    let mut config = fx.open();
    let reset = config
        .reset_profile("mako", [("multiplier", ConfValue::Int(2))])
        .unwrap();
    assert!(reset.changed.is_empty() && !reset.removed_power_sets);
    assert_eq!(config.to_toml(), BASIC_CONF);
}

#[test]
fn reset_refuses_bad_requests_without_changing_anything() {
    let fx = Fixture::new(RESET_CONF);
    let mut config = fx.open();
    let before = config.to_toml();
    assert!(matches!(
        config.reset_profile("nope", [("multiplier", ConfValue::Int(2))]),
        Err(MakoConfigError::NoSuchProfile(_))
    ));
    assert!(matches!(
        config.reset_profile(
            "Racing Game",
            [
                ("multiplier", ConfValue::Int(2)),
                ("name", ConfValue::Int(1))
            ]
        ),
        Err(MakoConfigError::ReservedKey(_))
    ));
    assert_eq!(config.to_toml(), before);
}

#[test]
fn a_rejected_reset_leaves_the_file_as_it_was() {
    let fx = Fixture::new(RESET_CONF);
    let (run, calls) = runner(1, "unsupported\n");
    let mut config = fx.open().with_validator(PathBuf::from("/x/mako-cli"), run);
    config
        .reset_profile("Racing Game", [("multiplier", ConfValue::Int(2))])
        .unwrap();
    assert!(matches!(
        config.save(),
        Err(MakoConfigError::Rejected { .. })
    ));
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert_eq!(fx.conf_text(), RESET_CONF);
}
