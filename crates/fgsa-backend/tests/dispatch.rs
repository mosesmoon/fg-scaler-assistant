#![allow(clippy::unwrap_used, clippy::result_large_err)]
//! The dispatcher against a service on fixture machines: reads, a mutating call, error mapping,
//! `busy`, and a task with progress events.

mod common;

use std::io::{Cursor, Read};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use common::{Fx, code_of};
use fgsa_backend::{ErrorCode, Event, LogLevel};
use fgsa_testkit::{TestDir, write};
use fgsa_updater::fetch::FetchError;
use fgsa_updater::manifest::{ArchiveKind, Asset, ComponentEntry};
use serde_json::{Value, json};

fn types_of(events: &[Event]) -> Vec<&'static str> {
    events
        .iter()
        .map(|event| match event {
            Event::Progress { .. } => "progress",
            Event::GameChanged { .. } => "game_changed",
            Event::GamesRescanned => "games_rescanned",
            Event::Runtime { .. } => "runtime",
            Event::Log { .. } => "log",
            Event::TaskFinished { .. } => "task_finished",
        })
        .collect()
}

#[test]
fn scan_then_list_get_and_counts() {
    let fx = Fx::new();
    let (backend, sink) = fx.backend();

    // Before the first scan the list is empty.
    assert_eq!(backend.call("games.list", Value::Null).unwrap(), json!([]));

    let summary = backend
        .call("games.scan", json!({ "task_id": "scan-1" }))
        .unwrap();
    assert_eq!(summary["scanned"], true);
    assert_eq!(summary["counts"]["all"], 3);

    // The scan is a task: progress, the rescan notice, the log entry, then the end.
    let events = sink.take();
    let kinds = types_of(&events);
    let n = events.len();
    assert_eq!(kinds[0], "progress");
    assert_eq!(kinds[n - 3..], ["games_rescanned", "log", "task_finished"]);
    assert!(kinds[..n - 3].iter().all(|kind| *kind == "progress"));
    assert!(matches!(
        &events[0],
        Event::Progress { task_id, stage, .. } if task_id == "scan-1" && stage == "start"
    ));
    // Then the phases: Steam, Heroic, Lutris, one report per game, done.
    let stages: Vec<(&str, &str, u64, u64)> = events
        .iter()
        .filter_map(|event| match event {
            Event::Progress {
                stage,
                text_key,
                done,
                total,
                ..
            } => Some((stage.as_str(), text_key.as_str(), *done, *total)),
            _ => None,
        })
        .collect();
    assert_eq!(
        stages[..4]
            .iter()
            .map(|(stage, key, ..)| (*stage, *key))
            .collect::<Vec<_>>(),
        [
            ("start", "progress.games.scan.start"),
            ("steam", "progress.games.scan.steam"),
            ("heroic", "progress.games.scan.heroic"),
            ("lutris", "progress.games.scan.lutris"),
        ]
    );
    let layouts: Vec<_> = stages.iter().filter(|s| s.0 == "layouts").collect();
    assert_eq!(layouts.len(), 3);
    assert_eq!(
        layouts.iter().map(|s| (s.2, s.3)).collect::<Vec<_>>(),
        [(0, 3), (1, 3), (2, 3)]
    );
    assert_eq!(stages.last().unwrap().1, "progress.games.scan.done");
    assert!(matches!(
        &events[n - 2],
        Event::Log { level: LogLevel::Info, key, .. } if key == "log.games.scan.ok"
    ));
    assert!(matches!(
        &events[n - 1],
        Event::TaskFinished { task_id, ok: true } if task_id == "scan-1"
    ));

    let all = backend.call("games.list", json!({})).unwrap();
    let titles: Vec<&str> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 3);
    assert!(titles.contains(&"DlssGame"));

    let filtered = backend
        .call(
            "games.list",
            json!({ "filter": { "status": "all", "launchers": [], "query": "dlss" } }),
        )
        .unwrap();
    assert_eq!(filtered.as_array().unwrap().len(), 1);

    let one = backend
        .call("games.get", json!({ "id": "steam:200" }))
        .unwrap();
    assert_eq!(one["id"], "steam:200");
    assert_eq!(one["title"], "DlssGame");

    let counts = backend.call("games.counts", json!({})).unwrap();
    assert_eq!(counts["all"], 3);
    assert_eq!(counts["steam"], 3);

    // Reads emit nothing.
    assert!(sink.take().is_empty());
}

#[test]
fn a_mutating_call_changes_the_launch_options_and_reports_the_game() {
    let fx = Fx::new();
    let (backend, sink) = fx.scanned();

    let view = backend
        .call("launch.view", json!({ "id": "steam:200" }))
        .unwrap();
    assert_eq!(view["has_mako_wrapper"], false);
    assert_eq!(view["dll_overrides"], json!({}));

    let report = backend
        .call(
            "launch.apply",
            json!({ "id": "steam:200", "change": { "kind": "add_dll_override", "dll": "winmm.dll" } }),
        )
        .unwrap();
    assert_eq!(report["outcome"], "added");
    assert_eq!(report["route"], "file");
    assert!(fx.localconfig().contains("WINEDLLOVERRIDES"));

    let view = backend
        .call("launch.view", json!({ "id": "steam:200" }))
        .unwrap();
    assert_eq!(view["dll_overrides"]["winmm"], "n,b");

    let events = sink.take();
    assert_eq!(types_of(&events), ["game_changed", "log"]);
    assert!(matches!(&events[0], Event::GameChanged { id } if id.as_str() == "steam:200"));
    let Event::Log { key, params, .. } = &events[1] else {
        panic!()
    };
    assert_eq!(key, "log.launch.apply.ok");
    assert_eq!(params["game"], "steam:200");
}

#[test]
fn settings_round_trip_through_set() {
    let fx = Fx::new();
    let (backend, _sink) = fx.backend();
    let set = backend
        .call(
            "settings.set",
            json!({ "language": "en", "theme": "dark", "overlay": false, "fsr4_pack": "rx6000" }),
        )
        .unwrap();
    assert_eq!(set["language"], "en");
    assert_eq!(set["theme"], "dark");
    assert_eq!(set["overlay"], false);
    assert_eq!(set["fsr4_pack"], "rx6000");
    // An empty string follows the system again; keys that are absent stay as they are.
    let cleared = backend
        .call("settings.set", json!({ "language": "" }))
        .unwrap();
    assert_eq!(cleared["language"], Value::Null);
    assert_eq!(cleared["theme"], "dark");
    assert_eq!(backend.call("settings.get", Value::Null).unwrap(), cleared);
    // A HelixSR folder that does not exist is refused before anything is changed.
    let refused = backend.call(
        "settings.set",
        json!({ "theme": "light", "helixsr_folder": "/nonexistent/helixsr" }),
    );
    assert!(refused.is_err());
    assert_eq!(
        backend.call("settings.get", Value::Null).unwrap()["theme"],
        "dark"
    );
}

#[test]
fn steam_must_close_is_a_typed_error() {
    let fx = Fx::new();
    let (backend, sink) = fx.scanned();
    fx.steam_process();
    let error = backend
        .call(
            "launch.apply",
            json!({ "id": "steam:200", "change": { "kind": "add_dll_override", "dll": "winmm.dll" } }),
        )
        .unwrap_err();
    assert_eq!(error.code, "steam_must_close");
    assert_eq!(error.message_key, "error.steam_must_close");
    assert_eq!(error.params["can_close"], true);
    assert!(!fx.localconfig().contains("WINEDLLOVERRIDES"));
    // A failed write is logged with its code and does not announce a change.
    let events = sink.take();
    assert_eq!(types_of(&events), ["log"]);
    assert!(matches!(
        &events[0],
        Event::Log { level: LogLevel::Error, key, params }
            if key == "log.launch.apply.failed" && params["code"] == "steam_must_close"
    ));
}

#[test]
fn needs_confirmation_carries_the_next_confirmation() {
    let fx = Fx::new();
    let (backend, sink) = fx.scanned();
    let error = backend
        .call(
            "scaler.apply",
            json!({ "id": "steam:200", "backend": "fsr3", "confirmations": [], "task_id": "apply-1" }),
        )
        .unwrap_err();
    assert_eq!(error.code, "needs_confirmation");
    assert_eq!(error.params["next"]["kind"], "download");
    assert!(
        error.params["next"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["key"] == "optiscaler")
    );
    // The same call with the answer the plan asked for gets past that question (the download
    // itself fails offline, which is a different error).
    let plan = backend
        .call(
            "scaler.plan",
            json!({ "id": "steam:200", "backend": "fsr3" }),
        )
        .unwrap();
    let confirmations = plan["confirmations"].clone();
    let retry = backend.call(
        "scaler.apply",
        json!({ "id": "steam:200", "backend": "fsr3", "confirmations": confirmations, "task_id": "apply-2" }),
    );
    assert_ne!(code_of(&retry), "needs_confirmation");
    // The task ended either way, and a question is not an entry of the log.
    let events = sink.take();
    assert!(
        events.iter().any(
            |e| matches!(e, Event::TaskFinished { task_id, ok: false } if task_id == "apply-1")
        )
    );
    assert!(!events.iter().any(|e| matches!(
        e,
        Event::Log { params, .. } if params.get("code").is_some_and(|c| c == "needs_confirmation")
    )));
}

#[test]
fn a_running_game_is_refused() {
    let fx = Fx::new();
    let (backend, _sink) = fx.scanned();
    fx.running(200);
    let error = backend
        .call(
            "scaler.apply",
            json!({ "id": "steam:200", "backend": "fsr3", "confirmations": [], "task_id": "t" }),
        )
        .unwrap_err();
    assert_eq!(error.code, "game_running");
    assert_eq!(error.params["game"], "steam:200");
}

#[test]
fn unknown_game_bad_params_and_unknown_method_are_errors_not_panics() {
    let fx = Fx::new();
    let (backend, _sink) = fx.scanned();

    let missing = backend
        .call("games.get", json!({ "id": "steam:999" }))
        .unwrap_err();
    assert_eq!(missing.code, "not_found");
    assert_eq!(missing.params["kind"], "game");
    assert_eq!(missing.params["id"], "steam:999");
    assert_eq!(
        code_of(&backend.call("mako.enable", json!({ "id": "steam:999" }))),
        "not_found"
    );
    assert_eq!(
        code_of(&backend.call("scaler.info", json!({ "id": "steam:999" }))),
        "not_found"
    );

    let absent = backend.call("games.get", json!({})).unwrap_err();
    assert_eq!(absent.code, "invalid_params");
    assert_eq!(absent.params["field"], "id");
    assert_eq!(
        code_of(&backend.call("games.get", json!({ "id": 5 }))),
        "invalid_params"
    );
    assert_eq!(
        code_of(&backend.call("games.get", json!(["steam:1"]))),
        "invalid_params"
    );
    assert_eq!(
        code_of(&backend.call(
            "scaler.plan",
            json!({ "id": "steam:200", "backend": "no-such-backend" })
        )),
        "invalid_params"
    );
    // A task without its task id is a parameter error, before anything runs.
    assert_eq!(
        code_of(&backend.call("games.scan", json!({}))),
        "invalid_params"
    );

    let unknown = backend.call("games.explode", json!({})).unwrap_err();
    assert_eq!(unknown.code, "method_not_found");
    assert_eq!(unknown.params["method"], "games.explode");
    assert!(unknown.is(ErrorCode::MethodNotFound));
}

#[test]
fn a_second_write_gets_busy_while_a_task_runs_and_the_poll_answers_stale() {
    let fx = Fx::new();
    let (backend, sink) = fx.scanned();
    let body = b"ASI plugin bytes".to_vec();
    let scratch = TestDir::new();
    write(scratch.join("f"), &body);
    let sha = fgsa_testkit::sha256_file(scratch.join("f"));

    let (entered_tx, entered_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let entered_tx = Mutex::new(entered_tx);
    let release_rx = Mutex::new(release_rx);
    backend.with_service(|service| {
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
                    sha256: sha,
                    size: body.len() as u64,
                    archive: ArchiveKind::None,
                    members: Vec::new(),
                    when: None,
                }],
            },
        );
        service.set_manifest(manifest);
        let mut backends = fx.offline_backends();
        let served = body.clone();
        backends.opener = Arc::new(move |_: &str| -> Result<Box<dyn Read>, FetchError> {
            entered_tx.lock().unwrap().send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
            Ok(Box::new(Cursor::new(served.clone())))
        });
        service.set_scaler_backends(backends);
    });

    // A poll before anything ran has nothing to fall back on.
    std::thread::scope(|scope| {
        let download = scope.spawn(|| {
            backend.call(
                "components.download",
                json!({ "keys": ["optipatcher"], "task_id": "dl-1" }),
            )
        });
        entered_rx.recv().unwrap(); // the download is inside the opener, holding the service

        let busy = backend
            .call("settings.set", json!({ "overlay": false }))
            .unwrap_err();
        assert_eq!(busy.code, "busy");
        assert_eq!(busy.params["running"], "components.download");
        assert_eq!(
            code_of(&backend.call("components.prune", json!({}))),
            "busy"
        );

        let poll = backend.call("runtime.poll", json!({})).unwrap();
        assert_eq!(poll["stale"], true);
        assert_eq!(poll["mako"], json!([]));

        release_tx.send(()).unwrap();
        let report = download.join().unwrap().unwrap();
        assert_eq!(report["downloaded"].as_array().unwrap().len(), 1);
    });

    // The gate is free again, and the poll is live.
    assert!(
        backend
            .call("settings.set", json!({ "overlay": false }))
            .is_ok()
    );
    assert_eq!(
        backend.call("runtime.poll", json!({})).unwrap()["stale"],
        false
    );

    let events = sink.take();
    let progress: Vec<(String, u64, u64)> = events
        .iter()
        .filter_map(|e| match e {
            Event::Progress {
                task_id,
                stage,
                done,
                total,
                item,
                ..
            } if task_id == "dl-1" && stage == "download" => {
                assert_eq!(item.as_deref(), Some("optipatcher"));
                Some((stage.clone(), *done, *total))
            }
            _ => None,
        })
        .collect();
    assert!(!progress.is_empty());
    let last = progress.last().unwrap();
    assert_eq!(last.1, body.len() as u64);
    let kinds = types_of(&events);
    // start ... download progress ... log ... task_finished, and the busy calls left no trace.
    assert_eq!(kinds.first(), Some(&"progress"));
    assert!(matches!(
        events.iter().find(|e| matches!(e, Event::TaskFinished { .. })),
        Some(Event::TaskFinished { task_id, ok: true }) if task_id == "dl-1"
    ));
    let finished_at = kinds.iter().position(|k| *k == "task_finished").unwrap();
    assert!(
        kinds[..finished_at].contains(&"log"),
        "the log entry comes before the end of the task"
    );
}

#[test]
fn the_runtime_poll_lists_running_games_and_can_be_pushed_as_an_event() {
    let fx = Fx::new();
    let (backend, sink) = fx.scanned();
    let idle = backend.call("runtime.poll", json!({})).unwrap();
    assert_eq!(idle, json!({ "mako": [], "upscaler": [], "stale": false }));
    backend.emit_runtime();
    assert!(matches!(
        sink.take().as_slice(),
        [Event::Runtime { mako, upscaler }] if mako.is_empty() && upscaler.is_empty()
    ));
}

#[test]
fn events_reach_every_subscriber_until_it_is_dropped() {
    let fx = Fx::new();
    let (backend, first) = fx.backend();
    let second = Arc::new(fgsa_backend::MemorySink::new());
    {
        let _subscription = backend.subscribe(second.clone());
        backend
            .call("games.scan", json!({ "task_id": "a" }))
            .unwrap();
    }
    backend
        .call("games.scan", json!({ "task_id": "b" }))
        .unwrap();
    assert_eq!(first.events().len(), 22);
    assert_eq!(second.events().len(), 11);
}

#[test]
fn the_runtime_poller_pushes_events_until_it_is_dropped() {
    let fx = Fx::new();
    let (backend, sink) = fx.scanned();
    let backend = Arc::new(backend);
    let poller = backend.spawn_runtime_poller(std::time::Duration::from_millis(5));
    let started = std::time::Instant::now();
    while sink.events().len() < 3 {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "no runtime events"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    drop(poller);
    let seen = sink.events().len();
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert_eq!(sink.events().len(), seen, "the poller stopped");
    assert!(
        sink.events()
            .iter()
            .all(|event| matches!(event, Event::Runtime { .. }))
    );
}

#[test]
fn launch_launchers_lists_the_three_launchers() {
    let fx = Fx::new();
    let (backend, _sink) = fx.scanned();
    let list = backend.call("launch.launchers", json!({})).unwrap();
    let rows = list.as_array().unwrap();
    let names: Vec<&str> = rows
        .iter()
        .map(|row| row["launcher"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["steam", "heroic", "lutris"]);
    for row in rows {
        for key in ["found", "flatpak", "running", "write_mode", "games"] {
            assert!(row.get(key).is_some(), "{key}");
        }
    }
    assert_eq!(rows[0]["found"], true);
    assert_eq!(rows[0]["running"], false);
    assert_eq!(rows[0]["write_mode"], "file");
}

#[test]
fn app_gpu_reports_the_gpus_and_the_main_one() {
    let fx = Fx::new();
    let (backend, _sink) = fx.backend();
    let empty = backend.call("app.gpu", json!({})).unwrap();
    assert_eq!(empty, json!({ "gpus": [], "main": null }));

    let sys = &fx.env.sys_root;
    // An Intel built-in GPU and an RX 7800 XT (gfx1101).
    let intel = sys.join("class/drm/card0/device");
    write(intel.join("vendor"), "0x8086\n");
    write(intel.join("device"), "0x46a6\n");
    write(intel.join("uevent"), "PCI_SLOT_NAME=0000:00:02.0\n");
    let amd = sys.join("class/drm/card1/device");
    write(amd.join("vendor"), "0x1002\n");
    write(amd.join("device"), "0x747e\n");
    write(amd.join("product_name"), "Radeon RX 7800 XT\n");
    write(
        sys.join("class/kfd/kfd/topology/nodes/1/properties"),
        "cpu_cores_count 0\ndevice_id 29822\ngfx_target_version 110001\n",
    );
    let report = backend.call("app.gpu", json!({})).unwrap();
    assert_eq!(report["gpus"].as_array().unwrap().len(), 2);
    assert_eq!(
        report["main"],
        json!({
            "vendor": "amd", "family": "rdna3", "name": "Radeon RX 7800 XT",
            "apu": false, "fsr4_pack": "rx7000",
        })
    );
    assert_eq!(report["gpus"][0]["vendor"], "intel");
    assert_eq!(report["gpus"][0]["family"], Value::Null);
}

#[test]
fn settings_carry_the_first_run_flag() {
    let fx = Fx::new();
    let (backend, _sink) = fx.backend();
    assert_eq!(
        backend.call("settings.get", json!({})).unwrap()["first_run_done"],
        false
    );
    let after = backend
        .call("settings.set", json!({ "first_run_done": true }))
        .unwrap();
    assert_eq!(after["first_run_done"], true);
    // A patch without the key leaves it as it is.
    let after = backend
        .call("settings.set", json!({ "overlay": false }))
        .unwrap();
    assert_eq!(after["first_run_done"], true);
    assert_eq!(
        backend.call("settings.get", json!({})).unwrap()["first_run_done"],
        true
    );
}

#[test]
fn games_details_reports_sources_with_their_launch_views() {
    let fx = Fx::new();
    let (backend, _sink) = fx.scanned();
    let details = backend
        .call("games.details", json!({ "id": "steam:200" }))
        .unwrap();
    assert_eq!(details["id"], "steam:200");
    assert_eq!(details["sources"].as_array().unwrap().len(), 1);
    let source = &details["sources"][0];
    assert_eq!(source["badge"], "steam");
    assert_eq!(source["write_target"], true);
    let view = backend
        .call("launch.view", json!({ "id": "steam:200" }))
        .unwrap();
    assert_eq!(source["launch"], view);
    assert!(details["mako"].is_null());
    assert!(details["wine_prefix"].is_null());
    let missing = backend.call("games.details", json!({ "id": "steam:999" }));
    assert_eq!(code_of(&missing), "not_found");
}

#[test]
fn mako_status_carries_the_download_sizes_of_the_bundled_component() {
    let fx = Fx::new();
    let (backend, _sink) = fx.backend();
    let status = backend.call("mako.status", Value::Null).unwrap();
    assert!(status.get("download_size").is_some());
    assert!(status.get("flatpak_bundle_size").is_some());
    assert!(status["download_size"].is_u64());
}

#[test]
fn warning_text_answers_empty_for_unknown_keys_and_before_the_download() {
    let fx = Fx::new();
    let (backend, sink) = fx.backend();
    for key in ["fsr4_lossy_r2", "fsr4_lite_lossy", "unknown", "../x"] {
        let answer = backend
            .call("scaler.warning_text", json!({ "key": key }))
            .unwrap();
        assert_eq!(answer, json!({ "text": null, "source": null }), "{key}");
    }
    assert!(sink.take().is_empty());
    let bad = backend.call("scaler.warning_text", json!({}));
    assert_eq!(code_of(&bad), "invalid_params");
}

#[test]
fn scaler_log_has_a_summary_only_for_helixsr_logs() {
    let fx = Fx::new();
    let (backend, _sink) = fx.scanned();
    let none = backend
        .call(
            "scaler.log",
            json!({ "id": "steam:100", "which": "helix_sr" }),
        )
        .unwrap();
    assert!(none.is_null(), "{none}");
    write(
        fx.steam_root()
            .join("steamapps/common/FsrGame/Game/Binaries/Win64/OptiScaler.log"),
        "an error line\n",
    );
    let opti = backend
        .call(
            "scaler.log",
            json!({ "id": "steam:100", "which": "opti_scaler" }),
        )
        .unwrap();
    assert_eq!(opti["text"], "an error line\n");
    assert!(opti["summary"].is_null(), "{opti}");
}

#[test]
fn steam_cannot_be_closed_mode_changes_plans_errors_and_shutdown() {
    let fx = Fx::new();
    let (backend, _sink) = fx.scanned();
    assert_eq!(
        backend.call("app.info", Value::Null).unwrap()["steam_close_allowed"],
        true
    );
    fx.steam_process();
    let add =
        json!({ "id": "steam:200", "change": { "kind": "add_dll_override", "dll": "winmm.dll" } });
    let retry = json!({
        "id": "steam:200",
        "change": { "kind": "add_dll_override", "dll": "winmm.dll" },
        "task_id": "t",
    });
    // Default: the error says Steam can be closed; the retry flow closes it.
    let error = backend.call("launch.apply", add.clone()).unwrap_err();
    assert_eq!(error.params["can_close"], true);
    let _ = backend.call("launch.close_steam_and_retry", retry.clone());
    assert!(
        fx.actions
            .calls
            .lock()
            .unwrap()
            .contains(&"shutdown".to_owned())
    );
    fx.actions.calls.lock().unwrap().clear();

    backend.with_service(|svc| svc.set_steam_close_allowed(false));
    assert_eq!(
        backend.call("app.info", Value::Null).unwrap()["steam_close_allowed"],
        false
    );
    let error = backend.call("launch.apply", add).unwrap_err();
    assert_eq!(error.code, "steam_must_close");
    assert_eq!(error.params["can_close"], false);
    for (method, params) in [
        ("launch.close_steam_and_retry", retry),
        ("steam.shutdown", json!({ "task_id": "t" })),
    ] {
        let error = backend.call(method, params).unwrap_err();
        assert_eq!(error.code, "unsupported", "{method}");
        assert_eq!(error.params["feature"], "steam_cannot_be_closed");
    }
    assert!(fx.actions.calls.lock().unwrap().is_empty());
    // The plan has no close step and no confirmation for it.
    let plan = backend
        .call(
            "scaler.plan",
            json!({ "id": "steam:200", "backend": "fsr4:exact" }),
        )
        .unwrap();
    let text = plan.to_string();
    assert!(!text.contains("close_steam"), "{text}");
}
