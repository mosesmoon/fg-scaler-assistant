//! The one error type of the RPC layer.
//!
//! Every failure a method can produce is an [`RpcError`]: a stable `code` string (the
//! [`ErrorCode`] table), typed `params` (paths, the launcher, the next confirmation, ...), the
//! i18n key the UI shows (`message_key`) and an optional `detail` for the log drawer only (an OS
//! error text or a `Debug`-free `Display` of the original error; never shown as a sentence and
//! never used to decide anything).
//!
//! The conversions from the service's error enums are written as exhaustive `match`es without
//! wildcard arms: a new variant in the service stops this crate from compiling until it is
//! given a code.

use fgsa_core::hostenv::HostError;
use fgsa_launchers::model::LauncherKind;
use fgsa_mako::config::MakoConfigError;
use fgsa_mako::diagnostics::DiagnosticsError;
use fgsa_mako::flatpak::FlatpakError;
use fgsa_mako::install::MakoInstallError;
use fgsa_mako::remote_play::RemotePlayError;
use fgsa_mako::settings::SettingError;
use fgsa_mako::shader_params::ParamError;
use fgsa_mako::shaders::ShaderError;
use fgsa_mako::update::UpdateError;
use fgsa_service::ServiceError;
use fgsa_service::dto::LauncherGroup;
use fgsa_service::launch_apply::LaunchError;
use fgsa_service::mako_extra::MakoExtraError;
use fgsa_service::mako_ops::{MakoDeckyPlugin, MakoError, MakoPolicy};
use fgsa_service::scaler_ops::{HxFgBlock, HxFgConfigError, LaunchFailure, ScalerError};
use fgsa_steam::client::ClientError;
use fgsa_updater::store::StoreError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

macro_rules! error_codes {
    ($( $variant:ident => $code:literal, $ts:literal; )*) => {
        /// The stable error codes. The wire form is the snake_case string of
        /// [`ErrorCode::as_str`]; clients may meet codes of newer builds.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum ErrorCode {
            $(
                #[doc = concat!("`", $code, "`: params `", $ts, "`.")]
                $variant,
            )*
        }

        impl ErrorCode {
            /// Every code, in declaration order.
            pub const ALL: &'static [ErrorCode] = &[$(ErrorCode::$variant),*];

            /// The wire string.
            pub fn as_str(self) -> &'static str {
                match self { $(ErrorCode::$variant => $code),* }
            }

            /// The TypeScript type of this code's `params`.
            pub fn params_ts(self) -> &'static str {
                match self { $(ErrorCode::$variant => $ts),* }
            }
        }
    };
}

error_codes! {
    InvalidParams => "invalid_params", "{ field?: string }";
    MethodNotFound => "method_not_found", "{ method: string }";
    Internal => "internal", "Record<string, never>";
    Busy => "busy", "{ running: string }";
    NotFound => "not_found", "{ kind: string; id: string }";
    GameRunning => "game_running", "{ game: string }";
    GameUnavailable => "game_unavailable", "{ game: string }";
    NoWriteTarget => "no_write_target", "Record<string, never>";
    InvalidWriteTarget => "invalid_write_target", "{ game: string; target: string }";
    FolderMissing => "folder_missing", "{ path: string }";
    StateError => "state_error", "Record<string, never>";
    SteamNotFound => "steam_not_found", "Record<string, never>";
    SteamMustClose => "steam_must_close", "{ can_close?: boolean }";
    SteamDidNotClose => "steam_did_not_close", "Record<string, never>";
    LauncherMustClose => "launcher_must_close", "{ launcher: LauncherGroup }";
    DllConflict => "dll_conflict", "{ dll: string }";
    LaunchWriteFailed => "launch_write_failed", "{ target: string }";
    NeedsConfirmation => "needs_confirmation", "{ next: Confirmation }";
    NeedsDownload => "needs_download", "{ components: Array<ComponentNeed> }";
    NeedsHelixsr => "needs_helixsr", "Record<string, never>";
    NeedsHelixsrBuild => "needs_helixsr_build", "Record<string, never>";
    Unavailable => "unavailable", "{ reason: BackendBlock }";
    NotAnUpscaler => "not_an_upscaler", "{ backend: BackendId }";
    NotInstalled => "not_installed", "Record<string, never>";
    NothingToTakeOver => "nothing_to_take_over", "Record<string, never>";
    EngineFailed => "engine_failed", "{ engine: Engine; code: EngineCode; paths: Array<string> }";
    DownloadFailed => "download_failed", "{ component?: string }";
    RolledBack => "rolled_back", "{ cause: RpcError; restored: boolean }";
    HostError => "host_error", "{ reason: string }";
    MakoLauncherMissing => "mako_launcher_missing", "{ path?: string }";
    MakoConfigMissing => "mako_config_missing", "{ path: string }";
    MakoConfigInvalid => "mako_config_invalid", "{ reason: string; path?: string; profile?: string; key?: string }";
    NoGameProfile => "no_game_profile", "{ game: string }";
    NoPowerSets => "no_power_sets", "Record<string, never>";
    SettingRejected => "setting_rejected", "{ reason: string; field: string; min?: number; max?: number }";
    AlreadyManaged => "already_managed", "{ game: string }";
    NotManaged => "not_managed", "{ game: string }";
    NoWrapperToImport => "no_wrapper_to_import", "{ game: string }";
    NoManifestComponent => "no_manifest_component", "Record<string, never>";
    MakoNotInstalled => "mako_not_installed", "Record<string, never>";
    MakoInstallRefused => "mako_install_refused", "{ policy: MakoPolicy }";
    MakoInstallFailed => "mako_install_failed", "{ reason: string; path?: string }";
    ShaderFailed => "shader_failed", "{ reason: string; name?: string; key?: string }";
    FlatpakMissing => "flatpak_missing", "Record<string, never>";
    FlatpakFailed => "flatpak_failed", "{ reason: string; app_id?: string; path?: string }";
    NoMatchingFlatpakBundle => "no_matching_flatpak_bundle", "{ installed: string; pinned: string }";
    NoFlatpakRecord => "no_flatpak_record", "{ app_id: string }";
    RemotePlayFailed => "remote_play_failed", "{ reason: string; pids?: Array<number>; paths?: Array<string>; plugin?: MakoDeckyPlugin; unsupported?: RemotePlayUnsupported }";
    NoRemotePlayRecord => "no_remote_play_record", "Record<string, never>";
    DiagnosticsFailed => "diagnostics_failed", "{ reason: string }";
    Unsupported => "unsupported", "{ feature: UnsupportedFeature }";
    LosslessScalingNotFound => "lossless_scaling_not_found", "Record<string, never>";
    FrameGenerationUnavailable => "frame_generation_unavailable", "{ block: HxFgBlock }";
    FrameGenerationFilesMissing => "frame_generation_files_missing", "Record<string, never>";
    FrameGenerationMultiplierInvalid => "frame_generation_multiplier_invalid", "{ value: number; min: number; max: number }";
    FrameGenerationTargetFpsInvalid => "frame_generation_target_fps_invalid", "{ value: number; min: number; max: number }";
    FrameGenerationCapInvalid => "frame_generation_cap_invalid", "{ value: number; min: number; max: number }";
}

/// What a failed method returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct RpcError {
    /// Stable code (see [`ErrorCode`]); the UI branches on it.
    pub code: String,
    /// Typed details; the shape depends on the code (see `ErrorParams` in the generated client).
    #[ts(type = "Record<string, unknown>")]
    pub params: Map<String, Value>,
    /// The i18n key of the message to show (`error.<code>`).
    pub message_key: String,
    /// Diagnostic text for the log drawer; never to be parsed or displayed as a sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<String>,
}

impl RpcError {
    /// An error with only its code.
    pub fn new(code: ErrorCode) -> Self {
        Self {
            code: code.as_str().to_owned(),
            params: Map::new(),
            message_key: format!("error.{}", code.as_str()),
            detail: None,
        }
    }

    /// Adds one typed parameter. A value that cannot be serialised is stored as `null`.
    #[must_use]
    pub fn with(mut self, key: &str, value: impl Serialize) -> Self {
        self.params.insert(
            key.to_owned(),
            serde_json::to_value(value).unwrap_or(Value::Null),
        );
        self
    }

    /// Sets the diagnostic text.
    #[must_use]
    pub fn detail(mut self, detail: impl ToString) -> Self {
        self.detail = Some(detail.to_string());
        self
    }

    /// Sets the diagnostic text when the error does not have one yet.
    #[must_use]
    pub fn detail_if_missing(mut self, detail: impl ToString) -> Self {
        if self.detail.is_none() {
            self.detail = Some(detail.to_string());
        }
        self
    }

    /// `invalid_params`, with the offending field when known.
    pub fn invalid_params(field: Option<&str>, detail: impl ToString) -> Self {
        let error = Self::new(ErrorCode::InvalidParams).detail(detail);
        match field {
            Some(field) => error.with("field", field),
            None => error,
        }
    }

    /// `method_not_found`.
    pub fn method_not_found(method: &str) -> Self {
        Self::new(ErrorCode::MethodNotFound).with("method", method)
    }

    /// `internal`, for a failure of the layer itself (never of the service).
    pub fn internal(detail: impl ToString) -> Self {
        Self::new(ErrorCode::Internal).detail(detail)
    }

    /// `steam_must_close` with `can_close: true` (the dispatcher sets it to `false` when the
    /// backend runs in the "Steam cannot be closed" mode).
    pub fn steam_must_close() -> Self {
        Self::new(ErrorCode::SteamMustClose).with("can_close", true)
    }

    /// Sets `can_close` of a `steam_must_close` error (also of one nested as the cause of a
    /// `rolled_back`). Other errors are left alone.
    pub fn set_can_close(&mut self, can_close: bool) {
        if self.is(ErrorCode::SteamMustClose) {
            self.params
                .insert("can_close".to_owned(), Value::Bool(can_close));
        }
        if let Some(Value::Object(cause)) = self.params.get_mut("cause")
            && cause.get("code").and_then(Value::as_str) == Some("steam_must_close")
        {
            let params = cause
                .entry("params")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(params) = params {
                params.insert("can_close".to_owned(), Value::Bool(can_close));
            }
        }
    }

    /// `busy`: another mutating call is running.
    pub fn busy(running: &str) -> Self {
        Self::new(ErrorCode::Busy).with("running", running)
    }

    /// `not_found` for a thing of `kind` (`game`, `component`, ...).
    pub fn not_found(kind: &str, id: impl ToString) -> Self {
        Self::new(ErrorCode::NotFound)
            .with("kind", kind)
            .with("id", id.to_string())
    }

    /// True when the error has this code.
    pub fn is(&self, code: ErrorCode) -> bool {
        self.code == code.as_str()
    }

    /// The JSON-RPC error number of this error (`-32601` unknown method, `-32602` bad params,
    /// `-32603` internal, `-32000` for everything the application reports).
    pub fn jsonrpc_code(&self) -> i64 {
        if self.is(ErrorCode::MethodNotFound) {
            -32601
        } else if self.is(ErrorCode::InvalidParams) {
            -32602
        } else if self.is(ErrorCode::Internal) {
            -32603
        } else {
            -32000
        }
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code)?;
        if let Some(detail) = &self.detail {
            write!(f, ": {detail}")?;
        }
        Ok(())
    }
}

impl std::error::Error for RpcError {}

// ---------------------------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------------------------

fn launcher_group(kind: LauncherKind) -> LauncherGroup {
    match kind {
        LauncherKind::Heroic => LauncherGroup::Heroic,
        LauncherKind::Lutris => LauncherGroup::Lutris,
    }
}

fn reason(code: ErrorCode, reason: &str, detail: impl ToString) -> RpcError {
    RpcError::new(code).with("reason", reason).detail(detail)
}

// ---------------------------------------------------------------------------------------------
// Service layer
// ---------------------------------------------------------------------------------------------

impl From<ServiceError> for RpcError {
    fn from(error: ServiceError) -> Self {
        let detail = error.to_string();
        match error {
            ServiceError::State(_) => RpcError::new(ErrorCode::StateError).detail(detail),
            ServiceError::UnknownGame(game) => RpcError::not_found("game", game),
            ServiceError::InvalidWriteTarget { game, target } => {
                RpcError::new(ErrorCode::InvalidWriteTarget)
                    .with("game", game)
                    .with("target", target)
            }
            ServiceError::FolderMissing(path) => {
                RpcError::new(ErrorCode::FolderMissing).with("path", path)
            }
        }
    }
}

impl From<LaunchError> for RpcError {
    fn from(error: LaunchError) -> Self {
        let detail = error.to_string();
        let write_failed = |target: &str| {
            RpcError::new(ErrorCode::LaunchWriteFailed)
                .with("target", target)
                .detail(&detail)
        };
        match error {
            LaunchError::UnknownGame(game) => RpcError::not_found("game", game),
            LaunchError::NoWriteTarget => RpcError::new(ErrorCode::NoWriteTarget),
            LaunchError::UnknownTarget(target) => {
                RpcError::invalid_params(Some("target"), format!("{target} is not a source"))
            }
            LaunchError::SteamNotFound => RpcError::new(ErrorCode::SteamNotFound),
            LaunchError::SteamMustClose => RpcError::steam_must_close(),
            LaunchError::SteamDidNotClose => RpcError::new(ErrorCode::SteamDidNotClose),
            LaunchError::SteamCloseUnsupported => RpcError::new(ErrorCode::Unsupported).with(
                "feature",
                fgsa_service::mako_extra::UnsupportedFeature::SteamCannotBeClosed,
            ),
            LaunchError::LauncherMustClose { launcher } => {
                RpcError::new(ErrorCode::LauncherMustClose)
                    .with("launcher", launcher_group(launcher))
            }
            LaunchError::DllConflict { dll } => {
                RpcError::new(ErrorCode::DllConflict).with("dll", dll)
            }
            LaunchError::MakoLauncherMissing => RpcError::new(ErrorCode::MakoLauncherMissing),
            // Heroic and Lutris keep structured settings, not one options string.
            LaunchError::NoOptionsString => RpcError::new(ErrorCode::Unsupported).with(
                "feature",
                fgsa_service::mako_extra::UnsupportedFeature::LauncherHasNoRawOptions,
            ),
            LaunchError::LocalConfig(_) => write_failed("localconfig"),
            LaunchError::Shortcuts(_) => write_failed("shortcuts"),
            LaunchError::Launcher(_) => write_failed("launcher"),
            LaunchError::Client(error) => RpcError::from(error),
            LaunchError::Record(_) => write_failed("record"),
            LaunchError::State(error) => RpcError::from(error),
        }
    }
}

impl From<ClientError> for RpcError {
    fn from(error: ClientError) -> Self {
        let detail = error.to_string();
        match error {
            ClientError::SteamMustClose => RpcError::steam_must_close(),
            ClientError::Host(error) => RpcError::from(error).detail_if_missing(detail),
        }
    }
}

impl From<HostError> for RpcError {
    fn from(error: HostError) -> Self {
        let detail = error.to_string();
        let why = match error {
            HostError::EmptyCommand => "empty_command",
            HostError::Io(_) => "io",
            HostError::Timeout => "timeout",
        };
        reason(ErrorCode::HostError, why, detail)
    }
}

impl From<LaunchFailure> for RpcError {
    fn from(failure: LaunchFailure) -> Self {
        match failure {
            LaunchFailure::NoWriteTarget => RpcError::new(ErrorCode::NoWriteTarget),
            LaunchFailure::SteamNotFound => RpcError::new(ErrorCode::SteamNotFound),
            LaunchFailure::SteamMustClose => RpcError::steam_must_close(),
            LaunchFailure::SteamDidNotClose => RpcError::new(ErrorCode::SteamDidNotClose),
            LaunchFailure::LauncherMustClose { launcher } => {
                RpcError::new(ErrorCode::LauncherMustClose).with("launcher", launcher)
            }
            LaunchFailure::DllConflict { dll } => {
                RpcError::new(ErrorCode::DllConflict).with("dll", dll)
            }
            LaunchFailure::WriteFailed { detail } => RpcError::new(ErrorCode::LaunchWriteFailed)
                .with("target", "unknown")
                .detail(detail),
        }
    }
}

impl From<ScalerError> for RpcError {
    fn from(error: ScalerError) -> Self {
        let detail = error.to_string();
        match error {
            ScalerError::UnknownGame { game } => RpcError::not_found("game", game),
            ScalerError::GameUnavailable { game } => {
                RpcError::new(ErrorCode::GameUnavailable).with("game", game)
            }
            ScalerError::NotAnUpscaler { backend } => {
                RpcError::new(ErrorCode::NotAnUpscaler).with("backend", backend)
            }
            ScalerError::GameRunning { game } => {
                RpcError::new(ErrorCode::GameRunning).with("game", game)
            }
            ScalerError::NeedsConfirmation { next } => {
                RpcError::new(ErrorCode::NeedsConfirmation).with("next", next)
            }
            ScalerError::NeedsDownload { components } => {
                RpcError::new(ErrorCode::NeedsDownload).with("components", components)
            }
            ScalerError::NeedsHelixSr => RpcError::new(ErrorCode::NeedsHelixsr),
            ScalerError::NeedsHelixSrBuild => RpcError::new(ErrorCode::NeedsHelixsrBuild),
            ScalerError::Unavailable { reason } => {
                RpcError::new(ErrorCode::Unavailable).with("reason", reason)
            }
            ScalerError::NotInstalled => RpcError::new(ErrorCode::NotInstalled),
            ScalerError::UnknownComponent { key } => RpcError::not_found("component", key),
            ScalerError::InvalidValue { field } => {
                RpcError::invalid_params(Some(&field), format!("invalid {field}"))
            }
            ScalerError::NothingToTakeOver => RpcError::new(ErrorCode::NothingToTakeOver),
            ScalerError::Launch { error } => RpcError::from(error),
            ScalerError::Engine { error } => RpcError::new(ErrorCode::EngineFailed)
                .with("engine", error.engine)
                .with("code", error.code)
                .with("paths", error.paths)
                .detail(error.detail),
            ScalerError::Download { component, detail } => RpcError::new(ErrorCode::DownloadFailed)
                .with("component", component)
                .detail(detail),
            ScalerError::RolledBack { cause, restored } => RpcError::new(ErrorCode::RolledBack)
                .with("cause", RpcError::from(*cause))
                .with("restored", restored)
                .detail(detail),
            ScalerError::FrameGenerationUnavailable { block } => match block {
                HxFgBlock::FilesMissing => RpcError::new(ErrorCode::FrameGenerationFilesMissing),
                block => RpcError::new(ErrorCode::FrameGenerationUnavailable).with("block", block),
            },
            ScalerError::FrameGenConfigInvalid { error } => {
                let range = |code, value: u32, min: u32, max: u32| {
                    RpcError::new(code)
                        .with("value", value)
                        .with("min", min)
                        .with("max", max)
                };
                match error {
                    HxFgConfigError::Multiplier { value } => range(
                        ErrorCode::FrameGenerationMultiplierInvalid,
                        value.into(),
                        2,
                        6,
                    ),
                    HxFgConfigError::TargetFps { value } => {
                        range(ErrorCode::FrameGenerationTargetFpsInvalid, value, 10, 600)
                    }
                    HxFgConfigError::MaxGeneratedFrames { value } => {
                        range(ErrorCode::FrameGenerationCapInvalid, value.into(), 1, 5)
                    }
                }
            }
            ScalerError::State { detail } => RpcError::new(ErrorCode::StateError).detail(detail),
        }
    }
}

impl From<fgsa_service::TargetChangeError> for RpcError {
    fn from(error: fgsa_service::TargetChangeError) -> Self {
        match error {
            fgsa_service::TargetChangeError::Service(error) => RpcError::from(error),
            fgsa_service::TargetChangeError::Launch(error) => RpcError::from(error),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// MAKO
// ---------------------------------------------------------------------------------------------

fn config_error(error: MakoConfigError) -> RpcError {
    let detail = error.to_string();
    let invalid = |why: &str| reason(ErrorCode::MakoConfigInvalid, why, &detail);
    match error {
        MakoConfigError::ConfMissing(path) => {
            RpcError::new(ErrorCode::MakoConfigMissing).with("path", path)
        }
        MakoConfigError::LauncherMissing(path) => {
            RpcError::new(ErrorCode::MakoLauncherMissing).with("path", path)
        }
        MakoConfigError::Read { path, .. } => invalid("unreadable").with("path", path),
        MakoConfigError::Parse { path, .. } => invalid("parse").with("path", path),
        MakoConfigError::ProfilesNotArray => invalid("profiles_not_array"),
        MakoConfigError::NoProfiles => invalid("no_profiles"),
        MakoConfigError::NoSuchProfile(profile) => {
            invalid("no_such_profile").with("profile", profile)
        }
        MakoConfigError::NoPowerSets { profile } => RpcError::new(ErrorCode::NoPowerSets)
            .with("profile", profile)
            .detail(&detail),
        MakoConfigError::ReservedKey(key) => invalid("reserved_key").with("key", key),
        MakoConfigError::Rejected { .. } => invalid("rejected"),
        MakoConfigError::ValidatorFailed(_) => invalid("validator_failed"),
        MakoConfigError::Fs(_) => invalid("io"),
        MakoConfigError::Metadata(_) => invalid("metadata"),
    }
}

fn setting_error(error: SettingError) -> RpcError {
    let detail = error.to_string();
    let rejected = |why: &str, field: String| {
        reason(ErrorCode::SettingRejected, why, &detail).with("field", field)
    };
    match error {
        SettingError::UnknownField(field) => rejected("unknown_field", field),
        SettingError::ExpectedBool(field) => rejected("expected_bool", field),
        SettingError::ExpectedNumber(field) => rejected("expected_number", field),
        SettingError::ExpectedWhole(field) => rejected("expected_whole", field),
        SettingError::NotAllowed(field) => rejected("not_allowed", field),
        SettingError::OutOfRange { id, min, max } => rejected("out_of_range", id)
            .with("min", min)
            .with("max", max),
    }
}

fn install_error(error: MakoInstallError) -> RpcError {
    let detail = error.to_string();
    let failed = |why: &str| reason(ErrorCode::MakoInstallFailed, why, &detail);
    match error {
        MakoInstallError::Refused(policy) => RpcError::new(ErrorCode::MakoInstallRefused)
            .with("policy", MakoPolicy::from(&policy))
            .detail(&detail),
        MakoInstallError::UnsupportedArchitecture(_) => failed("unsupported_architecture"),
        MakoInstallError::StagingNotEmpty(path) => failed("staging_not_empty").with("path", path),
        MakoInstallError::Extract(_) => failed("extract"),
        MakoInstallError::Io { path, .. } => failed("io").with("path", path),
        MakoInstallError::Hash(_) => failed("hash"),
        MakoInstallError::MissingFile(_) => failed("missing_file"),
        MakoInstallError::InvalidManifest { .. } => failed("invalid_manifest"),
        MakoInstallError::InvalidVersion => failed("invalid_version"),
        MakoInstallError::MissingPayloadFile(_) => failed("missing_payload_file"),
        MakoInstallError::PayloadMismatch(_) => failed("payload_mismatch"),
        MakoInstallError::InstallerMismatch => failed("installer_mismatch"),
        MakoInstallError::Runner(error) => RpcError::from(error),
        MakoInstallError::InstallerFailed { .. } => failed("installer_failed"),
        MakoInstallError::Incomplete { .. } => failed("incomplete"),
        MakoInstallError::NotInstalled => RpcError::new(ErrorCode::NotInstalled),
        MakoInstallError::NotManaged => failed("not_managed"),
        MakoInstallError::DeckyPresent => failed("decky_present"),
        MakoInstallError::UninstallerMissing => failed("uninstaller_missing"),
        MakoInstallError::UninstallIncomplete { .. } => failed("uninstall_incomplete"),
    }
}

fn update_error(error: UpdateError) -> RpcError {
    let detail = error.to_string();
    match error {
        UpdateError::NoNativeAsset => {
            reason(ErrorCode::MakoInstallFailed, "no_native_asset", detail)
        }
        UpdateError::InvalidManifestVersion(_) => reason(
            ErrorCode::MakoInstallFailed,
            "invalid_manifest_version",
            detail,
        ),
        UpdateError::Download(_) => RpcError::new(ErrorCode::DownloadFailed).detail(detail),
        UpdateError::Io { path, .. } => {
            reason(ErrorCode::MakoInstallFailed, "io", detail).with("path", path)
        }
        UpdateError::Install(error) => install_error(error),
    }
}

impl From<MakoError> for RpcError {
    fn from(error: MakoError) -> Self {
        let detail = error.to_string();
        match error {
            MakoError::UnknownGame(game) => RpcError::not_found("game", game),
            MakoError::GameUnavailable(game) => {
                RpcError::new(ErrorCode::GameUnavailable).with("game", game)
            }
            MakoError::LauncherMissing { path } => {
                RpcError::new(ErrorCode::MakoLauncherMissing).with("path", path)
            }
            MakoError::ConfigMissing { path } => {
                RpcError::new(ErrorCode::MakoConfigMissing).with("path", path)
            }
            MakoError::Config(error) => config_error(error),
            MakoError::NoGameProfile(game) => {
                RpcError::new(ErrorCode::NoGameProfile).with("game", game)
            }
            MakoError::NoPowerSets => RpcError::new(ErrorCode::NoPowerSets),
            MakoError::Settings(error) => setting_error(error),
            MakoError::Shaders(error) => shader_error(error),
            MakoError::AlreadyManaged(game) => {
                RpcError::new(ErrorCode::AlreadyManaged).with("game", game)
            }
            MakoError::NoWrapperToImport(game) => {
                RpcError::new(ErrorCode::NoWrapperToImport).with("game", game)
            }
            MakoError::NoManifestComponent => RpcError::new(ErrorCode::NoManifestComponent),
            MakoError::Update(error) => update_error(error),
            MakoError::Uninstall(error) => install_error(error),
            MakoError::Launch(error) => RpcError::from(error),
            MakoError::Client(error) => RpcError::from(error),
            MakoError::Host(error) => RpcError::from(error),
            MakoError::State(error) => RpcError::from(error),
        }
        .detail_if_missing(detail)
    }
}

fn shader_error(error: ShaderError) -> RpcError {
    let detail = error.to_string();
    match error {
        ShaderError::UnknownShader(name) => {
            reason(ErrorCode::ShaderFailed, "unknown_shader", detail).with("name", name)
        }
        ShaderError::DuplicateShader(name) => {
            reason(ErrorCode::ShaderFailed, "duplicate_shader", detail).with("name", name)
        }
        ShaderError::Params(error) => param_error(error),
        ShaderError::Fs(_) => reason(ErrorCode::ShaderFailed, "io", detail),
    }
}

fn param_error(error: ParamError) -> RpcError {
    let detail = error.to_string();
    let failed = |why: &str| reason(ErrorCode::ShaderFailed, why, &detail);
    match error {
        ParamError::TooManyChanges(_) => failed("too_many_changes"),
        ParamError::UnknownKey(key) => failed("unknown_key").with("key", key),
        ParamError::NotFinite { key } => failed("not_finite").with("key", key),
        ParamError::NotWhole { key } => failed("not_whole").with("key", key),
        ParamError::NotBool { key } => failed("not_bool").with("key", key),
        ParamError::OutOfRange { key, .. } => failed("out_of_range").with("key", key),
        ParamError::BadChoice { key, .. } => failed("bad_choice").with("key", key),
        ParamError::Read { .. } => failed("io"),
        ParamError::Fs(_) => failed("io"),
    }
}

fn flatpak_error(error: FlatpakError) -> RpcError {
    let detail = error.to_string();
    let failed = |why: &str| reason(ErrorCode::FlatpakFailed, why, &detail);
    match error {
        FlatpakError::FlatpakMissing => RpcError::new(ErrorCode::FlatpakMissing),
        FlatpakError::Host(error) => RpcError::from(error),
        FlatpakError::CommandFailed { .. } => failed("command_failed"),
        FlatpakError::UnsupportedRuntime { app_id, .. } => {
            failed("unsupported_runtime").with("app_id", app_id)
        }
        FlatpakError::UnsupportedBranch(_) => failed("unsupported_branch"),
        FlatpakError::BundleMissing(path) => failed("bundle_missing").with("path", path),
        FlatpakError::StagingNotEmpty(path) => failed("staging_not_empty").with("path", path),
        FlatpakError::AppMismatch { requested, .. } => {
            failed("app_mismatch").with("app_id", requested)
        }
        FlatpakError::Extract(_) => failed("extract"),
        FlatpakError::Io { path, .. } => failed("io").with("path", path),
    }
}

fn remote_play_error(error: RemotePlayError) -> RpcError {
    use fgsa_service::mako_extra::RemotePlayUnsupported;
    let detail = error.to_string();
    let failed = |why: &str| reason(ErrorCode::RemotePlayFailed, why, &detail);
    let at = |why: &str, path: std::path::PathBuf| failed(why).with("paths", vec![path]);
    match error {
        RemotePlayError::NotInstalled => RpcError::new(ErrorCode::MakoNotInstalled),
        RemotePlayError::ManagedByDecky { plugin } => {
            failed("managed_by_decky").with("plugin", MakoDeckyPlugin::from(plugin))
        }
        RemotePlayError::Unsupported { reason } => {
            failed("unsupported").with("unsupported", RemotePlayUnsupported::from(reason))
        }
        RemotePlayError::LauncherUnavailable(path) => at("launcher_unavailable", path),
        RemotePlayError::SdrHelperInvalid(path) => at("sdr_helper_invalid", path),
        RemotePlayError::TemplateUnavailable(path) => at("template_unavailable", path),
        RemotePlayError::Configuration(_) => failed("configuration"),
        RemotePlayError::AlreadyEnabled => failed("already_enabled"),
        RemotePlayError::ExistingFiles(paths) => failed("existing_files").with("paths", paths),
        RemotePlayError::ExperimentalManifest(path) => at("experimental_manifest", path),
        RemotePlayError::StreamRunning { pids } => failed("stream_running").with("pids", pids),
        RemotePlayError::Busy => failed("busy"),
        RemotePlayError::LockInvalid(path) => at("lock_invalid", path),
        RemotePlayError::ClientUnavailable(path) => at("client_unavailable", path),
        RemotePlayError::ClientOwnership(path) => at("client_ownership", path),
        RemotePlayError::ClientChanged(path) => at("client_changed", path),
        RemotePlayError::BackupInvalid(path) => at("backup_invalid", path),
        RemotePlayError::RecordInvalid(path) => at("record_invalid", path),
        RemotePlayError::NothingToReapply => failed("nothing_to_reapply"),
        RemotePlayError::Fs(_) => failed("io"),
        RemotePlayError::Io { path, .. } => at("io", path),
        RemotePlayError::Runner(error) => RpcError::from(error),
    }
}

fn diagnostics_error(error: DiagnosticsError) -> RpcError {
    let detail = error.to_string();
    let failed = |why: &str| reason(ErrorCode::DiagnosticsFailed, why, &detail);
    match error {
        DiagnosticsError::HelperMissing => failed("helper_missing"),
        DiagnosticsError::TimedOut => failed("timed_out"),
        DiagnosticsError::Runner(error) => RpcError::from(error),
        DiagnosticsError::HelperFailed { .. } => failed("helper_failed"),
        DiagnosticsError::Fs(_) => failed("io"),
    }
}

fn store_error(error: StoreError) -> RpcError {
    let detail = error.to_string();
    match error {
        StoreError::Fetch(_) => RpcError::new(ErrorCode::DownloadFailed).detail(detail),
        StoreError::Io(_) | StoreError::Extract(_) | StoreError::Record(_) => {
            RpcError::new(ErrorCode::StateError).detail(detail)
        }
        StoreError::InvalidName(name) => RpcError::invalid_params(Some("name"), name),
        StoreError::PathCollision(name) => RpcError::invalid_params(Some("name"), name),
    }
}

impl From<MakoExtraError> for RpcError {
    fn from(error: MakoExtraError) -> Self {
        let detail = error.to_string();
        match error {
            MakoExtraError::UnknownGame(game) => RpcError::not_found("game", game),
            MakoExtraError::NotManaged(game) => {
                RpcError::new(ErrorCode::NotManaged).with("game", game)
            }
            MakoExtraError::NoGameProfile(game) => {
                RpcError::new(ErrorCode::NoGameProfile).with("game", game)
            }
            MakoExtraError::ConfigMissing { path } => {
                RpcError::new(ErrorCode::MakoConfigMissing).with("path", path)
            }
            MakoExtraError::Config(error) => config_error(error),
            MakoExtraError::Shaders(error) => shader_error(error),
            MakoExtraError::Params(error) => param_error(error),
            MakoExtraError::Flatpak(error) => flatpak_error(error),
            MakoExtraError::UnknownFlatpakApp(app) => RpcError::not_found("flatpak_app", app),
            MakoExtraError::NoManifestComponent => RpcError::new(ErrorCode::NoManifestComponent),
            MakoExtraError::MakoNotInstalled => RpcError::new(ErrorCode::MakoNotInstalled),
            MakoExtraError::NoMatchingFlatpakBundle { installed, pinned } => {
                RpcError::new(ErrorCode::NoMatchingFlatpakBundle)
                    .with("installed", installed)
                    .with("pinned", pinned)
            }
            MakoExtraError::Store(error) => store_error(error),
            MakoExtraError::NoFlatpakRecord(app) => {
                RpcError::new(ErrorCode::NoFlatpakRecord).with("app_id", app)
            }
            MakoExtraError::RemotePlay(error) => remote_play_error(error),
            MakoExtraError::NoRemotePlayRecord => RpcError::new(ErrorCode::NoRemotePlayRecord),
            MakoExtraError::Diagnostics(error) => diagnostics_error(error),
            MakoExtraError::Launch(error) => RpcError::from(error),
            MakoExtraError::Unsupported { reason } => {
                RpcError::new(ErrorCode::Unsupported).with("feature", reason)
            }
            MakoExtraError::LosslessScalingNotFound => {
                RpcError::new(ErrorCode::LosslessScalingNotFound)
            }
            MakoExtraError::State(error) => RpcError::from(error),
        }
        .detail_if_missing(detail)
    }
}
