#![allow(clippy::unwrap_used)]
//! The whole user flow through `Backend::call` only, on fake trees (no network, no real home).

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::{Fx, USER};
use fgsa_backend::{Backend, Event, LogLevel, MemorySink};
use fgsa_testkit::helixsr::{make_components, make_helixsr};
use fgsa_testkit::launchers::{FakeHeroic, HeroicGame, HeroicStore, heroic_native_root};
use fgsa_testkit::pe::pe_exe;
use fgsa_testkit::steam::{FakeSteam, GameSpec, Shortcut};
use fgsa_testkit::{snapshot, write};
use serde_json::{Value, json};

const DX12: &str = "steam:501";
const OTHER: &str = "steam:502";
const HEROIC: &str = "heroic:epic:Hero";
const SHORTCUT: &str = "shortcut:3000000001";

struct World {
    fx: Fx,
    backend: Backend,
    sink: Arc<MemorySink>,
    /// Every event of every call so far.
    events: Mutex<Vec<Event>>,
    tasks: Mutex<u32>,
}

fn world() -> World {
    let fx = Fx::with_steam(|root| {
        let mut steam = FakeSteam::new(root);
        steam
            .add_game(
                GameSpec::new(501, "Dx12Game")
                    // Unreal layout: the "-Win64-Shipping" executable is what MAKO profiles.
                    .exe("Game/Binaries/Win64/Game-Win64-Shipping.exe")
                    .imports(&["d3d12.dll"])
                    .padding(2000)
                    .dll("Game/Binaries/Win64/nvngx_dlss.dll", &["NVIDIA", "DLSS"])
                    .dll(
                        "Game/Binaries/Win64/amd_fidelityfx_upscaler_dx12.dll",
                        &["ffxCreateContext", "game", "FSR"],
                    )
                    .dll(
                        "Game/Binaries/Win64/amd_fidelityfx_dx12.dll",
                        &["ffxCreateContext", "game", "loader"],
                    )
                    // Its own dxgi.dll: OptiScaler then takes another name, which needs an
                    // WINEDLLOVERRIDES entry.
                    .own_dxgi("Game/Binaries/Win64")
                    // So the plan asks for a confirmation the test has to answer.
                    .anticheat("EasyAntiCheat"),
            )
            .add_game(
                GameSpec::new(502, "OtherGame")
                    .exe("bin/other.exe")
                    .imports(&["d3d12.dll"])
                    .padding(2000)
                    .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"]),
            )
            .launch_option(USER, 501, "PROTON_LOG=1 %command% -skipintro")
            .shortcuts(
                USER,
                vec![Shortcut {
                    app_id: 3_000_000_001,
                    app_name: "Hero".into(),
                    exe: "\"/opt/Heroic/heroic\"".into(),
                    start_dir: "\"/opt/Heroic\"".into(),
                    launch_options:
                        "--no-gui --no-sandbox \"heroic://launch?appName=Hero&runner=legendary\""
                            .into(),
                    ..Shortcut::default()
                }],
            );
        steam
    });
    let home = fx.env.home.clone();
    // The Heroic game.
    let folder = home.join("Games/Heroic/Hero");
    write(
        folder.join("bin/nvngx_dlss.dll"),
        fgsa_testkit::fake_dll(&["NVIDIA", "DLSS"]),
    );
    FakeHeroic::new(heroic_native_root(&home))
        .add_game(
            HeroicGame::new(HeroicStore::Epic, "Hero", "Hero Game", &folder)
                .env("DXVK_ASYNC", "1")
                .exe("bin/game.exe"),
        )
        .build();
    // A real executable (the fake store writes a stub), so the game's API is known.
    write(
        folder.join("bin/game.exe"),
        pe_exe(&["d3d12.dll"], &[], 2000),
    );
    // Its own dxgi.dll again, so OptiScaler takes another name and a launch override is written.
    write(folder.join("bin/dxgi.dll"), b"MZ the game's own dxgi");
    // MAKO installed.
    for name in ["mako-launch", "mako-cli"] {
        let path = home.join(".local/bin").join(name);
        write(&path, "#!/bin/sh\n");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    write(
        home.join(".config/mako-render/conf.toml"),
        "version = 2\n\n[global]\nallow_fp16 = true\n\n[[profile]]\nname = \"mako\"\nmultiplier = 2\nflow_scale = 0.75\n",
    );
    let hx = make_helixsr(&fx.dir.join("hx/HelixSR-1.8.1"), "1.8.1", true);
    let mut service = fx.service();
    service.set_mako_backends(fx.accepting_mako_backends());
    make_components(service.component_store().root());
    let sink = Arc::new(MemorySink::new());
    let backend = Backend::new(service, sink.clone());
    backend
        .call("helixsr.set_folder", json!({ "path": hx }))
        .unwrap();
    World {
        fx,
        backend,
        sink,
        events: Mutex::default(),
        tasks: Mutex::new(0),
    }
}

/// The only paths that legitimately differ after a full removal, relative to the home: the
/// tool's own state file and settings (`~/.config/fg-scaler-assistant`) and its data
/// (`~/.local/share/fg-scaler-assistant`: the component store the fake components were put in,
/// downloads, the backups it keeps for its own records). They are outside every game folder and
/// every launcher config file, so nothing a launcher or a game reads is excluded.
const TOOL_STATE: [&str; 2] = [
    ".config/fg-scaler-assistant",
    ".local/share/fg-scaler-assistant",
];

impl World {
    fn home(&self) -> &Path {
        &self.fx.env.home
    }

    /// A call that must succeed; its events are kept.
    fn call(&self, method: &str, params: Value) -> Value {
        self.sink.take();
        let result = self.backend.call(method, params.clone());
        let events = self.sink.take();
        self.events.lock().unwrap().extend(events);
        result.unwrap_or_else(|error| panic!("{method} {params}: {error:?}"))
    }

    /// A long call (needs a task id): it must succeed and end with `task_finished`.
    fn long(&self, method: &str, mut params: Value) -> Value {
        let task_id = {
            let mut n = self.tasks.lock().unwrap();
            *n += 1;
            format!("e2e-{n}")
        };
        params["task_id"] = json!(task_id);
        self.sink.take();
        let result = self.backend.call(method, params.clone());
        let events = self.sink.take();
        let finished: Vec<bool> = events
            .iter()
            .filter_map(|event| match event {
                Event::TaskFinished { task_id: id, ok } if *id == task_id => Some(*ok),
                _ => None,
            })
            .collect();
        assert_eq!(finished, [true], "{method}: {events:?}");
        assert!(
            matches!(events.last(), Some(Event::TaskFinished { .. })),
            "{method}: task_finished is not the last event: {events:?}"
        );
        self.events.lock().unwrap().extend(events);
        result.unwrap_or_else(|error| panic!("{method} {params}: {error:?}"))
    }

    /// `scaler.plan`, then `scaler.apply` with the confirmations the plan asked for.
    fn choose(&self, id: &str, backend: &str) -> (Value, Value) {
        let plan = self.call("scaler.plan", json!({ "id": id, "backend": backend }));
        assert_eq!(plan["block"], Value::Null, "{backend}: {plan}");
        assert_eq!(plan["launch_failure"], Value::Null, "{backend}: {plan}");
        assert_eq!(plan["running"], false);
        let applied = self.long(
            "scaler.apply",
            json!({ "id": id, "backend": backend, "confirmations": plan["confirmations"] }),
        );
        (plan, applied)
    }

    fn game(&self, id: &str) -> Value {
        self.call("games.get", json!({ "id": id }))
    }

    fn view(&self, id: &str) -> Value {
        self.call("launch.view", json!({ "id": id }))
    }

    fn info(&self, id: &str) -> Value {
        self.call("scaler.info", json!({ "id": id }))
    }

    fn folder(&self, name: &str) -> PathBuf {
        match name {
            "Hero" => self.home().join("Games/Heroic/Hero"),
            other => self.fx.steam_root().join("steamapps/common").join(other),
        }
    }

    /// Every path under the home directory except the tool's own state (see [`TOOL_STATE`]),
    /// relative to the home, with its content hash.
    fn tree(&self) -> BTreeMap<PathBuf, String> {
        snapshot(self.home())
            .into_iter()
            .filter(|(path, _)| !TOOL_STATE.iter().any(|dir| path.starts_with(dir)))
            .collect()
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.home().join(relative)).unwrap()
    }
}

/// The paths whose content differs between two trees (added, removed or changed).
fn differences(
    before: &BTreeMap<PathBuf, String>,
    after: &BTreeMap<PathBuf, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (path, hash) in before {
        match after.get(path) {
            None => out.push(format!("removed {}", path.display())),
            Some(other) if other != hash => out.push(format!("changed {}", path.display())),
            _ => {}
        }
    }
    for path in after.keys().filter(|path| !before.contains_key(*path)) {
        out.push(format!("added {}", path.display()));
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Checks used by the flow
// ---------------------------------------------------------------------------------------------

const LOCALCONFIG: &str = ".local/share/Steam/userdata/12345/config/localconfig.vdf";
const SHORTCUTS: &str = ".local/share/Steam/userdata/12345/config/shortcuts.vdf";
const HEROIC_CONFIG: &str = ".config/heroic/GamesConfig/Hero.json";
const MAKO_CONF: &str = ".config/mako-render/conf.toml";
/// MAKO's sidecar that names the owner of each profile; it is created with the first profile.
const MAKO_METADATA: &str = ".config/mako-render/profile-metadata.json";

/// The launch options of the DX12 game after the wrapper and the override were added: each of
/// them once, the wrapper before `%command%`, and what the user had kept.
fn assert_launch_options(raw: &str, with_override: bool) {
    assert_eq!(raw.matches("mako-launch").count(), 1, "{raw}");
    assert_eq!(raw.matches("%command%").count(), 1, "{raw}");
    assert!(
        raw.find("mako-launch").unwrap() < raw.find("%command%").unwrap(),
        "the wrapper must come before %command%: {raw}"
    );
    assert_eq!(
        raw.matches("WINEDLLOVERRIDES=").count(),
        usize::from(with_override),
        "{raw}"
    );
    if with_override {
        assert_eq!(raw.matches("winmm=n,b").count(), 1, "{raw}");
    }
    assert_eq!(raw.matches("PROTON_LOG=1").count(), 1, "{raw}");
    assert!(
        raw.ends_with("%command% -skipintro"),
        "what follows %command% is the user's: {raw}"
    );
}

/// The localconfig of the fake Steam holds the same line, once.
fn assert_localconfig_has(w: &World, raw: &str) {
    let text = w.read(LOCALCONFIG);
    // The VDF file escapes the quotes of the value.
    assert_eq!(text.matches(&raw.replace('"', "\\\"")).count(), 1, "{text}");
    assert_eq!(text.matches("mako-launch").count(), 1, "{text}");
    assert_eq!(
        text.matches("WINEDLLOVERRIDES=").count(),
        raw.matches("WINEDLLOVERRIDES=").count()
    );
}

/// True when some file of the folder contains these bytes.
fn folder_contains(folder: &Path, needle: &[u8]) -> bool {
    snapshot(folder).keys().any(|relative| {
        let path = folder.join(relative);
        path.is_file()
            && fs::read(&path)
                .unwrap()
                .windows(needle.len())
                .any(|window| window == needle)
    })
}

/// The method names whose `Log` event says they failed.
fn failed_logs(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Log {
                level: LogLevel::Error,
                key,
                ..
            } => Some(key.clone()),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The flow
// ---------------------------------------------------------------------------------------------

/// The whole chain: scan, MAKO and FSR 4.1 Lite on a Steam game, a switch to OptiScaler with
/// HelixSR, an upscaler on the merged Heroic game (its launch override goes to the Heroic
/// config, the write target, and not to the Steam shortcut), then everything removed again.
#[test]
fn chain_steam_dx12_game_then_merged_heroic_game_writes_to_the_heroic_config() {
    let w = world();

    // 1. The trees as they are before anything is changed: the three game folders and the
    //    launcher config files (everything but the tool's own state, see TOOL_STATE).
    let before = w.tree();
    for (label, folder) in [
        ("Dx12Game", w.folder("Dx12Game")),
        ("OtherGame", w.folder("OtherGame")),
        ("Hero", w.folder("Hero")),
    ] {
        let relative = folder.strip_prefix(w.home()).unwrap();
        assert!(
            before.keys().filter(|p| p.starts_with(relative)).count() > 3,
            "{label} is in the snapshot"
        );
    }
    for file in [LOCALCONFIG, SHORTCUTS, HEROIC_CONFIG, MAKO_CONF] {
        assert!(before.contains_key(Path::new(file)), "{file}");
    }
    assert!(!before.contains_key(Path::new(MAKO_METADATA)));

    // 2. games.scan -> games.list: three entries; the Heroic game and the shortcut that starts
    //    it are one entry with both sources shown; the shortcut is not listed on its own.
    w.long("games.scan", json!({}));
    let list = w.call("games.list", json!({}));
    let mut ids: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|game| game["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [HEROIC, DX12, OTHER]);
    let counts = w.call("games.counts", json!({}));
    assert_eq!(
        (counts["all"].as_u64(), counts["not_configured"].as_u64()),
        (Some(3), Some(3))
    );
    let hero = list
        .as_array()
        .unwrap()
        .iter()
        .find(|game| game["id"] == HEROIC)
        .unwrap();
    let badges: Vec<(&str, &str, bool)> = hero["badges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["kind"].as_str().unwrap(),
                b["source"].as_str().unwrap(),
                b["write_target"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        badges,
        [("heroic_epic", HEROIC, true), ("shortcut", SHORTCUT, false)]
    );
    // The entry actually used for launch settings is the Heroic one.
    assert_eq!(hero["write_target"]["source"], HEROIC);
    assert_eq!(hero["write_target"]["launch"], "heroic_config");
    assert_eq!(hero["write_target"]["user_chosen"], false);
    assert_eq!(hero["write_target"]["choices"], json!([HEROIC, SHORTCUT]));
    assert!(
        w.backend
            .call("games.get", json!({ "id": SHORTCUT }))
            .is_err()
    );
    assert!(
        w.events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, Event::GamesRescanned))
    );

    // 3. MAKO on the DX12 game, then FSR 4.1 Lite. The plan asks for the anti-cheat risk to be
    //    accepted; without the answer nothing happens.
    let enabled = w.call("mako.enable", json!({ "id": DX12 }));
    assert_eq!(enabled["profile_created"], true, "{enabled}");
    assert_eq!(enabled["warnings"], json!([]), "{enabled}");
    assert_eq!(enabled["launch"]["outcome"], "added");
    assert_eq!(enabled["launch"]["target"], DX12);
    let after_mako = w.tree();
    assert_eq!(
        w.read(MAKO_CONF).matches("name = \"Dx12Game\"").count(),
        1,
        "{}",
        w.read(MAKO_CONF)
    );
    let plan = w.call("scaler.plan", json!({ "id": DX12, "backend": "fsr4:lite" }));
    assert_eq!(plan["kind"], "install");
    assert_eq!(plan["confirmations"].as_array().unwrap().len(), 1, "{plan}");
    assert_eq!(plan["confirmations"][0]["kind"], "anti_cheat");
    let refused = w
        .backend
        .call(
            "scaler.apply",
            json!({ "id": DX12, "backend": "fsr4:lite", "confirmations": [], "task_id": "unconfirmed" }),
        )
        .unwrap_err();
    assert_eq!(refused.code, "needs_confirmation");
    assert_eq!(refused.params["next"]["kind"], "anti_cheat");
    w.sink.take();
    assert_eq!(w.tree(), after_mako, "a refused apply changed something");

    let (_, applied) = w.choose(DX12, "fsr4:lite");
    assert_eq!(applied["optiscaler_name"], "winmm.dll");
    assert_eq!(applied["kind"], "install");
    let raw = w.view(DX12);
    assert_eq!(raw["has_mako_wrapper"], true);
    assert_eq!(raw["dll_overrides"], json!({ "winmm": "n,b" }));
    let options = raw["raw"].as_str().unwrap().to_owned();
    assert_launch_options(&options, true);
    assert_localconfig_has(&w, &options);
    let card = w.game(DX12);
    assert_eq!(card["frame_generation"]["kind"], "mako");
    assert_eq!(card["frame_generation"]["profile"], "Dx12Game");
    assert_eq!(card["upscaling"]["kind"], "opti_scaler");
    assert_eq!(card["upscaling"]["upscaler"], "fsr4");
    assert_eq!(card["upscaling"]["variant"], "lite");
    assert_eq!(card["mako_managed"], true);
    assert_eq!(card["status"]["kind"], "configured");
    assert_eq!(card["issues"], json!([]));
    let info = w.info(DX12);
    assert_eq!(info["backend"], "fsr4:lite");
    assert_eq!(info["proxy_dll"], "winmm.dll");
    let folder = w.folder("Dx12Game");
    let win64 = folder.join("Game/Binaries/Win64");
    assert!(win64.join("winmm.dll").is_file());
    assert!(win64.join("ScalerAssistant").is_dir());
    // The FSR 4 pack's DLL (it carries its component key as a marker) is in the game now.
    assert!(folder_contains(&folder, b"fsr4-rx7000"));
    let with_lite = snapshot(&folder);

    // 4. Switch to OptiScaler + HelixSR (`opti_helix`).
    let (plan, applied) = w.choose(DX12, "opti_helix");
    assert_eq!(plan["kind"], "switch");
    assert_eq!(plan["current"], "fsr4:lite");
    assert_eq!(applied["previous"], "fsr4:lite");
    assert_eq!(applied["optiscaler_name"], "winmm.dll");
    let with_helix = snapshot(&folder);
    // The old variant's files are gone: nothing of the FSR 4 pack is left in the game ...
    assert!(!folder_contains(&folder, b"fsr4-rx7000"));
    assert_ne!(
        with_helix
            [Path::new("Game/Binaries/Win64/ScalerAssistant/amd_fidelityfx_upscaler_dx12.dll")],
        with_lite
            [Path::new("Game/Binaries/Win64/ScalerAssistant/amd_fidelityfx_upscaler_dx12.dll")]
    );
    // ... the new ones are there ...
    for new in [
        "ScalerAssistant/HelixSR-OptiScaler/helixsr.dll",
        "ScalerAssistant/HelixSR-OptiScaler/helixsr_upscaler.dll",
    ] {
        assert!(!with_lite.contains_key(&Path::new("Game/Binaries/Win64").join(new)));
        assert!(win64.join(new).is_file(), "{new}");
    }
    assert!(win64.join("winmm.dll").is_file());
    // ... and the game's own files are as they were.
    for own in [
        "dxgi.dll",
        "nvngx_dlss.dll",
        "amd_fidelityfx_dx12.dll",
        "Game-Win64-Shipping.exe",
    ] {
        assert_eq!(
            with_helix[&Path::new("Game/Binaries/Win64").join(own)],
            before[&folder
                .strip_prefix(w.home())
                .unwrap()
                .join("Game/Binaries/Win64")
                .join(own)],
            "{own}"
        );
    }
    assert_eq!(w.info(DX12)["backend"], "opti_helix");
    let card = w.game(DX12);
    assert_eq!(card["upscaling"]["kind"], "opti_scaler");
    assert_eq!(card["upscaling"]["upscaler"], "opti_helix");
    assert_eq!(card["issues"], json!([]));
    // MAKO is still on and the launch options are still right, with nothing added twice.
    assert_eq!(card["frame_generation"]["kind"], "mako");
    assert_eq!(card["mako_managed"], true);
    assert_eq!(w.read(MAKO_CONF).matches("name = \"Dx12Game\"").count(), 1);
    let raw = w.view(DX12);
    assert_eq!(raw["has_mako_wrapper"], true);
    let options = raw["raw"].as_str().unwrap().to_owned();
    assert_launch_options(&options, true);
    assert_localconfig_has(&w, &options);
    assert_eq!(applied["launch"][0]["outcome"], "already_present");

    // 5. An upscaler on the merged Heroic game. Heroic is the write target, so the launch
    //    override goes into Heroic's config for the game (`enviromentOptions`); the Steam
    //    shortcut that starts the game through Heroic is not touched.
    let steam_before = (
        w.read(LOCALCONFIG),
        fs::read(w.home().join(SHORTCUTS)).unwrap(),
    );
    let (plan, applied) = w.choose(HEROIC, "fsr3");
    assert_eq!(plan["steps"][2]["kind"], "add_launch_override");
    assert_eq!(applied["optiscaler_name"], "winmm.dll");
    assert_eq!(applied["launch"][0]["target"], HEROIC);
    assert_eq!(applied["launch"][0]["launch"], "heroic_config");
    assert_eq!(applied["launch"][0]["route"], "launcher_file");
    assert_eq!(w.view(HEROIC)["dll_overrides"], json!({ "winmm": "n,b" }));
    let config: Value = serde_json::from_str(&w.read(HEROIC_CONFIG)).unwrap();
    let environment = config["Hero"]["enviromentOptions"].as_array().unwrap();
    let overrides: Vec<&Value> = environment
        .iter()
        .filter(|entry| entry["key"] == "WINEDLLOVERRIDES")
        .collect();
    assert_eq!(overrides.len(), 1, "{config}");
    assert_eq!(overrides[0]["value"], "winmm=n,b");
    assert!(
        environment
            .iter()
            .any(|e| e["key"] == "DXVK_ASYNC" && e["value"] == "1")
    );
    let details = w.call("games.details", json!({ "id": HEROIC }));
    let sources = details["sources"].as_array().unwrap();
    assert_eq!(sources[0]["id"], HEROIC);
    assert_eq!(sources[0]["write_target"], true);
    assert_eq!(
        sources[0]["launch"]["dll_overrides"],
        json!({ "winmm": "n,b" })
    );
    assert_eq!(sources[1]["id"], SHORTCUT);
    assert_eq!(sources[1]["write_target"], false);
    assert_eq!(sources[1]["launch"]["dll_overrides"], json!({}));
    assert_eq!(
        sources[1]["launch"]["raw"],
        "--no-gui --no-sandbox \"heroic://launch?appName=Hero&runner=legendary\""
    );
    // Neither Steam file changed, and the Steam game's options are the ones from step 4.
    assert_eq!(
        (
            w.read(LOCALCONFIG),
            fs::read(w.home().join(SHORTCUTS)).unwrap()
        ),
        steam_before
    );
    assert_eq!(w.game(HEROIC)["upscaling"]["kind"], "opti_scaler");
    assert_eq!(w.game(HEROIC)["status"]["kind"], "configured");

    // 6. Remove everything again: the upscaler of both games, then MAKO.
    for id in [DX12, HEROIC] {
        let removed = w.long(
            "scaler.uninstall",
            json!({ "id": id, "remove_settings": false, "confirmations": [] }),
        );
        assert_eq!(
            removed["backend"],
            if id == DX12 { "opti_helix" } else { "fsr3" }
        );
        assert_eq!(removed["left_in_place"], json!([]));
        assert_eq!(w.info(id)["backend"], Value::Null, "{id}");
        assert_eq!(w.game(id)["upscaling"]["kind"], "none", "{id}");
    }
    // Only the override is gone from the Steam game's options; the wrapper stays until MAKO is
    // disabled.
    let raw = w.view(DX12);
    assert_eq!(raw["dll_overrides"], json!({}));
    assert_eq!(
        raw["raw"],
        "PROTON_LOG=1 ~/.local/bin/mako-launch %command% -skipintro"
    );
    assert_eq!(w.view(HEROIC)["dll_overrides"], json!({}));
    let disabled = w.call(
        "mako.disable",
        json!({ "id": DX12, "remove_profile": true }),
    );
    assert_eq!(disabled["profile_removed"], "Dx12Game", "{disabled}");
    assert_eq!(disabled["launch"][0]["outcome"], "restored");
    assert_eq!(
        w.view(DX12)["raw"],
        "PROTON_LOG=1 %command% -skipintro",
        "the user's own options are what is left"
    );
    let card = w.game(DX12);
    assert_eq!(card["frame_generation"]["kind"], "off");
    assert_eq!(card["mako_managed"], false);
    assert_eq!(card["status"]["kind"], "not_configured");
    assert_eq!(w.game(HEROIC)["status"]["kind"], "not_configured");

    // Every game folder and launcher config file is byte for byte what it was. The only
    // differences are files the tool created itself, none inside a game folder:
    //  * `<file>.fgsa.bak`: the copy it keeps next to a launcher config before it rewrites it
    //    (`localconfig.vdf`, Heroic's `Hero.json`, MAKO's `conf.toml` and its sidecar). It holds
    //    the version before the last rewrite, so it cannot equal the original.
    //  * MAKO's `profile-metadata.json`, created with the first profile; after the removal it
    //    only lists MAKO's default profile.
    let after = w.tree();
    let mut expected_extras = vec![
        format!("added {HEROIC_CONFIG}.fgsa.bak"),
        format!("added {MAKO_CONF}.fgsa.bak"),
        format!("added {MAKO_METADATA}"),
        format!("added {MAKO_METADATA}.fgsa.bak"),
        format!("added {LOCALCONFIG}.fgsa.bak"),
    ];
    expected_extras.sort();
    let mut found = differences(&before, &after);
    found.sort();
    assert_eq!(found, expected_extras);
    let metadata: Value = serde_json::from_str(&w.read(MAKO_METADATA)).unwrap();
    assert_eq!(
        metadata["profiles"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["mako"],
        "the game's profile is gone from MAKO's sidecar"
    );
    let rest: BTreeMap<_, _> = after
        .iter()
        .filter(|(path, _)| {
            !path.to_string_lossy().ends_with(".fgsa.bak")
                && path.as_path() != Path::new(MAKO_METADATA)
        })
        .map(|(path, hash)| (path.clone(), hash.clone()))
        .collect();
    assert_eq!(rest, before);

    // 7. No error beyond the one documented confirmation; every task finished, successfully.
    let events = w.events.lock().unwrap();
    assert_eq!(failed_logs(&events), Vec::<String>::new());
    let mut started: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            Event::Progress { task_id, .. } => Some(task_id.as_str()),
            _ => None,
        })
        .collect();
    started.dedup();
    assert!(started.len() >= 6, "{started:?}");
    for task in started {
        let finished: Vec<bool> = events
            .iter()
            .filter_map(|event| match event {
                Event::TaskFinished { task_id, ok } if task_id == task => Some(*ok),
                _ => None,
            })
            .collect();
        assert_eq!(finished, [true], "{task}");
    }
    for id in [DX12, HEROIC] {
        assert!(
            events.iter().any(
                |event| matches!(event, Event::GameChanged { id: game } if game.as_str() == id)
            ),
            "{id} never reported game_changed"
        );
    }
}
