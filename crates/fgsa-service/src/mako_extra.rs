//! MAKO's extra features through the application service: vkBasalt shaders, Flatpak app support,
//! Remote Play, frame recording (read-only for now), diagnostics, and Lossless Scaling detection
//! and configuration.
//!
//! Every function is a thin, typed composition of `fgsa-mako`: this module decides which game,
//! which paths and which backends, keeps the records the undo operations need, and turns the
//! results into serde + ts-rs DTOs (`packages/ui/src/generated`). It adds no rules of its own.
//!
//! Records the operations must keep live in [`AppState::extra`] under [`FLATPAK_RECORDS_KEY`]
//! and [`REMOTE_PLAY_RECORD_KEY`] (a map that survives a state load and save), read and written
//! through [`flatpak_records`], [`set_flatpak_record`], [`remote_play_record`] and
//! [`set_remote_play_record`].
//!
//! Programs run through `mako_backends.installer` (so tests script them), downloads through
//! `mako_backends.opener`, and `conf.toml` is saved through the validator backend like every
//! other MAKO write.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fgsa_core::gpu::Vendor;
use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_mako::config::{
    CommandRunner, ConfValue, DEFAULT_PROFILE_NAME, GameProfile, MakoConfig, MakoConfigError,
};
use fgsa_mako::diagnostics::{self, ConfigCheck, DiagnosticsError, Finding};
use fgsa_mako::flatpak::{
    self, AppliedOverrides, ExtensionStatus, FlatpakApp, FlatpakError, OverridePaths,
};
use fgsa_mako::install::{self, HostArch, Runner};
use fgsa_mako::launch as mako_launch;
use fgsa_mako::layers::{LayerOwner, LayerScope};
use fgsa_mako::remote_play::{
    self, DisableOutcome, ReapplyReason, RecordMode, RemotePlayError, RemotePlayRecord,
    RemotePlayStatus, UnsupportedReason,
};
use fgsa_mako::shader_params::{self, ParamError, ParamKind};
use fgsa_mako::shaders::{self, ShaderError};
use fgsa_mako::update;
use fgsa_mako::version::installed_version;
use fgsa_updater::manifest::{ArchiveKind, Asset};
use fgsa_updater::store::{Store, StoreError};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::games::{Game, GameId};
use crate::launch_apply::{LaunchError, path_dirs};
use crate::mako_ops::MakoDeckyPlugin;
use crate::{AppState, Service, ServiceError};

/// Key of the Flatpak override records in [`AppState::extra`]: app id to [`AppliedOverrides`].
pub const FLATPAK_RECORDS_KEY: &str = "mako_flatpak";
/// Key of the Remote Play record in [`AppState::extra`].
pub const REMOTE_PLAY_RECORD_KEY: &str = "mako_remote_play";

/// Component store key of the MAKO Flatpak bundle asset.
const FLATPAK_STORE_KEY: &str = "mako-flatpak";

// ---------------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------------

/// Why a feature was refused as not supported (yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum UnsupportedFeature {
    /// The launch layer cannot write an arbitrary launch-options string. (No longer returned: the
    /// launch layer has `set_launch_options_raw`; the value stays for the generated types.)
    LaunchLayerCannotWriteRawOptions,
    /// Heroic and Lutris keep no raw launch-options string to read or write.
    LauncherHasNoRawOptions,
    /// This client cannot close Steam (Game Mode: the Steam client is the shell).
    SteamCannotBeClosed,
}

/// Why an operation of this module was refused or failed. Nothing is left changed unless the
/// variant says otherwise.
#[derive(Debug, thiserror::Error)]
pub enum MakoExtraError {
    /// No game with this id in the last scan.
    #[error("unknown game {0}")]
    UnknownGame(GameId),
    /// This tool does not manage MAKO for the game.
    #[error("MAKO is not managed for {0}")]
    NotManaged(GameId),
    /// The game has no profile of its own in MAKO's configuration.
    #[error("{0} has no MAKO profile of its own")]
    NoGameProfile(GameId),
    /// `conf.toml` does not exist: MAKO's UI has never been started.
    #[error("MAKO configuration not found: {path}")]
    ConfigMissing {
        /// The file.
        path: PathBuf,
    },
    /// MAKO's configuration could not be read, changed or validated (the file is unchanged).
    #[error(transparent)]
    Config(MakoConfigError),
    /// Installing or enabling shaders failed.
    #[error(transparent)]
    Shaders(#[from] ShaderError),
    /// Reading or writing shader parameters failed.
    #[error(transparent)]
    Params(#[from] ParamError),
    /// A Flatpak operation failed (`FlatpakMissing` when Flatpak is not available).
    #[error(transparent)]
    Flatpak(#[from] FlatpakError),
    /// The app is not among the installed Flatpak apps.
    #[error("{0} is not an installed Flatpak app")]
    UnknownFlatpakApp(String),
    /// No manifest entry for MAKO Renderer is known (no update source loaded).
    #[error("no manifest entry for MAKO Renderer")]
    NoManifestComponent,
    /// MAKO Renderer is not installed (its version is unknown).
    #[error("MAKO Renderer is not installed")]
    MakoNotInstalled,
    /// The manifest has no Flatpak bundle for the installed renderer version.
    #[error("no Flatpak bundle for MAKO Renderer {installed} (manifest pins {pinned})")]
    NoMatchingFlatpakBundle {
        /// The installed renderer version.
        installed: String,
        /// The version the manifest pins.
        pinned: String,
    },
    /// Downloading or storing the Flatpak bundle failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// This tool made no overrides for the app: there is nothing to undo.
    #[error("no recorded Flatpak overrides for {0}")]
    NoFlatpakRecord(String),
    /// Remote Play was refused or failed (unsupported, running, busy, ...).
    #[error(transparent)]
    RemotePlay(#[from] RemotePlayError),
    /// This tool did not enable Remote Play: there is nothing to undo.
    #[error("no recorded Remote Play setup")]
    NoRemotePlayRecord,
    /// The diagnostics helper failed.
    #[error(transparent)]
    Diagnostics(#[from] DiagnosticsError),
    /// The game's launch settings could not be read.
    #[error(transparent)]
    Launch(#[from] LaunchError),
    /// Not supported (yet).
    #[error("not supported: {reason:?}")]
    Unsupported {
        /// Why.
        reason: UnsupportedFeature,
    },
    /// Lossless Scaling was not found in any Steam library.
    #[error("Lossless Scaling was not found")]
    LosslessScalingNotFound,
    /// The state file could not be written.
    #[error(transparent)]
    State(#[from] ServiceError),
}

impl From<MakoConfigError> for MakoExtraError {
    fn from(error: MakoConfigError) -> Self {
        match error {
            MakoConfigError::ConfMissing(path) => MakoExtraError::ConfigMissing { path },
            other => MakoExtraError::Config(other),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Records in the state
// ---------------------------------------------------------------------------------------------

/// The Flatpak override records this tool made, by app id.
pub fn flatpak_records(state: &AppState) -> BTreeMap<String, AppliedOverrides> {
    state
        .extra
        .get(FLATPAK_RECORDS_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

/// Stores (`Some`) or forgets (`None`) the override record of `app_id`. Memory only: save the
/// state afterwards.
pub fn set_flatpak_record(state: &mut AppState, app_id: &str, record: Option<AppliedOverrides>) {
    let mut records = flatpak_records(state);
    match record {
        Some(record) => {
            records.insert(app_id.to_string(), record);
        }
        None => {
            records.remove(app_id);
        }
    }
    if records.is_empty() {
        state.extra.remove(FLATPAK_RECORDS_KEY);
    } else if let Ok(value) = serde_json::to_value(&records) {
        state.extra.insert(FLATPAK_RECORDS_KEY.to_string(), value);
    }
}

/// The record of the Remote Play setup this tool made.
pub fn remote_play_record(state: &AppState) -> Option<RemotePlayRecord> {
    state
        .extra
        .get(REMOTE_PLAY_RECORD_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

/// Stores (`Some`) or forgets (`None`) the Remote Play record. Memory only.
pub fn set_remote_play_record(state: &mut AppState, record: Option<&RemotePlayRecord>) {
    match record.and_then(|r| serde_json::to_value(r).ok()) {
        Some(value) => {
            state
                .extra
                .insert(REMOTE_PLAY_RECORD_KEY.to_string(), value);
        }
        None => {
            state.extra.remove(REMOTE_PLAY_RECORD_KEY);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// DTOs: shaders
// ---------------------------------------------------------------------------------------------

/// Type and range of a shader parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ShaderParamKind {
    /// A real number within `min..=max`.
    Float {
        /// Lowest value.
        min: f64,
        /// Highest value.
        max: f64,
        /// UI increment.
        step: f64,
    },
    /// A whole number within `min..=max`.
    Int {
        /// Lowest value.
        min: f64,
        /// Highest value.
        max: f64,
    },
    /// 0 or 1.
    Bool,
    /// An index into the items.
    Choice {
        /// Item names.
        items: Vec<String>,
    },
}

/// One parameter of a shader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ShaderParamDto {
    /// Uniform name in the shader source.
    pub name: String,
    /// The key in the vkBasalt config (and in [`ShadersDto::values`]).
    pub key: String,
    /// Type and range.
    pub kind: ShaderParamKind,
    /// Default value (choice index, 0/1 for bool).
    pub default: f64,
    /// Translation key of the label.
    pub label_key: String,
}

/// One shader of the bundled catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ShaderDto {
    /// Stable id.
    pub id: String,
    /// Translation key of the label.
    pub label_key: String,
    /// Built into vkBasalt (no file to install).
    pub built_in: bool,
    /// The parameters the UI may offer.
    pub parameters: Vec<ShaderParamDto>,
}

/// A game's shaders: the catalogue, what its profile enables and the parameter values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ShadersDto {
    /// The game's profile can take shaders (MAKO manages the game and its profile exists); when
    /// false the rest shows the catalogue only.
    pub available: bool,
    /// Every shader that can be enabled, in UI order.
    pub catalogue: Vec<ShaderDto>,
    /// The enabled shader ids in chain order.
    pub enabled: Vec<String>,
    /// The parameter values written in the profile's vkBasalt config, by key.
    pub values: BTreeMap<String, String>,
    /// The profile's vkBasalt config file.
    pub conf_path: Option<PathBuf>,
}

fn param_kind(kind: &ParamKind) -> ShaderParamKind {
    match kind {
        ParamKind::Float { min, max, step } => ShaderParamKind::Float {
            min: *min,
            max: *max,
            step: *step,
        },
        ParamKind::Int { min, max } => ShaderParamKind::Int {
            min: *min as f64,
            max: *max as f64,
        },
        ParamKind::Bool => ShaderParamKind::Bool,
        ParamKind::Choice(items) => ShaderParamKind::Choice {
            items: items.clone(),
        },
    }
}

fn catalogue_dto() -> Vec<ShaderDto> {
    shaders::catalogue()
        .iter()
        .map(|shader| ShaderDto {
            id: shader.id.to_string(),
            label_key: shader.label_key.clone(),
            built_in: shader.built_in,
            parameters: shader
                .parameters
                .iter()
                .map(|spec| ShaderParamDto {
                    name: spec.name.clone(),
                    key: spec.key(shader.effect_name),
                    kind: param_kind(&spec.kind),
                    default: spec.default,
                    label_key: spec.label_key.clone(),
                })
                .collect(),
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// DTOs: Flatpak
// ---------------------------------------------------------------------------------------------

/// State of MAKO's runtime extension for the branch an app needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum FlatpakExtensionState {
    /// Not looked at (the app is not one MAKO supports).
    NotChecked,
    /// The state could not be read.
    Unknown,
    /// The app's runtime has no MAKO extension.
    Unsupported,
    /// No MAKO extension is installed.
    NotInstalled,
    /// The extension for the app's branch is installed.
    Installed {
        /// The branch.
        version: String,
    },
    /// Extensions for other branches are installed, not the one the app needs.
    Mismatch {
        /// The installed branches.
        installed: Vec<String>,
        /// The branch the app needs.
        needed: String,
    },
}

/// Which of MAKO's overrides an app has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum FlatpakOverrideState {
    /// Not looked at (the app is not one MAKO supports).
    NotChecked,
    /// The state could not be read.
    Unknown,
    /// None of the required overrides is in place.
    Absent,
    /// Some of the required overrides are in place.
    Partial {
        /// How many are in place.
        present: u32,
        /// How many are missing.
        missing: u32,
    },
    /// Every required override is in place.
    Complete,
}

/// One installed Flatpak app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct FlatpakAppDto {
    /// Application id.
    pub app_id: String,
    /// Display name.
    pub name: String,
    /// A launcher or runner MAKO supports.
    pub relevant: bool,
    /// MAKO's runtime extension for the app.
    pub extension: FlatpakExtensionState,
    /// MAKO's overrides for the app.
    pub overrides: FlatpakOverrideState,
    /// This tool made overrides for the app (and can undo exactly those).
    pub applied_by_us: bool,
}

/// What the Flatpak page shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct FlatpakDto {
    /// The `flatpak` program runs.
    pub flatpak_available: bool,
    /// The installed apps (the status of unsupported apps is not looked at).
    pub apps: Vec<FlatpakAppDto>,
}

/// Progress of [`Service::flatpak_setup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum FlatpakProgress {
    /// Downloading the bundle asset.
    Downloading {
        /// Bytes received.
        #[ts(type = "number")]
        done: u64,
        /// Bytes expected.
        #[ts(type = "number")]
        total: u64,
    },
    /// Installing the extension.
    InstallingExtension,
    /// Applying the overrides.
    ApplyingOverrides,
}

/// What [`Service::flatpak_setup`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct FlatpakSetupReport {
    /// The app.
    pub app_id: String,
    /// The runtime branch the extension was installed for.
    pub branch: String,
    /// The extension was already installed and was reinstalled in place.
    pub extension_reinstalled: bool,
    /// Filesystem overrides added (those the app already had are not counted).
    pub filesystem_added: u32,
    /// Environment overrides added.
    pub environment_added: u32,
}

/// What [`Service::flatpak_undo`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct FlatpakUndoReport {
    /// The app.
    pub app_id: String,
    /// Filesystem overrides removed (or put back to what the user had).
    pub filesystem_removed: u32,
    /// Environment overrides removed (or put back).
    pub environment_removed: u32,
    /// MAKO's extension is still installed (undo removes only the recorded overrides).
    pub extension_left_installed: bool,
}

// ---------------------------------------------------------------------------------------------
// DTOs: Remote Play, recording
// ---------------------------------------------------------------------------------------------

/// Why Remote Play setup cannot work on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum RemotePlayUnsupported {
    /// Not an x86-64 host.
    HostArchitecture,
    /// Only Flatpak Steam is present.
    FlatpakSteam,
    /// The Renderer comes from the system package.
    SystemPackage,
    /// No usable system Python.
    PythonUnavailable,
}

impl From<UnsupportedReason> for RemotePlayUnsupported {
    fn from(reason: UnsupportedReason) -> Self {
        match reason {
            UnsupportedReason::HostArchitecture => Self::HostArchitecture,
            UnsupportedReason::FlatpakSteam => Self::FlatpakSteam,
            UnsupportedReason::SystemPackage => Self::SystemPackage,
            UnsupportedReason::PythonUnavailable => Self::PythonUnavailable,
        }
    }
}

/// What the Remote Play override looks like on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct RemotePlayDto {
    /// Steam's streaming client is MAKO's wrapper.
    pub installed: bool,
    /// The wrapper is installed or its state file exists.
    pub managed: bool,
    /// The override can be set up (or is set up).
    pub available: bool,
    /// Pids of a running stream client.
    pub running: Vec<u32>,
    /// The profile streams use.
    pub profile_name: Option<String>,
    /// The wrapper is gone but files of an earlier override remain.
    pub conflict: bool,
    /// MAKO 5.5: Steam replaced the wrapper with a newer client and the override can be
    /// installed over it again (the conflict is of that kind, and the reapply action fixes it).
    pub steam_updated: bool,
    /// MAKO 5.5: the wrapper sits in the older client directory while Steam launches the newer
    /// one; the reapply action moves it.
    pub newer_client: bool,
    /// Launcher the wrapper starts.
    pub launcher: Option<PathBuf>,
    /// Configuration the wrapper reads.
    pub configuration: Option<PathBuf>,
    /// Why it cannot work here, when it cannot.
    pub unsupported: Option<RemotePlayUnsupported>,
    /// This tool holds the record to undo the setup exactly.
    pub recorded: bool,
}

impl RemotePlayDto {
    fn new(status: RemotePlayStatus, recorded: bool) -> Self {
        Self {
            installed: status.installed,
            managed: status.managed,
            available: status.available,
            running: status.running,
            profile_name: status.profile_name,
            conflict: status.conflict,
            steam_updated: status.steam_updated,
            newer_client: status.newer_client,
            launcher: status.launcher,
            configuration: status.configuration,
            unsupported: status.unsupported.map(Into::into),
            recorded,
        }
    }
}

/// What [`Service::remote_play_enable`] set up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct RemotePlayEnabled {
    /// Steam's streaming client, now MAKO's wrapper.
    pub client: PathBuf,
    /// The launcher the wrapper starts.
    pub launcher: PathBuf,
    /// The configuration the wrapper reads.
    pub configuration: PathBuf,
}

/// What [`Service::remote_play_disable`] found and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum RemotePlayDisabled {
    /// The original client was put back.
    Restored,
    /// Steam had already replaced the wrapper with a new client; the stale backup was removed.
    SteamReplacedClient,
    /// Nothing of the override was left.
    NothingToRemove,
}

impl From<DisableOutcome> for RemotePlayDisabled {
    fn from(outcome: DisableOutcome) -> Self {
        match outcome {
            DisableOutcome::Restored => Self::Restored,
            DisableOutcome::SteamReplacedClient => Self::SteamReplacedClient,
            DisableOutcome::NothingToRemove => Self::NothingToRemove,
        }
    }
}

/// What [`Service::remote_play_reapply`] found and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum RemotePlayReapplied {
    /// Nothing to do: the wrapper sits in the client Steam launches, or Steam did not replace it.
    Unchanged,
    /// The wrapper moved from the older client directory to the newer one.
    MovedToNewerClient,
    /// The override was installed again over the newer client Steam put in place of the wrapper.
    AfterSteamUpdate,
}

impl From<ReapplyReason> for RemotePlayReapplied {
    fn from(reason: ReapplyReason) -> Self {
        match reason {
            ReapplyReason::MovedToNewerClient => Self::MovedToNewerClient,
            ReapplyReason::AfterSteamUpdate => Self::AfterSteamUpdate,
        }
    }
}

/// How a game records frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum RecordingMode {
    /// `MAKO_RECORD_FRAMES=1`: pause frame generation and record a few seconds.
    Burst,
    /// `MAKO_RECORD_FRAMES=ring`: keep the last seconds in memory, save on request.
    Ring,
}

impl From<RecordMode> for RecordingMode {
    fn from(mode: RecordMode) -> Self {
        match mode {
            RecordMode::Burst => Self::Burst,
            RecordMode::Ring => Self::Ring,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// DTOs: diagnostics
// ---------------------------------------------------------------------------------------------

/// Result of validating `conf.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum DiagnosticConfigCheck {
    /// `conf.toml` does not exist.
    Missing,
    /// MAKO accepts it.
    Valid,
    /// MAKO rejects it.
    Rejected {
        /// What `mako-cli` printed.
        output: String,
    },
    /// `mako-cli` is not installed.
    ValidatorUnavailable,
    /// `mako-cli` could not be run.
    ValidatorFailed,
}

/// CPU architecture of the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum DiagnosticArch {
    /// x86-64.
    X86_64,
    /// 64-bit ARM.
    Aarch64,
    /// Anything else.
    Other,
}

/// Who owns a Vulkan layer manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum DiagnosticLayerOwner {
    /// MAKO's standalone installer.
    Standalone,
    /// A Decky plugin.
    Decky,
    /// The system package.
    System,
    /// Anything else.
    Unknown,
}

impl From<LayerOwner> for DiagnosticLayerOwner {
    fn from(owner: LayerOwner) -> Self {
        match owner {
            LayerOwner::Standalone => Self::Standalone,
            LayerOwner::Decky => Self::Decky,
            LayerOwner::System => Self::System,
            LayerOwner::Unknown => Self::Unknown,
        }
    }
}

/// Where a Vulkan layer manifest is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum DiagnosticLayerScope {
    /// Below the user's home.
    User,
    /// System-wide.
    System,
}

/// GPU vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum DiagnosticGpuVendor {
    /// AMD.
    Amd,
    /// NVIDIA.
    Nvidia,
    /// Intel.
    Intel,
}

/// One typed observation of a diagnostics run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum DiagnosticFinding {
    /// The helper read this log.
    LogSource {
        /// The log.
        path: PathBuf,
    },
    /// No log was found (diagnostics were never enabled for a launch).
    NoLogFound,
    /// Number of lines of the helper's report.
    ReportLines {
        /// The count.
        count: u32,
    },
    /// Host architecture.
    Architecture {
        /// The architecture.
        arch: DiagnosticArch,
    },
    /// No MAKO install was found.
    NotInstalled,
    /// The standalone install.
    NativeInstall {
        /// Version, when known.
        version: Option<String>,
        /// Every required file exists.
        complete: bool,
        /// MAKO's installer manages it.
        managed: bool,
    },
    /// The system package.
    SystemInstall {
        /// Version, when known.
        version: Option<String>,
    },
    /// A Decky-managed install.
    DeckyInstall {
        /// The plugin.
        plugin: MakoDeckyPlugin,
        /// Version, when known.
        version: Option<String>,
        /// The payload files exist.
        payload_present: bool,
    },
    /// Owner of the active frame-generation layer manifest.
    ActiveLayerOwner {
        /// `None` when no MAKO layer manifest is registered.
        owner: Option<DiagnosticLayerOwner>,
    },
    /// One MAKO Vulkan layer manifest.
    LayerManifest {
        /// Layer name.
        name: String,
        /// Per-user or system.
        scope: DiagnosticLayerScope,
        /// In one of MAKO's private directories.
        private: bool,
        /// Who owns the library it selects.
        owner: DiagnosticLayerOwner,
        /// The library file exists.
        library_exists: bool,
    },
    /// Result of validating `conf.toml`.
    Config {
        /// The result.
        check: DiagnosticConfigCheck,
    },
    /// A GPU.
    Gpu {
        /// Vendor.
        vendor: DiagnosticGpuVendor,
        /// PCI device id.
        device_id: u32,
        /// Product name (may be empty).
        name: String,
        /// Built into the processor.
        apu: bool,
    },
    /// No GPU was found.
    NoGpu,
    /// Whether the Vulkan loader is installed.
    VulkanLoader {
        /// It was found.
        found: bool,
    },
    /// Whether the `mako-diagnostics` helper is installed.
    DiagnosticsHelper {
        /// It is installed.
        installed: bool,
    },
}

fn count_u32(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

impl From<&Finding> for DiagnosticFinding {
    fn from(finding: &Finding) -> Self {
        match finding {
            Finding::LogSource { path } => Self::LogSource { path: path.clone() },
            Finding::NoLogFound => Self::NoLogFound,
            Finding::ReportLines { count } => Self::ReportLines {
                count: count_u32(*count),
            },
            Finding::Architecture { arch } => Self::Architecture {
                arch: match arch {
                    HostArch::X86_64 => DiagnosticArch::X86_64,
                    HostArch::Aarch64 => DiagnosticArch::Aarch64,
                    HostArch::Other => DiagnosticArch::Other,
                },
            },
            Finding::NotInstalled => Self::NotInstalled,
            Finding::NativeInstall {
                version,
                complete,
                managed,
            } => Self::NativeInstall {
                version: version.clone(),
                complete: *complete,
                managed: *managed,
            },
            Finding::SystemInstall { version } => Self::SystemInstall {
                version: version.clone(),
            },
            Finding::DeckyInstall {
                plugin,
                version,
                payload_present,
            } => Self::DeckyInstall {
                plugin: (*plugin).into(),
                version: version.clone(),
                payload_present: *payload_present,
            },
            Finding::ActiveLayerOwner { owner } => Self::ActiveLayerOwner {
                owner: owner.map(Into::into),
            },
            Finding::LayerManifest {
                name,
                scope,
                private,
                owner,
                library_exists,
            } => Self::LayerManifest {
                name: name.clone(),
                scope: match scope {
                    LayerScope::User => DiagnosticLayerScope::User,
                    LayerScope::System => DiagnosticLayerScope::System,
                },
                private: *private,
                owner: (*owner).into(),
                library_exists: *library_exists,
            },
            Finding::Config { check } => Self::Config {
                check: match check {
                    ConfigCheck::Missing => DiagnosticConfigCheck::Missing,
                    ConfigCheck::Valid => DiagnosticConfigCheck::Valid,
                    ConfigCheck::Rejected { output } => DiagnosticConfigCheck::Rejected {
                        output: output.clone(),
                    },
                    ConfigCheck::ValidatorUnavailable => {
                        DiagnosticConfigCheck::ValidatorUnavailable
                    }
                    ConfigCheck::ValidatorFailed => DiagnosticConfigCheck::ValidatorFailed,
                },
            },
            Finding::Gpu {
                vendor,
                device_id,
                name,
                apu,
            } => Self::Gpu {
                vendor: match vendor {
                    Vendor::Amd => DiagnosticGpuVendor::Amd,
                    Vendor::Nvidia => DiagnosticGpuVendor::Nvidia,
                    Vendor::Intel => DiagnosticGpuVendor::Intel,
                },
                device_id: *device_id,
                name: name.clone(),
                apu: *apu,
            },
            Finding::NoGpu => Self::NoGpu,
            Finding::VulkanLoader { found } => Self::VulkanLoader { found: *found },
            Finding::DiagnosticsHelper { installed } => Self::DiagnosticsHelper {
                installed: *installed,
            },
        }
    }
}

/// Where a diagnostics report came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum DiagnosticsSource {
    /// MAKO's own `mako-diagnostics` helper.
    Helper,
    /// The basic report this tool builds when the helper is not installed.
    Basic,
}

/// A diagnostics report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct DiagnosticsDto {
    /// Who made it.
    pub source: DiagnosticsSource,
    /// The file the helper's output was written to (the basic report has none).
    pub report_file: Option<PathBuf>,
    /// What the report says.
    pub findings: Vec<DiagnosticFinding>,
    /// The report can contain file paths (and so user and game names): the UI tells the user
    /// to read it before sharing it.
    pub may_contain_paths: bool,
}

// ---------------------------------------------------------------------------------------------
// DTOs: Lossless Scaling
// ---------------------------------------------------------------------------------------------

/// Lossless Scaling's DLL and whether MAKO is set up to use it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LosslessScalingStatus {
    /// `Lossless.dll` in a Steam library, when Lossless Scaling is installed.
    pub found: Option<PathBuf>,
    /// `[global].dll` in MAKO's configuration points at an existing file.
    pub configured_in_mako: bool,
}

/// What [`Service::configure_lossless_scaling`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LosslessScalingConfigured {
    /// The DLL now named by `[global].dll`.
    pub dll: PathBuf,
    /// The configuration changed (false when it already named this file).
    pub changed: bool,
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// Lets a shared runner be handed to [`MakoConfig::with_validator`].
struct SharedRunner(Arc<dyn CommandRunner + Send + Sync>);

impl CommandRunner for SharedRunner {
    fn run(&self, argv: &[String]) -> Result<CommandOutput, HostError> {
        self.0.run(argv)
    }
}

/// The game's own (non-default) MAKO profile.
fn own_profile(config: &MakoConfig, game: &Game) -> Result<GameProfile, MakoExtraError> {
    game.mako_keys()
        .iter()
        .find_map(|key| config.profile_for_game(key))
        .filter(|profile| profile.name != DEFAULT_PROFILE_NAME)
        .ok_or_else(|| MakoExtraError::NoGameProfile(game.id.clone()))
}

fn plain_count(count: usize) -> u32 {
    count_u32(count)
}

// ---------------------------------------------------------------------------------------------
// Service
// ---------------------------------------------------------------------------------------------

impl Service {
    /// Opens MAKO's configuration with the validator attached.
    fn extra_config(&self) -> Result<MakoConfig, MakoExtraError> {
        let config = MakoConfig::open(self.env.mako_config_dir())?;
        Ok(
            match mako_launch::find_mako_cli(&self.env.home, &path_dirs(&self.env)) {
                Some(cli) => {
                    config.with_validator(cli, SharedRunner(self.mako_backends.validator.clone()))
                }
                None => config,
            },
        )
    }

    fn extra_game(&self, id: &GameId) -> Result<Game, MakoExtraError> {
        self.game(id)
            .cloned()
            .ok_or_else(|| MakoExtraError::UnknownGame(id.clone()))
    }

    /// The game, refused unless this tool manages MAKO for it.
    fn extra_managed_game(&self, id: &GameId) -> Result<Game, MakoExtraError> {
        let game = self.extra_game(id)?;
        let managed = self
            .state
            .record_for(&game)
            .is_some_and(|record| record.mako.is_some());
        if managed {
            Ok(game)
        } else {
            Err(MakoExtraError::NotManaged(id.clone()))
        }
    }

    /// The vkBasalt config file of a managed game's own profile. Never the default profile's.
    fn shader_conf_path(&self, game: &Game) -> Result<PathBuf, MakoExtraError> {
        let config = self.extra_config()?;
        let profile = own_profile(&config, game)?;
        Ok(shader_params::profile_conf_path(
            &config,
            &profile.name,
            &self.env.dirs.config_home,
        ))
    }

    /// The directory MAKO expects the bundled shader sources in.
    pub(crate) fn shader_dir(&self) -> PathBuf {
        self.env
            .mako_env()
            .prefix()
            .join("share/mako-render/vkbasalt-shaders")
    }

    // ---- shaders ---------------------------------------------------------------------------

    /// The shaders of a game: the catalogue, the enabled ids and the parameter values written
    /// in its profile's vkBasalt config. `available` is false (catalogue only) when MAKO's
    /// configuration or the game's own profile does not exist. Refuses a game this tool does
    /// not manage MAKO for.
    pub fn mako_shaders(&self, id: &GameId) -> Result<ShadersDto, MakoExtraError> {
        let game = self.extra_managed_game(id)?;
        let conf_path = self.shader_conf_path(&game).ok();
        self.shaders_dto(conf_path)
    }

    fn shaders_dto(&self, conf_path: Option<PathBuf>) -> Result<ShadersDto, MakoExtraError> {
        let (enabled, values) = match &conf_path {
            Some(path) => (
                shaders::enabled(path)?,
                shader_params::read_params(path)?
                    .into_iter()
                    .filter(|(key, _)| shader_params::find_param(key).is_some())
                    .collect(),
            ),
            None => (Vec::new(), BTreeMap::new()),
        };
        Ok(ShadersDto {
            available: conf_path.is_some(),
            catalogue: catalogue_dto(),
            enabled,
            values,
            conf_path,
        })
    }

    /// Enables exactly these shaders, in this order, in the game's own profile (an empty list
    /// disables them all). The bundled sources are installed into the directory MAKO expects
    /// first (identical files are left alone). Nothing is written for an unknown or repeated
    /// id. Returns the shaders as they are now.
    pub fn mako_set_shaders(
        &self,
        id: &GameId,
        enabled: &[String],
    ) -> Result<ShadersDto, MakoExtraError> {
        let game = self.extra_managed_game(id)?;
        let conf_path = self.shader_conf_path(&game)?;
        let dir = self.shader_dir();
        if !enabled.is_empty() {
            shaders::install_shader_files(&dir)?;
        }
        shaders::set_enabled(&conf_path, &dir, enabled)?;
        self.shaders_dto(Some(conf_path))
    }

    /// Changes shader parameters in the game's own profile (`None` resets a parameter to its
    /// default). Nothing is written when a key or value is rejected. Returns the shaders as
    /// they are now.
    pub fn mako_set_shader_params(
        &self,
        id: &GameId,
        changes: &BTreeMap<String, Option<f64>>,
    ) -> Result<ShadersDto, MakoExtraError> {
        let game = self.extra_managed_game(id)?;
        let conf_path = self.shader_conf_path(&game)?;
        shader_params::write_params(&conf_path, changes)?;
        self.shaders_dto(Some(conf_path))
    }

    // ---- Flatpak ---------------------------------------------------------------------------

    /// The directory holding the dll of Lossless Scaling, as `conf.toml` names it.
    fn configured_dll_dir(&self) -> Option<PathBuf> {
        let config = MakoConfig::open(self.env.mako_config_dir()).ok()?;
        let dll = config.get_global("dll")?;
        PathBuf::from(dll.as_str()?).parent().map(Path::to_path_buf)
    }

    fn override_paths(&self) -> OverridePaths {
        OverridePaths::from_env(&self.env.mako_env(), self.configured_dll_dir())
    }

    /// The installed Flatpak apps with the state of MAKO's extension and overrides for the
    /// supported ones. Without Flatpak the list is empty.
    pub fn flatpak_status(&self) -> FlatpakDto {
        let runner: &dyn Runner = self.mako_backends.installer.as_ref();
        if !flatpak::flatpak_available(runner) {
            return FlatpakDto {
                flatpak_available: false,
                apps: Vec::new(),
            };
        }
        let records = flatpak_records(&self.state);
        let paths = self.override_paths();
        let apps = flatpak::list_apps(runner)
            .unwrap_or_default()
            .into_iter()
            .map(|app| {
                let relevant = flatpak::RELEVANT_APPS.contains(&app.app_id.as_str());
                let (extension, overrides) = if relevant {
                    (
                        extension_state(runner, &app.app_id),
                        override_state(runner, &app.app_id, &paths),
                    )
                } else {
                    (
                        FlatpakExtensionState::NotChecked,
                        FlatpakOverrideState::NotChecked,
                    )
                };
                FlatpakAppDto {
                    applied_by_us: records.contains_key(&app.app_id),
                    app_id: app.app_id,
                    name: app.name,
                    relevant,
                    extension,
                    overrides,
                }
            })
            .collect();
        FlatpakDto {
            flatpak_available: true,
            apps,
        }
    }

    /// Makes an app ready for MAKO: makes sure the Flatpak bundle asset that matches the
    /// installed renderer is in the component store (downloaded once, size and SHA-256
    /// checked), installs the extension the app's runtime needs, applies the overrides and
    /// records the ones it added (merged with an earlier record of the app) so
    /// [`Service::flatpak_undo`] can remove exactly those.
    pub fn flatpak_setup(
        &mut self,
        app_id: &str,
        progress: &mut dyn FnMut(FlatpakProgress),
    ) -> Result<FlatpakSetupReport, MakoExtraError> {
        let installer = self.mako_backends.installer.clone();
        let runner: &dyn Runner = installer.as_ref();
        if !flatpak::flatpak_available(runner) {
            return Err(FlatpakError::FlatpakMissing.into());
        }
        if !flatpak::list_apps(runner)?
            .iter()
            .any(|app: &FlatpakApp| app.app_id == app_id)
        {
            return Err(MakoExtraError::UnknownFlatpakApp(app_id.to_string()));
        }
        let component = self
            .mako_component
            .clone()
            .ok_or(MakoExtraError::NoManifestComponent)?;
        let version =
            installed_version(&self.mako_detect_extra()).ok_or(MakoExtraError::MakoNotInstalled)?;
        let asset = update::flatpak_asset(&component, &version).ok_or_else(|| {
            MakoExtraError::NoMatchingFlatpakBundle {
                installed: version.to_string(),
                pinned: component.version.clone(),
            }
        })?;
        let branch = flatpak::needed_branch(runner, app_id)?;

        // The store extracts archives; the bundle asset is an archive of bundles that the
        // Flatpak module extracts itself, so it is kept as the downloaded file.
        let raw = Asset {
            archive: ArchiveKind::None,
            members: Vec::new(),
            ..asset.clone()
        };
        let store = Store::new(self.data_dir().join("components"));
        store.install(
            FLATPAK_STORE_KEY,
            &component,
            &raw,
            self.mako_backends.opener.as_ref(),
            &mut |done, total| progress(FlatpakProgress::Downloading { done, total }),
        )?;
        let archive = store.path(FLATPAK_STORE_KEY, &component.version, &raw.name);

        progress(FlatpakProgress::InstallingExtension);
        let staging = self.data_dir().join("mako-flatpak-staging");
        if let Err(error) = std::fs::remove_dir_all(&staging)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("could not clear {}: {error}", staging.display());
        }
        let installed = flatpak::install_extensions_from_archive(
            &archive,
            &staging,
            std::slice::from_ref(&branch),
            runner,
        )?;

        progress(FlatpakProgress::ApplyingOverrides);
        let applied = flatpak::apply_overrides(runner, app_id, &self.override_paths())?;
        let report = FlatpakSetupReport {
            app_id: app_id.to_string(),
            branch,
            extension_reinstalled: installed.iter().any(|ext| ext.reinstalled),
            filesystem_added: plain_count(applied.filesystem.len()),
            environment_added: plain_count(applied.environment.len()),
        };
        let merged = match flatpak_records(&self.state).remove(app_id) {
            Some(mut earlier) => {
                for entry in applied.filesystem {
                    if !earlier.filesystem.iter().any(|e| e.path == entry.path) {
                        earlier.filesystem.push(entry);
                    }
                }
                for entry in applied.environment {
                    if !earlier.environment.iter().any(|e| e.name == entry.name) {
                        earlier.environment.push(entry);
                    }
                }
                earlier
            }
            None => applied,
        };
        if !merged.is_empty() {
            self.update_state(|state| set_flatpak_record(state, app_id, Some(merged)))?;
        }
        Ok(report)
    }

    /// Removes the overrides this tool recorded for the app, and only those (what the user had
    /// before is put back). MAKO's extension stays installed: the report says so. The record is
    /// forgotten when every command succeeded.
    pub fn flatpak_undo(&mut self, app_id: &str) -> Result<FlatpakUndoReport, MakoExtraError> {
        let record = flatpak_records(&self.state)
            .remove(app_id)
            .ok_or_else(|| MakoExtraError::NoFlatpakRecord(app_id.to_string()))?;
        let runner: &dyn Runner = self.mako_backends.installer.as_ref();
        flatpak::remove_overrides(runner, app_id, &record)?;
        self.update_state(|state| set_flatpak_record(state, app_id, None))?;
        Ok(FlatpakUndoReport {
            app_id: app_id.to_string(),
            filesystem_removed: plain_count(record.filesystem.len()),
            environment_removed: plain_count(record.environment.len()),
            extension_left_installed: true,
        })
    }

    fn mako_detect_extra(&self) -> install::Detection {
        install::detect(
            &self.env.mako_env(),
            Some(self.mako_backends.installer.as_ref()),
        )
    }

    // ---- Remote Play -----------------------------------------------------------------------

    /// What the Remote Play override looks like on disk, and whether this tool can undo it.
    pub fn remote_play_status(&self) -> RemotePlayDto {
        RemotePlayDto::new(
            remote_play::status(&self.env.mako_env()),
            remote_play_record(&self.state).is_some(),
        )
    }

    /// Sets up MAKO's Remote Play override and stores the record that undoes it. The refusals
    /// (unsupported host, Decky-managed, a stream running, files in the way, ...) come back as
    /// [`MakoExtraError::RemotePlay`] with nothing changed.
    ///
    /// Enabling again after Steam replaced the wrapper with a newer client installs the override
    /// over that client (see [`Service::remote_play_reapply`]).
    pub fn remote_play_enable(&mut self) -> Result<RemotePlayEnabled, MakoExtraError> {
        let env = self.env.mako_env();
        let runner = self.mako_backends.installer.as_ref();
        let record = match remote_play_record(&self.state) {
            Some(old) if remote_play::status(&env).steam_updated => {
                remote_play::reapply(&env, runner, &old)?.record
            }
            _ => remote_play::enable(&env, runner)?,
        };
        let enabled = RemotePlayEnabled {
            client: record.client.clone(),
            launcher: record.launcher.clone(),
            configuration: record.configuration.clone(),
        };
        self.update_state(|state| set_remote_play_record(state, Some(&record)))?;
        Ok(enabled)
    }

    /// MAKO 5.5: moves the override to the client Steam launches now, or installs it again over
    /// the newer client Steam put in place of the wrapper, and stores the new record. Needs the
    /// stored record ([`MakoExtraError::NoRemotePlayRecord`]). Nothing to do is
    /// [`RemotePlayReapplied::Unchanged`]; the refusals come back as
    /// [`MakoExtraError::RemotePlay`] with nothing changed.
    pub fn remote_play_reapply(&mut self) -> Result<RemotePlayReapplied, MakoExtraError> {
        let old = remote_play_record(&self.state).ok_or(MakoExtraError::NoRemotePlayRecord)?;
        match remote_play::reapply(
            &self.env.mako_env(),
            self.mako_backends.installer.as_ref(),
            &old,
        ) {
            Ok(done) => {
                self.update_state(|state| set_remote_play_record(state, Some(&done.record)))?;
                Ok(done.reason.into())
            }
            Err(RemotePlayError::NothingToReapply) => Ok(RemotePlayReapplied::Unchanged),
            Err(other) => Err(other.into()),
        }
    }

    /// Takes the Remote Play override out with the stored record and forgets the record.
    /// Refuses without a record (the override is not this tool's to remove).
    pub fn remote_play_disable(&mut self) -> Result<RemotePlayDisabled, MakoExtraError> {
        let record = remote_play_record(&self.state).ok_or(MakoExtraError::NoRemotePlayRecord)?;
        let outcome = remote_play::disable(
            &self.env.mako_env(),
            self.mako_backends.installer.as_ref(),
            &record,
        )?;
        self.update_state(|state| set_remote_play_record(state, None))?;
        Ok(outcome.into())
    }

    // ---- frame recording -------------------------------------------------------------------

    /// The recording mode armed by the game's launch options (`None`: not armed). Heroic and
    /// Lutris games keep no launch-options string: [`MakoExtraError::Unsupported`].
    pub fn recording_mode(&self, id: &GameId) -> Result<Option<RecordingMode>, MakoExtraError> {
        self.extra_game(id)?;
        let raw = self
            .launch_view(id)?
            .raw
            .ok_or(MakoExtraError::Unsupported {
                reason: UnsupportedFeature::LauncherHasNoRawOptions,
            })?;
        Ok(remote_play::recording_mode(&raw).map(Into::into))
    }

    /// Arms (`Some`) or disarms (`None`) frame recording for the game by editing the launch
    /// options of its Steam app or shortcut (everything else in the string, MAKO's wrapper
    /// and a `WINEDLLOVERRIDES` entry included, stays) and writing them through the launch
    /// layer's raw write (same routes and refusals as every launch change). Heroic and Lutris
    /// games keep no launch-options string: [`MakoExtraError::Unsupported`].
    pub fn set_recording(
        &mut self,
        id: &GameId,
        mode: Option<RecordingMode>,
    ) -> Result<(), MakoExtraError> {
        let game = self.extra_game(id)?;
        let steam_options = game.write_target().is_some_and(|target| {
            matches!(
                target.launch,
                crate::games::LaunchKind::SteamLaunchOptions
                    | crate::games::LaunchKind::ShortcutLaunchOptions
            )
        });
        if !steam_options {
            return Err(MakoExtraError::Unsupported {
                reason: UnsupportedFeature::LauncherHasNoRawOptions,
            });
        }
        let raw = self.launch_view(id)?.raw.unwrap_or_default();
        let mode = mode.map(|mode| match mode {
            RecordingMode::Burst => RecordMode::Burst,
            RecordingMode::Ring => RecordMode::Ring,
        });
        let options = remote_play::set_recording(&raw, mode);
        if options != raw {
            self.set_launch_options_raw(id, &options)?;
        }
        Ok(())
    }

    // ---- diagnostics -----------------------------------------------------------------------

    /// Collects diagnostics: MAKO's helper when it is installed (its output is written to
    /// `<out_dir>/mako-diagnostics.txt`), the basic report built from what this tool detects
    /// otherwise. The report can contain file paths.
    pub fn mako_diagnostics(&self, out_dir: &Path) -> Result<DiagnosticsDto, MakoExtraError> {
        let env = self.env.mako_env();
        let runner: &dyn Runner = self.mako_backends.installer.as_ref();
        if diagnostics::locate(&env).is_some() {
            let report = diagnostics::run(&env, runner, out_dir)?;
            return Ok(DiagnosticsDto {
                source: DiagnosticsSource::Helper,
                report_file: Some(report.archive_or_file),
                findings: report.summary.iter().map(Into::into).collect(),
                may_contain_paths: true,
            });
        }
        let report = diagnostics::collect_basic(&env, runner);
        Ok(DiagnosticsDto {
            source: DiagnosticsSource::Basic,
            report_file: None,
            findings: report.findings.iter().map(Into::into).collect(),
            may_contain_paths: true,
        })
    }

    // ---- Lossless Scaling ------------------------------------------------------------------

    fn find_lossless_dll(&self) -> Option<PathBuf> {
        let libraries = self
            .env
            .steam()
            .map(|steam| steam.library_folders())
            .unwrap_or_default();
        install::find_lossless_scaling(&libraries)
    }

    /// Where Lossless Scaling's DLL is, and whether MAKO's `[global].dll` names an existing
    /// file.
    pub fn lossless_scaling_status(&self) -> LosslessScalingStatus {
        let configured = MakoConfig::open(self.env.mako_config_dir())
            .ok()
            .and_then(|config| config.get_global("dll"))
            .and_then(|value| value.as_str().map(PathBuf::from))
            .is_some_and(|path| path.is_file());
        LosslessScalingStatus {
            found: self.find_lossless_dll(),
            configured_in_mako: configured,
        }
    }

    /// Writes the DLL found in the Steam libraries into `[global].dll` and saves the
    /// configuration through MAKO's validator (a rejected file leaves `conf.toml` as it was).
    /// Refuses when Lossless Scaling is not found or MAKO has no configuration.
    pub fn configure_lossless_scaling(&self) -> Result<LosslessScalingConfigured, MakoExtraError> {
        let dll = self
            .find_lossless_dll()
            .ok_or(MakoExtraError::LosslessScalingNotFound)?;
        let mut config = self.extra_config()?;
        let text = dll.to_string_lossy().into_owned();
        let same = config
            .get_global("dll")
            .is_some_and(|value| value.as_str() == Some(text.as_str()));
        if !same {
            config.set_global("dll", ConfValue::Str(text));
            config.save()?;
        }
        Ok(LosslessScalingConfigured {
            dll,
            changed: !same,
        })
    }
}

fn extension_state(runner: &dyn Runner, app_id: &str) -> FlatpakExtensionState {
    match flatpak::extension_status(runner, app_id) {
        Ok(ExtensionStatus::NotInstalled) => FlatpakExtensionState::NotInstalled,
        Ok(ExtensionStatus::Installed { version }) => FlatpakExtensionState::Installed { version },
        Ok(ExtensionStatus::Mismatch { installed, needed }) => {
            FlatpakExtensionState::Mismatch { installed, needed }
        }
        Err(FlatpakError::UnsupportedRuntime { .. } | FlatpakError::UnsupportedBranch(_)) => {
            FlatpakExtensionState::Unsupported
        }
        Err(_) => FlatpakExtensionState::Unknown,
    }
}

fn override_state(
    runner: &dyn Runner,
    app_id: &str,
    paths: &OverridePaths,
) -> FlatpakOverrideState {
    match flatpak::override_status(runner, app_id, paths) {
        Ok(status) if status.is_complete() => FlatpakOverrideState::Complete,
        Ok(status) if status.is_partial() => FlatpakOverrideState::Partial {
            present: plain_count(status.present.len()),
            missing: plain_count(status.missing.len()),
        },
        Ok(_) => FlatpakOverrideState::Absent,
        Err(_) => FlatpakOverrideState::Unknown,
    }
}
