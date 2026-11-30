#![allow(clippy::unwrap_used)]
//! The conversions from the service's error enums and the shape of `RpcError`.

use std::path::PathBuf;

use fgsa_backend::errors::{ErrorCode, RpcError};
use fgsa_launchers::model::LauncherKind;
use fgsa_mako::config::MakoConfigError;
use fgsa_mako::remote_play::RemotePlayError;
use fgsa_mako::settings::SettingError;
use fgsa_service::ServiceError;
use fgsa_service::combo::BackendId;
use fgsa_service::confirm::Confirmation;
use fgsa_service::dto::LauncherGroup;
use fgsa_service::games::GameId;
use fgsa_service::launch_apply::LaunchError;
use fgsa_service::mako_extra::MakoExtraError;
use fgsa_service::mako_ops::MakoError;
use fgsa_service::scaler_ops::{Engine, EngineCode, EngineFailure, LaunchFailure, ScalerError};
use fgsa_steam::client::ClientError;
use serde_json::{Value, json};

fn game(text: &str) -> GameId {
    GameId::parse(text).unwrap()
}

fn known(error: &RpcError) {
    assert!(
        ErrorCode::ALL
            .iter()
            .any(|code| code.as_str() == error.code),
        "{} is not in the code table",
        error.code
    );
    assert_eq!(error.message_key, format!("error.{}", error.code));
    // The code is a key, never a dump of a Debug string.
    assert!(
        error
            .code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '_')
    );
}

#[test]
fn service_errors() {
    let unknown = RpcError::from(ServiceError::UnknownGame(game("steam:9")));
    known(&unknown);
    assert_eq!(unknown.code, "not_found");
    assert_eq!(unknown.params["kind"], "game");
    assert_eq!(unknown.params["id"], "steam:9");

    let folder = RpcError::from(ServiceError::FolderMissing(PathBuf::from("/nope")));
    assert_eq!(folder.code, "folder_missing");
    assert_eq!(folder.params["path"], "/nope");

    let target = RpcError::from(ServiceError::InvalidWriteTarget {
        game: game("steam:1"),
        target: game("heroic:gog:2"),
    });
    assert_eq!(target.code, "invalid_write_target");
    assert_eq!(target.params["target"], "heroic:gog:2");
}

#[test]
fn launch_errors() {
    let must_close = RpcError::from(LaunchError::SteamMustClose);
    known(&must_close);
    assert_eq!(must_close.code, "steam_must_close");
    assert_eq!(must_close.params["can_close"], true);
    let mut refused = must_close.clone();
    refused.set_can_close(false);
    assert_eq!(refused.params["can_close"], false);
    let unsupported = RpcError::from(LaunchError::SteamCloseUnsupported);
    known(&unsupported);
    assert_eq!(unsupported.code, "unsupported");
    assert_eq!(unsupported.params["feature"], "steam_cannot_be_closed");

    let launcher = RpcError::from(LaunchError::LauncherMustClose {
        launcher: LauncherKind::Heroic,
    });
    assert_eq!(launcher.code, "launcher_must_close");
    assert_eq!(launcher.params["launcher"], "heroic");
    let lutris = RpcError::from(LaunchError::LauncherMustClose {
        launcher: LauncherKind::Lutris,
    });
    assert_eq!(lutris.params["launcher"], "lutris");

    let conflict = RpcError::from(LaunchError::DllConflict {
        dll: "winmm".into(),
    });
    assert_eq!(conflict.code, "dll_conflict");
    assert_eq!(conflict.params["dll"], "winmm");

    for (error, code) in [
        (LaunchError::NoWriteTarget, "no_write_target"),
        (LaunchError::SteamNotFound, "steam_not_found"),
        (LaunchError::SteamDidNotClose, "steam_did_not_close"),
        (LaunchError::MakoLauncherMissing, "mako_launcher_missing"),
        (
            LaunchError::UnknownTarget(game("steam:3")),
            "invalid_params",
        ),
        (
            LaunchError::Client(ClientError::SteamMustClose),
            "steam_must_close",
        ),
    ] {
        let converted = RpcError::from(error);
        known(&converted);
        assert_eq!(converted.code, code);
    }
}

#[test]
fn mako_errors() {
    let missing = RpcError::from(MakoError::LauncherMissing {
        path: PathBuf::from("/home/u/.local/bin/mako-launch"),
    });
    known(&missing);
    assert_eq!(missing.code, "mako_launcher_missing");
    assert_eq!(missing.params["path"], "/home/u/.local/bin/mako-launch");

    let profile = RpcError::from(MakoError::NoGameProfile(game("steam:5")));
    assert_eq!(profile.code, "no_game_profile");
    assert_eq!(profile.params["game"], "steam:5");

    let managed = RpcError::from(MakoError::AlreadyManaged(game("steam:5")));
    assert_eq!(managed.code, "already_managed");

    let range = RpcError::from(MakoError::Settings(SettingError::OutOfRange {
        id: "multiplier".into(),
        min: 1.0,
        max: 4.0,
    }));
    known(&range);
    assert_eq!(range.code, "setting_rejected");
    assert_eq!(range.params["reason"], "out_of_range");
    assert_eq!(range.params["field"], "multiplier");
    assert_eq!(range.params["max"], 4.0);

    let config = RpcError::from(MakoError::Config(MakoConfigError::NoSuchProfile(
        "game".into(),
    )));
    assert_eq!(config.code, "mako_config_invalid");
    assert_eq!(config.params["reason"], "no_such_profile");
    assert!(config.detail.is_some(), "the log gets the original text");

    let nested = RpcError::from(MakoError::Launch(LaunchError::SteamMustClose));
    assert_eq!(nested.code, "steam_must_close");
}

#[test]
fn scaler_errors() {
    let confirm = RpcError::from(ScalerError::NeedsConfirmation {
        next: Confirmation::CloseSteam,
    });
    known(&confirm);
    assert_eq!(confirm.code, "needs_confirmation");
    assert_eq!(confirm.params["next"], json!({ "kind": "close_steam" }));

    let running = RpcError::from(ScalerError::GameRunning {
        game: game("steam:200"),
    });
    assert_eq!(running.code, "game_running");
    assert_eq!(running.params["game"], "steam:200");

    let launch = RpcError::from(ScalerError::Launch {
        error: LaunchFailure::LauncherMustClose {
            launcher: LauncherGroup::Lutris,
        },
    });
    assert_eq!(launch.code, "launcher_must_close");
    assert_eq!(launch.params["launcher"], "lutris");

    let engine = RpcError::from(ScalerError::Engine {
        error: EngineFailure {
            engine: Engine::Scaler,
            code: EngineCode::FilesMissing,
            paths: vec![PathBuf::from("/game/a.dll")],
            detail: "missing".into(),
        },
    });
    assert_eq!(engine.code, "engine_failed");
    assert_eq!(engine.params["engine"], "scaler");
    assert_eq!(engine.params["code"], "files_missing");
    assert_eq!(engine.params["paths"], json!(["/game/a.dll"]));
    assert_eq!(engine.detail.as_deref(), Some("missing"));

    let rolled = RpcError::from(ScalerError::RolledBack {
        cause: Box::new(ScalerError::NotInstalled),
        restored: true,
    });
    assert_eq!(rolled.code, "rolled_back");
    assert_eq!(rolled.params["restored"], true);
    assert_eq!(rolled.params["cause"]["code"], "not_installed");

    let not_upscaler = RpcError::from(ScalerError::NotAnUpscaler {
        backend: BackendId::parse("fsr3").unwrap(),
    });
    assert_eq!(not_upscaler.code, "not_an_upscaler");
    assert_eq!(not_upscaler.params["backend"], "fsr3");

    let value = RpcError::from(ScalerError::InvalidValue {
        field: "size".into(),
    });
    assert_eq!(value.code, "invalid_params");
    assert_eq!(value.params["field"], "size");
}

#[test]
fn mako_extra_errors() {
    let play = RpcError::from(MakoExtraError::RemotePlay(RemotePlayError::StreamRunning {
        pids: vec![11, 12],
    }));
    known(&play);
    assert_eq!(play.code, "remote_play_failed");
    assert_eq!(play.params["reason"], "stream_running");
    assert_eq!(play.params["pids"], json!([11, 12]));

    let lossless = RpcError::from(MakoExtraError::LosslessScalingNotFound);
    assert_eq!(lossless.code, "lossless_scaling_not_found");

    let app = RpcError::from(MakoExtraError::UnknownFlatpakApp("org.x.Y".into()));
    assert_eq!(app.code, "not_found");
    assert_eq!(app.params["kind"], "flatpak_app");

    let bundle = RpcError::from(MakoExtraError::NoMatchingFlatpakBundle {
        installed: "5.0.0".into(),
        pinned: "5.1.0".into(),
    });
    assert_eq!(bundle.params["pinned"], "5.1.0");
}

#[test]
fn the_wire_form_is_stable() {
    let error = RpcError::new(ErrorCode::Busy)
        .with("running", "mako.install")
        .detail("log text");
    let value = serde_json::to_value(&error).unwrap();
    assert_eq!(
        value,
        json!({
            "code": "busy",
            "params": { "running": "mako.install" },
            "message_key": "error.busy",
            "detail": "log text",
        })
    );
    let back: RpcError = serde_json::from_value(value).unwrap();
    assert_eq!(back, error);
    // No detail: the key is absent, not null.
    let plain = serde_json::to_value(RpcError::new(ErrorCode::Internal)).unwrap();
    assert!(plain.get("detail").is_none());
    assert_eq!(plain["params"], Value::Object(Default::default()));
}

#[test]
fn jsonrpc_numbers() {
    assert_eq!(RpcError::method_not_found("x").jsonrpc_code(), -32601);
    assert_eq!(RpcError::invalid_params(None, "x").jsonrpc_code(), -32602);
    assert_eq!(RpcError::internal("x").jsonrpc_code(), -32603);
    assert_eq!(RpcError::busy("x").jsonrpc_code(), -32000);
}

#[test]
fn frame_generation_errors() {
    use fgsa_service::TargetChangeError;
    use fgsa_service::scaler_ops::{HxFgBlock, HxFgConfigError};
    let missing = RpcError::from(ScalerError::FrameGenerationUnavailable {
        block: HxFgBlock::FilesMissing,
    });
    known(&missing);
    assert_eq!(missing.code, "frame_generation_files_missing");
    assert!(missing.params.is_empty());
    let blocked = RpcError::from(ScalerError::FrameGenerationUnavailable {
        block: HxFgBlock::NoDlssFrameGen,
    });
    known(&blocked);
    assert_eq!(blocked.code, "frame_generation_unavailable");
    assert_eq!(blocked.params["block"], "no_dlss_frame_gen");
    for (error, code, value, min, max) in [
        (
            HxFgConfigError::Multiplier { value: 9 },
            "frame_generation_multiplier_invalid",
            9,
            2,
            6,
        ),
        (
            HxFgConfigError::TargetFps { value: 700 },
            "frame_generation_target_fps_invalid",
            700,
            10,
            600,
        ),
        (
            HxFgConfigError::MaxGeneratedFrames { value: 0 },
            "frame_generation_cap_invalid",
            0,
            1,
            5,
        ),
    ] {
        let rpc = RpcError::from(ScalerError::FrameGenConfigInvalid { error });
        known(&rpc);
        assert_eq!(rpc.code, code);
        assert_eq!(
            (&rpc.params["value"], &rpc.params["min"], &rpc.params["max"]),
            (&json!(value), &json!(min), &json!(max))
        );
    }
    // The write-target change is the service's or the launch layer's error as they are.
    let refused = RpcError::from(TargetChangeError::Launch(LaunchError::SteamMustClose));
    assert_eq!(refused.code, "steam_must_close");
    let unknown = RpcError::from(TargetChangeError::Service(ServiceError::UnknownGame(game(
        "steam:9",
    ))));
    assert_eq!(unknown.code, "not_found");
}
