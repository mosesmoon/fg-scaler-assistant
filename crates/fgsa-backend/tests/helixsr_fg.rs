#![allow(clippy::unwrap_used, clippy::result_large_err)]
//! HelixSR 3.4's frame generation through the dispatcher: the read, the switch with its warning,
//! the settings with their typed validation errors, `files_missing`, MAKO beside it, and the
//! service gaps that surface in the methods (`games.change_write_target`, the scan's MAKO sync).
//! Runs HelixSR's stand-in installer, so it returns early without `python3`.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use common::{Fx, code_of};
use fgsa_backend::{Backend, ErrorCode, MemorySink};
use fgsa_core::hostenv::HostEnv;
use fgsa_testkit::helixsr::{HelixNgx, make_helixsr_ngx};
use fgsa_testkit::write;
use serde_json::{Value, json};

const GAME: &str = "steam:200";
const FG_DLL: &str = "OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll";

fn hx34() -> HelixNgx {
    HelixNgx {
        version: "3.4.1".into(),
        scaler: "2.3.1".into(),
        hlx_builder: false,
        custom: true,
        frame_gen: true,
        ..HelixNgx::default()
    }
}

struct World {
    fx: Fx,
    backend: Backend,
    bin: PathBuf,
}

/// HelixSR 3.4 as the folder in use and HelixSR Scaler installed in the DLSS game, which has
/// Streamline's frame generation.
fn world() -> Option<World> {
    let python = HostEnv::detect().which("python3")?;
    let fx = Fx::new();
    let bin = fx
        .env
        .home
        .join(".local/share/Steam/steamapps/common/DlssGame/bin");
    write(bin.join("sl.dlss_g.dll"), b"MZ Streamline DLSS-G");
    let release = make_helixsr_ngx(&fx.dir.join("hx/HelixSR-3.4.1"), &hx34());
    let mut service = fx.service();
    let mut backends = fx.offline_backends();
    backends.python = Some(python.display().to_string());
    service.set_scaler_backends(backends);
    let backend = Backend::new(service, Arc::new(MemorySink::new()));
    backend
        .call("helixsr.set_folder", json!({ "path": release }))
        .unwrap();
    backend
        .call("games.scan", json!({ "task_id": "setup" }))
        .unwrap();
    let plan = backend
        .call(
            "scaler.plan",
            json!({ "id": GAME, "backend": "helixsr:scaler" }),
        )
        .unwrap();
    backend
        .call(
            "scaler.apply",
            json!({
                "id": GAME, "backend": "helixsr:scaler",
                "confirmations": plan["confirmations"], "task_id": "install",
            }),
        )
        .unwrap();
    // The stand-in installer's record names HelixSR Desktop; see the service tests.
    let record = bin.join("HelixSR-Scaler.files");
    let text = fs::read_to_string(&record).unwrap();
    fs::write(
        &record,
        text.replace(
            "installed by HelixSR Desktop",
            "installed by FG-Scaler Assistant",
        ),
    )
    .unwrap();
    backend
        .call("games.scan", json!({ "task_id": "again" }))
        .unwrap();
    Some(World { fx, backend, bin })
}

fn config(multiplier: Value, target: Value, cap: u32) -> Value {
    json!({
        "multiplier": multiplier, "dynamic": true, "target_fps": target,
        "max_generated_frames": cap, "scene_change": false,
        "latency_pacing": true, "pause_in_menu": true,
    })
}

#[test]
fn the_view_the_switch_and_the_settings() {
    let Some(w) = world() else { return };
    let view = w
        .backend
        .call("scaler.hx_frame_generation", json!({ "id": GAME }))
        .unwrap();
    assert_eq!(view["kind"], "custom");
    assert_eq!(view["state"], "off");
    assert_eq!(view["block"], Value::Null);
    assert_eq!(view["max_multiplier"], 6);
    assert_eq!(view["dynamic_supported"], true);
    assert_eq!(view["unverified"], true);
    assert_eq!(view["config"]["multiplier"], Value::Null);
    assert_eq!(view["config"]["max_generated_frames"], 5);
    assert_eq!(view["known_issue_keys"].as_array().unwrap().len(), 6);
    let settings = view["settings"].as_array().unwrap();
    let setting = |id: &str| settings.iter().find(|s| s["id"] == id).unwrap();
    assert_eq!(
        setting("DLSSG.OverrideInterpolationCount")["verified"],
        false
    );
    assert_eq!(setting("DlssFrameGeneration.SceneChange")["verified"], true);
    assert_eq!(setting("DLSSG.OverrideInterpolationCount")["kind"], "range");

    // The info and the options carry the kind, the state and the unverified flag.
    let info = w
        .backend
        .call("scaler.info", json!({ "id": GAME }))
        .unwrap();
    assert_eq!(info["frame_generation"]["kind"], "custom");
    assert_eq!(info["unverified"], true);

    // On: no MAKO yet, so no warning (the answer is null).
    let answer = w
        .backend
        .call(
            "scaler.hx_set_frame_generation",
            json!({ "id": GAME, "on": true }),
        )
        .unwrap();
    assert_eq!(answer, Value::Null);
    let ini = fs::read_to_string(w.bin.join("OptiScaler.ini")).unwrap();
    assert!(ini.contains("FGInput=nvngxfg") && ini.contains("FGNvngxReplacement=HelixSR-FG"));

    // The settings come back as written.
    let after = w
        .backend
        .call(
            "scaler.hx_set_frame_generation_config",
            json!({ "id": GAME, "config": config(json!(4), json!(120), 3) }),
        )
        .unwrap();
    assert_eq!(after["state"], "on");
    assert_eq!(after["config"]["multiplier"], 4);
    assert_eq!(after["config"]["target_fps"], 120);
    assert_eq!(after["config"]["max_generated_frames"], 3);
    assert_eq!(after["config"]["scene_change"], false);
    assert!(
        fs::read_to_string(w.bin.join("OptiScaler.ini"))
            .unwrap()
            .contains("OverrideInterpolationCount=3")
    );
}

#[test]
fn validation_errors_have_codes_and_nothing_is_written() {
    let Some(w) = world() else { return };
    let before = fs::read_to_string(w.bin.join("OptiScaler.ini")).unwrap();
    for (config, code, value) in [
        (
            config(json!(7), Value::Null, 5),
            "frame_generation_multiplier_invalid",
            7,
        ),
        (
            config(json!(4), json!(5), 5),
            "frame_generation_target_fps_invalid",
            5,
        ),
        (
            config(json!(4), json!(601), 5),
            "frame_generation_target_fps_invalid",
            601,
        ),
        (
            config(json!(4), Value::Null, 6),
            "frame_generation_cap_invalid",
            6,
        ),
    ] {
        let error = w
            .backend
            .call(
                "scaler.hx_set_frame_generation_config",
                json!({ "id": GAME, "config": config }),
            )
            .unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.params["value"], value);
        assert!(error.params["min"].is_number() && error.params["max"].is_number());
        assert_eq!(error.message_key, format!("error.{code}"));
    }
    assert_eq!(
        fs::read_to_string(w.bin.join("OptiScaler.ini")).unwrap(),
        before
    );
    // A value that does not fit the type is refused as a parameter.
    let error = w
        .backend
        .call(
            "scaler.hx_set_frame_generation_config",
            json!({ "id": GAME, "config": config(json!(300), Value::Null, 5) }),
        )
        .unwrap_err();
    assert!(error.is(ErrorCode::InvalidParams));
}

#[test]
fn missing_files_and_a_game_without_frame_generation_have_their_own_codes() {
    let Some(w) = world() else { return };
    fs::remove_file(w.bin.join(FG_DLL)).unwrap();
    let view = w
        .backend
        .call("scaler.hx_frame_generation", json!({ "id": GAME }))
        .unwrap();
    assert_eq!(view["block"], "files_missing");
    for call in [
        (
            "scaler.hx_set_frame_generation",
            json!({ "id": GAME, "on": true }),
        ),
        (
            "scaler.hx_set_frame_generation_config",
            json!({ "id": GAME, "config": config(json!(2), Value::Null, 5) }),
        ),
    ] {
        let result = w.backend.call(call.0, call.1);
        assert_eq!(code_of(&result), "frame_generation_files_missing");
    }
    // Another block: the game has no DLSS Frame Generation.
    fs::write(w.bin.join(FG_DLL), b"MZ HelixSR-FG stand-in").unwrap();
    fs::remove_file(w.bin.join("sl.dlss_g.dll")).unwrap();
    w.backend
        .call("games.scan", json!({ "task_id": "again" }))
        .unwrap();
    let error = w
        .backend
        .call(
            "scaler.hx_set_frame_generation",
            json!({ "id": GAME, "on": true }),
        )
        .unwrap_err();
    assert_eq!(error.code, "frame_generation_unavailable");
    assert_eq!(error.params["block"], "no_dlss_frame_gen");
}

#[test]
fn mako_beside_helixsr_frame_generation_is_a_warning_not_an_error() {
    let Some(w) = world() else { return };
    // MAKO installed.
    let launcher = w.fx.env.home.join(".local/bin/mako-launch");
    write(&launcher, "#!/bin/sh\n");
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
    write(
        w.fx.env.home.join(".config/mako-render/conf.toml"),
        "version = 2\n\n[global]\nallow_fp16 = true\n\n[[profile]]\nname = \"mako\"\nmultiplier = 2\n",
    );
    // HelixSR's frame generation first, then MAKO: `mako.enable` carries the warning.
    w.backend
        .call(
            "scaler.hx_set_frame_generation",
            json!({ "id": GAME, "on": true }),
        )
        .unwrap();
    let enabled = w
        .backend
        .call("mako.enable", json!({ "id": GAME }))
        .unwrap();
    assert_eq!(enabled["combo_warning"], "two_frame_generators");
    // MAKO is on: switching HelixSR's frame generation on again says so too, after an off.
    w.backend
        .call(
            "scaler.hx_set_frame_generation",
            json!({ "id": GAME, "on": false }),
        )
        .unwrap();
    let answer = w
        .backend
        .call(
            "scaler.hx_set_frame_generation",
            json!({ "id": GAME, "on": true }),
        )
        .unwrap();
    assert_eq!(answer, "two_frame_generators");
    let options = w
        .backend
        .call("scaler.options", json!({ "id": GAME }))
        .unwrap();
    let scaler = options
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["id"] == "helixsr:scaler")
        .unwrap();
    assert_eq!(scaler["combo_warning"], "two_frame_generators");
    assert_eq!(scaler["verified"], false);
    let view = w
        .backend
        .call("scaler.hx_frame_generation", json!({ "id": GAME }))
        .unwrap();
    assert_eq!(view["state"], "on");
    assert_eq!(view["combo_warning"], "two_frame_generators");
}

#[test]
fn the_gaps_of_the_service_show_in_the_methods() {
    let fx = Fx::new();
    let (backend, _sink) = fx.backend();
    // The manifest, the compatibility data and MAKO's component are there at once.
    let scan = backend
        .call("games.scan", json!({ "task_id": "scan" }))
        .unwrap();
    assert_eq!(scan["mako_sync"], json!([]));
    let status = backend.call("mako.status", json!({})).unwrap();
    assert_ne!(status["update"]["kind"], "not_checked");
    let manifest = backend
        .call("components.manifest_status", json!({}))
        .unwrap();
    assert_eq!(manifest["manifest"], "bundled");
    // `games.change_write_target`: a game and a source of it.
    let result = backend.call(
        "games.change_write_target",
        json!({ "id": "steam:999", "target": "steam:999" }),
    );
    assert_eq!(code_of(&result), "not_found");
    let result = backend.call(
        "games.change_write_target",
        json!({ "id": GAME, "target": "heroic:epic:Nope" }),
    );
    assert_eq!(code_of(&result), "invalid_write_target");
    let change = backend
        .call(
            "games.change_write_target",
            json!({ "id": GAME, "target": GAME }),
        )
        .unwrap();
    assert_eq!(change["game"], GAME);
    assert_eq!(change["old"], GAME);
    assert_eq!(change["new"], GAME);
    assert_eq!(change["migration"]["mako_wrapper"], false);
    // The poll takes one snapshot for both answers.
    let poll = backend.call("runtime.poll", json!({})).unwrap();
    assert_eq!(poll["stale"], false);
    assert!(poll["mako"].is_array() && poll["upscaler"].is_array());
}
