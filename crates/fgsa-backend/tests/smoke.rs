#![allow(clippy::unwrap_used)]
//! Every method of the table is callable with the parameter shape it documents: no sample is
//! refused as `invalid_params`, nothing comes back `internal` (which is what a result that does
//! not serialise would be), and every task ends with `task_finished`.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::Fx;
use fgsa_backend::methods::table;
use fgsa_backend::{ErrorCode, Event};
use serde_json::{Value, json};

const GAME: &str = "steam:200";

/// One valid parameter object per method.
fn samples(out_dir: &str) -> BTreeMap<&'static str, Value> {
    let change = json!({ "kind": "remove_dll_override", "dll": "winmm.dll" });
    let confirmed = json!({ "id": GAME, "confirmations": [], "task_id": "smoke" });
    let game = json!({ "id": GAME });
    let task = json!({ "task_id": "smoke" });
    let none = json!({});
    BTreeMap::from([
        ("app.info", none.clone()),
        ("app.migration", none.clone()),
        ("app.gpu", none.clone()),
        ("games.scan", task.clone()),
        ("games.summary", none.clone()),
        (
            "games.list",
            json!({ "filter": { "status": "all", "launchers": ["steam"], "query": "" } }),
        ),
        ("games.counts", none.clone()),
        ("games.get", game.clone()),
        ("games.details", game.clone()),
        (
            "games.set_write_target",
            json!({ "id": GAME, "target": null }),
        ),
        (
            "games.change_write_target",
            json!({ "id": GAME, "target": GAME }),
        ),
        (
            "games.set_manual_folder",
            json!({ "id": GAME, "folder": null }),
        ),
        ("settings.get", none.clone()),
        (
            "settings.set",
            json!({ "overlay": true, "theme": "auto", "language": "" }),
        ),
        ("launch.start", game.clone()),
        ("launch.launchers", none.clone()),
        ("launch.view", game.clone()),
        ("launch.check_writable", game.clone()),
        (
            "launch.apply",
            json!({ "id": GAME, "change": { "kind": "remove_mako_wrapper" } }),
        ),
        (
            "launch.close_steam_and_retry",
            json!({ "id": GAME, "change": change, "task_id": "smoke" }),
        ),
        ("launch.migrate_target", json!({ "id": GAME, "old": GAME })),
        ("launch.fix_command", game.clone()),
        ("steam.shutdown", task.clone()),
        ("steam.start", none.clone()),
        ("mako.status", none.clone()),
        ("mako.install", task.clone()),
        (
            "mako.uninstall",
            json!({ "purge_configuration": false, "task_id": "smoke" }),
        ),
        ("mako.fg_shaders", none.clone()),
        ("mako.prepare_fg_shaders", none.clone()),
        ("mako.enable", game.clone()),
        (
            "mako.disable",
            json!({ "id": GAME, "remove_profile": false }),
        ),
        ("mako.import", game.clone()),
        ("mako.sync", none.clone()),
        ("mako.settings", json!({ "id": GAME, "power_set": "base" })),
        (
            "mako.apply_settings",
            json!({ "id": GAME, "power_set": "base", "values": { "multiplier": 2 } }),
        ),
        ("mako.reset_settings", game.clone()),
        ("mako.runtime", none.clone()),
        ("mako.shaders", game.clone()),
        ("mako.set_shaders", json!({ "id": GAME, "enabled": [] })),
        (
            "mako.set_shader_params",
            json!({ "id": GAME, "changes": { "makoShader_x_y_0": 1.5, "other": null } }),
        ),
        ("flatpak.status", none.clone()),
        (
            "flatpak.setup",
            json!({ "app_id": "com.valvesoftware.Steam", "task_id": "smoke" }),
        ),
        (
            "flatpak.undo",
            json!({ "app_id": "com.valvesoftware.Steam" }),
        ),
        ("remote_play.status", none.clone()),
        ("remote_play.enable", none.clone()),
        ("remote_play.reapply", none.clone()),
        ("remote_play.disable", none.clone()),
        ("recording.get", game.clone()),
        ("recording.set", json!({ "id": GAME, "mode": null })),
        (
            "diagnostics.run",
            json!({ "out_dir": out_dir, "task_id": "smoke" }),
        ),
        ("lossless.status", none.clone()),
        ("lossless.configure", none.clone()),
        ("scaler.warning_text", json!({ "key": "fsr4_lossy_r2" })),
        ("scaler.options", game.clone()),
        ("scaler.plan", json!({ "id": GAME, "backend": "fsr3" })),
        (
            "scaler.apply",
            json!({ "id": GAME, "backend": "fsr3", "confirmations": [], "task_id": "smoke" }),
        ),
        (
            "scaler.uninstall",
            json!({ "id": GAME, "remove_settings": false, "confirmations": [], "task_id": "smoke" }),
        ),
        ("scaler.repair", confirmed.clone()),
        ("scaler.update", confirmed.clone()),
        (
            "scaler.update_all",
            json!({ "confirmations": [], "task_id": "smoke" }),
        ),
        ("scaler.opti_names", game.clone()),
        (
            "scaler.set_opti_name",
            json!({ "id": GAME, "name": null, "confirmations": [], "task_id": "smoke" }),
        ),
        (
            "scaler.hx_set_upscaler",
            json!({ "id": GAME, "value": "fsr4" }),
        ),
        ("scaler.hx_frame_generation", game.clone()),
        (
            "scaler.hx_set_frame_generation",
            json!({ "id": GAME, "on": true }),
        ),
        (
            "scaler.hx_set_frame_generation_config",
            json!({ "id": GAME, "config": {
                "multiplier": 4, "dynamic": false, "target_fps": null,
                "max_generated_frames": 5, "scene_change": true,
                "latency_pacing": true, "pause_in_menu": false } }),
        ),
        ("scaler.hx_settings", game.clone()),
        (
            "scaler.hx_set_settings",
            json!({ "id": GAME, "values": { "HelixSR.Quality": null } }),
        ),
        ("scaler.anr_model_size", game.clone()),
        (
            "scaler.set_anr_model_size",
            json!({ "id": GAME, "size": "auto" }),
        ),
        ("scaler.log", json!({ "id": GAME, "which": "opti_scaler" })),
        ("scaler.info", game.clone()),
        ("scaler.runtime", none.clone()),
        ("components.status", none.clone()),
        (
            "components.download",
            json!({ "keys": [], "task_id": "smoke" }),
        ),
        ("components.remove", json!({ "keys": [] })),
        ("components.prune", none.clone()),
        ("components.refresh_manifests", task.clone()),
        ("components.manifest_status", none.clone()),
        (
            "components.decide_unverified",
            json!({ "key": "amd-lite", "sha256": "00", "accept": false }),
        ),
        ("helixsr.status", none.clone()),
        (
            "helixsr.set_folder",
            json!({ "path": "/nonexistent/helixsr" }),
        ),
        (
            "helixsr.build",
            json!({ "request": { "version": null, "preset_k": false, "vulkan": false }, "confirmations": [], "task_id": "smoke" }),
        ),
        ("tools.takeover", game.clone()),
        ("tools.leftovers", game.clone()),
        ("tools.remove_leftovers", json!({ "id": GAME, "paths": [] })),
        ("runtime.poll", none),
    ])
}

#[test]
fn every_method_has_a_sample_and_the_samples_are_all_methods() {
    let samples = samples("/tmp");
    let table_names: BTreeSet<&str> = table().iter().map(|spec| spec.name).collect();
    let sample_names: BTreeSet<&str> = samples.keys().copied().collect();
    assert_eq!(table_names, sample_names);
}

#[test]
fn every_method_is_callable_with_its_documented_params() {
    let fx = Fx::new();
    let (backend, sink) = fx.scanned();
    let out = fx.dir.join("diagnostics");
    let samples = samples(&out.display().to_string());
    let mut ok = 0;
    let progress_keys = fgsa_backend::keys::progress_keys();
    let log_keys = fgsa_backend::keys::log_keys();
    for spec in table() {
        let params = samples[spec.name].clone();
        sink.take();
        let result = backend.call(spec.name, params);
        let events = sink.take();
        for event in &events {
            match event {
                Event::Progress { text_key, .. } => {
                    assert!(
                        progress_keys.contains(text_key),
                        "{}: {text_key}",
                        spec.name
                    );
                }
                Event::Log { key, .. } => {
                    assert!(log_keys.contains(key), "{}: {key}", spec.name);
                }
                _ => {}
            }
        }
        match &result {
            Ok(_) => ok += 1,
            Err(error) => {
                for refused in [
                    ErrorCode::InvalidParams,
                    ErrorCode::MethodNotFound,
                    ErrorCode::Internal,
                    ErrorCode::Busy,
                ] {
                    assert!(
                        !error.is(refused),
                        "{} answered {} for its own sample: {error}",
                        spec.name,
                        refused.as_str()
                    );
                }
                assert_eq!(error.message_key, format!("error.{}", error.code));
            }
        }
        if spec.long_running {
            assert!(
                events.iter().any(|event| matches!(
                    event,
                    Event::TaskFinished { task_id, ok: finished }
                        if task_id == "smoke" && *finished == result.is_ok()
                )),
                "{} did not end with task_finished: {events:?}",
                spec.name
            );
            assert!(
                matches!(events.first(), Some(Event::Progress { stage, .. }) if stage == "start"),
                "{} did not start with progress",
                spec.name
            );
        }
        if !spec.mutates {
            assert!(
                events.is_empty(),
                "{} is a read but emitted {events:?}",
                spec.name
            );
        }
    }
    // The fixture is a real machine in miniature: most reads answer.
    assert!(ok > 30, "only {ok} methods answered");
}

#[test]
fn every_read_result_is_json_of_the_declared_kind() {
    let fx = Fx::new();
    let (backend, _sink) = fx.scanned();
    for (method, shape) in [
        ("games.list", "array"),
        ("games.counts", "object"),
        ("games.get", "object"),
        ("settings.get", "object"),
        ("scaler.options", "array"),
        ("scaler.info", "object"),
        ("components.status", "array"),
        ("runtime.poll", "object"),
        ("mako.status", "object"),
        ("helixsr.status", "object"),
    ] {
        let params = samples("/tmp")[method].clone();
        let value = backend.call(method, params).unwrap();
        match shape {
            "array" => assert!(value.is_array(), "{method}: {value}"),
            _ => assert!(value.is_object(), "{method}: {value}"),
        }
    }
}
