//! The MAKO operations of the application service: status, Renderer install and removal, enabling
//! MAKO for a game, disabling it, importing a game that already has the wrapper, path sync after
//! a scan, per-game settings, the live state of running games and starting a game.
//!
//! Every operation that can fail on a precondition checks it before it changes anything: the
//! launcher script and `conf.toml` exist, the game can be found, and the launch settings can be
//! written (see [`launch_apply::check_writable`]). `mako_enable` saves the profile first and
//! then writes the wrapper; when the wrapper cannot be written the configuration files are put
//! back as they were, so nothing stays half applied.
//!
//! Port of `MAKO Assistant`'s `service.py` (`install`, `uninstall`, `sync_paths`,
//! `game_settings`, `apply_game_settings`): the same ordering of refusals and the same rules for
//! executables, aliases, the default profile and profiles the user deleted. Where the Python
//! returned prose the operations return typed reports ([`MakoWarning`], [`MakoSyncChange`], ...)
//! the UI translates.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fgsa_core::executables::{detect_executables, process_names};
use fgsa_core::fsx::{self, FsError};
use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_core::power::{self, PowerSource};
use fgsa_core::procscan::{self, ProcessInfo};
use fgsa_launchers::model::Store;
use fgsa_mako::config::{
    self, CommandRunner, ConfValue, DEFAULT_PROFILE_NAME, GameKey, GameProfile, HostRunner,
    MakoConfig, MakoConfigError,
};
use fgsa_mako::fg_shaders::{self, PreparationState};
use fgsa_mako::install::{
    self, ConfigStatus, DeckyPlugin, Detection, HostCommandRunner, InstallPolicy, MakoInstall,
    MakoInstallError,
};
use fgsa_mako::launch as mako_launch;
use fgsa_mako::runtime::{self, RunningGame, RuntimeSummary};
use fgsa_mako::settings::{
    self, Field, FieldKind, Generation, Section, SettingError, SettingValue, Values,
};
use fgsa_mako::shader_params;
use fgsa_mako::shaders::{self, ShaderError};
use fgsa_mako::update::{
    self, ConfigInit, ConfigInitError, ManagedBy, UpdateError, UpdateProgress, UpdateStatus,
};
use fgsa_mako::version::{Capabilities, installed_version};
use fgsa_steam::client::ClientError;
use fgsa_steam::shortcuts::shortcut_game_id;
use fgsa_updater::fetch::{Opener, UreqOpener};
use serde::{Deserialize, Serialize};
use serde_json::Map;
use ts_rs::TS;

use crate::combo::ComboWarning;
use crate::games::{Game, GameId, LaunchKind, ScanResult, SourceDetail};
use crate::launch_apply::{self, ApplyReport, LaunchChange, LaunchContext, LaunchError, path_dirs};
use crate::{MakoManaged, Service, ServiceEnv, ServiceError};

// ---------------------------------------------------------------------------------------------
// Backends and errors
// ---------------------------------------------------------------------------------------------

/// The programs and downloads MAKO operations use, injectable for tests.
#[derive(Clone)]
pub struct MakoBackends {
    /// Runs MAKO's installer and uninstaller (and `pacman -Q` for detection).
    pub installer: Arc<dyn install::Runner + Send + Sync>,
    /// Runs `mako-cli validate` before a configuration is kept.
    pub validator: Arc<dyn CommandRunner + Send + Sync>,
    /// Downloads the Renderer tarball.
    pub opener: Arc<dyn Opener + Send + Sync>,
}

impl MakoBackends {
    /// The real machine: the host bridge for programs, HTTPS for downloads.
    pub fn system(env: &ServiceEnv) -> Self {
        Self {
            installer: Arc::new(HostCommandRunner {
                host: env.host.clone(),
            }),
            validator: Arc::new(HostRunner::new(env.host.clone())),
            opener: Arc::new(UreqOpener),
        }
    }
}

/// Lets a shared runner be handed to [`MakoConfig::with_validator`].
struct SharedRunner(Arc<dyn CommandRunner + Send + Sync>);

impl CommandRunner for SharedRunner {
    fn run(&self, argv: &[String]) -> Result<CommandOutput, HostError> {
        self.0.run(argv)
    }
}

/// Why a MAKO operation was refused or failed. Nothing is left changed unless the variant says
/// otherwise.
#[derive(Debug, thiserror::Error)]
pub enum MakoError {
    /// No game with this id in the last scan.
    #[error("unknown game {0}")]
    UnknownGame(GameId),
    /// The game is listed but cannot be worked on (library offline, folder unknown, ...).
    #[error("{0} is not available")]
    GameUnavailable(GameId),
    /// `mako-launch` was not found: MAKO Renderer is not installed.
    #[error("mako-launch not found: {path}")]
    LauncherMissing {
        /// Where it is expected.
        path: PathBuf,
    },
    /// `conf.toml` does not exist: MAKO's UI has never been started.
    #[error("MAKO configuration not found: {path}")]
    ConfigMissing {
        /// The file.
        path: PathBuf,
    },
    /// MAKO's configuration could not be read, changed or validated.
    #[error(transparent)]
    Config(MakoConfigError),
    /// The game has no profile of its own in MAKO's configuration.
    #[error("{0} has no MAKO profile of its own")]
    NoGameProfile(GameId),
    /// The profile has no separate `handheld`/`docked` settings.
    #[error("the profile has no separate power settings")]
    NoPowerSets,
    /// A value was rejected before anything was written.
    #[error(transparent)]
    Settings(#[from] SettingError),
    /// The profile's shaders could not be switched off (the profile is back as it was).
    #[error(transparent)]
    Shaders(#[from] ShaderError),
    /// This tool already manages MAKO for the game.
    #[error("MAKO is already managed for {0}")]
    AlreadyManaged(GameId),
    /// The game's launch settings do not contain the MAKO wrapper: there is nothing to import.
    #[error("{0} has no MAKO wrapper to import")]
    NoWrapperToImport(GameId),
    /// No manifest component for MAKO Renderer is known (no update source loaded).
    #[error("no manifest entry for MAKO Renderer")]
    NoManifestComponent,
    /// Installing or updating the Renderer failed or was refused.
    #[error(transparent)]
    Update(#[from] UpdateError),
    /// Removing the Renderer failed or was refused.
    #[error(transparent)]
    Uninstall(#[from] MakoInstallError),
    /// The launch settings could not be written.
    #[error(transparent)]
    Launch(#[from] LaunchError),
    /// Steam could not be asked to start a game.
    #[error(transparent)]
    Client(#[from] ClientError),
    /// A launcher could not be started.
    #[error(transparent)]
    Host(#[from] HostError),
    /// The state file could not be written.
    #[error(transparent)]
    State(#[from] ServiceError),
}

impl From<MakoConfigError> for MakoError {
    fn from(error: MakoConfigError) -> Self {
        match error {
            MakoConfigError::LauncherMissing(path) => MakoError::LauncherMissing { path },
            MakoConfigError::ConfMissing(path) => MakoError::ConfigMissing { path },
            other => MakoError::Config(other),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// DTOs (TypeScript bindings in packages/ui/src/generated)
// ---------------------------------------------------------------------------------------------

/// Which kind of install of MAKO Renderer was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoInstallKind {
    /// The standalone install in `~/.local`.
    Native,
    /// The system package (`mako-renderer-bin`).
    SystemPackage,
    /// Managed by the MAKO Decky plugin.
    DeckyMako,
    /// Managed by Decky MultiFrameGen.
    DeckyMultiFrameGen,
    /// Decky payload files whose plugin was removed.
    DeckyUnknown,
}

/// One install of MAKO Renderer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoInstallInfo {
    /// What kind of install.
    pub kind: MakoInstallKind,
    /// Its version, when known.
    pub version: Option<String>,
    /// Every required file is present.
    pub complete: bool,
    /// MAKO's own installer manages it (standalone installs only).
    pub managed: bool,
}

/// A Decky plugin that manages the Renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoDeckyPlugin {
    /// MAKO Decky.
    MakoDecky,
    /// Decky MultiFrameGen.
    DeckyMultiFrameGen,
    /// The plugin is gone, its payload remains.
    Unknown,
}

impl From<DeckyPlugin> for MakoDeckyPlugin {
    fn from(plugin: DeckyPlugin) -> Self {
        match plugin {
            DeckyPlugin::MakoDecky => MakoDeckyPlugin::MakoDecky,
            DeckyPlugin::DeckyMultiFrameGen => MakoDeckyPlugin::DeckyMultiFrameGen,
            DeckyPlugin::Unknown => MakoDeckyPlugin::Unknown,
        }
    }
}

/// What this tool may do about the Renderer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoPolicy {
    /// Nothing is installed: it may be installed.
    CanInstall,
    /// A standalone install managed by MAKO's installer: it may be updated.
    CanUpdate {
        /// The installed version, when known.
        installed: Option<String>,
    },
    /// The system package owns it: update through the package manager.
    ManagedBySystemPackage {
        /// The installed version, when known.
        version: Option<String>,
    },
    /// A Decky plugin manages it.
    ManagedByDecky {
        /// Which plugin.
        plugin: MakoDeckyPlugin,
    },
    /// A standalone and a Decky-managed install both exist.
    Conflict {
        /// Which plugin.
        plugin: MakoDeckyPlugin,
    },
    /// Files exist but nothing establishes who owns them: do not write.
    UnknownOwner,
}

impl From<&InstallPolicy> for MakoPolicy {
    fn from(policy: &InstallPolicy) -> Self {
        match policy {
            InstallPolicy::CanInstall => MakoPolicy::CanInstall,
            InstallPolicy::CanUpdate { installed } => MakoPolicy::CanUpdate {
                installed: installed.clone(),
            },
            InstallPolicy::ManagedBySystemPackage { version } => {
                MakoPolicy::ManagedBySystemPackage {
                    version: version.clone(),
                }
            }
            InstallPolicy::ManagedByDecky { plugin } => MakoPolicy::ManagedByDecky {
                plugin: (*plugin).into(),
            },
            InstallPolicy::Conflict { plugin, .. } => MakoPolicy::Conflict {
                plugin: (*plugin).into(),
            },
            InstallPolicy::UnknownOwner => MakoPolicy::UnknownOwner,
        }
    }
}

/// Who manages an install this tool must not touch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoManager {
    /// The system package.
    SystemPackage {
        /// Installed version, when known.
        installed: Option<String>,
    },
    /// A Decky plugin.
    Decky {
        /// Which plugin.
        plugin: MakoDeckyPlugin,
        /// Installed version, when known.
        installed: Option<String>,
    },
}

/// How the installed Renderer compares with the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoUpdate {
    /// No manifest entry is loaded, so nothing was compared.
    NotChecked,
    /// Nothing is installed.
    NotInstalled {
        /// The manifest has a tarball this tool can install.
        can_install: bool,
    },
    /// The installed version is the manifest's or newer.
    UpToDate,
    /// The manifest pins a newer version.
    UpdateAvailable {
        /// Installed version, when it could be read.
        installed: Option<String>,
        /// The manifest's version.
        target: String,
    },
    /// GitHub has a newer renderer than the manifest pins (informational).
    NewerUpstream {
        /// The newest published version.
        latest: String,
    },
    /// Someone else manages the install.
    ManagedElsewhere {
        /// Who.
        by: MakoManager,
    },
    /// Detection found a state in which this tool must not write.
    Blocked {
        /// Why.
        policy: MakoPolicy,
    },
    /// The manifest's own version is not a version.
    ManifestVersionInvalid {
        /// The text found.
        version: String,
    },
}

fn version_text(version: Option<&fgsa_mako::version::MakoVersion>) -> Option<String> {
    version.map(ToString::to_string)
}

impl From<&UpdateStatus> for MakoUpdate {
    fn from(status: &UpdateStatus) -> Self {
        match status {
            UpdateStatus::NotInstalled { can_install } => MakoUpdate::NotInstalled {
                can_install: *can_install,
            },
            UpdateStatus::UpToDate => MakoUpdate::UpToDate,
            UpdateStatus::UpdateAvailable { installed, target } => MakoUpdate::UpdateAvailable {
                installed: version_text(installed.as_ref()),
                target: target.to_string(),
            },
            UpdateStatus::NewerUpstream { latest } => MakoUpdate::NewerUpstream {
                latest: latest.to_string(),
            },
            UpdateStatus::ManagedElsewhere { by } => MakoUpdate::ManagedElsewhere {
                by: match by {
                    ManagedBy::SystemPackage { installed, .. } => MakoManager::SystemPackage {
                        installed: version_text(installed.as_ref()),
                    },
                    ManagedBy::Decky { plugin, installed } => MakoManager::Decky {
                        plugin: (*plugin).into(),
                        installed: version_text(installed.as_ref()),
                    },
                },
            },
            UpdateStatus::Blocked { policy } => MakoUpdate::Blocked {
                policy: policy.into(),
            },
            UpdateStatus::ManifestVersionInvalid { version } => {
                MakoUpdate::ManifestVersionInvalid {
                    version: version.clone(),
                }
            }
        }
    }
}

/// State of MAKO's `conf.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoConfigState {
    /// The file does not exist yet.
    Missing,
    /// It exists and has the default profile `mako`.
    DefaultProfilePresent,
    /// It exists without a profile named `mako` (written by MAKO's own UI).
    DefaultProfileAbsent,
    /// It exists but cannot be read.
    Unreadable,
}

impl From<ConfigStatus> for MakoConfigState {
    fn from(status: ConfigStatus) -> Self {
        match status {
            ConfigStatus::NeedsFirstRunOfMakoUi => MakoConfigState::Missing,
            ConfigStatus::DefaultProfilePresent => MakoConfigState::DefaultProfilePresent,
            ConfigStatus::DefaultProfileAbsent => MakoConfigState::DefaultProfileAbsent,
            ConfigStatus::Unreadable => MakoConfigState::Unreadable,
        }
    }
}

/// The Renderer generation, which decides which settings exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoGeneration {
    /// 4.0 (the baseline, also assumed when the version is unknown).
    V4_0,
    /// 4.5.
    V4_5,
    /// 4.6.
    V4_6,
    /// 5.0.
    V5_0,
    /// 5.5.
    V5_5,
}

impl From<Generation> for MakoGeneration {
    fn from(generation: Generation) -> Self {
        match generation {
            Generation::V4_0 => MakoGeneration::V4_0,
            Generation::V4_5 => MakoGeneration::V4_5,
            Generation::V4_6 => MakoGeneration::V4_6,
            Generation::V5_0 => MakoGeneration::V5_0,
            Generation::V5_5 => MakoGeneration::V5_5,
        }
    }
}

/// What the installed Renderer supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoCapabilities {
    /// The MAKO FG model (5.0+).
    pub mako_fg: bool,
    /// Separate `handheld`/`docked` settings (4.5+).
    pub power_sets: bool,
    /// The GPU headroom setting (4.5+).
    pub gpu_headroom: bool,
    /// Adaptive mode can follow the refresh rate (4.6+).
    pub adaptive_target_refresh_rate: bool,
    /// The HDR quality setting (4.6+).
    pub hdr_quality: bool,
    /// The mailbox presentation switch (5.0+).
    pub mailbox_presentation_compatibility: bool,
}

impl From<Capabilities> for MakoCapabilities {
    fn from(c: Capabilities) -> Self {
        Self {
            mako_fg: c.mako_fg,
            power_sets: c.power_sets,
            gpu_headroom: c.gpu_headroom,
            adaptive_target_refresh_rate: c.adaptive_target_refresh_rate,
            hdr_quality: c.hdr_quality,
            mailbox_presentation_compatibility: c.mailbox_presentation_compatibility,
        }
    }
}

/// Everything the MAKO page shows about the Renderer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoStatusDto {
    /// Some install of MAKO Renderer exists.
    pub installed: bool,
    /// Every install found.
    pub installs: Vec<MakoInstallInfo>,
    /// What this tool may do about it.
    pub policy: MakoPolicy,
    /// The version in use, when known.
    pub version: Option<String>,
    /// Its generation (`None` when the version is unknown).
    pub generation: Option<MakoGeneration>,
    /// What it supports (the 4.0 baseline when the version is unknown).
    pub capabilities: MakoCapabilities,
    /// How it compares with the manifest.
    pub update: MakoUpdate,
    /// State of `conf.toml`.
    pub config: MakoConfigState,
    /// The `mako-launch` script that would be used.
    pub launcher: Option<PathBuf>,
    /// The `mako-cli` that validates saved configurations; without it saves are not validated.
    pub cli: Option<PathBuf>,
    /// Lossless Scaling's DLL (for the LSFG models), when installed.
    pub lossless_scaling: Option<PathBuf>,
    /// Size in bytes of the native renderer download in the manifest component the service
    /// holds (`None` without a component or without a native asset).
    #[serde(default)]
    #[ts(optional, type = "number | null")]
    pub download_size: Option<u64>,
    /// Size in bytes of the Flatpak bundle download in that component.
    #[serde(default)]
    #[ts(optional, type = "number | null")]
    pub flatpak_bundle_size: Option<u64>,
}

/// The initial `conf.toml` step of an install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoInitialConfig {
    /// `conf.toml` was written and MAKO accepted it.
    Created,
    /// It already existed and was left alone.
    AlreadyExists,
    /// No `mako-cli` was found to validate the file with: none was written.
    ValidatorMissing,
    /// `mako-cli` could not be run.
    ValidatorFailed,
    /// MAKO rejected the file.
    Rejected {
        /// What `mako-cli` printed (for the log).
        details: String,
    },
    /// Writing failed.
    WriteFailed,
}

impl From<&Result<ConfigInit, ConfigInitError>> for MakoInitialConfig {
    fn from(result: &Result<ConfigInit, ConfigInitError>) -> Self {
        match result {
            Ok(ConfigInit::Created { .. }) => MakoInitialConfig::Created,
            Ok(ConfigInit::AlreadyExists { .. }) => MakoInitialConfig::AlreadyExists,
            Err(ConfigInitError::ValidatorMissing) => MakoInitialConfig::ValidatorMissing,
            Err(ConfigInitError::Runner(_)) => MakoInitialConfig::ValidatorFailed,
            Err(ConfigInitError::Rejected { details }) => MakoInitialConfig::Rejected {
                details: details.clone(),
            },
            Err(ConfigInitError::Fs(_)) => MakoInitialConfig::WriteFailed,
        }
    }
}

/// Where the preparation of MAKO FG's shaders stands (5.5+).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoFgShaderState {
    /// No usable record: the shaders compile at the next game launch.
    NotPrepared,
    /// A preparation is running.
    Preparing,
    /// The shaders are prepared.
    Ready,
    /// The last preparation failed.
    Failed,
    /// This Renderer build has no MAKO FG support.
    Unavailable,
}

impl From<PreparationState> for MakoFgShaderState {
    fn from(state: PreparationState) -> Self {
        match state {
            PreparationState::NotPrepared => MakoFgShaderState::NotPrepared,
            PreparationState::Preparing => MakoFgShaderState::Preparing,
            PreparationState::Ready => MakoFgShaderState::Ready,
            PreparationState::Failed => MakoFgShaderState::Failed,
            PreparationState::Unavailable => MakoFgShaderState::Unavailable,
        }
    }
}

/// The saved preparation of MAKO FG's shaders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoFgShadersDto {
    /// Where it stands.
    pub state: MakoFgShaderState,
    /// Steps done.
    pub completed_steps: u32,
    /// Steps in all.
    pub total_steps: u32,
    /// How long the last finished preparation took.
    pub seconds: Option<f64>,
    /// When it finished (Unix seconds).
    #[ts(type = "number | null")]
    pub finished_at: Option<u64>,
    /// What failed, in the Renderer's own words (for `failed` and `unavailable`).
    pub error: Option<String>,
}

/// What asking for a preparation of MAKO FG's shaders did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoFgShaderStart {
    /// `mako-cli prepare-mako-fg` was started in the background (it returns at once when the
    /// record already matches the install, or when another preparation is running).
    Started,
    /// `mako-cli` was not found: MAKO Renderer is not installed.
    NotInstalled,
    /// The installed Renderer is older than 5.5 and has no shader preparation.
    NeedsNewerRenderer,
}

/// What installing or updating the Renderer did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoInstallReport {
    /// The version before (`None` for a fresh install).
    pub from: Option<String>,
    /// The version now installed.
    pub to: String,
    /// The initial configuration step; the Renderer is installed whatever it says.
    pub config: MakoInitialConfig,
}

/// What removing the Renderer did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoUninstallReport {
    /// MAKO's configuration folder still exists (profiles were kept).
    pub configuration_kept: bool,
    /// Games this tool manages MAKO for: their launch settings still name the removed launcher
    /// until MAKO is disabled for them.
    pub managed_games: Vec<GameId>,
}

/// A thing the user should know after enabling or importing MAKO for a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum MakoWarning {
    /// No executable of the game was found: the wrapper is set but no profile could be made.
    NoExecutable,
    /// The default profile claimed the game's executables; they were handed to the game's own
    /// profile.
    ReleasedFromDefault {
        /// The executables released.
        processes: Vec<String>,
        /// The default profile.
        default_profile: String,
        /// The game's profile.
        profile: String,
    },
    /// Another game's profile matches some of the same executables.
    SharedWithOtherProfile {
        /// The other profile.
        profile: String,
        /// The executables both match.
        processes: Vec<String>,
    },
}

/// What [`Service::mako_enable`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoEnableReport {
    /// The game.
    pub game: GameId,
    /// Its profile (`None` when no executable was found).
    pub profile: Option<String>,
    /// The profile was created (else an existing one was refreshed).
    pub profile_created: bool,
    /// The executables the profile matches now (detected ones and the user's aliases).
    pub processes: Vec<String>,
    /// The executables detected.
    pub executables: Vec<PathBuf>,
    /// Things to tell the user.
    pub warnings: Vec<MakoWarning>,
    /// How the wrapper was written.
    pub launch: ApplyReport,
    /// The game's upscaling slot generates frames too (ANR FG, or HelixSR with its frame
    /// generation on): allowed, but the UI warns.
    pub combo_warning: Option<ComboWarning>,
}

/// What [`Service::mako_disable`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoDisableReport {
    /// The game.
    pub game: GameId,
    /// How the wrapper was taken out (every source that had one).
    pub launch: Vec<ApplyReport>,
    /// The profile that was removed (`None` when it was kept or there was none).
    pub profile_removed: Option<String>,
}

/// What [`Service::mako_import`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoImportReport {
    /// The game.
    pub game: GameId,
    /// Its profile (`None` when none exists and no executable was found).
    pub profile: Option<String>,
    /// The profile was created by the import.
    pub profile_created: bool,
    /// The executables detected.
    pub executables: Vec<PathBuf>,
    /// Things to tell the user.
    pub warnings: Vec<MakoWarning>,
}

/// One game whose executables [`Service::mako_sync_paths`] refreshed or whose default-profile
/// conflict it resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoSyncChange {
    /// The game.
    pub game: GameId,
    /// Its title.
    pub name: String,
    /// The profile's executables before.
    pub before: Vec<String>,
    /// The profile's executables after (user aliases are kept).
    pub after: Vec<String>,
    /// The executable paths before.
    pub old_paths: Vec<PathBuf>,
    /// The executable paths now.
    pub new_paths: Vec<PathBuf>,
    /// The game's profile.
    pub profile: String,
    /// Executables taken out of the default profile.
    pub released: Vec<String>,
}

impl MakoSyncChange {
    /// True when the executables of the game moved or changed.
    pub fn paths_changed(&self) -> bool {
        self.before != self.after || self.old_paths != self.new_paths
    }
}

/// The settings of one game's profile: the schema (for the installed generation), the values
/// shown and the power sets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MakoSettingsDto {
    /// The game.
    pub game: GameId,
    /// Its profile.
    pub profile: String,
    /// The renderer generation the schema was filtered for.
    pub generation: Generation,
    /// What the renderer supports.
    pub capabilities: Capabilities,
    /// Sections and fields (visibility and enabled rules are evaluated by the UI against
    /// `values`).
    pub sections: Vec<Section>,
    /// The values shown for `power_set`: its own, else the profile's, the default profile's and
    /// MAKO's defaults.
    pub values: Values,
    /// The set `values` shows.
    pub power_set: settings::PowerSet,
    /// The sets the profile has (only the base set without separate power settings).
    pub power_sets: Vec<settings::PowerSet>,
    /// The set MAKO Renderer uses right now (the base set on a desktop).
    pub active_power: settings::PowerSet,
}

/// What [`Service::mako_apply_settings`] wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoSettingsApplied {
    /// The profile written.
    pub profile: String,
    /// The set written.
    #[ts(type = "\"base\" | \"handheld\" | \"docked\"")]
    pub power_set: settings::PowerSet,
    /// The profile keys whose value changed (empty: nothing was written).
    pub changed: Vec<String>,
    /// Some changed setting takes effect at the next game start.
    pub needs_restart: bool,
}

/// What [`Service::mako_reset_settings`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MakoSettingsReset {
    /// The profile reset.
    pub profile: String,
    /// The profile keys whose value changed or that were added.
    pub changed: Vec<String>,
    /// The profile's separate `handheld`/`docked` settings were removed.
    pub power_sets_removed: bool,
    /// Shaders of the profile were switched off (their registrations and parameters stay).
    pub shaders_cleared: bool,
    /// Some changed setting takes effect at the next game start.
    pub needs_restart: bool,
}

/// A running game and what MAKO is doing in it, for the 3-second poll.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MakoRuntimeDto {
    /// The game.
    pub game: GameId,
    /// The pids of the processes the state was read from.
    pub pids: Vec<u32>,
    /// What the MAKO layer reports.
    pub summary: RuntimeSummary,
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

struct MakoLauncher {
    path: PathBuf,
    /// The file can be seen from here (a launcher on the host's `PATH` cannot inside Flatpak).
    visible: bool,
}

fn locate_launcher(env: &ServiceEnv) -> Option<MakoLauncher> {
    if let Some(path) = mako_launch::find_mako_launch(&env.home, &path_dirs(env)) {
        return Some(MakoLauncher {
            path,
            visible: true,
        });
    }
    if env.host.in_flatpak
        && let Some(path) = env.host.which("mako-launch")
    {
        return Some(MakoLauncher {
            path,
            visible: false,
        });
    }
    None
}

fn to_config(set: settings::PowerSet) -> config::PowerSet {
    match set {
        settings::PowerSet::Base => config::PowerSet::Base,
        settings::PowerSet::Handheld => config::PowerSet::Handheld,
        settings::PowerSet::Docked => config::PowerSet::Docked,
    }
}

fn from_source(source: PowerSource) -> settings::PowerSet {
    match source {
        PowerSource::Base => settings::PowerSet::Base,
        PowerSource::Handheld => settings::PowerSet::Handheld,
        PowerSource::Docked => settings::PowerSet::Docked,
    }
}

fn conf_value(value: &SettingValue) -> ConfValue {
    match value {
        SettingValue::Bool(b) => ConfValue::Bool(*b),
        SettingValue::Int(i) => ConfValue::Int(*i),
        SettingValue::Float(f) => ConfValue::Float(*f),
        SettingValue::Str(s) => ConfValue::Str(s.clone()),
    }
}

/// The plain values of a profile table as settings values.
fn read_values(config: &MakoConfig, profile: &str, set: config::PowerSet) -> Values {
    config
        .values(profile, set)
        .into_iter()
        .filter_map(|(key, value)| {
            let setting = if let Some(b) = value.as_bool() {
                SettingValue::Bool(b)
            } else if let Some(i) = value.as_integer() {
                SettingValue::Int(i)
            } else if let Some(f) = value.as_float() {
                SettingValue::Float(f)
            } else {
                SettingValue::Str(value.as_str()?.to_owned())
            };
            Some((key, setting))
        })
        .collect()
}

/// The executables of a game: detected in its folder, else (non-Steam games) the executable its
/// source names.
fn game_executables(game: &Game) -> Vec<PathBuf> {
    let Some(folder) = game.folder.as_deref() else {
        return Vec::new();
    };
    let mut paths = detect_executables(folder, &game.launch_entries);
    if paths.is_empty() {
        let own = game
            .write_target()
            .into_iter()
            .chain(game.sources.iter())
            .find_map(|source| match &source.detail {
                SourceDetail::Launcher { game } => game.executable.clone(),
                SourceDetail::Shortcut { shortcut, .. } => {
                    Some(PathBuf::from(&shortcut.exe)).filter(|p| p.extension().is_some())
                }
                SourceDetail::Steam { .. } => None,
            })
            .filter(|exe| exe.is_file() && !process_names(std::slice::from_ref(exe)).is_empty());
        paths.extend(own);
    }
    paths
}

/// The key a game's profile is recorded under: the one an existing profile uses, else the
/// preferred one.
fn profile_key(config: &MakoConfig, game: &Game) -> GameKey {
    game.mako_keys()
        .into_iter()
        .find(|key| config.profile_for_game(key).is_some())
        .unwrap_or_else(|| game.mako_key())
}

fn game_profile(config: &MakoConfig, game: &Game) -> Result<GameProfile, MakoError> {
    game.mako_keys()
        .iter()
        .find_map(|key| config.profile_for_game(key))
        .filter(|profile| profile.name != DEFAULT_PROFILE_NAME)
        .ok_or_else(|| MakoError::NoGameProfile(game.id.clone()))
}

/// The profile files as they were, to put back when a later step fails.
struct ConfigBackup {
    files: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl ConfigBackup {
    fn take(config: &MakoConfig) -> Self {
        let read = |path: PathBuf| {
            let bytes = std::fs::read(&path).ok();
            (path, bytes)
        };
        Self {
            files: vec![read(config.conf_path()), read(config.metadata_path())],
        }
    }

    fn restore(&self) {
        for (path, bytes) in &self.files {
            let result = match bytes {
                Some(bytes) => fsx::atomic_write(path, bytes),
                None => std::fs::remove_file(path).map_err(|source| FsError::Io {
                    path: path.clone(),
                    source,
                }),
            };
            if let Err(error) = result {
                log::warn!("could not restore {}: {error}", path.display());
            }
        }
    }
}

/// What a path sync learned about one managed game, applied to the state once the
/// configuration is saved.
struct ManagedUpdate {
    game: GameId,
    /// The profile name when the sync made or refreshed the profile.
    profile: Option<String>,
    executables: Vec<PathBuf>,
    folder: PathBuf,
}

/// What making or finding the game's profile did.
struct ProfileWork {
    name: Option<String>,
    created: bool,
    warnings: Vec<MakoWarning>,
    changed_config: bool,
}

// ---------------------------------------------------------------------------------------------
// Service
// ---------------------------------------------------------------------------------------------

impl Service {
    /// Replaces the programs and downloads MAKO operations use; tests inject fakes.
    pub fn set_mako_backends(&mut self, backends: MakoBackends) {
        self.mako_backends = backends;
    }

    /// Sets the manifest component of MAKO Renderer (`components.mako-renderer`): the version to
    /// install and the update source for [`Service::mako_status`].
    pub fn set_mako_component(
        &mut self,
        component: Option<fgsa_updater::manifest::ComponentEntry>,
    ) {
        self.mako_component = component;
    }

    fn mako_detect(&self) -> Detection {
        install::detect(
            &self.env.mako_env(),
            Some(self.mako_backends.installer.as_ref()),
        )
    }

    /// Opens MAKO's configuration with the validator attached (saves are checked by
    /// `mako-cli validate` when it exists). With `need_launcher` it also refuses when
    /// `mako-launch` is missing, as the Python `require_mako` does.
    fn open_mako_config(&self, need_launcher: Option<&Path>) -> Result<MakoConfig, MakoError> {
        let dir = self.env.mako_config_dir();
        let config = match need_launcher {
            Some(launcher) => MakoConfig::require_mako(&dir, launcher)?,
            None => MakoConfig::open(&dir)?,
        };
        Ok(
            match mako_launch::find_mako_cli(&self.env.home, &path_dirs(&self.env)) {
                Some(cli) => {
                    config.with_validator(cli, SharedRunner(self.mako_backends.validator.clone()))
                }
                None => config,
            },
        )
    }

    /// The launcher and the configuration for an operation that writes the wrapper: refuses
    /// before anything changed when MAKO is not installed or has never been set up.
    fn require_mako(&self) -> Result<(MakoConfig, PathBuf), MakoError> {
        let launcher = locate_launcher(&self.env).ok_or_else(|| MakoError::LauncherMissing {
            path: mako_launch::default_mako_launch(&self.env.home),
        })?;
        let config = self.open_mako_config(launcher.visible.then_some(launcher.path.as_path()))?;
        Ok((config, launcher.path))
    }

    fn mako_game(&self, id: &GameId, needs_folder: bool) -> Result<Game, MakoError> {
        let game = self
            .game(id)
            .cloned()
            .ok_or_else(|| MakoError::UnknownGame(id.clone()))?;
        if game.write_target().is_none() {
            return Err(LaunchError::NoWriteTarget.into());
        }
        if needs_folder && !game.is_available() {
            return Err(MakoError::GameUnavailable(id.clone()));
        }
        Ok(game)
    }

    // ---- Renderer ------------------------------------------------------------------------

    /// What the MAKO page shows: detection and policy, the installed version and its
    /// capabilities, the update status against the manifest component, the configuration state
    /// and Lossless Scaling.
    pub fn mako_status(&self) -> MakoStatusDto {
        let env = self.env.mako_env();
        let detection = self.mako_detect();
        let policy = install::policy(&detection);
        let version = installed_version(&detection);
        let update = match &self.mako_component {
            Some(component) => MakoUpdate::from(&update::check(&detection, component, None)),
            None => MakoUpdate::NotChecked,
        };
        let installs = detection
            .installs
            .iter()
            .map(|found| match found {
                MakoInstall::Native {
                    version,
                    complete,
                    managed,
                    ..
                } => MakoInstallInfo {
                    kind: MakoInstallKind::Native,
                    version: version.clone(),
                    complete: *complete,
                    managed: *managed,
                },
                MakoInstall::SystemPackage { version } => MakoInstallInfo {
                    kind: MakoInstallKind::SystemPackage,
                    version: version.clone(),
                    complete: true,
                    managed: false,
                },
                MakoInstall::DeckyManaged {
                    plugin,
                    version,
                    payload_present,
                } => MakoInstallInfo {
                    kind: match plugin {
                        DeckyPlugin::MakoDecky => MakoInstallKind::DeckyMako,
                        DeckyPlugin::DeckyMultiFrameGen => MakoInstallKind::DeckyMultiFrameGen,
                        DeckyPlugin::Unknown => MakoInstallKind::DeckyUnknown,
                    },
                    version: version.clone(),
                    complete: *payload_present,
                    managed: false,
                },
            })
            .collect();
        let libraries: Vec<PathBuf> = self
            .env
            .steam()
            .map(|steam| steam.library_folders())
            .unwrap_or_default();
        MakoStatusDto {
            installed: detection.has_renderer(),
            installs,
            policy: MakoPolicy::from(&policy),
            generation: version.map(|v| v.generation().into()),
            capabilities: version
                .map_or_else(Capabilities::baseline, |v| v.capabilities())
                .into(),
            version: version_text(version.as_ref()),
            update,
            config: install::ensure_default_config(&env).into(),
            launcher: locate_launcher(&self.env).map(|l| l.path),
            cli: mako_launch::find_mako_cli(&self.env.home, &path_dirs(&self.env)),
            lossless_scaling: install::find_lossless_scaling(&libraries),
            download_size: self
                .mako_component
                .as_ref()
                .and_then(update::native_asset)
                .map(|asset| asset.size),
            flatpak_bundle_size: self.mako_component.as_ref().and_then(|component| {
                component
                    .assets
                    .iter()
                    .find(|asset| {
                        asset
                            .when
                            .as_ref()
                            .and_then(|when| when.get("kind"))
                            .is_some_and(|kind| kind == "flatpak")
                    })
                    .map(|asset| asset.size)
            }),
        }
    }

    /// Installs or updates the standalone Renderer to the manifest's version and creates the
    /// initial `conf.toml` when there is none. Refuses (nothing downloaded or written) without a
    /// manifest component and when the detected install must not be touched.
    pub fn mako_install_or_update(
        &mut self,
        progress: &mut dyn FnMut(UpdateProgress),
    ) -> Result<MakoInstallReport, MakoError> {
        let component = self
            .mako_component
            .clone()
            .ok_or(MakoError::NoManifestComponent)?;
        let report = update::update_native(
            &self.env.mako_env(),
            &component,
            &self.data_dir(),
            self.mako_backends.opener.as_ref(),
            self.mako_backends.installer.as_ref(),
            progress,
        )?;
        // Compile MAKO FG's shaders now rather than at the first game launch. The install is
        // done whatever happens here.
        match self.mako_prepare_fg_shaders() {
            Ok(MakoFgShaderStart::Started) => {
                log::info!("MAKO FG shader preparation started after the install");
            }
            Ok(other) => {
                log::info!("MAKO FG shader preparation not started after the install: {other:?}");
            }
            Err(error) => {
                log::warn!("could not start MAKO FG shader preparation: {error}");
            }
        }
        Ok(MakoInstallReport {
            from: version_text(report.from.as_ref()),
            to: report.to.to_string(),
            config: (&report.config).into(),
        })
    }

    /// The saved preparation of MAKO FG's shaders (`prepared.json` in the shared cache below the
    /// user's home). A missing, damaged or interrupted record is `not_prepared`.
    pub fn mako_fg_shaders(&self) -> MakoFgShadersDto {
        let status = fg_shaders::read_status(&self.env.home);
        MakoFgShadersDto {
            state: status.state.into(),
            completed_steps: status.completed_steps,
            total_steps: status.total_steps,
            seconds: status.seconds,
            finished_at: status.finished_at,
            error: status.error,
        }
    }

    /// Starts `mako-cli prepare-mako-fg --background` of the installed Renderer, detached: it
    /// compiles MAKO FG's shaders into the cache the games share and returns at once when the
    /// record already matches the install or another preparation runs. Does not wait for it.
    /// Starts nothing without `mako-cli` or below generation 5.5. A program that cannot be
    /// started is [`MakoError::Host`].
    pub fn mako_prepare_fg_shaders(&self) -> Result<MakoFgShaderStart, MakoError> {
        let Some(cli) = mako_launch::find_mako_cli(&self.env.home, &path_dirs(&self.env)) else {
            return Ok(MakoFgShaderStart::NotInstalled);
        };
        let generation = installed_version(&self.mako_detect()).map(|version| version.generation());
        if !generation.is_some_and(fg_shaders::supported) {
            return Ok(MakoFgShaderStart::NeedsNewerRenderer);
        }
        self.actions
            .spawn(&fg_shaders::prepare_argv(&cli, &self.env.home))?;
        Ok(MakoFgShaderStart::Started)
    }

    /// Removes the standalone Renderer with its own uninstaller. Profiles and MAKO's
    /// configuration folder are kept unless `purge_configuration` is set. The report lists the
    /// games this tool manages MAKO for, whose launch settings still name the launcher.
    pub fn mako_uninstall(
        &mut self,
        purge_configuration: bool,
    ) -> Result<MakoUninstallReport, MakoError> {
        let report = install::uninstall_native(
            &self.env.mako_env(),
            self.mako_backends.installer.as_ref(),
            purge_configuration,
        )?;
        Ok(MakoUninstallReport {
            configuration_kept: report.configuration_kept,
            managed_games: self
                .state
                .games
                .iter()
                .filter(|(_, record)| record.mako.is_some())
                .map(|(id, _)| id.clone())
                .collect(),
        })
    }

    // ---- per game ------------------------------------------------------------------------

    /// Creates or refreshes the game's profile for the detected process names, hands the
    /// executables over from the default profile and collects the warnings. Changes `config` in
    /// memory only.
    fn prepare_profile(
        config: &mut MakoConfig,
        game: &Game,
        names: &[String],
    ) -> Result<ProfileWork, MakoError> {
        let key = profile_key(config, game);
        if names.is_empty() {
            return Ok(ProfileWork {
                name: None,
                created: false,
                warnings: vec![MakoWarning::NoExecutable],
                changed_config: false,
            });
        }
        let template = update::ensure_default_profile(config);
        let (name, created) = config.upsert_game(&key, &game.title, names, template.template())?;
        let released = config.release_default_matches(&key);
        let mut warnings = Vec::new();
        if !released.is_empty() {
            warnings.push(MakoWarning::ReleasedFromDefault {
                processes: released,
                default_profile: DEFAULT_PROFILE_NAME.to_owned(),
                profile: name.clone(),
            });
        }
        for (profile, processes) in config.shared_with_other_profiles(&key) {
            warnings.push(MakoWarning::SharedWithOtherProfile { profile, processes });
        }
        Ok(ProfileWork {
            name: Some(name),
            created,
            warnings,
            changed_config: true,
        })
    }

    fn record_managed(&mut self, game: &Game, profile: Option<String>, paths: Vec<PathBuf>) {
        let language = self.state.settings.language.clone();
        let record = self.state.record_for_mut(game);
        record.title = Some(game.localized_title(language.as_deref()).to_owned());
        record.mako = Some(MakoManaged {
            profile,
            executables: paths,
            install_dir: game.folder.clone().or_else(|| game.install_dir.clone()),
            extra: Map::new(),
        });
    }

    /// Enables MAKO for a game: makes (or refreshes) its profile for the executables found,
    /// puts the MAKO wrapper into the launch settings of the game's write target and remembers
    /// that this tool manages the game.
    ///
    /// Refuses before anything is changed when MAKO's launcher or configuration is missing,
    /// the game cannot be found, or the launch settings cannot be written right now (Steam
    /// without a reachable client, a running launcher). The profile is saved before the wrapper
    /// is written; if the wrapper fails after that, the configuration files are restored.
    pub fn mako_enable(&mut self, id: &GameId) -> Result<MakoEnableReport, MakoError> {
        let game = self.mako_game(id, true)?;
        let (mut config, launcher) = self.require_mako()?;
        self.check_launch_writable(id)?;

        let paths = game_executables(&game);
        let names = process_names(&paths);
        let backup = ConfigBackup::take(&config);
        let work = Self::prepare_profile(&mut config, &game, &names)?;
        if work.changed_config {
            config.save()?;
        }
        let change = LaunchChange::AddMakoWrapper {
            launcher_path: launcher,
        };
        let launch =
            match self.with_launch(|ctx, state| launch_apply::apply(ctx, state, &game, change)) {
                Ok(report) => report,
                Err(error) => {
                    if work.changed_config {
                        backup.restore();
                    }
                    return Err(error.into());
                }
            };
        let key = profile_key(&config, &game);
        let processes = config
            .profile_for_game(&key)
            .map(|p| p.processes)
            .unwrap_or_default();
        self.record_managed(&game, work.name.clone(), paths.clone());
        self.save()?;
        Ok(MakoEnableReport {
            game: game.id.clone(),
            profile: work.name,
            profile_created: work.created,
            processes,
            executables: paths,
            warnings: work.warnings,
            launch,
            combo_warning: self.frame_generator_beside_mako(&game),
        })
    }

    /// Disables MAKO for a game: takes the wrapper out of the launch settings (using the
    /// recorded text, or by pattern when the wrapper was not added by this tool). The profile is
    /// kept, and the game stays managed so its executables keep being synced, unless
    /// `remove_profile` is set. Refuses before anything is changed when the launch settings
    /// cannot be written (or, with `remove_profile`, when MAKO's configuration is missing).
    pub fn mako_disable(
        &mut self,
        id: &GameId,
        remove_profile: bool,
    ) -> Result<MakoDisableReport, MakoError> {
        let game = self.mako_game(id, false)?;
        let mut config = if remove_profile {
            Some(self.open_mako_config(None)?)
        } else {
            None
        };
        self.check_launch_writable(id)?;

        // The write target, plus any other source this tool put the wrapper on.
        let write_target = game.write_target().map(|s| s.id.clone());
        let mut targets: Vec<GameId> = write_target.into_iter().collect();
        if let Some(record) = self.state.record_for(&game) {
            for (source, launch) in &record.launch {
                if launch.mako_wrapper.is_some() && !targets.contains(source) {
                    targets.push(source.clone());
                }
            }
        }
        let mut launch = Vec::new();
        for target in &targets {
            let Some(source) = game.source(target) else {
                continue;
            };
            let report = self.with_launch(|ctx, state| {
                launch_apply::check_source_writable(ctx, source)?;
                launch_apply::apply_to_source(
                    ctx,
                    state,
                    &game,
                    source,
                    LaunchChange::RemoveMakoWrapper,
                )
            })?;
            launch.push(report);
        }

        let mut profile_removed = None;
        if let Some(config) = config.as_mut() {
            let keys = game.mako_keys();
            profile_removed = keys.iter().find_map(|key| config.remove_game(key));
            if profile_removed.is_some() {
                config.save()?;
            }
            self.state.record_for_mut(&game).mako = None;
            self.state.prune_empty();
        }
        self.save()?;
        Ok(MakoDisableReport {
            game: game.id.clone(),
            launch,
            profile_removed,
        })
    }

    /// Imports a game whose launch settings already contain the MAKO wrapper (set up in MAKO's
    /// UI, Decky or by the old Python tool) but which this tool does not manage: the game
    /// becomes managed and its profile is created when missing. The launch settings are not
    /// changed.
    pub fn mako_import(&mut self, id: &GameId) -> Result<MakoImportReport, MakoError> {
        let game = self.mako_game(id, true)?;
        if self
            .state
            .record_for(&game)
            .is_some_and(|r| r.mako.is_some())
        {
            return Err(MakoError::AlreadyManaged(id.clone()));
        }
        let mut config = self.open_mako_config(None)?;
        let has_wrapper = {
            let ctx = LaunchContext::new(&self.env, self.actions.as_ref());
            game.sources
                .iter()
                .any(|source| launch_apply::current_of(&ctx, &game, source).has_mako_wrapper)
        };
        if !has_wrapper {
            return Err(MakoError::NoWrapperToImport(id.clone()));
        }

        let paths = game_executables(&game);
        let names = process_names(&paths);
        let existing = game_profile_any(&config, &game);
        let work = match existing {
            Some(name) => ProfileWork {
                name: Some(name),
                created: false,
                warnings: Vec::new(),
                changed_config: false,
            },
            None => Self::prepare_profile(&mut config, &game, &names)?,
        };
        if work.changed_config {
            config.save()?;
        }
        self.record_managed(&game, work.name.clone(), paths.clone());
        self.save()?;
        Ok(MakoImportReport {
            game: game.id.clone(),
            profile: work.name,
            profile_created: work.created,
            executables: paths,
            warnings: work.warnings,
        })
    }

    /// After a scan: re-detects the executables of every game this tool manages and updates the
    /// profiles' `active_in` (user-added aliases are kept), resolves default-profile conflicts,
    /// and returns what changed. A game whose profile the user deleted in MAKO's UI is left
    /// alone (not recreated); games that cannot be found or whose library is offline are
    /// skipped. Does nothing (and returns an empty list) when MAKO's configuration does not
    /// exist.
    pub fn mako_sync_paths(&mut self) -> Result<Vec<MakoSyncChange>, MakoError> {
        let scan = self.scan.take();
        let result = self.sync_paths_in(scan.as_ref());
        self.scan = scan;
        result
    }

    /// [`Service::mako_sync_paths`] against a scan that is not stored yet (what
    /// [`Service::scan`] does after it).
    pub(crate) fn sync_paths_in(
        &mut self,
        scan: Option<&ScanResult>,
    ) -> Result<Vec<MakoSyncChange>, MakoError> {
        let managed: Vec<GameId> = self
            .state
            .games
            .iter()
            .filter(|(_, record)| record.mako.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        if managed.is_empty() {
            return Ok(Vec::new());
        }
        let Ok(mut config) = self.open_mako_config(None) else {
            return Ok(Vec::new());
        };
        let language = self.state.settings.language.clone();
        let mut changes = Vec::new();
        let mut updates: Vec<ManagedUpdate> = Vec::new();
        let mut dirty = false;
        for id in managed {
            let Some(game) = scan
                .and_then(|scan| scan.games.iter().find(|g| g.id == id))
                .cloned()
            else {
                continue; // uninstalled: keep the old match
            };
            let Some(folder) = game
                .folder
                .clone()
                .filter(|f| game.is_available() && f.is_dir())
            else {
                continue; // library offline: keep the old match
            };
            let paths = game_executables(&game);
            let names = process_names(&paths);
            if names.is_empty() {
                continue;
            }
            let record = self.state.record_for(&game).and_then(|r| r.mako.clone());
            let key = profile_key(&config, &game);
            let profile = config.profile_for_game(&key);
            if profile.is_none() && record.as_ref().is_some_and(|m| m.profile.is_some()) {
                continue; // the user deleted the profile in MAKO's UI: respect that
            }
            let before = profile
                .as_ref()
                .map(|p| p.processes.clone())
                .unwrap_or_default();
            let wanted: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
            let captured = profile.as_ref().map(|p| {
                p.captured
                    .iter()
                    .map(|n| n.to_lowercase())
                    .collect::<Vec<_>>()
            });
            let mut new_profile = None;
            if captured.as_ref() != Some(&wanted) {
                let template = update::ensure_default_profile(&config);
                let (name, _) =
                    config.upsert_game(&key, &game.title, &names, template.template())?;
                new_profile = Some(name);
                dirty = true;
            }
            let Some(after_profile) = config.profile_for_game(&key) else {
                continue;
            };
            let released = config.release_default_matches(&key);
            dirty |= !released.is_empty();
            let change = MakoSyncChange {
                game: game.id.clone(),
                name: game.localized_title(language.as_deref()).to_owned(),
                before,
                after: after_profile.processes.clone(),
                old_paths: record.map(|m| m.executables).unwrap_or_default(),
                new_paths: paths.clone(),
                profile: after_profile.name,
                released,
            };
            if change.paths_changed() || !change.released.is_empty() {
                changes.push(change);
            }
            updates.push(ManagedUpdate {
                game: id,
                profile: new_profile,
                executables: paths,
                folder,
            });
        }
        if dirty {
            config.save()?;
        }
        for update in updates {
            if let Some(managed) = self
                .state
                .games
                .get_mut(&update.game)
                .and_then(|record| record.mako.as_mut())
            {
                if update.profile.is_some() {
                    managed.profile = update.profile;
                }
                managed.executables = update.executables;
                managed.install_dir = Some(update.folder);
            }
        }
        self.save()?;
        Ok(changes)
    }

    // ---- settings ------------------------------------------------------------------------

    /// The settings panel's view of a game's MAKO profile: the schema filtered by the installed
    /// generation, the values for a power set, the sets the profile has and the one MAKO uses
    /// now. `power_set` picks the set to show (by default the one in use; the base set when the
    /// profile has no separate power settings). Fails with [`MakoError::NoGameProfile`] without
    /// a profile of its own.
    pub fn mako_settings(
        &self,
        id: &GameId,
        power_set: Option<settings::PowerSet>,
    ) -> Result<MakoSettingsDto, MakoError> {
        let game = self
            .game(id)
            .cloned()
            .ok_or_else(|| MakoError::UnknownGame(id.clone()))?;
        let config = self.open_mako_config(None)?;
        let profile = game_profile(&config, &game)?;
        let separate = config.has_power_sets(&profile.name);
        let sets = settings::power_sets(separate, separate);
        let active = from_source(power::detect(&self.env.sys_root));
        let chosen = if separate {
            power_set.filter(|set| sets.contains(set)).unwrap_or(active)
        } else {
            settings::PowerSet::Base
        };
        let version = installed_version(&self.mako_detect());
        let generation = version.map_or(Generation::V4_0, |v| v.generation());
        Ok(MakoSettingsDto {
            game: game.id.clone(),
            generation,
            capabilities: version.map_or_else(Capabilities::baseline, |v| v.capabilities()),
            sections: schema_for(generation),
            values: effective_values(&config, &profile.name, chosen),
            power_set: chosen,
            power_sets: sets,
            active_power: active,
            profile: profile.name,
        })
    }

    /// Writes edited settings into the game's own profile (never the default profile): the
    /// edited control values are turned into profile writes (`settings::changes_for`; ratio 0
    /// pauses generation, the model picker writes the keys behind it), validated, and saved
    /// through MAKO's validator. Nothing is written when a value is rejected or nothing
    /// changed.
    pub fn mako_apply_settings(
        &mut self,
        id: &GameId,
        power_set: settings::PowerSet,
        edited: &Values,
    ) -> Result<MakoSettingsApplied, MakoError> {
        let game = self
            .game(id)
            .cloned()
            .ok_or_else(|| MakoError::UnknownGame(id.clone()))?;
        let mut config = self.open_mako_config(None)?;
        let profile = game_profile(&config, &game)?;
        if power_set != settings::PowerSet::Base && !config.has_power_sets(&profile.name) {
            return Err(MakoError::NoPowerSets);
        }
        let current = effective_values(&config, &profile.name, power_set);
        let mut changes = settings::changes_for(&current, edited)?;
        // A value the user sets explicitly is pinned in the profile even when it equals what
        // is inherited (MAKO Assistant wrote every key the profile's own table lacked).
        let own = read_values(&config, &profile.name, to_config(power_set));
        for (key, raw) in edited {
            let is_ratio = matches!(
                settings::field(key).map(|field| &field.kind),
                Some(FieldKind::Ratio { .. })
            );
            if key == settings::FG_MODEL_KEY
                || is_ratio
                || changes.contains_key(key)
                || own.contains_key(key)
            {
                continue;
            }
            if let Ok(value) = settings::coerce_key(key, raw) {
                changes.insert(key.clone(), value);
            }
        }
        let applied = |changed: Vec<String>| MakoSettingsApplied {
            needs_restart: changed
                .iter()
                .any(|key| settings::field(key).is_some_and(|f: &Field| f.needs_restart)),
            profile: profile.name.clone(),
            power_set,
            changed,
        };
        if changes.is_empty() {
            return Ok(applied(Vec::new()));
        }
        let changed = config.set_values(
            &profile.name,
            to_config(power_set),
            changes
                .iter()
                .map(|(key, value)| (key.as_str(), conf_value(value))),
        )?;
        if !changed.is_empty() {
            config.save()?;
        }
        Ok(applied(changed))
    }

    /// Puts the game's own profile back to the defaults, as MAKO Decky's "reset profile" does:
    /// every setting this tool owns for the installed generation is written with its default
    /// (explicitly, as [`Service::mako_apply_settings`] pins a value the user sets), the
    /// separate `handheld`/`docked` tables are removed and the profile's shaders are switched
    /// off. The profile's name and process matches, keys this tool does not know, the shaders'
    /// registrations and parameters, the global section and the other profiles stay.
    ///
    /// Saved through MAKO's validator like every other write (the configuration is put back
    /// when MAKO rejects it) and put back as well when the shaders cannot be switched off.
    pub fn mako_reset_settings(&mut self, id: &GameId) -> Result<MakoSettingsReset, MakoError> {
        let game = self
            .game(id)
            .cloned()
            .ok_or_else(|| MakoError::UnknownGame(id.clone()))?;
        let mut config = self.open_mako_config(None)?;
        let profile = game_profile(&config, &game)?;
        let generation = installed_version(&self.mako_detect())
            .map_or(Generation::V4_0, |version| version.generation());
        let backup = ConfigBackup::take(&config);
        let reset = config.reset_profile(&profile.name, reset_values(generation))?;
        if !reset.changed.is_empty() || reset.removed_power_sets {
            config.save()?;
        }
        let conf_path =
            shader_params::profile_conf_path(&config, &profile.name, &self.env.dirs.config_home);
        let shaders_cleared = match self.clear_profile_shaders(&conf_path) {
            Ok(cleared) => cleared,
            Err(error) => {
                backup.restore();
                return Err(error.into());
            }
        };
        Ok(MakoSettingsReset {
            needs_restart: reset
                .changed
                .iter()
                .any(|key| settings::field(key).is_some_and(|field: &Field| field.needs_restart)),
            profile: profile.name,
            changed: reset.changed,
            power_sets_removed: reset.removed_power_sets,
            shaders_cleared,
        })
    }

    /// Switches off the enabled shaders of a vkBasalt config (the other entries of its
    /// `effects` line, the registrations and the parameters stay). False when none was on.
    fn clear_profile_shaders(&self, conf_path: &Path) -> Result<bool, ShaderError> {
        if shaders::enabled(conf_path)?.is_empty() {
            return Ok(false);
        }
        shaders::set_enabled(conf_path, &self.shader_dir(), &[] as &[&str])?;
        Ok(true)
    }

    // ---- running games ----------------------------------------------------------------------

    /// What MAKO is doing in each running game of the last scan, for the 3-second poll: Steam
    /// games by app id, shortcuts by the ids Steam exports, other games by the processes that
    /// run from their folder (found through the process snapshot with their install folders as
    /// extra directories). Games that are not running are not listed.
    pub fn mako_runtime(&self) -> Vec<MakoRuntimeDto> {
        let Some(scan) = &self.scan else {
            return Vec::new();
        };
        let extra_dirs: Vec<PathBuf> = scan
            .games
            .iter()
            .filter(|game| game.steam_app_id().is_none())
            .filter_map(|game| game.folder.clone())
            .collect();
        let processes = procscan::scan_with(&self.env.host, &self.env.proc_root, &extra_dirs);
        self.mako_runtime_in(&processes)
    }

    /// [`Service::mako_runtime`] on a process snapshot taken by the caller.
    pub(crate) fn mako_runtime_in(&self, processes: &[ProcessInfo]) -> Vec<MakoRuntimeDto> {
        let Some(scan) = &self.scan else {
            return Vec::new();
        };
        let state_dir = self.env.mako_config_dir().join("runtime-state");
        let by_app = runtime::detect_running(processes, &state_dir);
        let mut result = Vec::new();
        for game in &scan.games {
            if let Some(app_id) = game.steam_app_id() {
                if let Some(running) = by_app.get(&app_id) {
                    result.push(MakoRuntimeDto {
                        game: game.id.clone(),
                        pids: running.pids.clone(),
                        summary: runtime::describe(running),
                    });
                }
                continue;
            }
            let matched = non_steam_processes(game, processes);
            if matched.is_empty() {
                continue;
            }
            let by_pid = runtime::detect_running_by_pid(&matched, &state_dir);
            let pids: Vec<u32> = matched.iter().map(|p| p.pid).collect();
            if let Some(best) = best_running(by_pid.values()) {
                result.push(MakoRuntimeDto {
                    game: game.id.clone(),
                    pids,
                    summary: runtime::describe(best),
                });
            }
        }
        result
    }

    // ---- starting ---------------------------------------------------------------------------

    /// Starts a game through the launcher of its write target: Steam (`steam://rungameid/..`,
    /// with the 64-bit game id of a shortcut), Heroic (`heroic://launch?...`) or Lutris
    /// (`lutris:rungameid/<id>`).
    pub fn launch_game(&self, id: &GameId) -> Result<(), MakoError> {
        let game = self
            .game(id)
            .ok_or_else(|| MakoError::UnknownGame(id.clone()))?;
        let source = game
            .write_target()
            .or_else(|| game.sources.first())
            .ok_or(LaunchError::NoWriteTarget)?;
        match (&source.detail, source.launch) {
            (SourceDetail::Steam { game }, _) => {
                self.actions.launch_steam_game(u64::from(game.app_id))?;
            }
            (SourceDetail::Shortcut { shortcut, .. }, _) => {
                self.actions
                    .launch_steam_game(shortcut_game_id(shortcut.app_id))?;
            }
            (SourceDetail::Launcher { game: launcher }, LaunchKind::HeroicConfig) => {
                let runner = match launcher.store {
                    Store::Gog => "gog",
                    Store::Amazon => "nile",
                    Store::Sideload => "sideload",
                    _ => "legendary",
                };
                let url = format!(
                    "heroic://launch?appName={}&runner={runner}",
                    percent_encode(&launcher.id)
                );
                let argv = if launcher.flatpak {
                    vec![
                        "flatpak".to_owned(),
                        "run".to_owned(),
                        "com.heroicgameslauncher.hgl".to_owned(),
                        url,
                    ]
                } else {
                    vec!["xdg-open".to_owned(), url]
                };
                self.actions.spawn(&argv)?;
            }
            (SourceDetail::Launcher { game: launcher }, _) => {
                let url = format!("lutris:rungameid/{}", launcher.id);
                let argv = if launcher.flatpak {
                    vec![
                        "flatpak".to_owned(),
                        "run".to_owned(),
                        "net.lutris.Lutris".to_owned(),
                        url,
                    ]
                } else if self.env.host.which("lutris").is_some() {
                    vec!["lutris".to_owned(), url]
                } else {
                    vec!["xdg-open".to_owned(), url]
                };
                self.actions.spawn(&argv)?;
            }
        }
        Ok(())
    }
}

/// The profile a game already has under any of its keys (not the default profile).
fn game_profile_any(config: &MakoConfig, game: &Game) -> Option<String> {
    game_profile(config, game).ok().map(|p| p.name)
}

/// The values the panel shows for a set: MAKO's defaults under the default profile, the game's
/// profile and the power set's own table.
fn effective_values(config: &MakoConfig, profile: &str, set: settings::PowerSet) -> Values {
    let default = read_values(config, DEFAULT_PROFILE_NAME, config::PowerSet::Base);
    let own = read_values(config, profile, config::PowerSet::Base);
    match set {
        settings::PowerSet::Base => settings::effective_values_over(&default, &own, None),
        other => {
            let table = read_values(config, profile, to_config(other));
            settings::effective_values_over(&default, &own, Some(&table))
        }
    }
}

/// What a reset writes into a profile: the default of every setting this tool owns that a
/// renderer of `generation` has. The model picker is virtual; the keys behind it exist from 5.0.
fn reset_values(generation: Generation) -> Vec<(String, ConfValue)> {
    let mut keys: Vec<&str> = schema_for(generation)
        .iter()
        .flat_map(|section| section.fields.iter().map(|field| field.id))
        .filter(|id| *id != settings::FG_MODEL_KEY)
        .collect();
    keys.push("frame_generation_enabled");
    if generation >= Generation::V5_0 {
        keys.extend(["frame_generation_model", "performance_mode"]);
    }
    let defaults = settings::defaults();
    keys.into_iter()
        .filter_map(|key| Some((key.to_owned(), conf_value(defaults.get(key)?))))
        .collect()
}

/// The schema without the fields a renderer of `generation` does not have.
fn schema_for(generation: Generation) -> Vec<Section> {
    settings::sections()
        .iter()
        .filter_map(|section| {
            let fields: Vec<Field> = section
                .fields
                .iter()
                .filter(|field| field.min_generation <= generation)
                .cloned()
                .collect();
            (!fields.is_empty()).then(|| Section {
                fields,
                ..section.clone()
            })
        })
        .collect()
}

/// True when the process runs from, or maps a file in, the game's folder.
fn process_in_dir(process: &ProcessInfo, dir: &Path) -> bool {
    let dir = procscan::normalize_path(&dir.to_string_lossy());
    let under = |text: &str| procscan::is_under(&dir, &procscan::normalize_path(text));
    process
        .exe
        .as_deref()
        .is_some_and(|exe| under(&exe.to_string_lossy()))
        || process.cmdline.iter().any(|arg| under(arg))
        || process.libraries.iter().any(|lib| under(lib))
}

/// The processes of a game that does not start through a Steam app id: a shortcut's by the ids
/// Steam exports, every non-Steam game's by its folder.
fn non_steam_processes(game: &Game, processes: &[ProcessInfo]) -> Vec<ProcessInfo> {
    let shortcut_ids: Vec<(String, String)> = game
        .sources
        .iter()
        .filter_map(|source| match &source.detail {
            SourceDetail::Shortcut { shortcut, .. } => Some((
                crate::games::shortcut_steam_game_id(shortcut.app_id),
                shortcut.app_id.to_string(),
            )),
            _ => None,
        })
        .collect();
    processes
        .iter()
        .filter(|process| {
            shortcut_ids.iter().any(|(game_id, app_id)| {
                process.env.get("SteamGameId") == Some(game_id)
                    || process.env.get("SteamAppId") == Some(app_id)
            }) || game
                .folder
                .as_deref()
                .is_some_and(|dir| process_in_dir(process, dir))
        })
        .cloned()
        .collect()
}

/// Of several processes of one game, the one that shows MAKO best: live state, then loaded.
fn best_running<'a>(games: impl Iterator<Item = &'a RunningGame>) -> Option<&'a RunningGame> {
    let mut best: Option<&RunningGame> = None;
    for game in games {
        let rank = |g: &RunningGame| (!g.contexts.is_empty(), g.mako_loaded);
        if best.is_none_or(|b| rank(game) > rank(b)) {
            best = Some(game);
        }
    }
    best
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}
