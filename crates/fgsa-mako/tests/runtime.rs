#![allow(clippy::unwrap_used)]

use std::path::Path;

use fgsa_core::procscan::ProcessInfo;
use fgsa_mako::runtime::*;
use serde_json::{Value, json};

fn process(pid: u32, app: Option<&str>, libs: &[&str], ticks: u64) -> ProcessInfo {
    let mut info = ProcessInfo {
        pid,
        start_ticks: ticks,
        libraries: libs.iter().map(|l| format!("/usr/lib/{l}")).collect(),
        ..ProcessInfo::default()
    };
    if let Some(app) = app {
        info.env.insert("SteamAppId".into(), app.into());
    }
    info
}

fn write_state(dir: &Path, name: &str, data: &Value) {
    std::fs::write(dir.join(name), serde_json::to_vec(data).unwrap()).unwrap();
}

fn state(pid: u32, ticks: u64, role: &str, updated: u64) -> Value {
    json!({
        "pid": pid, "process_start_ticks": ticks, "role": role, "phase": "active",
        "updated_unix_ms": updated, "frame_generation_active": true,
        "spatial_scaling": {}, "applied": {"name": "game", "multiplier": 2,
        "frame_generation_enabled": true}, "pending": {}, "error": null
    })
}

fn game_with(applied: Value) -> RunningGame {
    let mut dir_less = RunningGame {
        app_id: Some(1),
        pids: vec![1],
        mako_loaded: true,
        vkbasalt_loaded: false,
        zink: false,
        alsa: false,
        contexts: Vec::new(),
    };
    dir_less.contexts.push(context(applied, json!({}), true));
    dir_less
}

/// Build a context through the public reader (a state file in a temp dir).
fn context(applied: Value, spatial: Value, fg_active: bool) -> RuntimeContext {
    let dir = tempfile::tempdir().unwrap();
    let mut data = state(1, 5, "frame-generation", 1);
    data["applied"] = applied;
    data["spatial_scaling"] = spatial;
    data["frame_generation_active"] = json!(fg_active);
    write_state(dir.path(), "1-a.json", &data);
    let games = detect_running(
        &[process(1, Some("1"), &["libmako-render.so"], 5)],
        dir.path(),
    );
    games[&1].contexts[0].clone()
}

fn live(game: &RunningGame) -> LiveSummary {
    match describe(game) {
        RuntimeSummary::Live(live) => *live,
        other => panic!("not live: {other:?}"),
    }
}

fn active_fg(game: &RunningGame) -> (FgMode, Option<FgModelKind>, bool) {
    match live(game).frame_generation {
        FrameGenerationSummary::Active {
            mode,
            model,
            performance_mode,
            ..
        } => (mode, model, performance_mode),
        other => panic!("not active: {other:?}"),
    }
}

#[test]
fn model_is_shown() {
    let base = json!({"multiplier": 2, "frame_generation_enabled": true,
        "effective_performance_mode": true});
    let with = |model: Option<&str>| {
        let mut applied = base.clone();
        if let Some(model) = model {
            applied["frame_generation_model"] = json!(model);
        }
        active_fg(&game_with(applied))
    };
    let (mode, model, perf) = with(Some("mako-fg"));
    assert_eq!(
        mode,
        FgMode::Fixed {
            multiplier: Some(2)
        }
    );
    assert_eq!((model, perf), (Some(FgModelKind::MakoFg), false));
    assert_eq!(with(Some("lossless-scaling")).1, Some(FgModelKind::Lsfg));
    assert!(with(Some("lossless-scaling")).2);
    // 4.x: no model key, the lighter model is LSFG-only
    let (_, model, perf) = with(None);
    assert_eq!((model, perf), (None, true));
}

#[test]
fn adaptive_modes_flow_headroom_and_ultra() {
    let game = game_with(
        json!({"adaptive": true, "adaptive_target_refresh_rate": true,
        "adaptive_max_multiplier": 4, "flow_scale": 0.8, "effective_flow_scale": 0.65,
        "ultra_performance": true, "gpu_headroom_percent": 10}),
    );
    let FrameGenerationSummary::Active {
        mode,
        flow_scale,
        ultra_performance,
        gpu_headroom_percent,
        ..
    } = live(&game).frame_generation
    else {
        panic!("inactive")
    };
    assert_eq!(
        mode,
        FgMode::AdaptiveRefresh {
            max_multiplier: Some(4)
        }
    );
    assert_eq!(flow_scale, Some(0.65));
    assert!(ultra_performance);
    assert_eq!(gpu_headroom_percent, Some(10));

    let game = game_with(
        json!({"adaptive": true, "target_fps": 90, "adaptive_max_multiplier": 3,
        "flow_scale": 0.5, "gpu_headroom_percent": 0}),
    );
    let FrameGenerationSummary::Active {
        mode,
        flow_scale,
        gpu_headroom_percent,
        ..
    } = live(&game).frame_generation
    else {
        panic!("inactive")
    };
    assert_eq!(
        mode,
        FgMode::Adaptive {
            target_fps: Some(90.0),
            max_multiplier: Some(3)
        }
    );
    assert_eq!((flow_scale, gpu_headroom_percent), (Some(0.5), None));
}

#[test]
fn inactive_reasons_and_scaling() {
    let ctx = context(
        json!({"frame_generation_enabled": false, "scaling_enabled": true}),
        json!({"fallback_reason": "unsupported"}),
        false,
    );
    let game = RunningGame {
        app_id: Some(1),
        pids: vec![1],
        mako_loaded: true,
        vkbasalt_loaded: true,
        zink: true,
        alsa: true,
        contexts: vec![ctx],
    };
    let summary = live(&game);
    assert_eq!(
        summary.frame_generation,
        FrameGenerationSummary::Inactive {
            reason: FgInactiveReason::Disabled
        }
    );
    assert_eq!(
        summary.scaling,
        Some(ScalingSummary::Inactive {
            reason: Some("unsupported".into())
        })
    );
    assert_eq!(
        summary.layers,
        OtherLayers {
            vkbasalt: true,
            zink: true,
            alsa: true
        }
    );

    let ctx = context(json!({"frame_generation_enabled": true}), json!({}), false);
    let game = RunningGame {
        contexts: vec![ctx],
        ..game
    };
    let summary = live(&game);
    assert_eq!(
        summary.frame_generation,
        FrameGenerationSummary::Inactive {
            reason: FgInactiveReason::Inactive
        }
    );
    assert_eq!(summary.scaling, None);

    let ctx = context(
        json!({"scaling_enabled": true, "frame_generation_enabled": true}),
        json!({"active": true, "active_method": "ls1-performance", "effective_factor": 1.5,
            "source_width": 1280, "source_height": 720, "presentation_width": 1920,
            "presentation_height": 1080, "supersampling_active": true}),
        true,
    );
    let game = RunningGame {
        contexts: vec![ctx],
        ..game
    };
    assert_eq!(
        live(&game).scaling,
        Some(ScalingSummary::Active {
            method: Some(ScalingMethod::Ls1Performance),
            factor: Some(1.5),
            source: Some((1280, 720)),
            presentation: Some((1920, 1080)),
            supersampling: true
        })
    );
}

#[test]
fn pending_errors_and_phase() {
    let dir = tempfile::tempdir().unwrap();
    let mut data = state(7, 9, "frame-generation", 5);
    data["phase"] = json!("debouncing");
    data["pending"] = json!({"frame_generation_private": true, "process_restart": true, "spatial_private": false});
    data["error"] = json!("boom");
    write_state(dir.path(), "7-x.json", &data);
    let games = detect_running(
        &[process(7, Some("42"), &["libmako-render.so"], 9)],
        dir.path(),
    );
    let summary = live(&games[&42]);
    assert_eq!(summary.phase, Phase::Debouncing);
    assert_eq!(summary.profile.as_deref(), Some("game"));
    assert_eq!(
        summary.pending,
        vec![
            PendingChange::FrameGenerationPrivate,
            PendingChange::ProcessRestart
        ]
    );
    assert_eq!(summary.error.as_deref(), Some("boom"));
}

#[test]
fn not_loaded_and_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let games = detect_running(&[process(3, Some("70"), &[], 1)], dir.path());
    assert_eq!(describe(&games[&70]), RuntimeSummary::NotLoaded);
    let games = detect_running(
        &[process(3, Some("70"), &["libmako-render.so"], 1)],
        dir.path(),
    );
    assert!(games[&70].mako_loaded);
    assert_eq!(describe(&games[&70]), RuntimeSummary::WaitingForState);
}

#[test]
fn detect_groups_by_app_id_and_flags_layers() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = process(
        10,
        Some("424242"),
        &["libmako-render.so", "libvkbasalt.so"],
        1,
    );
    a.env
        .insert("MESA_LOADER_DRIVER_OVERRIDE".into(), "zink".into());
    a.env.insert("SDL_AUDIODRIVER".into(), "alsa".into());
    let b = process(11, Some("424242"), &[], 2);
    // Zink/ALSA only count once MAKO is loaded.
    let mut c = process(12, Some("99"), &[], 3);
    c.env.insert("SDL_AUDIODRIVER".into(), "alsa".into());
    let no_app = process(13, None, &["libmako-render.so"], 4);
    let zero = process(14, Some("0"), &[], 5);
    let games = detect_running(&[a, b, c, no_app, zero], dir.path());
    assert_eq!(games.keys().copied().collect::<Vec<_>>(), vec![99, 424242]);
    let game = &games[&424242];
    assert_eq!(game.pids, vec![10, 11]);
    assert!(game.mako_loaded && game.vkbasalt_loaded && game.zink && game.alsa);
    assert_eq!(game.app_id, Some(424242));
    assert!(!games[&99].alsa);
}

#[test]
fn stale_state_files_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    write_state(
        dir.path(),
        "5-a.json",
        &state(5, 100, "frame-generation", 1),
    ); // live
    write_state(dir.path(), "5-b.json", &state(5, 99, "frame-generation", 2)); // pid reused
    write_state(dir.path(), "6-a.json", &state(6, 1, "frame-generation", 3)); // no such process
    let mut missing = state(5, 100, "frame-generation", 4);
    missing
        .as_object_mut()
        .unwrap()
        .remove("process_start_ticks");
    write_state(dir.path(), "5-c.json", &missing);
    write_state(
        dir.path(),
        "5-d.json.lock",
        &state(5, 100, "frame-generation", 5),
    );
    write_state(
        dir.path(),
        "notapid-a.json",
        &state(5, 100, "frame-generation", 6),
    );
    let games = detect_running(
        &[process(5, Some("1"), &["libmako-render.so"], 100)],
        dir.path(),
    );
    let contexts = &games[&1].contexts;
    assert_eq!(contexts.len(), 1);
    assert_eq!(contexts[0].updated_ms, 1);
}

#[test]
fn malformed_state_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("5-a.json"), b"{not json").unwrap();
    std::fs::write(dir.path().join("5-b.json"), b"[1,2]").unwrap();
    write_state(
        dir.path(),
        "5-c.json",
        &state(5, 100, "frame-generation", 7),
    );
    let games = detect_running(&[process(5, Some("1"), &[], 100)], dir.path());
    assert_eq!(games[&1].contexts.len(), 1);
    // A missing directory is not an error.
    let games = detect_running(
        &[process(5, Some("1"), &[], 100)],
        Path::new("/nonexistent/fgsa"),
    );
    assert!(games[&1].contexts.is_empty());
}

#[test]
fn frame_generation_context_is_preferred_and_newest_wins() {
    let dir = tempfile::tempdir().unwrap();
    write_state(
        dir.path(),
        "5-a.json",
        &state(5, 100, "frame-generation", 10),
    );
    write_state(
        dir.path(),
        "5-b.json",
        &state(5, 100, "frame-generation", 20),
    );
    write_state(
        dir.path(),
        "5-c.json",
        &state(5, 100, "spatial-scaling", 30),
    );
    let games = detect_running(
        &[process(5, Some("1"), &["libmako-render.so"], 100)],
        dir.path(),
    );
    let game = &games[&1];
    assert_eq!(game.contexts.len(), 3);
    assert_eq!(game.frame_generation().unwrap().updated_ms, 20);
    assert_eq!(game.latest().unwrap().role, ContextRole::SpatialScaling);
}

#[test]
fn by_pid_variant_for_non_steam_games() {
    let dir = tempfile::tempdir().unwrap();
    write_state(
        dir.path(),
        "21-a.json",
        &state(21, 8, "frame-generation", 1),
    );
    write_state(
        dir.path(),
        "22-a.json",
        &state(22, 9, "frame-generation", 1),
    );
    let games = detect_running_by_pid(
        &[
            process(21, None, &["libmako-render.so"], 8),
            process(22, None, &[], 1),
        ],
        dir.path(),
    );
    assert_eq!(games.keys().copied().collect::<Vec<_>>(), vec![21, 22]);
    assert_eq!(games[&21].app_id, None);
    assert_eq!(games[&21].contexts.len(), 1);
    assert!(games[&22].contexts.is_empty(), "ticks differ");
}
