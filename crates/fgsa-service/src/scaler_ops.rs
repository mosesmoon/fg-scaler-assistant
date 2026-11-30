//! The upscaler operations of the application service: install, switch, repair, update and
//! remove an upscaling backend in one game, the downloads they need, HelixSR's download and
//! build, taking over other tools' installs, leftovers and the live status of running games.
//!
//! # Applying a choice
//!
//! [`Service::plan`](crate::confirm) says what a choice will do and which confirmations are
//! still needed; [`Service::apply`](crate::confirm) carries it out in this order (the order of
//! Scaler Assistant's `service.py`):
//!
//! 1. refuse while the game runs (a process snapshot that also looks into the game folder);
//! 2. refuse unless every confirmation was given (nothing is changed before that);
//! 3. check that the launch settings can be written (closing Steam when the user agreed);
//! 4. download the components that are missing;
//! 5. remove the current upscaling backend when it is of another family (OptiScaler ↔
//!    HelixSR ↔ ANR FG are "remove, then install"; inside a family the engine switches itself);
//! 6. install the new backend through its engine (`installer`, `hx_install`, `anrfg`);
//! 7. add / remove the `WINEDLLOVERRIDES` entry through the launch layer;
//! 8. save the state and rescan the game's folder.
//!
//! When the new backend cannot be installed after the old one was removed, the old one is
//! installed again from what was known (same choice and OptiScaler file name) and the error
//! is [`ScalerError::RolledBack`] saying whether that worked. When the launch step fails after
//! the files were installed, the new files are removed again (and the old backend put back).
//! The game is marked busy ([`Service::set_working`]) for the duration.
//!
//! # Components
//!
//! The service holds the manifest ([`Manifest`], the bundled copy until
//! [`Service::refresh_manifests`] fetched a newer one). Components live in
//! `<data>/fg-scaler-assistant/components` ([`Service::component_store`]); a complete
//! `<key>-<version>` folder of the old tool (`state.search_roots.components`) is read, never
//! changed: its files are copied into the store instead of downloading them again.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fgsa_core::gpu::{self, Fsr4Pack, Gpu, Vendor};
use fgsa_core::procscan::{self, ProcessInfo};
use fgsa_launchers::model::LauncherKind;
use fgsa_scaler::amd_driver::{self, DriverSpec, Extracted, PendingDll};
use fgsa_scaler::anrfg::{self, AnrError, AnrRunner, ModelSize};
use fgsa_scaler::bridge::Bridge;
use fgsa_scaler::dlloverride;
use fgsa_scaler::foreign::{
    self, ForeignError, ForeignKind, FragmentKind, IniRestore, TakeoverPlan, TakeoverStep,
};
use fgsa_scaler::helixsr::{self, FrameGenKind, HelixSrFolder, Layout as HxLayout, Problem};
use fgsa_scaler::hx_install::{self, HxInputs, HxInstallError, HxWay};
use fgsa_scaler::hxlog;
use fgsa_scaler::hxscaler::{self, HxScalerError, HxUpscaler};
use fgsa_scaler::hxsettings::{self, SettingsError};
use fgsa_scaler::hxsetup::{self, BuildOptions, BuildOutcome, SetupError};
use fgsa_scaler::ini;
use fgsa_scaler::installer::{self, ComponentId, InstallError, PlanInputs};
use fgsa_scaler::issues::{self, InstallState};
use fgsa_scaler::layout::{GameLayout, OPTI_INI, SCALER_FOLDER, detect_layout};
use fgsa_scaler::leftovers::{self, InstallMarkers, LeftoverError, LeftoverReason};
use fgsa_scaler::naming::{self, NameInputs, NameReason};
use fgsa_scaler::records::{self, Fsr4Variant, OPTI_LOG, ScalerChoice};
use fgsa_scaler::runtime::{self, DllRole, ExpectedDll, Watch};
use fgsa_scaler::status::{self, CardStatus as RuntimeStatus};
use fgsa_scaler::toolchain::{self, Runner, ToolDirs, ToolchainError, Tools};
use fgsa_scaler::variants;
use fgsa_updater::fetch::{FetchError, Opener, UreqOpener, get_text};
use fgsa_updater::manifest::{
    ArchiveKind, Asset, CompatDb, ComponentEntry, Manifest, Source as DocOrigin, load_with_fallback,
};
use fgsa_updater::store::{ComponentRecord, RECORD_FILE, Store};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::combo::{
    self, BackendBlock, BackendId, BackendOption, ComboContext, ComboGame, ComboWarning,
    ComponentNeed, Family, KEY_ANR, needed_keys, pack_key,
};
use crate::confirm::Confirmation;
use crate::dto::UnavailableReason;
use crate::dto::{
    self, AntiCheatVendor, ForeignToolKind, IssueKind, LauncherGroup, ScalerDtoData, SettingsDto,
    SettingsUpdate, WarningCode, WarningDto, WorkKind, Working,
};
use crate::games::{Availability as GameAvailability, Game, GameId};
use crate::launch_apply::{ApplyOutcome, ApplyReport, LaunchChange, LaunchError};
use crate::{RecordKind, Service, ServiceEnv, WarningKey};

/// Where the manifest is fetched from by default.
pub const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/mosesmoon/fg-scaler-assistant/main/manifest/manifest.json";
/// Where the compatibility database is fetched from by default.
pub const COMPAT_URL: &str =
    "https://raw.githubusercontent.com/mosesmoon/fg-scaler-assistant/main/manifest/compat.json";
/// The manifest bundled into the binary.
pub const BUNDLED_MANIFEST: &str = include_str!("../../../manifest/manifest.json");
/// The compatibility database bundled into the binary.
pub const BUNDLED_COMPAT: &str = include_str!("../../../manifest/compat.json");
/// Most bytes of a log [`Service::log_text`] returns (the end of the file).
pub const LOG_CAP: u64 = 64 * 1024;
/// Largest manifest or compatibility file fetched.
const DOCUMENT_LIMIT: u64 = 4 << 20;
/// Prefix of the installer's staging folders inside `ScalerAssistant`.
const SCALER_TXN_PREFIX: &str = ".fgsa-txn-";
/// Prefix of the HelixSR installer's staging folders next to the `.exe`.
const HX_TXN_PREFIX: &str = ".fgsa-hx-txn-";

// ---------------------------------------------------------------------------------------------
// Backends and state
// ---------------------------------------------------------------------------------------------

/// Fetches a small text document (the manifest, the release lists).
pub type Fetcher = Arc<dyn Fn(&str) -> Result<String, FetchError> + Send + Sync>;

/// The programs, downloads and machine facts the upscaler operations use, injectable for tests.
#[derive(Clone)]
pub struct ScalerBackends {
    /// Downloads components, the HelixSR release and the build tools.
    pub opener: Arc<dyn Opener + Send + Sync>,
    /// Fetches the manifest, the compatibility database and HelixSR's release list.
    pub fetcher: Fetcher,
    /// Runs HelixSR's setup and the build tools' probes.
    pub runner: Arc<dyn Runner + Send + Sync>,
    /// Runs ANR FG's package scripts.
    pub anr: Arc<dyn AnrRunner + Send + Sync>,
    /// The Python that runs HelixSR's installer (`None`: `python3` on the host).
    pub python: Option<String>,
    /// The GPUs to use instead of detecting them (`None`: detect).
    pub gpus: Option<Vec<Gpu>>,
    /// Where the manifest is fetched from.
    pub manifest_url: String,
    /// Where the compatibility database is fetched from.
    pub compat_url: String,
}

impl ScalerBackends {
    /// The real machine: HTTPS, the host bridge, detected GPUs, the default URLs.
    pub fn system(env: &ServiceEnv) -> Self {
        Self {
            opener: Arc::new(UreqOpener),
            fetcher: Arc::new(|url: &str| get_text(url, DOCUMENT_LIMIT)),
            runner: Arc::new(toolchain::HostRunner::new(env.host.clone())),
            anr: Arc::new(anrfg::HostRunner::new(env.host.clone())),
            python: None,
            gpus: None,
            manifest_url: MANIFEST_URL.to_owned(),
            compat_url: COMPAT_URL.to_owned(),
        }
    }
}

/// Where a loaded manifest or compatibility database came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum DocumentSource {
    /// Freshly fetched.
    Remote,
    /// The cache of an earlier fetch.
    Cache,
    /// The copy bundled into the program.
    Bundled,
}

impl From<DocOrigin> for DocumentSource {
    fn from(origin: DocOrigin) -> Self {
        match origin {
            DocOrigin::Remote => DocumentSource::Remote,
            DocOrigin::Cache => DocumentSource::Cache,
            DocOrigin::Bundled => DocumentSource::Bundled,
        }
    }
}

/// The upscaler side's part of the service: backends, the manifest and an AMD Lite DLL waiting
/// for the user's decision.
pub struct ScalerState {
    pub(crate) backends: ScalerBackends,
    pub(crate) manifest: Manifest,
    pub(crate) manifest_source: DocumentSource,
    pub(crate) compat_source: DocumentSource,
    pub(crate) pending_amd: Option<PendingDll>,
}

impl ScalerState {
    /// The real machine's backends and the bundled manifest.
    pub fn system(env: &ServiceEnv) -> Self {
        Self {
            backends: ScalerBackends::system(env),
            manifest: Manifest::parse(BUNDLED_MANIFEST).unwrap_or_else(|_| Manifest {
                schema: 1,
                generated: String::new(),
                components: BTreeMap::new(),
            }),
            manifest_source: DocumentSource::Bundled,
            compat_source: DocumentSource::Bundled,
            pending_amd: None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------------

/// Why the launch settings could not be written (a serialisable form of [`LaunchError`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum LaunchFailure {
    /// The game has no source whose settings can be edited.
    NoWriteTarget,
    /// Steam was not found.
    SteamNotFound,
    /// Steam runs without a reachable client: it must be closed.
    SteamMustClose,
    /// Steam was asked to close and is still running.
    SteamDidNotClose,
    /// Heroic or Lutris runs and would overwrite the change.
    LauncherMustClose {
        /// The launcher.
        launcher: LauncherGroup,
    },
    /// The user's `WINEDLLOVERRIDES` sets this DLL to something other than native.
    DllConflict {
        /// DLL base name.
        dll: String,
    },
    /// Writing failed (diagnostic detail for the log).
    WriteFailed {
        /// Detail.
        detail: String,
    },
}

fn launcher_group(kind: LauncherKind) -> LauncherGroup {
    match kind {
        LauncherKind::Heroic => LauncherGroup::Heroic,
        LauncherKind::Lutris => LauncherGroup::Lutris,
    }
}

impl From<LaunchError> for LaunchFailure {
    fn from(error: LaunchError) -> Self {
        match error {
            LaunchError::NoWriteTarget | LaunchError::UnknownTarget(_) => {
                LaunchFailure::NoWriteTarget
            }
            LaunchError::SteamNotFound => LaunchFailure::SteamNotFound,
            LaunchError::SteamMustClose | LaunchError::SteamCloseUnsupported => {
                LaunchFailure::SteamMustClose
            }
            LaunchError::SteamDidNotClose => LaunchFailure::SteamDidNotClose,
            LaunchError::LauncherMustClose { launcher } => LaunchFailure::LauncherMustClose {
                launcher: launcher_group(launcher),
            },
            LaunchError::DllConflict { dll } => LaunchFailure::DllConflict { dll },
            other => LaunchFailure::WriteFailed {
                detail: other.to_string(),
            },
        }
    }
}

/// Which engine failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum Engine {
    /// The OptiScaler installer.
    Scaler,
    /// The HelixSR installer.
    HelixSr,
    /// ANR FG's package scripts.
    AnrFg,
    /// Taking over another tool's install.
    Takeover,
    /// Removing leftovers.
    Leftovers,
    /// Settings files (`helixsr.ini`, `OptiScaler.ini`, ANR FG's ini).
    Settings,
    /// The component store and downloads.
    Components,
    /// HelixSR's download and build.
    HelixSrSetup,
}

/// What went wrong inside an engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum EngineCode {
    /// A native Linux game.
    NativeLinux,
    /// No usable `.exe` folder.
    NoExecutable,
    /// No upscaler in the game to take over.
    NoUpscaler,
    /// The choice needs another graphics API.
    WrongApi,
    /// A HelixSR install occupies the game.
    OccupiedByHelixSr,
    /// An OptiScaler install of this tool occupies the game.
    OccupiedByScaler,
    /// A component is not (completely) downloaded.
    ComponentNotReady,
    /// Files the install copies are missing.
    FilesMissing,
    /// No usable HelixSR folder.
    NeedsHelixSr,
    /// HelixSR's setup has not built what is needed.
    NotBuilt,
    /// The way is not available.
    WayUnavailable,
    /// HelixSR's DLSS way needs an NVIDIA GPU.
    DlssNeedsNvidia,
    /// The anti-cheat risk was not confirmed.
    AntiCheatNotConfirmed,
    /// HelixSR's frame generation cannot be switched here.
    FrameGenerationUnavailable,
    /// An old HelixSR 1.5 record is in the game.
    OldRecord,
    /// Nothing of this kind is installed.
    NotInstalled,
    /// An ini file could not be edited.
    Ini,
    /// A file operation failed.
    Io,
    /// A step failed and undoing the earlier steps failed too.
    RollbackIncomplete,
    /// The external installer (HelixSR's bridge) failed.
    Installer,
    /// A package script failed.
    Script,
    /// A download failed or did not match its checksum.
    Download,
    /// A program could not be run.
    Run,
    /// The user's consent to third-party downloads is missing.
    ConsentRequired,
    /// Something else.
    Other,
}

/// An engine's failure: typed code, the paths concerned and diagnostic detail for the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct EngineFailure {
    /// The engine.
    pub engine: Engine,
    /// What went wrong.
    pub code: EngineCode,
    /// Paths concerned.
    pub paths: Vec<PathBuf>,
    /// Diagnostic detail (not for display as a sentence).
    pub detail: String,
}

impl EngineFailure {
    fn new(engine: Engine, code: EngineCode, detail: impl ToString) -> Self {
        Self {
            engine,
            code,
            paths: Vec::new(),
            detail: detail.to_string(),
        }
    }

    fn paths(mut self, paths: Vec<PathBuf>) -> Self {
        self.paths = paths;
        self
    }
}

/// Why an upscaler operation was refused or failed. Nothing was changed unless the variant says
/// otherwise ([`ScalerError::RolledBack`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ScalerError {
    /// No game with this id in the last scan.
    #[error("unknown game {game}")]
    UnknownGame {
        /// The id.
        game: GameId,
    },
    /// The game cannot be worked on (no folder, library offline).
    #[error("{game} is not available")]
    GameUnavailable {
        /// The id.
        game: GameId,
    },
    /// MAKO is not handled here (see the MAKO operations).
    #[error("{backend} is not an upscaling backend")]
    NotAnUpscaler {
        /// The backend.
        backend: BackendId,
    },
    /// A process of the game is running.
    #[error("{game} is running")]
    GameRunning {
        /// The id.
        game: GameId,
    },
    /// A confirmation is still needed (the next one to ask).
    #[error("a confirmation is needed")]
    NeedsConfirmation {
        /// The confirmation to ask for.
        next: Confirmation,
    },
    /// Components have to be downloaded first.
    #[error("components must be downloaded")]
    NeedsDownload {
        /// The components.
        components: Vec<ComponentNeed>,
    },
    /// No usable HelixSR folder.
    #[error("no usable HelixSR folder")]
    NeedsHelixSr,
    /// HelixSR's setup has not built what the choice needs.
    #[error("HelixSR is not built")]
    NeedsHelixSrBuild,
    /// The choice cannot be used for this game.
    #[error("the choice is not available: {reason:?}")]
    Unavailable {
        /// Why.
        reason: BackendBlock,
    },
    /// Nothing of this tool is installed (or not the kind the operation needs).
    #[error("nothing installed")]
    NotInstalled,
    /// No component with this key.
    #[error("unknown component {key}")]
    UnknownComponent {
        /// The key.
        key: String,
    },
    /// A value given by the caller is not valid.
    #[error("invalid {field}")]
    InvalidValue {
        /// Which value.
        field: String,
    },
    /// No other tool's install that can be taken over automatically.
    #[error("nothing to take over")]
    NothingToTakeOver,
    /// The launch settings could not be written.
    #[error("launch settings: {error:?}")]
    Launch {
        /// Why.
        error: LaunchFailure,
    },
    /// HelixSR's frame generation cannot be switched or configured here.
    #[error("frame generation is unavailable: {block:?}")]
    FrameGenerationUnavailable {
        /// Why.
        block: HxFgBlock,
    },
    /// The frame generation settings are out of range (nothing was written).
    #[error("invalid frame generation settings: {error:?}")]
    FrameGenConfigInvalid {
        /// Which value.
        error: HxFgConfigError,
    },
    /// An engine failed (its own rollback left the files as before).
    #[error("{error:?}")]
    Engine {
        /// What failed.
        error: EngineFailure,
    },
    /// A download failed.
    #[error("download of {component} failed")]
    Download {
        /// The component.
        component: String,
        /// Diagnostic detail.
        detail: String,
    },
    /// A later step failed after the previous backend had been removed or the new one
    /// installed; the game was put back (`restored`) or could not be.
    #[error("rolled back after {cause} (restored: {restored})")]
    RolledBack {
        /// The failure.
        cause: Box<ScalerError>,
        /// The game is as it was before the operation.
        restored: bool,
    },
    /// The state file could not be written.
    #[error("state: {detail}")]
    State {
        /// Diagnostic detail.
        detail: String,
    },
}

impl From<LaunchError> for ScalerError {
    fn from(error: LaunchError) -> Self {
        match error {
            LaunchError::UnknownGame(game) => ScalerError::UnknownGame { game },
            LaunchError::State(error) => ScalerError::State {
                detail: error.to_string(),
            },
            other => ScalerError::Launch {
                error: other.into(),
            },
        }
    }
}

impl From<crate::ServiceError> for ScalerError {
    fn from(error: crate::ServiceError) -> Self {
        ScalerError::State {
            detail: error.to_string(),
        }
    }
}

impl From<EngineFailure> for ScalerError {
    fn from(error: EngineFailure) -> Self {
        ScalerError::Engine { error }
    }
}

impl From<InstallError> for EngineFailure {
    fn from(error: InstallError) -> Self {
        use EngineCode as C;
        let (code, paths) = match &error {
            InstallError::NativeLinux => (C::NativeLinux, Vec::new()),
            InstallError::NoExeFolder => (C::NoExecutable, Vec::new()),
            InstallError::NoUpscaler => (C::NoUpscaler, Vec::new()),
            InstallError::HelixSrPresent(_) => (C::OccupiedByHelixSr, Vec::new()),
            InstallError::NoFsr4Pack(_)
            | InstallError::ComponentNotReady { .. }
            | InstallError::ComponentMissing(_) => (C::ComponentNotReady, Vec::new()),
            InstallError::MissingComponentFile(path) => (C::FilesMissing, vec![path.clone()]),
            InstallError::NotDx12(_) => (C::WrongApi, Vec::new()),
            InstallError::NoHelixSr | InstallError::OptiHelix(_) => (C::NeedsHelixSr, Vec::new()),
            InstallError::NotInstalled => (C::NotInstalled, Vec::new()),
            InstallError::Ini(_) => (C::Ini, Vec::new()),
            InstallError::NotText(path) => (C::Ini, vec![path.clone()]),
            InstallError::NotAFile(path) => (C::Io, vec![path.clone()]),
            InstallError::Io { path, .. } => (C::Io, vec![path.clone()]),
            InstallError::Fs(_) => (C::Io, Vec::new()),
            InstallError::RollbackIncomplete { paths, .. } => {
                (C::RollbackIncomplete, paths.clone())
            }
        };
        EngineFailure::new(Engine::Scaler, code, &error).paths(paths)
    }
}

impl From<HxInstallError> for EngineFailure {
    fn from(error: HxInstallError) -> Self {
        use EngineCode as C;
        let (code, paths) = match &error {
            HxInstallError::NativeLinux => (C::NativeLinux, Vec::new()),
            HxInstallError::ScalerInstallPresent => (C::OccupiedByScaler, Vec::new()),
            HxInstallError::FolderUnusable(_) => (C::NeedsHelixSr, Vec::new()),
            HxInstallError::WayUnavailable(_) | HxInstallError::FolderChanged => {
                (C::WayUnavailable, Vec::new())
            }
            HxInstallError::DlssNeedsNvidia => (C::DlssNeedsNvidia, Vec::new()),
            HxInstallError::MissingFiles(paths) => (C::FilesMissing, paths.clone()),
            HxInstallError::NotBuilt => (C::NotBuilt, Vec::new()),
            HxInstallError::AntiCheatNotConfirmed => (C::AntiCheatNotConfirmed, Vec::new()),
            HxInstallError::FrameGenerationUnavailable(_) => {
                (C::FrameGenerationUnavailable, Vec::new())
            }
            HxInstallError::OldRecord(path) => (C::OldRecord, vec![path.clone()]),
            HxInstallError::NotInstalled => (C::NotInstalled, Vec::new()),
            HxInstallError::Bridge(_) | HxInstallError::NotInstalledByBridge(_) => {
                (C::Installer, Vec::new())
            }
            HxInstallError::Ini(_) | HxInstallError::Settings(_) => (C::Ini, Vec::new()),
            HxInstallError::NotAFile(path) => (C::Io, vec![path.clone()]),
            HxInstallError::Io { path, .. } => (C::Io, vec![path.clone()]),
            HxInstallError::Fs(_) => (C::Io, Vec::new()),
            HxInstallError::RollbackIncomplete { paths, .. } => {
                (C::RollbackIncomplete, paths.clone())
            }
        };
        EngineFailure::new(Engine::HelixSr, code, &error).paths(paths)
    }
}

impl From<AnrError> for EngineFailure {
    fn from(error: AnrError) -> Self {
        use EngineCode as C;
        let (code, paths) = match &error {
            AnrError::NoExeFolder => (C::NoExecutable, Vec::new()),
            AnrError::PackageIncomplete(path) => (C::FilesMissing, vec![path.clone()]),
            AnrError::NotInstalled | AnrError::NoRecord => (C::NotInstalled, Vec::new()),
            AnrError::Io { path, .. } => (C::Io, vec![path.clone()]),
            AnrError::Fs(_) => (C::Io, Vec::new()),
            AnrError::Run { .. }
            | AnrError::ScriptFailed { .. }
            | AnrError::RecordMissing { .. } => (C::Script, Vec::new()),
            AnrError::InvalidModelSize(_) => (C::Ini, Vec::new()),
        };
        EngineFailure::new(Engine::AnrFg, code, &error).paths(paths)
    }
}

/// What frame generation the HelixSR folder in use has; for a folder without any (or none in
/// use) what the game's HelixSR Scaler install has.
fn frame_gen_caps(layout: &GameLayout, folder: Option<&HelixSrFolder>) -> helixsr::FrameGenCaps {
    if let Some(folder) = folder
        && folder.frame_gen_kind() != FrameGenKind::None
    {
        return folder.frame_gen;
    }
    let ngx = layout
        .exe_dir
        .as_deref()
        .and_then(hx_install::hscaler_record)
        .map(|record| record.ngx);
    match (ngx, hx_install::frame_generation_state(layout)) {
        (Some(true), Some(_)) => helixsr::FrameGenCaps {
            kind: FrameGenKind::Custom,
            max_multiplier: helixsr::CUSTOM_FG_MAX_MULTIPLIER,
            dynamic: true,
        },
        (Some(false), Some(_)) => helixsr::FrameGenCaps {
            kind: FrameGenKind::Dlssg,
            max_multiplier: 2,
            dynamic: false,
        },
        _ => helixsr::FrameGenCaps::default(),
    }
}

/// A refusal to switch HelixSR's frame generation as a typed error; other failures stay engine
/// failures.
fn frame_generation_failure(error: HxInstallError) -> ScalerError {
    match error {
        HxInstallError::FrameGenerationUnavailable(block) => {
            ScalerError::FrameGenerationUnavailable {
                block: block.into(),
            }
        }
        other => EngineFailure::from(other).into(),
    }
}

fn setup_failure(error: SetupError) -> EngineFailure {
    let code = match &error {
        SetupError::ConsentRequired => EngineCode::ConsentRequired,
        SetupError::Download(_) | SetupError::Github(_) => EngineCode::Download,
        SetupError::Run(_) | SetupError::BuildToolsMissing => EngineCode::Run,
        SetupError::NetworkNotBuilt { .. } => EngineCode::NotBuilt,
        SetupError::Io(_) | SetupError::Extract(_) => EngineCode::Io,
        _ => EngineCode::Other,
    };
    EngineFailure::new(Engine::HelixSrSetup, code, error)
}

fn toolchain_failure(error: ToolchainError) -> EngineFailure {
    let code = match &error {
        ToolchainError::Fetch(_) => EngineCode::Download,
        ToolchainError::Run(_) | ToolchainError::Numpy(_) => EngineCode::Run,
        _ => EngineCode::Io,
    };
    EngineFailure::new(Engine::HelixSrSetup, code, error)
}

fn settings_failure(error: impl ToString) -> EngineFailure {
    EngineFailure::new(Engine::Settings, EngineCode::Ini, error.to_string())
}

impl From<SettingsError> for ScalerError {
    fn from(error: SettingsError) -> Self {
        settings_failure(error).into()
    }
}

impl From<HxScalerError> for ScalerError {
    fn from(error: HxScalerError) -> Self {
        settings_failure(error).into()
    }
}

pub(crate) fn block_error(block: BackendBlock) -> ScalerError {
    match block {
        BackendBlock::NeedsHelixSr | BackendBlock::NeedsHelixSrLegacy => ScalerError::NeedsHelixSr,
        BackendBlock::NeedsHelixSrBuild => ScalerError::NeedsHelixSrBuild,
        reason => ScalerError::Unavailable { reason },
    }
}

// ---------------------------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------------------------

/// Why OptiScaler gets its file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum OptiNameReason {
    /// Picked by hand.
    User,
    /// OptiScaler already sits beside the `.exe` under this name.
    Installed,
    /// The compatibility list asks for it.
    Listed,
    /// A Vulkan game (`winmm.dll`).
    Vulkan,
    /// The game has its own file under the usual name.
    Taken,
    /// The default (`dxgi.dll`).
    Default,
}

impl From<NameReason> for OptiNameReason {
    fn from(reason: NameReason) -> Self {
        match reason {
            NameReason::User => OptiNameReason::User,
            NameReason::Installed => OptiNameReason::Installed,
            NameReason::Listed => OptiNameReason::Listed,
            NameReason::Vulkan => OptiNameReason::Vulkan,
            NameReason::Taken => OptiNameReason::Taken,
            NameReason::Default => OptiNameReason::Default,
        }
    }
}

/// OptiScaler's file name and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct OptiName {
    /// The file name next to the `.exe`.
    pub name: String,
    /// Why.
    pub reason: OptiNameReason,
}

/// What an apply was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ApplyKind {
    /// Nothing was installed before.
    Install,
    /// Another backend was installed before.
    Switch,
    /// The same backend again (repair, update, new file name).
    Update,
}

/// What [`Service::apply`](crate::confirm) did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ApplyResult {
    /// The game.
    pub game: GameId,
    /// The backend now installed.
    pub backend: BackendId,
    /// The backend installed before.
    pub previous: Option<BackendId>,
    /// Install, switch or update.
    pub kind: ApplyKind,
    /// OptiScaler's file name, for backends that have one.
    pub optiscaler_name: Option<String>,
    /// Game files moved into a backup by this install.
    pub moved_aside: Vec<String>,
    /// Files the user replaced by hand that were left alone.
    pub kept: Vec<String>,
    /// Components downloaded for it.
    pub downloaded: Vec<ComponentNeed>,
    /// Launch-setting changes.
    pub launch: Vec<ApplyReport>,
    /// Steam was closed for the launch change and started again.
    pub steam_restarted: bool,
    /// A warning about the combination with MAKO.
    pub combo_warning: Option<ComboWarning>,
    /// HelixSR Scaler was installed over an install with HelixSR's frame generation on (an
    /// update): whether it is still on, was switched on again, or could not be.
    pub frame_generation: Option<HxFgCarryOver>,
}

/// What [`Service::uninstall`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct UninstallResult {
    /// The game.
    pub game: GameId,
    /// The backend removed.
    pub backend: BackendId,
    /// Game files put back.
    pub restored: Vec<String>,
    /// Files left in place (not provably the install's, or the user's).
    pub left_in_place: Vec<PathBuf>,
    /// Launch-setting changes.
    pub launch: Vec<ApplyReport>,
    /// Steam was closed for the launch change and started again.
    pub steam_restarted: bool,
}

/// Which way an update goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct UpdateInfo {
    /// What the game has (`<key>-<version>` or a HelixSR version).
    pub from: String,
    /// What the update installs.
    pub to: String,
    /// Why.
    pub reason: dto::UpdateReason,
}

/// One game's result in [`Service::update_all`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum UpdateOutcome {
    /// Updated.
    Updated {
        /// What was done.
        result: ApplyResult,
    },
    /// Skipped (game running, ...).
    Skipped {
        /// Why.
        error: ScalerError,
    },
    /// Failed.
    Failed {
        /// Why.
        error: ScalerError,
    },
}

/// One game in [`Service::update_all`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct GameUpdate {
    /// The game.
    pub game: GameId,
    /// What the update was.
    pub update: UpdateInfo,
    /// How it went.
    pub outcome: UpdateOutcome,
}

/// OptiScaler's file names for a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct OptiNames {
    /// The name OptiScaler is installed under now.
    pub current: Option<String>,
    /// The name picked by hand (`None`: automatic).
    pub chosen: Option<String>,
    /// The name automatic choice gives, and why.
    pub auto: OptiName,
    /// Every name that can be picked.
    pub options: Vec<String>,
}

/// The upscaler HelixSR Scaler runs (HelixSR 3.0 and newer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HxUpscalerName {
    /// HLX DLSS, Preset E.
    DlssE,
    /// HLX DLSS, Preset K.
    DlssK,
    /// HLX FSR 4.
    Fsr4,
    /// HLX FSR 4 Full.
    Fsr4Full,
}

impl From<HxUpscaler> for HxUpscalerName {
    fn from(value: HxUpscaler) -> Self {
        match value {
            HxUpscaler::DlssE => HxUpscalerName::DlssE,
            HxUpscaler::DlssK => HxUpscalerName::DlssK,
            HxUpscaler::Fsr4 => HxUpscalerName::Fsr4,
            HxUpscaler::Fsr4Full => HxUpscalerName::Fsr4Full,
        }
    }
}

impl From<HxUpscalerName> for HxUpscaler {
    fn from(value: HxUpscalerName) -> Self {
        match value {
            HxUpscalerName::DlssE => HxUpscaler::DlssE,
            HxUpscalerName::DlssK => HxUpscaler::DlssK,
            HxUpscalerName::Fsr4 => HxUpscaler::Fsr4,
            HxUpscalerName::Fsr4Full => HxUpscaler::Fsr4Full,
        }
    }
}

/// Why a HelixSR Scaler upscaler cannot be picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HxUpscalerBlock {
    /// Preset K is not built in the HelixSR folder.
    PresetKNotBuilt,
    /// HLX FSR 4 Full is not in the release.
    FullMissing,
    /// HLX FSR 4 Full is DirectX 12 only.
    FullNeedsDx12,
    /// HLX FSR 4 Full is not made for this GPU.
    FullGpu,
}

/// One HelixSR Scaler upscaler and whether it can be picked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HxUpscalerOption {
    /// The upscaler.
    pub value: HxUpscalerName,
    /// Why it cannot be picked (`None`: it can).
    pub block: Option<HxUpscalerBlock>,
}

/// The kind of frame generation a HelixSR release has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HxFgKind {
    /// None (1.x, 3.0 - 3.3, no folder).
    #[default]
    None,
    /// HelixSR 2.0: NVIDIA's DLSS Frame Generation run by HelixSR (2x), built by its setup.
    Dlssg,
    /// HelixSR 3.4 and newer: HelixSR's own frame generation (2x to 6x), shipped with HelixSR
    /// Scaler.
    Custom,
}

impl From<FrameGenKind> for HxFgKind {
    fn from(kind: FrameGenKind) -> Self {
        match kind {
            FrameGenKind::None => HxFgKind::None,
            FrameGenKind::Dlssg => HxFgKind::Dlssg,
            FrameGenKind::Custom => HxFgKind::Custom,
        }
    }
}

/// HelixSR's frame generation switch for a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HxFrameGeneration {
    /// Which frame generation (of the HelixSR folder in use, else of the install).
    pub kind: HxFgKind,
    /// It is on.
    pub on: bool,
    /// Why it cannot be switched (`None`: it can).
    pub block: Option<HxFgBlock>,
}

/// Why HelixSR's frame generation cannot be switched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HxFgBlock {
    /// The HelixSR folder has no frame generation (neither 2.0's nor 3.4's).
    NoFolder,
    /// HelixSR Scaler of the release's kind (2.0, or a 3.x install for 3.4) is not installed.
    NotInstalled,
    /// The game has no DLSS Frame Generation.
    NoDlssFrameGen,
    /// HelixSR 2.0: the setup has not built frame generation.
    NotBuilt,
    /// HelixSR 3.4: the game's HelixSR Scaler install lacks the frame generation files (it was
    /// installed from a release without them): update the install.
    FilesMissing,
}

impl From<hx_install::FgBlock> for HxFgBlock {
    fn from(block: hx_install::FgBlock) -> Self {
        match block {
            hx_install::FgBlock::NoFolder => HxFgBlock::NoFolder,
            hx_install::FgBlock::NotInstalled => HxFgBlock::NotInstalled,
            hx_install::FgBlock::NoDlssFrameGen => HxFgBlock::NoDlssFrameGen,
            hx_install::FgBlock::NotBuilt => HxFgBlock::NotBuilt,
            hx_install::FgBlock::FilesMissing => HxFgBlock::FilesMissing,
        }
    }
}

/// Frame generation on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HxFgState {
    /// Off.
    Off,
    /// On.
    On,
}

/// The frame generation settings of a game with HelixSR 3.4 (`OptiScaler.ini` and the frame
/// generation's own `helixsr.ini`). Every setting except `scene_change`, `latency_pacing` and
/// `pause_in_menu` is unverified (see [`HxFgSetting::verified`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HxFgConfig {
    /// Multiplier 2 to 6 forced on the game; `null` (auto): the game's own setting.
    pub multiplier: Option<u8>,
    /// Dynamic multi frame generation.
    pub dynamic: bool,
    /// Frame rate dynamic mode aims for, 10 to 600; `null` (auto): the monitor's refresh rate.
    pub target_fps: Option<u32>,
    /// Most generated frames per real frame, 1 to 5.
    pub max_generated_frames: u8,
    /// Handle camera cuts (default on).
    pub scene_change: bool,
    /// Lower input latency where frame generation makes the game wait (default on).
    pub latency_pacing: bool,
    /// Frame generation off while HelixSR Scaler's menu is open (default off).
    pub pause_in_menu: bool,
}

impl From<hxscaler::FgConfig> for HxFgConfig {
    fn from(c: hxscaler::FgConfig) -> Self {
        Self {
            multiplier: c.multiplier,
            dynamic: c.dynamic,
            target_fps: c.target_fps,
            max_generated_frames: c.max_generated_frames,
            scene_change: c.scene_change,
            latency_pacing: c.latency_pacing,
            pause_in_menu: c.pause_in_menu,
        }
    }
}

impl From<HxFgConfig> for hxscaler::FgConfig {
    fn from(c: HxFgConfig) -> Self {
        Self {
            multiplier: c.multiplier,
            dynamic: c.dynamic,
            target_fps: c.target_fps,
            max_generated_frames: c.max_generated_frames,
            scene_change: c.scene_change,
            latency_pacing: c.latency_pacing,
            pause_in_menu: c.pause_in_menu,
        }
    }
}

/// Why a [`HxFgConfig`] is not valid (nothing was written).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HxFgConfigError {
    /// The multiplier is not 2 to 6.
    Multiplier {
        /// The value given.
        value: u8,
    },
    /// The target frame rate is not 10 to 600.
    TargetFps {
        /// The value given.
        value: u32,
    },
    /// The cap is not 1 to 5 generated frames.
    MaxGeneratedFrames {
        /// The value given.
        value: u8,
    },
}

impl From<hxscaler::FgConfigError> for HxFgConfigError {
    fn from(error: hxscaler::FgConfigError) -> Self {
        match error {
            hxscaler::FgConfigError::Multiplier(value) => HxFgConfigError::Multiplier { value },
            hxscaler::FgConfigError::TargetFps(value) => HxFgConfigError::TargetFps { value },
            hxscaler::FgConfigError::MaxGeneratedFrames(value) => {
                HxFgConfigError::MaxGeneratedFrames { value }
            }
        }
    }
}

/// What a frame generation setting's value looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HxFgSettingKind {
    /// One of `choices`.
    Choice,
    /// A whole number from `min` to `max`.
    Range,
}

/// One setting of HelixSR 3.4's frame generation, as the files store it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HxFgSetting {
    /// `Section.Key` (the name in `OptiScaler.ini` or in the frame generation's `helixsr.ini`).
    pub id: String,
    /// Choice or number range.
    pub kind: HxFgSettingKind,
    /// The allowed values of a choice.
    pub choices: Vec<String>,
    /// Smallest value of a range (as stored).
    pub min: Option<u32>,
    /// Largest value of a range (as stored).
    pub max: Option<u32>,
    /// The value that means HelixSR's own default (`auto` in `OptiScaler.ini`).
    pub default: String,
    /// The release's files document this setting's encoding and effect; `false`: only read from
    /// the files, never run (the UI labels it).
    pub verified: bool,
    /// Translation key of the setting's label.
    pub label_key: String,
    /// The setting is part of [`HxFgConfig`] (the others are shown but not written by
    /// `set_hx_frame_generation_config`).
    pub editable: bool,
}

/// HelixSR's frame generation in a game: what it is, whether it is on, what is set and what can
/// be set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HxFrameGenDto {
    /// Which frame generation (of the HelixSR folder in use, else of the install).
    pub kind: HxFgKind,
    /// On or off.
    pub state: HxFgState,
    /// Why it cannot be switched on (`None`: it can).
    pub block: Option<HxFgBlock>,
    /// The settings as they are in the game (3.4 only).
    pub config: Option<HxFgConfig>,
    /// The settings the installed HelixSR reads (3.4 only).
    pub settings: Vec<HxFgSetting>,
    /// Largest multiplier (0: none, 2: HelixSR 2.0, 6: HelixSR 3.4).
    pub max_multiplier: u8,
    /// Dynamic multi frame generation is supported.
    pub dynamic_supported: bool,
    /// The HelixSR version involved is newer than what this project verified.
    pub unverified: bool,
    /// Translation keys of the problems HelixSR's release notes list.
    pub known_issue_keys: Vec<String>,
    /// MAKO is on for the game too: both generate frames.
    pub combo_warning: Option<ComboWarning>,
}

/// What became of HelixSR's frame generation when HelixSR was updated in a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HxFgCarryOver {
    /// It was on and is still on.
    Kept,
    /// The update turned it off (the older release's provider is gone) and it was switched on
    /// again.
    Reapplied,
    /// The update turned it off and it cannot be switched on again here.
    NotReapplied {
        /// Why not.
        block: HxFgBlock,
    },
    /// The update turned it off and switching it on again failed (a file error; see the log).
    ReapplyFailed,
}

/// The third-party downloads HelixSR's build makes on this PC (what the user consents to).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HxDownloads {
    /// NVIDIA's DLSS DLL (the network; every release).
    pub nvidia_dlss: bool,
    /// NVIDIA's DLSS Frame Generation DLL and NGX core (HelixSR 2.0's frame generation).
    pub nvidia_frame_generation: bool,
    /// Microsoft's shader compiler 1.9.2607.
    pub dxc_2607: bool,
    /// Microsoft's shader compiler 1.9.2609 (HLX FSR 4's shaders, 3.0 - 3.2).
    pub dxc_2609: bool,
    /// AMD's FSR 4 driver package (3.0 - 3.2).
    pub amd_driver: bool,
    /// The native Linux shader compiler for the Vulkan kernels.
    pub dxc_2609_linux_vulkan: bool,
}

impl From<hxsetup::Downloads> for HxDownloads {
    fn from(d: hxsetup::Downloads) -> Self {
        Self {
            nvidia_dlss: d.nvidia_dlss,
            nvidia_frame_generation: d.nvidia_frame_generation,
            dxc_2607: d.dxc_2607,
            dxc_2609: d.dxc_2609,
            amd_driver: d.amd_driver,
            dxc_2609_linux_vulkan: d.dxc_2609_linux_vulkan,
        }
    }
}

/// What a build of the HelixSR folder downloads from third parties
/// ([`hxsetup::downloads`]).
pub fn helixsr_build_downloads(folder: &Path, preset_k: bool, vulkan: bool) -> HxDownloads {
    hxsetup::downloads(
        folder,
        &BuildOptions {
            preset_k,
            vulkan,
            consent_third_party_downloads: true,
        },
    )
    .into()
}

/// The problems HelixSR's release notes list for 3.4 (translation keys, frame generation's
/// first).
pub const HX_KNOWN_ISSUES: [&str; 6] = [
    "helixsr.known_issue.menu_interpolated",
    "helixsr.known_issue.fast_camera_halo",
    "helixsr.known_issue.preset_k_overlay_freeze",
    "helixsr.known_issue.preset_k_deepreuse_hang",
    "helixsr.known_issue.fsr4_full_deepreuse_ghosting",
    "helixsr.known_issue.preset_k_foliage_sparkle",
];

/// Reported for HelixSR 3.4.0 only (not from the release; from a manager plugin's notes).
pub const HX_KNOWN_ISSUE_3_4_0: &str = "helixsr.known_issue.hlx_dlss_crash_3_4_0";

/// The translation key of a frame generation setting's label.
fn fg_label_key(name: &str) -> String {
    let key = match name {
        "HelixSR.QuickFlow" => "quick_flow",
        "HelixSR.PauseFGInMenu" => "pause_in_menu",
        "DLSSG.OverrideInterpolationCount" => "multiplier",
        "DLSSG.OverrideForceDMFG" => "dynamic",
        "DLSSG.FramerateTargetDMFG" => "target_fps",
        "DlssFrameGeneration.MaxGeneratedFrames" => "max_generated_frames",
        "DlssFrameGeneration.SceneChange" => "scene_change",
        "DlssFrameGeneration.LatencyPacing" => "latency_pacing",
        other => {
            return format!(
                "hx_fg.setting.{}.label",
                other.to_lowercase().replace('.', "_")
            );
        }
    };
    format!("hx_fg.setting.{key}.label")
}

/// Settings that [`HxFgConfig`] covers.
const FG_CONFIG_SETTINGS: [&str; 7] = [
    "DLSSG.OverrideInterpolationCount",
    "DLSSG.OverrideForceDMFG",
    "DLSSG.FramerateTargetDMFG",
    "DlssFrameGeneration.MaxGeneratedFrames",
    "DlssFrameGeneration.SceneChange",
    "DlssFrameGeneration.LatencyPacing",
    "HelixSR.PauseFGInMenu",
];

/// The frame generation settings an install of this version reads.
pub fn fg_settings_for(version: &[u32]) -> Vec<HxFgSetting> {
    hxscaler::settings_for(version)
        .filter(|s| s.frame_generation)
        .map(|s| {
            let id = hxscaler::setting_name(s);
            let (kind, choices, min, max) = match s.kind {
                hxscaler::ValueKind::Choice(values) => (
                    HxFgSettingKind::Choice,
                    values.iter().map(|v| (*v).to_owned()).collect(),
                    None,
                    None,
                ),
                hxscaler::ValueKind::Range { min, max } => {
                    (HxFgSettingKind::Range, Vec::new(), Some(min), Some(max))
                }
            };
            HxFgSetting {
                label_key: fg_label_key(&id),
                editable: FG_CONFIG_SETTINGS.contains(&id.as_str()),
                id,
                kind,
                choices,
                min,
                max,
                default: s.default.to_owned(),
                verified: s.verified,
            }
        })
        .collect()
}

/// ANR FG's model size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum AnrModelSize {
    /// ANR FG decides.
    Auto,
    /// The large model.
    Large,
    /// The small model.
    Small,
}

impl From<ModelSize> for AnrModelSize {
    fn from(size: ModelSize) -> Self {
        match size {
            ModelSize::Auto => AnrModelSize::Auto,
            ModelSize::Large => AnrModelSize::Large,
            ModelSize::Small => AnrModelSize::Small,
        }
    }
}

impl From<AnrModelSize> for ModelSize {
    fn from(size: AnrModelSize) -> Self {
        match size {
            AnrModelSize::Auto => ModelSize::Auto,
            AnrModelSize::Large => ModelSize::Large,
            AnrModelSize::Small => ModelSize::Small,
        }
    }
}

/// Everything about a game's upscaler install that the card's slot does not carry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct UpscaleInfo {
    /// The game.
    pub game: GameId,
    /// The backend installed (by this tool or the Python tool).
    pub backend: Option<BackendId>,
    /// OptiScaler's (or ANR FG's) proxy DLL name.
    pub proxy_dll: Option<String>,
    /// `<key>-<version>` of an OptiScaler install, or HelixSR's version.
    pub version: Option<String>,
    /// Problems of the install (launch entry missing included).
    pub issues: Vec<IssueKind>,
    /// An update is available.
    pub update: Option<UpdateInfo>,
    /// HelixSR Scaler's upscaler in the game (HelixSR 3.0 and newer).
    pub hx_upscaler: Option<HxUpscalerName>,
    /// The HelixSR Scaler upscalers offered.
    pub hx_upscalers: Vec<HxUpscalerOption>,
    /// HelixSR's frame generation (HelixSR 2.0's or 3.4's Scaler in a DLSS-G game): its kind and
    /// state.
    pub frame_generation: Option<HxFrameGeneration>,
    /// The installed HelixSR is newer than what this project verified (3.4.x): the UI labels it.
    pub unverified: bool,
    /// ANR FG's model size.
    pub anr_model_size: Option<AnrModelSize>,
}

/// One setting of HelixSR's settings form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HxSettingField {
    /// The ini section.
    pub section: String,
    /// The key.
    pub key: String,
    /// A fraction 0.0–1.0 (else one of `values`).
    pub fraction: bool,
    /// The allowed values of a choice.
    pub values: Vec<String>,
    /// The value set in the game (`None`: HelixSR's default).
    pub value: Option<String>,
    /// The installed HelixSR reads it.
    pub available: bool,
}

/// HelixSR's settings form for a game (`helixsr.ini`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HxSettings {
    /// The files written (one per folder HelixSR reads it from).
    pub files: Vec<PathBuf>,
    /// The fields.
    pub fields: Vec<HxSettingField>,
}

/// Which log [`Service::log_text`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum LogKind {
    /// `OptiScaler.log` next to the `.exe`.
    OptiScaler,
    /// The newest `helixsr.log` of the install.
    HelixSr,
}

/// The end of a log file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LogText {
    /// The file.
    pub path: PathBuf,
    /// Its last [`LOG_CAP`] bytes as text.
    pub text: String,
    /// The file is longer than what is returned.
    pub truncated: bool,
    /// What `helixsr.log` says (`None` for other logs and when the file cannot be inspected).
    #[serde(default)]
    #[ts(optional = nullable)]
    pub summary: Option<LogSummaryDto>,
}

/// What kind of problem a log line reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum LogProblemKind {
    /// The line says `error`.
    Error,
    /// The line says `failed`.
    Failed,
    /// The line says the network is not running.
    NotRunning,
    /// The line mentions a red frame or red border.
    RedFrame,
}

/// A log line that reports a problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LogProblemDto {
    /// What the line reports.
    pub kind: LogProblemKind,
    /// The line, trimmed.
    pub line: String,
}

/// The typed summary of `helixsr.log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LogSummaryDto {
    /// The first HelixSR version named in the log.
    pub version: Option<String>,
    /// Lanes of the network kernels (32 or 64) when the log says.
    pub wave_size: Option<u32>,
    /// The last `wave size:` line of the log (empty when there is none).
    pub wave_line: String,
    /// The last four distinct problem lines.
    pub problems: Vec<LogProblemDto>,
}

impl From<hxlog::LogSummary> for LogSummaryDto {
    fn from(summary: hxlog::LogSummary) -> Self {
        Self {
            version: summary.version,
            wave_size: summary.wave,
            wave_line: summary.wave_line,
            problems: summary
                .problems
                .into_iter()
                .map(|problem| LogProblemDto {
                    kind: match problem.kind {
                        hxlog::ProblemKind::Error => LogProblemKind::Error,
                        hxlog::ProblemKind::Failed => LogProblemKind::Failed,
                        hxlog::ProblemKind::NotRunning => LogProblemKind::NotRunning,
                        hxlog::ProblemKind::RedFrame => LogProblemKind::RedFrame,
                    },
                    line: problem.line,
                })
                .collect(),
        }
    }
}

/// Largest part of an upstream `WARNING.txt` that [`Service::warning_text`] returns.
pub const WARNING_TEXT_CAP: u64 = 64 * 1024;

/// The upstream text of a one-time warning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct WarningText {
    /// The upstream `WARNING.txt` (at most [`WARNING_TEXT_CAP`] bytes, UTF-8 lossy); `None`
    /// when the component is not downloaded yet (or the key has no upstream text).
    pub text: Option<String>,
    /// The file the text was read from.
    pub source: Option<PathBuf>,
}

/// The state of a component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ComponentState {
    /// Not downloaded.
    NotInstalled,
    /// The manifest's version is ready.
    Ready,
    /// An older version is there; the manifest has a newer one.
    UpdateAvailable,
    /// Extracted but not verified: waits for the user's decision (AMD Lite).
    Unverified,
}

/// One component for the components page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ComponentDto {
    /// Store key (`fsr4-rx7000`, `optiscaler`, ...).
    pub key: String,
    /// Manifest key (`fsr4-dll`, ...).
    pub component: String,
    /// Versions in the store (and the old tool's folders).
    pub installed: Vec<String>,
    /// The manifest's version.
    pub manifest_version: Option<String>,
    /// State.
    pub state: ComponentState,
    /// Download size in bytes.
    #[ts(type = "number")]
    pub size: u64,
    /// Marked experimental in the manifest.
    pub experimental: bool,
    /// Games whose install comes from it.
    pub used_by: u32,
}

/// Progress of a download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct DownloadProgress {
    /// Store key.
    pub key: String,
    /// Bytes done.
    #[ts(type = "number")]
    pub done: u64,
    /// Bytes in all.
    #[ts(type = "number")]
    pub total: u64,
}

/// What [`Service::download`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct DownloadReport {
    /// Downloaded and installed into the store.
    pub downloaded: Vec<ComponentNeed>,
    /// Copied from the old tool's component folder.
    pub imported: Vec<String>,
    /// Already ready.
    pub ready: Vec<String>,
    /// Stale component folders removed afterwards.
    pub pruned: Vec<PathBuf>,
}

/// The HelixSR folder layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HelixSrLayoutName {
    /// 1.8 – 1.9.
    Legacy,
    /// 2.0.
    Modern,
    /// 3.0 and newer.
    Ngx,
}

/// Why a HelixSR folder cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HelixSrProblem {
    /// Not a HelixSR release.
    NotHelixSr,
    /// Older than 1.8.
    TooOld,
    /// Not built.
    NotBuilt,
}

/// A HelixSR release that can be downloaded and built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HelixSrRelease {
    /// `X.Y.Z`.
    pub version: String,
    /// Download size in bytes.
    #[ts(type = "number")]
    pub size: u64,
    /// Newer than the version this project verified, or marked unverified by the manifest
    /// (3.4.x).
    pub unverified: bool,
    /// Its setup can build Preset K.
    pub preset_k: bool,
    /// Its setup can build HLX DLSS's Vulkan kernels.
    pub vulkan: bool,
}

/// The HelixSR page: the folder in use, what is built, the releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HelixSrStatus {
    /// The folder in use.
    pub folder: Option<PathBuf>,
    /// Its version.
    pub version: Option<String>,
    /// Its layout.
    pub layout: Option<HelixSrLayoutName>,
    /// Usable as it is.
    pub ready: bool,
    /// Why not.
    pub problem: Option<HelixSrProblem>,
    /// The network is built.
    pub network_built: bool,
    /// HLX FSR 4 is built.
    pub hlx_built: bool,
    /// Frame generation is built (2.0; 3.4's needs no build and counts as built).
    pub fg_built: bool,
    /// The frame generation the folder in use has: none, HelixSR 2.0's, or 3.4's own.
    pub frame_gen: HxFgKind,
    /// The HelixSR folder in use is newer than what this project verified (3.4.x).
    pub unverified: bool,
    /// What building the folder in use downloads from third parties (NVIDIA's DLSS DLL and the
    /// shader compiler for 3.4; more for older releases).
    pub downloads: Option<HxDownloads>,
    /// Preset K can be built (3.2.1 and newer).
    pub preset_k_available: bool,
    /// Preset K is built.
    pub preset_k_built: bool,
    /// The Vulkan kernels can be built (3.3 and newer).
    pub vulkan_available: bool,
    /// The Vulkan kernels are built.
    pub vulkan_built: bool,
    /// The upscaling backends the folder offers.
    pub ways: Vec<BackendId>,
    /// The folder was downloaded and built by this tool.
    pub managed: bool,
    /// The version this project verified (manifest component `helixsr`).
    pub recommended_version: Option<String>,
    /// Releases that can be downloaded and built.
    pub releases: Vec<HelixSrRelease>,
    /// The release list could not be fetched.
    pub releases_unavailable: bool,
}

/// What to download and build.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HelixSrBuildRequest {
    /// The version (`None`: the newest).
    pub version: Option<String>,
    /// Also build Preset K.
    pub preset_k: bool,
    /// Also build HLX DLSS's Vulkan kernels.
    pub vulkan: bool,
}

/// How a HelixSR build ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum HelixSrBuildOutcome {
    /// Nothing was due.
    UpToDate,
    /// Built.
    Built,
    /// The network is built, HLX FSR 4 is not.
    HlxNotBuilt,
    /// The network is built, Preset K is not.
    PresetKNotBuilt,
    /// The network is built, something else is not.
    Incomplete,
}

/// What [`Service::build_helixsr`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct HelixSrBuildResult {
    /// The folder now in use.
    pub folder: PathBuf,
    /// Its version.
    pub version: String,
    /// How the build ended.
    pub outcome: HelixSrBuildOutcome,
    /// Frame generation is built (`None`: the release has none to build).
    pub fg: Option<bool>,
    /// The frame generation the release has: none, HelixSR 2.0's (built by the setup) or 3.4's
    /// own (shipped, nothing to build).
    pub frame_gen: HxFgKind,
    /// The Vulkan kernels are built (`None`: not asked for).
    pub vulkan: Option<bool>,
    /// Preset K is built (`None`: not asked for).
    pub preset_k: Option<bool>,
    /// Older downloads removed.
    pub pruned: Vec<PathBuf>,
    /// The last lines of the setup (diagnostics).
    pub lines: Vec<String>,
}

/// A step of a takeover the user has to do by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ManualStep {
    /// Take this text out of the game's launch settings.
    RemoveLaunchFragment {
        /// The fragment.
        text: String,
    },
}

/// What [`Service::takeover`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct TakeoverResult {
    /// The game.
    pub game: GameId,
    /// The tool whose install was undone.
    pub tool: ForeignToolKind,
    /// Files moved into `fgsa-takeover-backup/` (from, to).
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// `OptiScaler.ini` keys put back.
    pub ini_restored: Vec<String>,
    /// Launch fragments removed through the launch layer.
    pub launch_removed: Vec<String>,
    /// What is left for the user.
    pub manual_steps: Vec<ManualStep>,
    /// Files left in place (not provably the tool's).
    pub left_in_place: Vec<PathBuf>,
    /// The backend of this tool that does the same job.
    pub suggested: Option<BackendId>,
}

/// Why a leftover is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum LeftoverKind {
    /// A backup identical to the file in place.
    StaleBackup,
    /// A backup that differs from the file in place.
    BackupDiffers,
    /// A backup that must be put back.
    BackupNeedsRestore,
    /// An empty tool folder.
    EmptyFolder,
    /// A log.
    Log,
    /// An OptiScaler / HelixSR build without record.
    OrphanedProxy,
    /// An orphaned build whose `.b` backup holds a game file.
    OrphanedProxyWithBackup,
    /// An orphaned build with an `OptiScaler.ini`.
    OrphanedProxyWithConfig,
    /// `OptiScaler.ini` without OptiScaler.
    ConfigFile,
    /// A helper script of a tool.
    ToolScript,
    /// HelixSR's copy of the previous state.
    PreviousStateArchive,
}

/// A file another tool left in the game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LeftoverDto {
    /// The file or folder.
    pub path: PathBuf,
    /// The tool it belongs to.
    pub tool: ForeignToolKind,
    /// Deleting it loses nothing.
    pub safe_to_delete: bool,
    /// Why it is listed.
    pub kind: LeftoverKind,
    /// The file in place it is a backup of.
    pub original: Option<PathBuf>,
}

/// What [`Service::remove_leftovers`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LeftoverRemoval {
    /// Moved to the trash.
    pub removed: Vec<PathBuf>,
    /// Not moved: changed since the scan, not safe, or not listed.
    pub skipped: Vec<PathBuf>,
    /// Not moved because they are on another filesystem than the trash and too large to copy
    /// into it (64 MiB); they are still in place.
    #[serde(default)]
    pub too_large: Vec<PathBuf>,
}

/// The live upscaler status of one running game (for the poll).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScalerRuntimeDto {
    /// The game.
    pub game: GameId,
    /// The backend installed.
    pub backend: Option<BackendId>,
    /// The card's status (headline, lines, notes).
    pub status: RuntimeStatus,
}

/// MAKO's and the upscaler's live status of the running games from one process snapshot
/// ([`Service::runtime`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RuntimeSnapshot {
    /// What MAKO is doing in each running game.
    pub mako: Vec<crate::mako_ops::MakoRuntimeDto>,
    /// What the upscaler layer is doing in each running game with an install.
    pub upscaler: Vec<ScalerRuntimeDto>,
}

/// The manifest and compatibility database in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ManifestStatus {
    /// Where the manifest came from.
    pub manifest: DocumentSource,
    /// Its date.
    pub generated: String,
    /// Where the compatibility database came from.
    pub compat: DocumentSource,
}

// ---------------------------------------------------------------------------------------------
// Internal model
// ---------------------------------------------------------------------------------------------

/// The upscaling install found in a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Installed {
    pub(crate) backend: BackendId,
    /// OptiScaler's / HelixSR Scaler's / ANR FG's proxy name.
    pub(crate) name: Option<String>,
    /// `<key>-<version>` of an OptiScaler install.
    pub(crate) source: Option<String>,
    /// HelixSR's version.
    pub(crate) version: Option<String>,
    /// The record names a replaced variant (`lossy2`).
    pub(crate) legacy: bool,
}

impl Installed {
    /// The `WINEDLLOVERRIDES` entry the install needs (ANR FG always adds its proxy).
    pub(crate) fn override_name(&self) -> Option<String> {
        launch_override(self.backend, self.name.as_deref())
    }
}

/// The DLL a backend under `name` needs in `WINEDLLOVERRIDES`.
pub(crate) fn launch_override(backend: BackendId, name: Option<&str>) -> Option<String> {
    let name = name?;
    (backend == BackendId::AnrFg || dlloverride::needs_override(name)).then(|| name.to_owned())
}

/// The upscaling install in a game, if any.
pub(crate) fn current_install(layout: &GameLayout) -> Option<Installed> {
    match issues::state(layout) {
        state @ InstallState::Scaler { .. } => {
            let choice = state.choice()?;
            let InstallState::Scaler {
                optiscaler_name,
                source,
                legacy_variant,
                ..
            } = state
            else {
                return None;
            };
            Some(Installed {
                backend: BackendId::of_choice(choice),
                name: Some(optiscaler_name),
                source: (!source.is_empty()).then_some(source),
                version: None,
                legacy: legacy_variant,
            })
        }
        InstallState::HelixSrPresent { kind } => {
            let hx = hx_install::hx_state(layout, None);
            let way = hx.way.unwrap_or(match kind {
                issues::HelixSrKind::Scaler => HxWay::Scaler,
                issues::HelixSrKind::OptiScaler => HxWay::OptiScaler,
                issues::HelixSrKind::Dlss => HxWay::Dlss,
                issues::HelixSrKind::Direct => HxWay::Direct,
            });
            Some(Installed {
                backend: BackendId::HelixSr(way),
                name: hx.optiscaler_name.filter(|_| way.uses_optiscaler_name()),
                source: None,
                version: hx.version,
                legacy: false,
            })
        }
        InstallState::NotInstalled => anrfg::state(layout).map(|anr| Installed {
            backend: BackendId::AnrFg,
            name: Some(anr.proxy),
            source: None,
            version: anr.record.and_then(|r| r.package_version),
            legacy: false,
        }),
    }
}

/// What an engine installed.
struct Placed {
    name: Option<String>,
    override_add: Option<String>,
    override_remove: Option<String>,
    moved_aside: Vec<String>,
    kept: Vec<String>,
    /// HelixSR Scaler: whether its frame generation was on before and after the install.
    fg: Option<(Option<bool>, Option<bool>)>,
}

/// What an engine removed.
struct Removed {
    override_remove: Option<String>,
    restored: Vec<String>,
    left_in_place: Vec<PathBuf>,
}

/// How the launch settings can be written right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LaunchNeed {
    /// No launch change is needed.
    None,
    /// Writable.
    Writable,
    /// Steam must be closed first.
    SteamMustClose,
    /// A launcher must be closed first.
    LauncherMustClose(LauncherGroup),
    /// It cannot be written.
    Failed(LaunchFailure),
}

/// Whether the user's earlier answers count (a repair asks nothing but downloads and Steam).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A choice made by the user.
    Choose,
    /// Re-applying the recorded choice.
    Repair,
    /// An update of the recorded choice.
    Update,
}

/// Everything [`Service::plan`](crate::confirm) shows and [`Service::apply`](crate::confirm)
/// needs, worked out before anything is changed.
#[derive(Debug, Clone)]
pub(crate) struct Prepared {
    pub(crate) game: Game,
    pub(crate) layout: GameLayout,
    pub(crate) backend: BackendId,
    pub(crate) current: Option<Installed>,
    pub(crate) kind: ApplyKind,
    pub(crate) block: Option<BackendBlock>,
    pub(crate) downloads: Vec<ComponentNeed>,
    pub(crate) name: Option<OptiName>,
    pub(crate) override_add: Option<String>,
    pub(crate) override_remove: Option<String>,
    pub(crate) placed: Vec<PathBuf>,
    pub(crate) launch: LaunchNeed,
    pub(crate) warning: Option<(String, Option<PathBuf>)>,
    pub(crate) anti_cheat: Vec<AntiCheatVendor>,
    pub(crate) experimental: bool,
    pub(crate) combo_warning: Option<ComboWarning>,
    pub(crate) mode: Mode,
}

/// Names and settings that feed OptiScaler's file name.
struct NameCtx {
    titles: Vec<String>,
    blocked: Vec<String>,
    chosen: Option<String>,
    db: Option<String>,
}

fn work_kind(kind: ApplyKind, mode: Mode) -> WorkKind {
    match (mode, kind) {
        (Mode::Repair, _) => WorkKind::Repairing,
        (Mode::Update, _) | (Mode::Choose, ApplyKind::Update) => WorkKind::Updating,
        _ => WorkKind::Installing,
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn fsr4_pack_name(key: &str) -> Option<Fsr4Pack> {
    match key.strip_prefix("fsr4-")? {
        "rx7000" => Some(Fsr4Pack::Rx7000),
        "rx6000" => Some(Fsr4Pack::Rx6000),
        "igpu-rdna2" => Some(Fsr4Pack::IgpuRdna2),
        "igpu-rdna3" => Some(Fsr4Pack::IgpuRdna3),
        _ => None,
    }
}

/// The manifest side of a store key: the manifest key, the version and the assets.
struct Resolved {
    component: String,
    version: String,
    assets: Vec<Asset>,
    experimental: bool,
}

impl Resolved {
    fn size(&self) -> u64 {
        self.assets.iter().map(|a| a.size).sum()
    }
}

// ---------------------------------------------------------------------------------------------
// Service: setup and shared helpers
// ---------------------------------------------------------------------------------------------

impl Service {
    /// Replaces the upscaler backends (downloads, programs, GPUs); tests inject fakes.
    pub fn set_scaler_backends(&mut self, backends: ScalerBackends) {
        self.scaler.backends = backends;
    }

    /// The upscaler backends in use.
    pub fn scaler_backends(&self) -> &ScalerBackends {
        &self.scaler.backends
    }

    /// The manifest in use.
    pub fn manifest(&self) -> &Manifest {
        &self.scaler.manifest
    }

    /// Replaces the manifest (tests, or a manifest loaded elsewhere). MAKO Renderer's component
    /// is taken from it.
    pub fn set_manifest(&mut self, manifest: Manifest) {
        self.scaler.manifest = manifest;
        self.wire_mako_component();
    }

    /// MAKO Renderer's component (`mako-renderer`) of the manifest in use becomes the one the
    /// install and the update status use.
    fn wire_mako_component(&mut self) {
        let component = self
            .scaler
            .manifest
            .components
            .get(crate::MAKO_COMPONENT)
            .cloned();
        self.set_mako_component(component);
    }

    /// Fetches the manifest and the compatibility database (falling back to the cached and then
    /// the bundled copies) and uses them; the compatibility data takes effect with the next scan.
    pub fn refresh_manifests(&mut self) -> ManifestStatus {
        let cache = self.data_dir().join("cache");
        let fetcher = self.scaler.backends.fetcher.clone();
        let manifest_url = self.scaler.backends.manifest_url.clone();
        let compat_url = self.scaler.backends.compat_url.clone();
        if let Ok(loaded) = load_with_fallback::<Manifest, FetchError>(
            || fetcher(&manifest_url),
            &cache.join("manifest.json"),
            BUNDLED_MANIFEST,
        ) {
            self.scaler.manifest = loaded.value;
            self.scaler.manifest_source = loaded.source.into();
            self.wire_mako_component();
        }
        if let Ok(loaded) = load_with_fallback::<CompatDb, FetchError>(
            || fetcher(&compat_url),
            &cache.join("compat.json"),
            BUNDLED_COMPAT,
        ) {
            self.set_compat(loaded.value);
            self.scaler.compat_source = loaded.source.into();
        }
        self.manifest_status()
    }

    /// Where the manifest and compatibility data in use came from.
    pub fn manifest_status(&self) -> ManifestStatus {
        ManifestStatus {
            manifest: self.scaler.manifest_source,
            generated: self.scaler.manifest.generated.clone(),
            compat: self.scaler.compat_source,
        }
    }

    /// The GPUs (the injected ones, else detected).
    pub(crate) fn scaler_gpus(&self) -> Vec<Gpu> {
        match &self.scaler.backends.gpus {
            Some(gpus) => gpus.clone(),
            None => self.env.gpus(),
        }
    }

    /// The GPU games run on.
    pub(crate) fn main_gpu(&self) -> Option<Gpu> {
        gpu::main_gpu(&self.scaler_gpus()).cloned()
    }

    /// The FSR 4.1 pack in use (`None`: AMD's own FSR 4).
    pub(crate) fn fsr4_pack(&self) -> Option<Fsr4Pack> {
        self.state
            .settings
            .fsr4_pack
            .resolve(self.main_gpu().as_ref())
    }

    /// This tool's component store (`<data>/fg-scaler-assistant/components`).
    pub fn component_store(&self) -> Store {
        Store::new(self.data_dir().join("components"))
    }

    fn extra_stores(&self) -> Vec<Store> {
        self.state
            .search_roots
            .components
            .iter()
            .map(Store::new)
            .collect()
    }

    fn bridge(&self) -> Bridge<'_> {
        let bridge = Bridge::new(&self.env.host);
        match &self.scaler.backends.python {
            Some(python) => bridge.with_python(python.clone()),
            None => bridge,
        }
    }

    /// The HelixSR folder in use: the one picked (when it still is a HelixSR folder), else the
    /// best one found in the usual places.
    pub fn helixsr_folder(&self) -> Option<HelixSrFolder> {
        if let Some(saved) = &self.state.settings.helixsr_folder
            && helixsr::looks_like_helixsr(saved)
            && let Some(folder) = helixsr::inspect(saved)
        {
            return Some(folder);
        }
        helixsr::find_candidates(&self.helixsr_roots())
            .into_iter()
            .next()
    }

    /// A set-up HelixSR 1.x release for OptiScaler + HelixSR.
    fn helixsr_legacy(&self) -> Option<HelixSrFolder> {
        let usable = |f: &HelixSrFolder| {
            f.layout == HxLayout::Legacy
                && f.ready()
                && f.version_tuple().as_slice() < opti_helix_limit()
        };
        if let Some(folder) = self.helixsr_folder().filter(usable) {
            return Some(folder);
        }
        let mut roots = self.helixsr_roots();
        roots.push(helixsr::SearchRoot {
            path: self.component_store().root().to_path_buf(),
            depth: 3,
        });
        helixsr::find_candidates(&roots)
            .into_iter()
            .find(|f| usable(f))
    }

    /// The manifest data of a store key.
    fn resolve(&self, key: &str) -> Option<Resolved> {
        let manifest = &self.scaler.manifest;
        if key == variants::KEY_AMD_LITE {
            return Some(Resolved {
                component: key.to_owned(),
                version: amd_driver::COMPONENT_VERSION.to_owned(),
                assets: Vec::new(),
                experimental: false,
            });
        }
        if let Some(pack) = fsr4_pack_name(key) {
            let entry = manifest.components.get("fsr4-dll")?;
            let asset = entry.assets.iter().find(|a| {
                a.when
                    .as_ref()
                    .and_then(|w| w.get("gpu_pack"))
                    .is_some_and(|p| p == pack.as_str())
            })?;
            return Some(Resolved {
                component: "fsr4-dll".to_owned(),
                version: entry.version.clone(),
                assets: vec![asset.clone()],
                experimental: entry.experimental,
            });
        }
        let entry: &ComponentEntry = manifest.components.get(key)?;
        Some(Resolved {
            component: key.to_owned(),
            version: entry.version.clone(),
            assets: entry.assets.clone(),
            experimental: entry.experimental,
        })
    }

    fn need_of(&self, key: &str) -> Option<ComponentNeed> {
        let resolved = self.resolve(key)?;
        let size = if key == variants::KEY_AMD_LITE {
            amd_driver::INSTALLER_SIZE
        } else {
            resolved.size()
        };
        Some(ComponentNeed {
            key: key.to_owned(),
            component: resolved.component,
            version: resolved.version,
            size,
        })
    }

    /// True when `store` holds the manifest version of `key` completely.
    fn ready_in(&self, store: &Store, key: &str) -> bool {
        if key == variants::KEY_AMD_LITE {
            return amd_driver::is_ready(store, &DriverSpec::ADRENALIN_26_10_1);
        }
        let Some(resolved) = self.resolve(key) else {
            return false;
        };
        let assets: Vec<&Asset> = resolved.assets.iter().collect();
        store.ready_assets(key, &resolved.version, &assets)
    }

    /// An old tool's folder holding the manifest version of `key` completely (by this
    /// project's record or Scaler Assistant's `.scaler-assistant.json`).
    fn ready_elsewhere(&self, key: &str) -> Option<PathBuf> {
        let resolved = self.resolve(key)?;
        // An archive kept whole without a member list cannot be checked file by file.
        if resolved.assets.is_empty()
            || resolved
                .assets
                .iter()
                .any(|a| a.archive != ArchiveKind::None && a.members.is_empty())
        {
            return None;
        }
        let members: Vec<String> = resolved.assets.iter().flat_map(asset_files).collect();
        self.extra_stores().into_iter().find_map(|store| {
            let folder = store.folder(key, &resolved.version);
            let complete = members.iter().all(|m| folder.join(m).is_file());
            let recorded = folder.join(RECORD_FILE).is_file()
                || folder.join(".scaler-assistant.json").is_file();
            (complete && recorded).then_some(folder)
        })
    }

    /// Components (store keys) that are not ready, with their download data.
    pub(crate) fn missing_components(&self, keys: &[String]) -> Vec<ComponentNeed> {
        let store = self.component_store();
        keys.iter()
            .filter(|key| !self.ready_in(&store, key) && self.ready_elsewhere(key).is_none())
            .filter_map(|key| self.need_of(key))
            .collect()
    }

    /// Copies a complete component folder of the old tool into the store (the old folder is
    /// only read) and records it as this store's.
    fn import_component(&self, key: &str, from: &Path) -> Result<(), ScalerError> {
        let resolved = self
            .resolve(key)
            .ok_or_else(|| ScalerError::UnknownComponent {
                key: key.to_owned(),
            })?;
        let store = self.component_store();
        let target = store.folder(key, &resolved.version);
        let staging = store
            .root()
            .join(format!(".import-{key}-{}", std::process::id()));
        let fail = |e: std::io::Error| {
            ScalerError::from(EngineFailure::new(Engine::Components, EngineCode::Io, e))
        };
        let _ = fs::remove_dir_all(&staging);
        let mut files = BTreeMap::new();
        for asset in &resolved.assets {
            for member in &asset_files(asset) {
                let src = from.join(member);
                let dst = staging.join(member);
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent).map_err(fail)?;
                }
                fs::copy(&src, &dst).map_err(fail)?;
                let sha = fgsa_core::fsx::sha256_file(&dst).map_err(|e| {
                    ScalerError::from(EngineFailure::new(Engine::Components, EngineCode::Io, e))
                })?;
                files.insert(member.clone(), sha);
            }
        }
        let record = ComponentRecord {
            key: key.to_owned(),
            version: resolved.version.clone(),
            url: from.to_string_lossy().into_owned(),
            files,
        };
        let text = serde_json::to_string_pretty(&record).map_err(|e| {
            ScalerError::from(EngineFailure::new(Engine::Components, EngineCode::Io, e))
        })?;
        fs::write(staging.join(RECORD_FILE), text).map_err(fail)?;
        let _ = fs::remove_dir_all(&target);
        fs::rename(&staging, &target).map_err(fail)?;
        Ok(())
    }

    /// Downloads (or imports) the components that are not ready.
    fn fetch_components(
        &mut self,
        keys: &[String],
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<DownloadReport, ScalerError> {
        let mut report = DownloadReport::default();
        let store = self.component_store();
        for key in keys {
            if self.ready_in(&store, key) {
                report.ready.push(key.clone());
                continue;
            }
            if let Some(folder) = self.ready_elsewhere(key) {
                self.import_component(key, &folder)?;
                report.imported.push(key.clone());
                continue;
            }
            if key == variants::KEY_AMD_LITE {
                self.download_amd_lite(progress)?;
                if let Some(need) = self.need_of(key) {
                    report.downloaded.push(need);
                }
                continue;
            }
            let resolved = self
                .resolve(key)
                .ok_or_else(|| ScalerError::UnknownComponent { key: key.clone() })?;
            let entry = ComponentEntry {
                version: resolved.version.clone(),
                supported: None,
                notes: None,
                experimental: resolved.experimental,
                assets: resolved.assets.clone(),
            };
            let opener = self.scaler.backends.opener.clone();
            let mut report_progress = |done: u64, total: u64| {
                progress(&DownloadProgress {
                    key: key.clone(),
                    done,
                    total,
                });
            };
            let result = match resolved.assets.as_slice() {
                [single] if single.when.is_some() || resolved.assets.len() == 1 => {
                    store.install(key, &entry, single, opener.as_ref(), &mut report_progress)
                }
                assets => {
                    let refs: Vec<&Asset> = assets.iter().collect();
                    store.install_all(key, &entry, &refs, opener.as_ref(), &mut report_progress)
                }
            };
            result.map_err(|e| ScalerError::Download {
                component: key.clone(),
                detail: e.to_string(),
            })?;
            if let Some(need) = self.need_of(key) {
                report.downloaded.push(need);
            }
        }
        Ok(report)
    }

    /// The AMD Lite path: download AMD's installer (checked by size; AMD publishes no hash), cut
    /// the DLL out of it and keep it in the store; an unverified DLL waits for the user.
    fn download_amd_lite(
        &mut self,
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<(), ScalerError> {
        let spec = DriverSpec::ADRENALIN_26_10_1;
        let store = self.component_store();
        if amd_driver::is_ready(&store, &spec) {
            return Ok(());
        }
        let key = variants::KEY_AMD_LITE.to_owned();
        let failed = |detail: String| ScalerError::Download {
            component: variants::KEY_AMD_LITE.to_owned(),
            detail,
        };
        let dir = store.root().join(".download-amd-lite");
        fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
        let installer = dir.join("amd-installer.exe");
        let downloaded = (|| -> Result<(), String> {
            let mut reader = self
                .scaler
                .backends
                .opener
                .open(spec.url)
                .map_err(|e| e.to_string())?;
            let mut out = fs::File::create(&installer).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 1 << 16];
            let mut done = 0u64;
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                done += n as u64;
                if done > spec.installer_size {
                    return Err(format!("larger than {} bytes", spec.installer_size));
                }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                progress(&DownloadProgress {
                    key: key.clone(),
                    done,
                    total: spec.installer_size,
                });
            }
            if done != spec.installer_size {
                return Err(format!("size {done}, expected {}", spec.installer_size));
            }
            Ok(())
        })();
        let extracted = downloaded.and_then(|()| {
            amd_driver::extract_lite(&installer, &spec, &store, None).map_err(|e| e.to_string())
        });
        let _ = fs::remove_dir_all(&dir);
        match extracted.map_err(failed)? {
            Extracted::Verified { .. } => Ok(()),
            Extracted::Unverified(pending) => {
                let next = Confirmation::AcceptUnverified {
                    key: variants::KEY_AMD_LITE.to_owned(),
                    sha256: pending.sha256.clone(),
                    size: pending.size,
                };
                self.scaler.pending_amd = Some(pending);
                Err(ScalerError::NeedsConfirmation { next })
            }
        }
    }

    /// Accepts (with the hash that was shown) or discards an unverified component waiting for the
    /// user (AMD Lite).
    pub fn decide_unverified(
        &mut self,
        key: &str,
        sha256: &str,
        accept: bool,
    ) -> Result<(), ScalerError> {
        let pending = match &self.scaler.pending_amd {
            Some(p) if key == variants::KEY_AMD_LITE && p.sha256 == sha256 => p.clone(),
            _ => {
                return Err(ScalerError::UnknownComponent {
                    key: key.to_owned(),
                });
            }
        };
        self.scaler.pending_amd = None;
        if !accept {
            amd_driver::discard_unverified(&pending);
            return Ok(());
        }
        amd_driver::accept_unverified(
            &self.component_store(),
            &DriverSpec::ADRENALIN_26_10_1,
            &pending,
        )
        .map(|_| ())
        .map_err(|e| ScalerError::Download {
            component: key.to_owned(),
            detail: e.to_string(),
        })
    }

    /// The store to install from: this tool's (after importing what the old tool has).
    fn store_for(&self, keys: &[String]) -> Result<Store, ScalerError> {
        let store = self.component_store();
        for key in keys {
            if !self.ready_in(&store, key)
                && let Some(folder) = self.ready_elsewhere(key)
            {
                self.import_component(key, &folder)?;
            }
        }
        Ok(store)
    }

    /// The installed ANR FG package folder (the one holding `install.sh`).
    fn anr_package(&self) -> Option<PathBuf> {
        let resolved = self.resolve(KEY_ANR)?;
        let base = self.component_store().folder(KEY_ANR, &resolved.version);
        if base.join(anrfg::INSTALL_SCRIPT).is_file() {
            return Some(base);
        }
        let mut dirs: Vec<PathBuf> = fs::read_dir(&base)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.join(anrfg::INSTALL_SCRIPT).is_file())
            .collect();
        dirs.sort();
        dirs.into_iter().next()
    }

    /// `<key>-<version>` an OptiScaler choice installs now (what `issues` compares with).
    pub(crate) fn expected_source(&self, choice: ScalerChoice) -> Option<String> {
        let version = |key: &str| self.resolve(key).map(|r| format!("{key}-{}", r.version));
        match choice {
            ScalerChoice::Fsr4(Fsr4Variant::ValveDeck) => version(variants::KEY_VALVE_DECK),
            ScalerChoice::Fsr4(Fsr4Variant::AmdLite) => version(variants::KEY_AMD_LITE),
            ScalerChoice::Fsr4(Fsr4Variant::Native) | ScalerChoice::Fsr3 => {
                version(variants::KEY_OPTISCALER)
            }
            ScalerChoice::Fsr4(_) => version(&pack_key(self.fsr4_pack()?)),
            ScalerChoice::OptiHelix => self
                .helixsr_legacy()
                .and_then(|f| f.version)
                .map(|v| format!("{}-{v}", variants::KEY_HELIXSR)),
        }
    }

    /// The data the cards need from the upscaler side.
    pub(crate) fn scaler_dto_data(&self) -> ScalerDtoData {
        ScalerDtoData {
            expected_sources: ScalerChoice::EVERY
                .iter()
                .filter_map(|c| Some((c.as_str().to_owned(), self.expected_source(*c)?)))
                .collect(),
            helixsr: self.helixsr_folder(),
        }
    }

    // ---- games ---------------------------------------------------------------------------

    fn scaler_game(&self, id: &GameId) -> Result<Game, ScalerError> {
        self.game(id)
            .cloned()
            .ok_or_else(|| ScalerError::UnknownGame { game: id.clone() })
    }

    /// The game and its folder's layout scanned again right before it is changed.
    fn work_game(&self, id: &GameId) -> Result<(Game, GameLayout), ScalerError> {
        let game = self.scaler_game(id)?;
        let layout =
            fresh_layout(&game).ok_or_else(|| ScalerError::GameUnavailable { game: id.clone() })?;
        Ok((game, layout))
    }

    /// Refuses while a process of the game runs.
    pub(crate) fn ensure_not_running(&self, game: &Game) -> Result<(), ScalerError> {
        let extra: Vec<PathBuf> = game.folder.iter().cloned().collect();
        let processes = procscan::scan_with(&self.env.host, &self.env.proc_root, &extra);
        let ids = procscan::running_app_ids(&processes);
        if dto::is_running(game, &processes, &ids) {
            return Err(ScalerError::GameRunning {
                game: game.id.clone(),
            });
        }
        Ok(())
    }

    /// Puts the game's new layout and foreign installs into the last scan (and drops its cached
    /// layout so the next scan looks again).
    fn refresh_layout(&mut self, id: &GameId) {
        self.state.layout_cache.remove(id);
        let Some(scan) = self.scan.as_mut() else {
            return;
        };
        let Some(game) = scan.games.iter_mut().find(|g| &g.id == id) else {
            return;
        };
        if let Some(layout) = fresh_layout(game) {
            game.foreign = match (&layout.exe_dir, &game.folder) {
                (Some(exe), Some(folder)) => foreign::detect_foreign(exe, folder),
                _ => Vec::new(),
            };
            game.layout = Some(layout);
        }
    }

    fn name_ctx(&self, game: &Game, chosen: Option<&str>) -> NameCtx {
        let mut titles = vec![game.title.clone()];
        titles.extend(game.names.values().cloned());
        let blocked = self
            .launch_view(&game.id)
            .map(|view| {
                view.dll_overrides
                    .iter()
                    .filter(|(_, mode)| !mode.starts_with('n'))
                    .map(|(name, _)| format!("{name}.dll"))
                    .collect()
            })
            .unwrap_or_default();
        let chosen = chosen.map(str::to_owned).or_else(|| {
            self.state
                .record_for(game)
                .and_then(|r| r.optiscaler_name.clone())
        });
        NameCtx {
            titles,
            blocked,
            chosen,
            db: game.compat.as_ref().and_then(|c| c.optiscaler_name.clone()),
        }
    }

    fn scaler_inputs<'a>(
        &self,
        choice: ScalerChoice,
        names: &'a NameCtx,
        titles: &'a [&'a str],
        blocked: &'a [&'a str],
        legacy: Option<&'a HelixSrFolder>,
    ) -> PlanInputs<'a> {
        let id = |key: &str| self.resolve(key).map(|r| ComponentId::new(key, r.version));
        let pack = self.fsr4_pack();
        let mut inputs = PlanInputs::new(
            id(variants::KEY_OPTISCALER)
                .unwrap_or_else(|| ComponentId::new(variants::KEY_OPTISCALER, "")),
        );
        inputs.fsr4_pack = pack.and_then(|p| id(&pack_key(p)));
        inputs.force_int8 = pack.is_some() && matches!(choice, ScalerChoice::Fsr4(_));
        inputs.game_names = titles;
        inputs.chosen_name = names.chosen.as_deref();
        inputs.blocked = blocked;
        inputs.db_name = names.db.as_deref();
        inputs.variant_components = installer::VariantComponents {
            valve_deck: id(variants::KEY_VALVE_DECK),
            nightly: id(variants::KEY_NIGHTLY),
            amd_lite: id(variants::KEY_AMD_LITE),
            optipatcher: id(variants::KEY_OPTIPATCHER),
        };
        inputs.helixsr = legacy;
        inputs
    }

    fn hx_inputs<'a>(
        &self,
        game_dir: &'a Path,
        names: &'a NameCtx,
        titles: &'a [&'a str],
        blocked: &'a [&'a str],
        anticheat_ok: bool,
    ) -> HxInputs<'a> {
        let mut inputs = HxInputs::new(game_dir);
        inputs.game_names = titles;
        inputs.chosen_name = names.chosen.as_deref();
        inputs.blocked = blocked;
        inputs.db_name = names.db.as_deref();
        inputs.nvidia_gpu = self.main_gpu().is_some_and(|g| g.vendor == Vendor::Nvidia);
        inputs.anticheat_ok = anticheat_ok;
        inputs
    }

    /// The combination input for a game.
    pub(crate) fn combo_inputs(
        &self,
        game: &Game,
        layout: Option<GameLayout>,
    ) -> (ComboGame, ComboContext) {
        let blocked = match game.availability {
            GameAvailability::Available => None,
            GameAvailability::Unavailable(UnavailableReason::FolderUnknown) => {
                Some(BackendBlock::FolderUnknown)
            }
            GameAvailability::Unavailable(_) => Some(BackendBlock::GameUnavailable),
        };
        let current = layout.as_ref().and_then(current_install).map(|i| i.backend);
        let foreign = game.foreign.first().map(|f| ForeignToolKind::from(f.tool));
        let mako = self.mako_on(game);
        let hx_fg = current == Some(BackendId::HelixSr(HxWay::Scaler))
            && layout
                .as_ref()
                .and_then(hx_install::frame_generation_state)
                .is_some_and(|fg| fg.on);
        let combo_game = ComboGame {
            hx_fg,
            blocked,
            native_linux: game.platform == dto::GamePlatform::Linux,
            current,
            mako,
            hidden: game
                .compat
                .as_ref()
                .map(|c| c.hide.clone())
                .unwrap_or_default(),
            notes_key: game.compat.as_ref().and_then(|c| c.notes_key.clone()),
            foreign,
            anti_cheat: layout
                .as_ref()
                .map(|l| {
                    l.anti_cheat
                        .iter()
                        .copied()
                        .map(AntiCheatVendor::from)
                        .collect()
                })
                .unwrap_or_default(),
            layout,
        };
        let mut keys = BTreeSet::new();
        let pack = self.fsr4_pack();
        for backend in BackendId::UPSCALING {
            keys.extend(needed_keys(backend, pack));
        }
        let keys: Vec<String> = keys.into_iter().collect();
        let mut accepted: BTreeSet<String> = self
            .state
            .settings
            .accepted_warnings
            .iter()
            .map(|k| k.as_str().to_owned())
            .collect();
        if let Some(record) = self.state.record_for(game) {
            accepted.extend(
                record
                    .accepted_warnings
                    .iter()
                    .map(|k| k.as_str().to_owned()),
            );
        }
        let helixsr_folder = self.helixsr_folder();
        let ctx = ComboContext {
            gpu: self.main_gpu(),
            fsr4_pack: pack,
            helixsr_unverified: helixsr_folder
                .as_ref()
                .is_some_and(|f| self.hx_unverified(&f.version_tuple())),
            helixsr: helixsr_folder,
            helixsr_legacy: self.helixsr_legacy(),
            missing: self
                .missing_components(&keys)
                .into_iter()
                .map(|n| (n.key.clone(), n))
                .collect(),
            accepted_warnings: accepted,
        };
        (combo_game, ctx)
    }

    /// The choices offered for a game, with availability and flags (a separate call from the
    /// game list: it reads the HelixSR folder and the component store).
    pub fn backend_options(&self, id: &GameId) -> Result<Vec<BackendOption>, ScalerError> {
        let game = self.scaler_game(id)?;
        let layout = fresh_layout(&game).or_else(|| game.layout.clone());
        let (combo_game, ctx) = self.combo_inputs(&game, layout);
        Ok(combo::options_for(&combo_game, &ctx))
    }

    // ---- prepare and execute (used by `confirm`) ----------------------------------------

    /// Works out what applying `backend` does, before anything is changed.
    pub(crate) fn prepare(
        &self,
        id: &GameId,
        backend: BackendId,
        mode: Mode,
    ) -> Result<Prepared, ScalerError> {
        if backend == BackendId::Mako {
            return Err(ScalerError::NotAnUpscaler { backend });
        }
        let (game, layout) = self.work_game(id)?;
        let current = current_install(&layout);
        let (combo_game, ctx) = self.combo_inputs(&game, Some(layout.clone()));
        let block = combo::block_of(backend, &combo_game, &ctx);
        let keys = needed_keys(backend, ctx.fsr4_pack);
        let downloads = self.missing_components(&keys);
        let kind = match &current {
            None => ApplyKind::Install,
            Some(c) if c.backend == backend => ApplyKind::Update,
            Some(_) => ApplyKind::Switch,
        };
        let same_family = current
            .as_ref()
            .is_none_or(|c| c.backend.family() == backend.family());

        let names = self.name_ctx(&game, None);
        let titles: Vec<&str> = names.titles.iter().map(String::as_str).collect();
        let blocked: Vec<&str> = names.blocked.iter().map(String::as_str).collect();
        let legacy = self.helixsr_legacy();
        let mut name = None;
        let mut override_add = None;
        let mut override_remove = None;
        let mut placed = Vec::new();
        let game_dir = game.folder.clone().unwrap_or_default();
        let anticheat_ok = true;
        match backend.family() {
            Family::Scaler if same_family => {
                let choice = backend.scaler_choice().unwrap_or(ScalerChoice::Fsr3);
                let inputs = self.scaler_inputs(choice, &names, &titles, &blocked, legacy.as_ref());
                if let Ok(plan) = installer::plan_scaler(&layout, choice, &inputs) {
                    name = Some(OptiName {
                        name: plan.optiscaler_name.clone(),
                        reason: plan.name_reason.into(),
                    });
                    override_add = plan.override_add.clone();
                    override_remove = plan.override_remove.clone();
                    placed.push(plan.exe_dir.join(&plan.optiscaler_name));
                    placed.push(records::scaler_dir(&plan.exe_dir));
                    placed.extend(plan.placed.iter().map(|p| plan.exe_dir.join(&p.rel)));
                }
            }
            Family::HelixSr if same_family => {
                if let (Some(folder), Some(way)) = (ctx.helixsr.as_ref(), backend.hx_way()) {
                    let inputs = self.hx_inputs(&game_dir, &names, &titles, &blocked, anticheat_ok);
                    if let Ok(plan) = hx_install::plan_helixsr(&layout, folder, way, &inputs) {
                        name = plan.optiscaler_name.clone().zip(plan.name_reason).map(
                            |(name, reason)| OptiName {
                                name,
                                reason: reason.into(),
                            },
                        );
                        override_add = plan.override_add.clone();
                        override_remove = plan.override_remove.clone();
                        placed = plan.placed.clone();
                    }
                }
            }
            Family::Anr => {
                let package = self.anr_package().unwrap_or_default();
                let plan = anrfg::plan(&layout, &package);
                override_add = Some(plan.proxy.clone());
                placed.push(layout.exe_dir.clone().unwrap_or_default().join(&plan.proxy));
            }
            _ => {
                // Another family: the name is chosen after the old install is gone.
                let uses_name = match backend {
                    BackendId::HelixSr(way) => way.uses_optiscaler_name(),
                    _ => backend.family() == Family::Scaler,
                };
                if uses_name && let Some(exe) = layout.exe_dir.as_deref() {
                    let old = current.as_ref().and_then(|c| c.name.clone());
                    let foreign_beside: Vec<&str> = naming::NAMES
                        .iter()
                        .copied()
                        .filter(|n| Some(*n) != old.as_deref() && issues_present(&exe.join(n)))
                        .collect();
                    let choice = naming::choose_name(&NameInputs {
                        is_vulkan: layout.api == Some(fgsa_scaler::layout::Api::Vulkan),
                        game_names: &titles,
                        chosen: names.chosen.as_deref(),
                        blocked: &blocked,
                        optiscaler_beside: &[],
                        foreign_beside: &foreign_beside,
                        db_name: names.db.as_deref(),
                    });
                    override_add = launch_override(backend, Some(&choice.name));
                    name = Some(OptiName {
                        name: choice.name,
                        reason: choice.reason.into(),
                    });
                }
            }
        }
        if let Some(old) = current
            .as_ref()
            .and_then(Installed::override_name)
            .filter(|dll| self.dll_recorded(id, dll))
            && override_add
                .as_deref()
                .is_none_or(|add| !add.eq_ignore_ascii_case(&old))
        {
            override_remove = Some(old);
        }
        let launch = if override_add.is_some() || override_remove.is_some() {
            match self.check_launch_writable(id) {
                Ok(()) => LaunchNeed::Writable,
                Err(LaunchError::SteamMustClose) => self.steam_close_need(),
                Err(LaunchError::LauncherMustClose { launcher }) => {
                    LaunchNeed::LauncherMustClose(launcher_group(launcher))
                }
                Err(error) => LaunchNeed::Failed(error.into()),
            }
        } else {
            LaunchNeed::None
        };
        let asks = mode == Mode::Choose;
        let warning = backend
            .one_time_warning()
            .filter(|key| asks && !ctx.accepted_warnings.contains(*key))
            .map(|key| (key.to_owned(), self.warning_text_source(backend)));
        let different = current.as_ref().is_none_or(|c| c.backend != backend);
        Ok(Prepared {
            anti_cheat: if asks && different {
                combo_game.anti_cheat.clone()
            } else {
                Vec::new()
            },
            experimental: asks && different && backend.experimental(),
            combo_warning: combo::warning_for(backend, &combo_game),
            game,
            layout,
            backend,
            current,
            kind,
            block,
            downloads,
            name,
            override_add,
            override_remove,
            placed,
            launch,
            warning,
            mode,
        })
    }

    /// The upstream `WARNING.txt` of a lossy variant in the FSR 4 pack, when downloaded.
    fn warning_text_source(&self, backend: BackendId) -> Option<PathBuf> {
        let folder = match backend {
            BackendId::Fsr4(variant) => variant.pack_folder()?,
            _ => return None,
        };
        let key = pack_key(self.fsr4_pack()?);
        let version = self.resolve(&key)?.version;
        let path = self
            .component_store()
            .path(&key, &version, &format!("{folder}/WARNING.txt"));
        path.is_file().then_some(path)
    }

    /// The upstream `WARNING.txt` of a one-time warning, by the key the confirmation carries.
    /// The caller never names a path: the key selects the backend whose component folder holds
    /// the file. `text` is `None` while that component is not downloaded.
    pub fn warning_text(&self, key: &str) -> WarningText {
        let backend = match key {
            crate::WARN_FSR4_LOSSY => BackendId::Fsr4(Fsr4Variant::Lossy),
            crate::WARN_FSR4_LITE_LOSSY => BackendId::Fsr4(Fsr4Variant::LiteLossy),
            _ => {
                return WarningText {
                    text: None,
                    source: None,
                };
            }
        };
        let source = self.warning_text_source(backend);
        let text = source.as_ref().and_then(|path| {
            let mut bytes = Vec::new();
            fs::File::open(path)
                .ok()?
                .take(WARNING_TEXT_CAP)
                .read_to_end(&mut bytes)
                .ok()?;
            Some(String::from_utf8_lossy(&bytes).into_owned())
        });
        WarningText {
            source: text.is_some().then_some(source).flatten(),
            text,
        }
    }

    /// Carries out a prepared apply (every confirmation was checked by the caller).
    pub(crate) fn execute(
        &mut self,
        prepared: Prepared,
        anticheat_ok: bool,
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<ApplyResult, ScalerError> {
        let id = prepared.game.id.clone();
        self.set_working(
            id.clone(),
            Working {
                operation: work_kind(prepared.kind, prepared.mode),
                progress: None,
            },
        );
        let result = self.execute_inner(prepared, anticheat_ok, progress);
        self.clear_working(&id);
        self.refresh_layout(&id);
        self.save()?;
        result
    }

    fn execute_inner(
        &mut self,
        prepared: Prepared,
        anticheat_ok: bool,
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<ApplyResult, ScalerError> {
        if let Some((key, _)) = &prepared.warning {
            self.state
                .settings
                .accepted_warnings
                .insert(WarningKey::new(key.clone()));
            self.save()?;
        }
        let closed_steam = self.prepare_launch(&prepared.launch)?;
        let result = self.switch_backend(prepared, anticheat_ok, progress);
        if closed_steam && let Err(error) = self.start_steam() {
            log::warn!("Steam could not be started again: {error}");
        }
        let mut result = result?;
        result.steam_restarted = closed_steam;
        Ok(result)
    }

    /// Makes sure the launch settings can be written: closes Steam when that is what it takes
    /// (the caller checked the user's agreement). `Ok(true)` when Steam was closed.
    /// What a launch change that needs Steam closed asks for: the confirmation, or (when this
    /// client cannot close Steam) a refusal up front.
    fn steam_close_need(&self) -> LaunchNeed {
        if self.steam_close_allowed {
            LaunchNeed::SteamMustClose
        } else {
            LaunchNeed::Failed(LaunchFailure::SteamMustClose)
        }
    }

    fn prepare_launch(&self, need: &LaunchNeed) -> Result<bool, ScalerError> {
        match need {
            LaunchNeed::None | LaunchNeed::Writable => Ok(false),
            LaunchNeed::SteamMustClose => {
                if self.shutdown_steam()? {
                    Ok(true)
                } else {
                    Err(ScalerError::Launch {
                        error: LaunchFailure::SteamDidNotClose,
                    })
                }
            }
            LaunchNeed::LauncherMustClose(launcher) => Err(ScalerError::NeedsConfirmation {
                next: Confirmation::CloseLauncher {
                    launcher: *launcher,
                },
            }),
            LaunchNeed::Failed(error) => Err(ScalerError::Launch {
                error: error.clone(),
            }),
        }
    }

    fn switch_backend(
        &mut self,
        prepared: Prepared,
        anticheat_ok: bool,
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<ApplyResult, ScalerError> {
        let Prepared {
            game,
            layout,
            backend,
            current,
            kind,
            downloads,
            combo_warning,
            ..
        } = prepared;
        let pack = self.fsr4_pack();
        let keys = needed_keys(backend, pack);
        let fetched = self.fetch_components(&keys, progress)?;
        let mut downloaded = fetched.downloaded;
        downloaded.retain(|d| downloads.iter().any(|n| n.key == d.key));
        let store = self.store_for(&keys)?;

        let cross = current
            .as_ref()
            .is_some_and(|c| c.backend.family() != backend.family());
        let keep_hx = match (&current, backend) {
            (Some(c), BackendId::HelixSr(HxWay::Scaler)) if c.backend == backend => layout
                .exe_dir
                .as_deref()
                .zip(layout.api)
                .and_then(|(exe, api)| hxscaler::current(exe, api_of(api))),
            _ => None,
        };

        // 1. Take the old backend out when the new one's engine cannot switch from it.
        let mut removed: Option<Removed> = None;
        let mut layout = layout;
        if cross && let Some(old) = &current {
            removed = Some(self.remove_backend(&layout, old.backend, false)?);
            layout = fresh_layout(&game).unwrap_or(layout);
        }

        // 2. Install the new backend.
        let placed = match self.install_backend(&game, &layout, backend, None, anticheat_ok, &store)
        {
            Ok(placed) => placed,
            Err(cause) => {
                let restored = match (&removed, &current) {
                    (Some(_), Some(old)) => self.reinstall(&game, old),
                    _ => return Err(cause),
                };
                return Err(ScalerError::RolledBack {
                    cause: Box::new(cause),
                    restored,
                });
            }
        };
        if let (Some(value), Some(exe)) = (keep_hx, layout.exe_dir.as_deref())
            && exe.join(OPTI_INI).is_file()
            && let Err(error) = hxscaler::write(exe, value)
        {
            log::warn!("HelixSR Scaler's upscaler could not be kept: {error}");
        }

        // 3. The launch settings.
        let mut remove = removed.as_ref().and_then(|r| r.override_remove.clone());
        if remove.is_none() {
            remove = placed.override_remove.clone();
        }
        if remove.is_none()
            && let Some(old) = current.as_ref().and_then(Installed::override_name)
            && placed
                .override_add
                .as_deref()
                .is_none_or(|add| !add.eq_ignore_ascii_case(&old))
        {
            remove = Some(old);
        }
        let launch =
            match self.apply_overrides(&game.id, placed.override_add.as_deref(), remove.as_deref())
            {
                Ok(reports) => reports,
                Err(cause) => {
                    let fresh = fresh_layout(&game).unwrap_or_else(|| layout.clone());
                    let mut restored = self.remove_backend(&fresh, backend, false).is_ok();
                    if restored && let Some(old) = &current {
                        restored = self.reinstall(&game, old);
                    }
                    return Err(ScalerError::RolledBack {
                        cause: Box::new(cause),
                        restored,
                    });
                }
            };
        let frame_generation = placed
            .fg
            .and_then(|fg| self.carry_over_frame_generation(&game, Some(fg)));
        Ok(ApplyResult {
            game: game.id.clone(),
            backend,
            previous: current.map(|c| c.backend),
            kind,
            optiscaler_name: placed.name,
            moved_aside: placed.moved_aside,
            kept: placed.kept,
            downloaded,
            launch,
            steam_restarted: false,
            combo_warning,
            frame_generation,
        })
    }

    /// Adds the new `WINEDLLOVERRIDES` entry and takes the old one out; on failure the change
    /// already made is undone.
    fn apply_overrides(
        &mut self,
        id: &GameId,
        add: Option<&str>,
        remove: Option<&str>,
    ) -> Result<Vec<ApplyReport>, ScalerError> {
        let mut reports = Vec::new();
        if let Some(dll) = add {
            reports.push(self.apply_launch(
                id,
                LaunchChange::AddDllOverride {
                    dll: dll.to_owned(),
                },
            )?);
        }
        let added = reports
            .first()
            .is_some_and(|r| r.outcome == ApplyOutcome::Added);
        if let Some(dll) = remove
            .filter(|r| add.is_none_or(|a| !a.eq_ignore_ascii_case(r)))
            .filter(|r| self.dll_recorded(id, r))
        {
            match self.apply_launch(
                id,
                LaunchChange::RemoveDllOverride {
                    dll: dll.to_owned(),
                },
            ) {
                Ok(report) => reports.push(report),
                Err(error) => {
                    if let Some(added) = add.filter(|_| added) {
                        let _ = self.apply_launch(
                            id,
                            LaunchChange::RemoveDllOverride {
                                dll: added.to_owned(),
                            },
                        );
                    }
                    return Err(error.into());
                }
            }
        }
        Ok(reports)
    }

    /// True when this tool's launch record on the game's write target is for `dll` (only what
    /// this tool added is taken out; an entry the user had stays).
    fn dll_recorded(&self, id: &GameId, dll: &str) -> bool {
        let Some(game) = self.game(id) else {
            return false;
        };
        let Some(target) = game.write_target() else {
            return false;
        };
        let Some(stored) = self
            .state
            .record_for(game)
            .and_then(|r| r.launch_for(&target.id))
            .and_then(|l| l.dll_override.as_ref())
        else {
            return false;
        };
        let recorded = match stored.kind {
            RecordKind::SteamOverride => stored
                .decode::<fgsa_scaler::dlloverride::OverrideRecord>()
                .ok()
                .map(|r| r.dll),
            RecordKind::LauncherEnv => stored
                .decode::<fgsa_launchers::heroic_write::EnvRecord>()
                .ok()
                .map(|r| r.dll),
            _ => None,
        };
        recorded.is_some_and(|r| dlloverride::base(&r) == dlloverride::base(dll))
    }

    /// Installs a backend through its engine.
    fn install_backend(
        &self,
        game: &Game,
        layout: &GameLayout,
        backend: BackendId,
        chosen: Option<&str>,
        anticheat_ok: bool,
        store: &Store,
    ) -> Result<Placed, ScalerError> {
        let names = self.name_ctx(game, chosen);
        let titles: Vec<&str> = names.titles.iter().map(String::as_str).collect();
        let blocked: Vec<&str> = names.blocked.iter().map(String::as_str).collect();
        match backend {
            BackendId::Mako => Err(ScalerError::NotAnUpscaler { backend }),
            BackendId::Fsr4(_) | BackendId::Fsr3 | BackendId::OptiHelix => {
                let choice = backend.scaler_choice().unwrap_or(ScalerChoice::Fsr3);
                let legacy = self.helixsr_legacy();
                let inputs = self.scaler_inputs(choice, &names, &titles, &blocked, legacy.as_ref());
                let plan =
                    installer::plan_scaler(layout, choice, &inputs).map_err(EngineFailure::from)?;
                let outcome =
                    installer::install_scaler(&plan, store).map_err(EngineFailure::from)?;
                Ok(Placed {
                    name: Some(outcome.optiscaler_name),
                    override_add: outcome.override_add,
                    override_remove: outcome.override_remove,
                    moved_aside: outcome.moved_aside,
                    kept: outcome.kept,
                    fg: None,
                })
            }
            BackendId::HelixSr(way) => {
                let folder = self.helixsr_folder().ok_or(ScalerError::NeedsHelixSr)?;
                let game_dir = game.folder.clone().unwrap_or_default();
                let inputs = self.hx_inputs(&game_dir, &names, &titles, &blocked, anticheat_ok);
                let plan = hx_install::plan_helixsr(layout, &folder, way, &inputs)
                    .map_err(EngineFailure::from)?;
                let outcome = hx_install::install_helixsr(&plan, &folder, &self.bridge())
                    .map_err(EngineFailure::from)?;
                Ok(Placed {
                    name: outcome.optiscaler_name,
                    override_add: outcome.override_add,
                    override_remove: outcome.override_remove,
                    moved_aside: outcome.moved_aside,
                    kept: outcome.kept,
                    fg: Some((outcome.fg_before, outcome.fg_after)),
                })
            }
            BackendId::AnrFg => {
                let package = self
                    .anr_package()
                    .ok_or_else(|| ScalerError::NeedsDownload {
                        components: self.need_of(KEY_ANR).into_iter().collect(),
                    })?;
                let plan = anrfg::plan(layout, &package);
                let outcome = anrfg::install(&plan, self.scaler.backends.anr.as_ref())
                    .map_err(EngineFailure::from)?;
                Ok(Placed {
                    name: Some(outcome.proxy),
                    override_add: Some(outcome.override_add),
                    override_remove: None,
                    moved_aside: Vec::new(),
                    kept: Vec::new(),
                    fg: None,
                })
            }
        }
    }

    /// After HelixSR Scaler was installed over an install that had HelixSR's frame generation
    /// on: says whether it is still on, and switches it on again when the installer left it off
    /// (an older release's provider is gone) and the game still qualifies.
    fn carry_over_frame_generation(
        &self,
        game: &Game,
        fg: Option<(Option<bool>, Option<bool>)>,
    ) -> Option<HxFgCarryOver> {
        let (Some(true), after) = fg? else {
            return None;
        };
        if after == Some(true) {
            return Some(HxFgCarryOver::Kept);
        }
        let layout = fresh_layout(game)?;
        let Some(folder) = self.helixsr_folder() else {
            return Some(HxFgCarryOver::NotReapplied {
                block: HxFgBlock::NoFolder,
            });
        };
        match hx_install::set_frame_generation(&layout, &folder, true, &self.bridge()) {
            Ok(_) => Some(HxFgCarryOver::Reapplied),
            Err(HxInstallError::FrameGenerationUnavailable(block)) => {
                Some(HxFgCarryOver::NotReapplied {
                    block: block.into(),
                })
            }
            Err(error) => {
                log::warn!("HelixSR's frame generation could not be switched on again: {error}");
                Some(HxFgCarryOver::ReapplyFailed)
            }
        }
    }

    /// Removes a backend through its engine.
    fn remove_backend(
        &self,
        layout: &GameLayout,
        backend: BackendId,
        remove_settings: bool,
    ) -> Result<Removed, ScalerError> {
        match backend.family() {
            Family::Mako => Err(ScalerError::NotAnUpscaler { backend }),
            Family::Scaler => {
                let outcome = installer::remove_scaler(layout).map_err(EngineFailure::from)?;
                Ok(Removed {
                    override_remove: outcome.override_remove,
                    restored: outcome.restored,
                    left_in_place: Vec::new(),
                })
            }
            Family::HelixSr => {
                let folder = self.helixsr_folder();
                let outcome = hx_install::remove_helixsr(
                    layout,
                    folder.as_ref(),
                    &self.bridge(),
                    remove_settings,
                )
                .map_err(EngineFailure::from)?;
                Ok(Removed {
                    override_remove: outcome.override_remove,
                    restored: outcome.restored,
                    left_in_place: outcome.left_in_place,
                })
            }
            Family::Anr => {
                let outcome = anrfg::remove(layout, self.scaler.backends.anr.as_ref())
                    .map_err(EngineFailure::from)?;
                Ok(Removed {
                    override_remove: outcome.override_remove,
                    restored: Vec::new(),
                    left_in_place: Vec::new(),
                })
            }
        }
    }

    /// Installs the backend the game had before, from what was known (same choice and file
    /// name). True when that worked.
    fn reinstall(&self, game: &Game, old: &Installed) -> bool {
        let Some(layout) = fresh_layout(game) else {
            return false;
        };
        let keys = needed_keys(old.backend, self.fsr4_pack());
        let Ok(store) = self.store_for(&keys) else {
            return false;
        };
        match self.install_backend(
            game,
            &layout,
            old.backend,
            old.name.as_deref(),
            true,
            &store,
        ) {
            Ok(_) => true,
            Err(error) => {
                log::warn!("the previous upscaler could not be put back: {error}");
                false
            }
        }
    }

    // ---- removal, repair, update ---------------------------------------------------------

    /// Removes the upscaling backend of a game and puts the game's files back; the launch entry
    /// this tool added is taken out. `remove_settings` also deletes HelixSR's `helixsr.ini`.
    /// Confirmations: [`Confirmation::CloseSteam`] when Steam has to close for the launch
    /// change.
    pub fn uninstall(
        &mut self,
        id: &GameId,
        remove_settings: bool,
        confirmations: &[Confirmation],
    ) -> Result<UninstallResult, ScalerError> {
        let (game, layout) = self.work_game(id)?;
        self.ensure_not_running(&game)?;
        let current = current_install(&layout).ok_or(ScalerError::NotInstalled)?;
        let launch = match current
            .override_name()
            .filter(|dll| self.dll_recorded(id, dll))
        {
            Some(_) => match self.check_launch_writable(id) {
                Ok(()) => LaunchNeed::Writable,
                Err(LaunchError::SteamMustClose) => self.steam_close_need(),
                Err(LaunchError::LauncherMustClose { launcher }) => {
                    LaunchNeed::LauncherMustClose(launcher_group(launcher))
                }
                Err(LaunchError::NoWriteTarget) => LaunchNeed::None,
                Err(error) => LaunchNeed::Failed(error.into()),
            },
            None => LaunchNeed::None,
        };
        if launch == LaunchNeed::SteamMustClose
            && !confirmations
                .iter()
                .any(|c| matches!(c, Confirmation::CloseSteam))
        {
            return Err(ScalerError::NeedsConfirmation {
                next: Confirmation::CloseSteam,
            });
        }
        self.set_working(
            id.clone(),
            Working {
                operation: WorkKind::Removing,
                progress: None,
            },
        );
        let result = (|| -> Result<UninstallResult, ScalerError> {
            let closed = self.prepare_launch(&launch)?;
            let removed = self.remove_backend(&layout, current.backend, remove_settings);
            let removed = match removed {
                Ok(removed) => removed,
                Err(error) => {
                    if closed {
                        let _ = self.start_steam();
                    }
                    return Err(error);
                }
            };
            let dll = removed
                .override_remove
                .clone()
                .or_else(|| current.override_name())
                .filter(|dll| self.dll_recorded(id, dll));
            let mut reports = Vec::new();
            let mut failure = None;
            if launch != LaunchNeed::None
                && let Some(dll) = dll
            {
                match self.apply_launch(id, LaunchChange::RemoveDllOverride { dll }) {
                    Ok(report) => reports.push(report),
                    Err(error) => failure = Some(ScalerError::from(error)),
                }
            }
            if closed && let Err(error) = self.start_steam() {
                log::warn!("Steam could not be started again: {error}");
            }
            if let Some(cause) = failure {
                // The files are gone but the entry stayed: put the install back.
                let restored = self.reinstall(&game, &current);
                return Err(ScalerError::RolledBack {
                    cause: Box::new(cause),
                    restored,
                });
            }
            Ok(UninstallResult {
                game: id.clone(),
                backend: current.backend,
                restored: removed.restored,
                left_in_place: removed.left_in_place,
                launch: reports,
                steam_restarted: closed,
            })
        })();
        self.clear_working(id);
        self.refresh_layout(id);
        self.save()?;
        result
    }

    /// Re-applies the recorded choice (game files the game put back are moved aside again, a
    /// missing launch entry is added again). Asks only for downloads and for closing Steam.
    pub fn repair(
        &mut self,
        id: &GameId,
        confirmations: &[Confirmation],
    ) -> Result<ApplyResult, ScalerError> {
        self.repair_with_progress(id, confirmations, &mut |_| {})
    }

    /// [`Service::repair`], reporting the downloads it makes.
    pub fn repair_with_progress(
        &mut self,
        id: &GameId,
        confirmations: &[Confirmation],
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<ApplyResult, ScalerError> {
        let (_, layout) = self.work_game(id)?;
        let current = current_install(&layout).ok_or(ScalerError::NotInstalled)?;
        self.apply_mode(id, current.backend, confirmations, Mode::Repair, progress)
    }

    /// Updates the game's install to the current download (or HelixSR build).
    pub fn update(
        &mut self,
        id: &GameId,
        confirmations: &[Confirmation],
    ) -> Result<ApplyResult, ScalerError> {
        self.update_with_progress(id, confirmations, &mut |_| {})
    }

    /// [`Service::update`], reporting the downloads it makes.
    pub fn update_with_progress(
        &mut self,
        id: &GameId,
        confirmations: &[Confirmation],
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<ApplyResult, ScalerError> {
        let (_, layout) = self.work_game(id)?;
        let current = current_install(&layout).ok_or(ScalerError::NotInstalled)?;
        self.apply_mode(id, current.backend, confirmations, Mode::Update, progress)
    }

    /// What an update of the game would change; `None` when it is current.
    pub(crate) fn update_of(&self, layout: &GameLayout) -> Option<UpdateInfo> {
        let current = current_install(layout)?;
        match current.backend.family() {
            Family::Scaler => {
                let choice = current.backend.scaler_choice()?;
                let expected = self.expected_source(choice)?;
                let from = current.source.clone().unwrap_or_default();
                (current.legacy || from != expected).then_some(UpdateInfo {
                    from,
                    to: expected,
                    reason: if current.legacy {
                        dto::UpdateReason::LegacyVariant
                    } else {
                        dto::UpdateReason::NewerComponent
                    },
                })
            }
            Family::HelixSr => {
                let folder = self.helixsr_folder()?;
                let state = hx_install::hx_state(layout, Some(&folder));
                state.outdated().then(|| UpdateInfo {
                    from: state.version.clone().unwrap_or_default(),
                    to: folder.version.clone().unwrap_or_default(),
                    reason: dto::UpdateReason::NewerComponent,
                })
            }
            Family::Anr => {
                let record = anrfg::state(layout)?.record?;
                let package = self.anr_package()?;
                (record.package_dir != package).then(|| UpdateInfo {
                    from: record.package_version.unwrap_or_default(),
                    to: self.resolve(KEY_ANR).map(|r| r.version).unwrap_or_default(),
                    reason: dto::UpdateReason::NewerComponent,
                })
            }
            Family::Mako => None,
        }
    }

    /// Updates every game whose install is outdated (the recorded component differs from the
    /// manifest's, the HelixSR build changed). The downloads of the whole batch are asked for
    /// once ([`Confirmation::Download`]); a game that fails or runs is reported and the next one
    /// is updated.
    pub fn update_all(
        &mut self,
        confirmations: &[Confirmation],
    ) -> Result<Vec<GameUpdate>, ScalerError> {
        let games: Vec<Game> = self
            .last_scan()
            .map(|s| s.games.clone())
            .unwrap_or_default();
        let mut todo = Vec::new();
        let mut keys = BTreeSet::new();
        let pack = self.fsr4_pack();
        for game in games {
            let Some(layout) = fresh_layout(&game) else {
                continue;
            };
            let (Some(info), Some(current)) = (self.update_of(&layout), current_install(&layout))
            else {
                continue;
            };
            keys.extend(needed_keys(current.backend, pack));
            todo.push((game.id.clone(), current.backend, info));
        }
        let keys: Vec<String> = keys.into_iter().collect();
        let missing = self.missing_components(&keys);
        let mut given: Vec<Confirmation> = confirmations.to_vec();
        if !missing.is_empty() {
            let next = Confirmation::download(missing.clone());
            if !next.satisfied_by(confirmations) {
                return Err(ScalerError::NeedsConfirmation { next });
            }
            self.fetch_components(&keys, &mut |_| {})?;
            given.push(next);
        }
        // Steam is closed once for the whole batch when a launch change needs it.
        let steam_needed = todo.iter().any(|(id, backend, _)| {
            self.prepare(id, *backend, Mode::Update)
                .is_ok_and(|p| p.launch == LaunchNeed::SteamMustClose)
        });
        let mut closed_steam = false;
        if steam_needed {
            if !Confirmation::CloseSteam.satisfied_by(confirmations) {
                return Err(ScalerError::NeedsConfirmation {
                    next: Confirmation::CloseSteam,
                });
            }
            closed_steam = self.prepare_launch(&LaunchNeed::SteamMustClose)?;
        }
        let mut results = Vec::new();
        for (id, backend, info) in todo {
            let outcome = match self.apply_mode(&id, backend, &given, Mode::Update, &mut |_| {}) {
                Ok(result) => UpdateOutcome::Updated { result },
                Err(error @ ScalerError::GameRunning { .. }) => UpdateOutcome::Skipped { error },
                Err(error @ ScalerError::NeedsConfirmation { .. }) => {
                    UpdateOutcome::Skipped { error }
                }
                Err(error) => UpdateOutcome::Failed { error },
            };
            results.push(GameUpdate {
                game: id,
                update: info,
                outcome,
            });
        }
        if closed_steam && let Err(error) = self.start_steam() {
            log::warn!("Steam could not be started again: {error}");
        }
        Ok(results)
    }

    // ---- OptiScaler's file name ----------------------------------------------------------

    /// OptiScaler's file name for a game: installed, picked by hand, automatic.
    pub fn optiscaler_names(&self, id: &GameId) -> Result<OptiNames, ScalerError> {
        let (game, layout) = self.work_game(id)?;
        let current = current_install(&layout).filter(|c| c.backend != BackendId::AnrFg);
        let names = self.name_ctx(&game, None);
        let titles: Vec<&str> = names.titles.iter().map(String::as_str).collect();
        let blocked: Vec<&str> = names.blocked.iter().map(String::as_str).collect();
        let installed = current.as_ref().and_then(|c| c.name.clone());
        let exe = layout.exe_dir.clone().unwrap_or_default();
        let foreign_beside: Vec<&str> = naming::NAMES
            .iter()
            .copied()
            .filter(|n| Some(*n) != installed.as_deref() && issues_present(&exe.join(n)))
            .collect();
        let beside: Vec<&str> = installed.iter().map(String::as_str).collect();
        let auto = naming::choose_name(&NameInputs {
            is_vulkan: layout.api == Some(fgsa_scaler::layout::Api::Vulkan),
            game_names: &titles,
            chosen: None,
            blocked: &blocked,
            optiscaler_beside: &beside,
            foreign_beside: &foreign_beside,
            db_name: names.db.as_deref(),
        });
        Ok(OptiNames {
            current: installed,
            chosen: names.chosen.clone(),
            auto: OptiName {
                name: auto.name,
                reason: auto.reason.into(),
            },
            options: naming::selectable_names()
                .iter()
                .map(|n| (*n).to_owned())
                .collect(),
        })
    }

    /// Picks OptiScaler's file name for a game (`None`: automatic) and saves it; when an install
    /// that uses the name is in the game, it is applied again under the new name.
    pub fn set_optiscaler_name(
        &mut self,
        id: &GameId,
        name: Option<&str>,
        confirmations: &[Confirmation],
    ) -> Result<Option<ApplyResult>, ScalerError> {
        self.set_optiscaler_name_with_progress(id, name, confirmations, &mut |_| {})
    }

    /// [`Service::set_optiscaler_name`], reporting the downloads of the reinstall.
    pub fn set_optiscaler_name_with_progress(
        &mut self,
        id: &GameId,
        name: Option<&str>,
        confirmations: &[Confirmation],
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<Option<ApplyResult>, ScalerError> {
        let canonical = match name {
            Some(text) => {
                Some(
                    naming::canonical_name(text).ok_or_else(|| ScalerError::InvalidValue {
                        field: "optiscaler_name".to_owned(),
                    })?,
                )
            }
            None => None,
        };
        let (game, layout) = self.work_game(id)?;
        let current = current_install(&layout);
        let uses_name = current.as_ref().is_some_and(|c| match c.backend {
            BackendId::HelixSr(way) => way.uses_optiscaler_name(),
            other => other.family() == Family::Scaler,
        });
        if uses_name {
            self.ensure_not_running(&game)?;
        }
        let previous = self
            .state
            .record_for(&game)
            .and_then(|r| r.optiscaler_name.clone());
        self.state.record_for_mut(&game).optiscaler_name = canonical.map(str::to_owned);
        self.state.prune_empty();
        self.save()?;
        let Some(current) = current.filter(|_| uses_name) else {
            return Ok(None);
        };
        match self.apply_mode(id, current.backend, confirmations, Mode::Repair, progress) {
            Ok(result) => Ok(Some(result)),
            Err(error) => {
                if let Some(game) = self.game(id).cloned() {
                    self.state.record_for_mut(&game).optiscaler_name = previous;
                    self.state.prune_empty();
                    self.save()?;
                }
                Err(error)
            }
        }
    }

    // ---- HelixSR in a game ---------------------------------------------------------------

    fn hx_upscaler_options(&self, layout: &GameLayout) -> Vec<HxUpscalerOption> {
        let Some(folder) = self.helixsr_folder() else {
            return Vec::new();
        };
        if folder.layout != HxLayout::Ngx {
            return Vec::new();
        }
        let gpus = self.scaler_gpus();
        HxUpscaler::ALL
            .iter()
            .map(|value| {
                let block = match value {
                    HxUpscaler::DlssK if !folder.path.join(hxscaler::K_DLL).is_file() => {
                        Some(HxUpscalerBlock::PresetKNotBuilt)
                    }
                    HxUpscaler::Fsr4Full
                        if !folder.scaler_pkg.join(hxscaler::FULL_DLL).is_file() =>
                    {
                        Some(HxUpscalerBlock::FullMissing)
                    }
                    HxUpscaler::Fsr4Full
                        if matches!(
                            layout.api,
                            Some(fgsa_scaler::layout::Api::Dx11 | fgsa_scaler::layout::Api::Vulkan)
                        ) =>
                    {
                        Some(HxUpscalerBlock::FullNeedsDx12)
                    }
                    HxUpscaler::Fsr4Full if !hxscaler::full_gpu_for(&gpus) => {
                        Some(HxUpscalerBlock::FullGpu)
                    }
                    _ => None,
                };
                HxUpscalerOption {
                    value: (*value).into(),
                    block,
                }
            })
            .collect()
    }

    /// Sets the upscaler HelixSR Scaler runs in a game (HelixSR 3.0 and newer).
    pub fn set_hx_upscaler(
        &mut self,
        id: &GameId,
        value: HxUpscalerName,
    ) -> Result<(), ScalerError> {
        let (game, layout) = self.work_game(id)?;
        let exe = layout.exe_dir.clone().ok_or(ScalerError::NotInstalled)?;
        let installed = current_install(&layout)
            .is_some_and(|c| c.backend == BackendId::HelixSr(HxWay::Scaler));
        let ngx = hx_install::hscaler_record(&exe).is_some_and(|r| r.ngx);
        if !installed || !ngx {
            return Err(ScalerError::NotInstalled);
        }
        if let Some(block) = self
            .hx_upscaler_options(&layout)
            .into_iter()
            .find(|o| o.value == value)
            .and_then(|o| o.block)
        {
            return Err(ScalerError::InvalidValue {
                field: format!("hx_upscaler:{block:?}"),
            });
        }
        self.ensure_not_running(&game)?;
        hxscaler::write(&exe, value.into())?;
        Ok(())
    }

    /// True when MAKO is on for the game (this tool manages it, or its wrapper is in the launch
    /// settings).
    pub(crate) fn mako_on(&self, game: &Game) -> bool {
        self.state
            .record_for(game)
            .is_some_and(|r| r.mako.is_some())
            || self
                .launch_view(&game.id)
                .is_ok_and(|view| view.has_mako_wrapper)
    }

    /// The warning for enabling MAKO in a game whose upscaling slot already generates frames
    /// (ANR FG, or HelixSR Scaler with its frame generation on). Never blocks.
    pub(crate) fn frame_generator_beside_mako(&self, game: &Game) -> Option<ComboWarning> {
        let layout = fresh_layout(game).or_else(|| game.layout.clone())?;
        let backend = current_install(&layout)?.backend;
        let hx_on = backend == BackendId::HelixSr(HxWay::Scaler)
            && hx_install::frame_generation_state(&layout).is_some_and(|fg| fg.on);
        (backend.generates_frames() || hx_on).then_some(ComboWarning::TwoFrameGenerators)
    }

    /// True for a HelixSR version this project has not verified: newer than the manifest's
    /// `helixsr` version, or in the release line the manifest marks `[UNVERIFIED]` (3.4.x).
    pub fn hx_unverified(&self, version: &[u32]) -> bool {
        let Some(entry) = self.scaler.manifest.components.get("helixsr") else {
            return false;
        };
        let recommended = helixsr::parse_version(&entry.version);
        if recommended.is_empty() || version.is_empty() {
            return false;
        }
        if version > recommended.as_slice() {
            return true;
        }
        let marked = entry
            .supported
            .as_deref()
            .is_some_and(|text| text.to_uppercase().contains("[UNVERIFIED]"));
        let line = |v: &[u32]| v.iter().take(2).copied().collect::<Vec<u32>>();
        marked && line(version) >= line(&recommended)
    }

    /// HelixSR's frame generation in a game: its kind (of the HelixSR folder in use, else of the
    /// install), on or off, why it cannot be switched on, the settings with their values (3.4),
    /// the settings the installed HelixSR reads, and the problems the release notes list.
    pub fn helixsr_frame_generation(&self, id: &GameId) -> Result<HxFrameGenDto, ScalerError> {
        let (game, layout) = self.work_game(id)?;
        Ok(self.frame_generation_dto(&game, &layout, self.helixsr_folder().as_ref()))
    }

    fn frame_generation_dto(
        &self,
        game: &Game,
        layout: &GameLayout,
        folder: Option<&HelixSrFolder>,
    ) -> HxFrameGenDto {
        let state = hx_install::frame_generation_state(layout);
        let caps = frame_gen_caps(layout, folder);
        let kind = caps.kind;
        let installed_version = hx_install::hx_state(layout, None)
            .version
            .map(|v| helixsr::parse_version(&v))
            .filter(|v| !v.is_empty());
        // the install's version when it has HelixSR 3.4's files, else the folder's
        let version = installed_version
            .filter(|v| v.as_slice() >= helixsr::CUSTOM_FG_VERSION.as_slice())
            .or_else(|| folder.map(HelixSrFolder::version_tuple))
            .unwrap_or_default();
        let on = state.is_some_and(|s| s.on);
        let custom = kind == FrameGenKind::Custom;
        let mut known_issue_keys: Vec<String> = Vec::new();
        if custom {
            known_issue_keys.extend(HX_KNOWN_ISSUES.iter().map(|k| (*k).to_owned()));
            if version == [3, 4, 0] {
                known_issue_keys.push(HX_KNOWN_ISSUE_3_4_0.to_owned());
            }
        }
        HxFrameGenDto {
            kind: kind.into(),
            state: if on { HxFgState::On } else { HxFgState::Off },
            block: match folder {
                Some(folder) => {
                    hx_install::frame_generation_block(layout, folder).map(HxFgBlock::from)
                }
                None => Some(HxFgBlock::NoFolder),
            },
            config: custom
                .then(|| hx_install::custom_frame_generation_config(layout))
                .flatten()
                .map(HxFgConfig::from),
            settings: if custom {
                fg_settings_for(&version)
            } else {
                Vec::new()
            },
            max_multiplier: caps.max_multiplier,
            dynamic_supported: caps.dynamic,
            unverified: custom && self.hx_unverified(&version),
            known_issue_keys,
            combo_warning: (on && self.mako_on(game)).then_some(ComboWarning::TwoFrameGenerators),
        }
    }

    /// Switches HelixSR's frame generation on or off in a game with HelixSR Scaler (2.0's, or
    /// 3.4's own frame generation). Returns the warning when it is switched on while MAKO
    /// generates frames for the game too (allowed).
    pub fn set_hx_frame_generation(
        &mut self,
        id: &GameId,
        on: bool,
    ) -> Result<Option<ComboWarning>, ScalerError> {
        let (game, layout) = self.work_game(id)?;
        let folder = self.helixsr_folder().ok_or(ScalerError::NeedsHelixSr)?;
        self.ensure_not_running(&game)?;
        hx_install::set_frame_generation(&layout, &folder, on, &self.bridge())
            .map_err(frame_generation_failure)?;
        self.refresh_layout(id);
        Ok((on && self.mako_on(&game)).then_some(ComboWarning::TwoFrameGenerators))
    }

    /// Writes the frame generation settings of a game with HelixSR 3.4 (multiplier, dynamic mode
    /// and its target frame rate, cap, scene change, latency pacing, pause in menu). Every value
    /// is checked first ([`ScalerError::FrameGenConfigInvalid`]); returns the state after.
    pub fn set_hx_frame_generation_config(
        &mut self,
        id: &GameId,
        config: &HxFgConfig,
    ) -> Result<HxFrameGenDto, ScalerError> {
        let config = hxscaler::FgConfig::from(*config);
        config
            .validate()
            .map_err(|error| ScalerError::FrameGenConfigInvalid {
                error: error.into(),
            })?;
        let (game, layout) = self.work_game(id)?;
        let folder = self.helixsr_folder().ok_or(ScalerError::NeedsHelixSr)?;
        self.ensure_not_running(&game)?;
        hx_install::set_custom_frame_generation_config(&layout, &folder, &config).map_err(
            |error| match error {
                hx_install::FgConfigWriteError::Unavailable(block) => {
                    ScalerError::FrameGenerationUnavailable {
                        block: block.into(),
                    }
                }
                hx_install::FgConfigWriteError::Settings(HxScalerError::FgConfig(error)) => {
                    ScalerError::FrameGenConfigInvalid {
                        error: error.into(),
                    }
                }
                hx_install::FgConfigWriteError::Settings(error) => error.into(),
            },
        )?;
        self.refresh_layout(id);
        self.helixsr_frame_generation(id)
    }

    fn hx_ini_dirs(&self, layout: &GameLayout) -> Result<Vec<PathBuf>, ScalerError> {
        let state = hx_install::hx_state(layout, None);
        if state.way.is_none() || state.ini_dirs.is_empty() {
            return Err(ScalerError::NotInstalled);
        }
        Ok(state.ini_dirs)
    }

    /// HelixSR's settings form for a game (`helixsr.ini`).
    pub fn hx_settings(&self, id: &GameId) -> Result<HxSettings, ScalerError> {
        let (_, layout) = self.work_game(id)?;
        let dirs = self.hx_ini_dirs(&layout)?;
        let files: Vec<PathBuf> = dirs.iter().map(|d| d.join(hxsettings::INI)).collect();
        let mut values = BTreeMap::new();
        for file in &files {
            let read = hxsettings::read(file)?;
            if !read.is_empty() {
                values = read;
                break;
            }
        }
        let version = hx_install::hx_state(&layout, None)
            .version
            .map(|v| helixsr::parse_version(&v))
            .unwrap_or_default();
        let fields = hxsettings::SETTINGS
            .iter()
            .map(|s| HxSettingField {
                section: s.section.to_owned(),
                key: s.key.to_owned(),
                fraction: s.kind == hxsettings::Kind::Fraction,
                values: s.values.iter().map(|v| (*v).to_owned()).collect(),
                value: values.get(s.key).cloned(),
                available: s
                    .min_version
                    .is_none_or(|min| version.is_empty() || version.as_slice() >= min.as_slice()),
            })
            .collect();
        Ok(HxSettings { files, fields })
    }

    /// Writes HelixSR's settings (key to value; `None` or `"default"`: HelixSR's default) into
    /// every `helixsr.ini` the install reads.
    pub fn set_hx_settings(
        &mut self,
        id: &GameId,
        values: &BTreeMap<String, Option<String>>,
    ) -> Result<HxSettings, ScalerError> {
        let (_, layout) = self.work_game(id)?;
        let dirs = self.hx_ini_dirs(&layout)?;
        let values: BTreeMap<String, String> = values
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.clone().unwrap_or_else(|| hxsettings::DEFAULT.to_owned()),
                )
            })
            .collect();
        for dir in dirs {
            hxsettings::write(&dir.join(hxsettings::INI), &values)?;
        }
        self.hx_settings(id)
    }

    // ---- ANR FG --------------------------------------------------------------------------

    /// ANR FG's model size in a game.
    pub fn anr_model_size(&self, id: &GameId) -> Result<Option<AnrModelSize>, ScalerError> {
        let (_, layout) = self.work_game(id)?;
        anrfg::model_size(&layout)
            .map(|size| size.map(AnrModelSize::from))
            .map_err(|e| EngineFailure::from(e).into())
    }

    /// Sets ANR FG's model size in a game.
    pub fn set_anr_model_size(
        &mut self,
        id: &GameId,
        size: AnrModelSize,
    ) -> Result<(), ScalerError> {
        let (_, layout) = self.work_game(id)?;
        anrfg::set_model_size(&layout, size.into()).map_err(|e| EngineFailure::from(e).into())
    }

    // ---- logs and details ----------------------------------------------------------------

    /// The end of the game's `OptiScaler.log` or newest `helixsr.log` (at most [`LOG_CAP`]
    /// bytes); `None` when there is none.
    pub fn log_text(&self, id: &GameId, which: LogKind) -> Result<Option<LogText>, ScalerError> {
        let (_, layout) = self.work_game(id)?;
        let candidates: Vec<PathBuf> = match which {
            LogKind::OptiScaler => layout
                .exe_dir
                .iter()
                .map(|exe| exe.join(OPTI_LOG))
                .collect(),
            LogKind::HelixSr => hx_install::hx_state(&layout, None).log_files,
        };
        let newest = candidates
            .into_iter()
            .filter(|p| p.is_file())
            .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
        let Some(path) = newest else {
            return Ok(None);
        };
        let (text, truncated) = tail(&path, LOG_CAP).map_err(|e| {
            ScalerError::from(EngineFailure::new(Engine::Settings, EngineCode::Io, e))
        })?;
        let summary = (path.file_name().and_then(|name| name.to_str()) == Some(hx_install::LOG))
            .then(|| hxlog::summarize(&path))
            .flatten()
            .map(LogSummaryDto::from);
        Ok(Some(LogText {
            path,
            text,
            truncated,
            summary,
        }))
    }

    /// Everything about the game's upscaler install the card's slot does not carry.
    pub fn upscale_info(&self, id: &GameId) -> Result<UpscaleInfo, ScalerError> {
        let (game, layout) = self.work_game(id)?;
        let current = current_install(&layout);
        let dto = self.game_dto(id);
        let hx_scaler = current
            .as_ref()
            .is_some_and(|c| c.backend == BackendId::HelixSr(HxWay::Scaler));
        let exe = layout.exe_dir.clone();
        let hx_upscaler = match (&exe, layout.api) {
            (Some(exe), Some(api)) if hx_scaler => {
                hxscaler::current(exe, api_of(api)).map(HxUpscalerName::from)
            }
            _ => None,
        };
        let folder = if hx_scaler {
            self.helixsr_folder()
        } else {
            None
        };
        let frame_generation = if hx_scaler && layout.dlss_fg {
            let fg = hx_install::frame_generation_state(&layout);
            let kind = frame_gen_caps(&layout, folder.as_ref()).kind;
            // a 3.4 folder with an install that lacks the files is shown (to say so), a release
            // without frame generation is not
            (fg.is_some() || kind == FrameGenKind::Custom).then(|| HxFrameGeneration {
                kind: kind.into(),
                on: fg.is_some_and(|fg| fg.on),
                block: folder
                    .as_ref()
                    .and_then(|f| hx_install::frame_generation_block(&layout, f))
                    .map(HxFgBlock::from),
            })
        } else {
            None
        };
        let hx_unverified = hx_scaler
            && hx_install::hx_state(&layout, None)
                .version
                .is_some_and(|v| self.hx_unverified(&helixsr::parse_version(&v)));
        let anr_model_size = if current
            .as_ref()
            .is_some_and(|c| c.backend == BackendId::AnrFg)
        {
            anrfg::model_size(&layout)
                .ok()
                .flatten()
                .map(AnrModelSize::from)
        } else {
            None
        };
        let _ = game;
        Ok(UpscaleInfo {
            game: id.clone(),
            backend: current.as_ref().map(|c| c.backend),
            proxy_dll: current.as_ref().and_then(|c| c.name.clone()),
            version: current
                .as_ref()
                .and_then(|c| c.source.clone().or_else(|| c.version.clone())),
            issues: dto.map(|d| d.issues).unwrap_or_default(),
            update: self.update_of(&layout),
            hx_upscaler,
            hx_upscalers: if hx_scaler {
                self.hx_upscaler_options(&layout)
            } else {
                Vec::new()
            },
            frame_generation,
            unverified: hx_unverified,
            anr_model_size,
        })
    }

    // ---- components ----------------------------------------------------------------------

    /// Store keys the components page lists: every upscaling component of the manifest (the
    /// FSR 4 pack in use, plus packs on disk) and AMD Lite.
    fn listed_keys(&self) -> Vec<String> {
        let mut keys = vec![variants::KEY_OPTISCALER.to_owned()];
        let store = self.component_store();
        for pack in [
            Fsr4Pack::Rx7000,
            Fsr4Pack::Rx6000,
            Fsr4Pack::IgpuRdna3,
            Fsr4Pack::IgpuRdna2,
        ] {
            let key = pack_key(pack);
            if self.fsr4_pack() == Some(pack) || !store.installed_versions(&key).is_empty() {
                keys.push(key);
            }
        }
        for key in [
            variants::KEY_VALVE_DECK,
            variants::KEY_NIGHTLY,
            variants::KEY_OPTIPATCHER,
            variants::KEY_AMD_LITE,
            variants::KEY_HELIXSR,
            KEY_ANR,
        ] {
            keys.push(key.to_owned());
        }
        keys
    }

    /// Sources (`<key>-<version>` folder names) installed games refer to.
    fn sources_in_use(&self) -> BTreeMap<String, u32> {
        let mut used: BTreeMap<String, u32> = BTreeMap::new();
        let Some(scan) = self.last_scan() else {
            return used;
        };
        for game in &scan.games {
            let Some(layout) = &game.layout else {
                continue;
            };
            match current_install(layout) {
                Some(Installed {
                    source: Some(source),
                    ..
                }) => *used.entry(source).or_default() += 1,
                Some(Installed {
                    backend: BackendId::AnrFg,
                    ..
                }) => {
                    if let Some(dir) = anrfg::state(layout)
                        .and_then(|a| a.record)
                        .map(|r| r.package_dir)
                    {
                        let store = self.component_store();
                        let name = dir
                            .strip_prefix(store.root())
                            .ok()
                            .and_then(|rel| rel.components().next())
                            .map(|c| c.as_os_str().to_string_lossy().into_owned());
                        if let Some(name) = name {
                            *used.entry(name).or_default() += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        used
    }

    /// The components page: installed and manifest versions, state, size, games using each.
    pub fn components_status(&self) -> Vec<ComponentDto> {
        let store = self.component_store();
        let used = self.sources_in_use();
        self.listed_keys()
            .into_iter()
            .filter_map(|key| {
                let resolved = self.resolve(&key)?;
                let mut installed = store.installed_versions(&key);
                for extra in self.extra_stores() {
                    if extra.folder(&key, &resolved.version).is_dir()
                        && !installed.contains(&resolved.version)
                    {
                        installed.push(resolved.version.clone());
                    }
                }
                let ready = self.ready_in(&store, &key) || self.ready_elsewhere(&key).is_some();
                let pending = key == variants::KEY_AMD_LITE && self.scaler.pending_amd.is_some();
                let state = if pending {
                    ComponentState::Unverified
                } else if ready {
                    ComponentState::Ready
                } else if installed.is_empty() {
                    ComponentState::NotInstalled
                } else {
                    ComponentState::UpdateAvailable
                };
                let prefix = format!("{key}-");
                let used_by = used
                    .iter()
                    .filter(|(source, _)| {
                        source
                            .strip_prefix(&prefix)
                            .is_some_and(|rest| installed.iter().any(|v| v == rest))
                    })
                    .map(|(_, n)| *n)
                    .sum();
                Some(ComponentDto {
                    size: self.need_of(&key).map(|n| n.size).unwrap_or_default(),
                    component: resolved.component,
                    manifest_version: Some(resolved.version),
                    experimental: resolved.experimental,
                    key,
                    installed,
                    state,
                    used_by,
                })
            })
            .collect()
    }

    /// Downloads components (store keys, e.g. `optiscaler`, `fsr4-rx7000`; the manifest key
    /// `fsr4-dll` means the pack for this GPU) and removes stale folders afterwards. The call is
    /// the user's consent; an unverified AMD Lite DLL comes back as
    /// [`ScalerError::NeedsConfirmation`] with [`Confirmation::AcceptUnverified`].
    pub fn download(
        &mut self,
        keys: &[String],
        progress: &mut dyn FnMut(&DownloadProgress),
    ) -> Result<DownloadReport, ScalerError> {
        let pack = self.fsr4_pack();
        let mut wanted = Vec::new();
        for key in keys {
            let key = if key == "fsr4-dll" {
                pack.map(pack_key)
                    .ok_or_else(|| ScalerError::UnknownComponent { key: key.clone() })?
            } else {
                key.clone()
            };
            if self.resolve(&key).is_none() {
                return Err(ScalerError::UnknownComponent { key });
            }
            if !wanted.contains(&key) {
                wanted.push(key);
            }
        }
        let mut report = self.fetch_components(&wanted, progress)?;
        report.pruned = self.prune_components();
        Ok(report)
    }

    /// Deletes downloaded components (every version of each key in this tool's store); games
    /// keep their copies. The old tool's folders are never touched.
    pub fn remove_downloads(&mut self, keys: &[String]) -> Result<Vec<PathBuf>, ScalerError> {
        let store = self.component_store();
        let mut removed = Vec::new();
        for key in keys {
            for version in store.installed_versions(key) {
                let folder = store.folder(key, &version);
                store.remove(key, &version).map_err(|e| {
                    ScalerError::from(EngineFailure::new(Engine::Components, EngineCode::Io, e))
                })?;
                removed.push(folder);
            }
        }
        Ok(removed)
    }

    /// Removes component folders that are neither the manifest's version nor used by an
    /// installed game; returns them.
    pub fn prune_components(&mut self) -> Vec<PathBuf> {
        let store = self.component_store();
        let mut keep: Vec<(String, String)> = Vec::new();
        for key in self.listed_keys() {
            if let Some(resolved) = self.resolve(&key) {
                keep.push((key, resolved.version));
            }
        }
        for pack in [
            Fsr4Pack::Rx7000,
            Fsr4Pack::Rx6000,
            Fsr4Pack::IgpuRdna3,
            Fsr4Pack::IgpuRdna2,
        ] {
            let key = pack_key(pack);
            if let Some(resolved) = self.resolve(&key) {
                keep.push((key, resolved.version));
            }
        }
        let pairs: Vec<(&str, &str)> = keep.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let used = self.sources_in_use();
        let mut pruned = Vec::new();
        for folder in store.stale_folders(&pairs) {
            let name = file_name(&folder);
            if used.contains_key(&name) || !folder.join(RECORD_FILE).is_file() {
                continue;
            }
            if fs::remove_dir_all(&folder).is_ok() {
                pruned.push(folder);
            }
        }
        pruned
    }

    // ---- HelixSR folder, download and build ----------------------------------------------

    /// Uses a HelixSR folder the user picked (a release's `HelixSR-fsrfg` / `HelixSR` subfolder
    /// or a parent holding one extracted release is accepted too).
    pub fn set_helixsr_folder(&mut self, path: &Path) -> Result<HelixSrStatus, ScalerError> {
        let mut path = path.to_path_buf();
        if let Some(parent) = path.parent()
            && (file_name(&path) == helixsr::FSRFG || file_name(&path) == helixsr::NGX_DIR)
            && helixsr::looks_like_helixsr(parent)
        {
            path = parent.to_path_buf();
        }
        if !helixsr::looks_like_helixsr(&path) {
            let inner: Vec<PathBuf> = fs::read_dir(&path)
                .map(|read| {
                    read.filter_map(Result::ok)
                        .map(|e| e.path())
                        .filter(|p| helixsr::looks_like_helixsr(p))
                        .collect()
                })
                .unwrap_or_default();
            if let [only] = inner.as_slice() {
                path = only.clone();
            }
        }
        let folder = helixsr::inspect(&path).filter(|f| f.version.is_some());
        let Some(folder) = folder else {
            return Err(ScalerError::NeedsHelixSr);
        };
        let resolved = folder.path.canonicalize().unwrap_or(folder.path);
        self.update_state(|s| s.settings.helixsr_folder = Some(resolved))?;
        Ok(self.helixsr_status_with(Vec::new(), false))
    }

    /// Changes the global settings that are present in `patch`; returns the settings after. The
    /// only step that can be refused (a HelixSR folder that is not one) goes first, so a refusal
    /// changes nothing.
    pub fn update_settings(&mut self, patch: SettingsUpdate) -> Result<SettingsDto, ScalerError> {
        if let Some(folder) = patch
            .helixsr_folder
            .as_ref()
            .filter(|f| !f.as_os_str().is_empty())
        {
            self.set_helixsr_folder(folder)?;
        }
        let settings = &mut self.state.settings;
        if let Some(language) = patch.language {
            settings.language = Some(language).filter(|code| !code.is_empty());
        }
        if let Some(theme) = patch.theme {
            settings.theme = theme.into();
        }
        if let Some(overlay) = patch.overlay {
            settings.overlay = overlay;
        }
        if let Some(pack) = patch.fsr4_pack {
            settings.fsr4_pack = pack.into();
        }
        if let Some(done) = patch.first_run_done {
            settings.first_run_done = done;
        }
        if patch
            .helixsr_folder
            .as_ref()
            .is_some_and(|f| f.as_os_str().is_empty())
        {
            settings.helixsr_folder = None;
        }
        self.save()?;
        Ok(self.settings())
    }

    fn helixsr_dest(&self) -> PathBuf {
        self.data_dir().join("helixsr")
    }

    fn helixsr_status_with(
        &self,
        releases: Vec<HelixSrRelease>,
        releases_unavailable: bool,
    ) -> HelixSrStatus {
        let folder = self.helixsr_folder();
        let recommended_version = self
            .scaler
            .manifest
            .components
            .get("helixsr")
            .map(|c| c.version.clone());
        let ways = folder
            .as_ref()
            .map(|f| {
                f.ways()
                    .into_iter()
                    .map(|w| BackendId::HelixSr(w.into()))
                    .collect()
            })
            .unwrap_or_default();
        HelixSrStatus {
            version: folder.as_ref().and_then(|f| f.version.clone()),
            layout: folder.as_ref().map(|f| match f.layout {
                HxLayout::Legacy => HelixSrLayoutName::Legacy,
                HxLayout::Modern => HelixSrLayoutName::Modern,
                HxLayout::Ngx => HelixSrLayoutName::Ngx,
            }),
            ready: folder.as_ref().is_some_and(HelixSrFolder::ready),
            problem: folder
                .as_ref()
                .and_then(HelixSrFolder::problem)
                .map(|p| match p {
                    Problem::NotHelixSr => HelixSrProblem::NotHelixSr,
                    Problem::TooOld => HelixSrProblem::TooOld,
                    Problem::NotBuilt => HelixSrProblem::NotBuilt,
                }),
            network_built: folder.as_ref().is_some_and(|f| f.network_built),
            hlx_built: folder.as_ref().is_some_and(|f| f.hlx_built),
            fg_built: folder.as_ref().is_some_and(HelixSrFolder::fg_ready),
            frame_gen: folder
                .as_ref()
                .map(HelixSrFolder::frame_gen_kind)
                .unwrap_or_default()
                .into(),
            unverified: folder
                .as_ref()
                .is_some_and(|f| self.hx_unverified(&f.version_tuple())),
            downloads: folder
                .as_ref()
                .map(|f| helixsr_build_downloads(&f.path, false, false)),
            preset_k_available: folder.as_ref().is_some_and(|f| f.preset_k.available),
            preset_k_built: folder.as_ref().is_some_and(|f| f.preset_k.built),
            vulkan_available: folder.as_ref().is_some_and(|f| f.vulkan_option),
            vulkan_built: folder.as_ref().is_some_and(|f| f.vulkan_built),
            managed: folder
                .as_ref()
                .is_some_and(|f| hxsetup::is_managed(&f.path, &self.helixsr_dest())),
            folder: folder.map(|f| f.path),
            ways,
            recommended_version,
            releases,
            releases_unavailable,
        }
    }

    /// The HelixSR page: the folder in use, what is built and the releases that can be
    /// downloaded (newer than the verified one flagged).
    pub fn helixsr_status(&self) -> HelixSrStatus {
        let fetcher = self.scaler.backends.fetcher.clone();
        let recommended = self
            .scaler
            .manifest
            .components
            .get("helixsr")
            .map(|c| c.version.clone());
        match hxsetup::list_releases(&|url| fetcher(url), recommended.as_deref()) {
            Ok(list) => self.helixsr_status_with(
                list.iter()
                    .map(|r| HelixSrRelease {
                        version: r.version.clone(),
                        size: r.size,
                        unverified: r.unverified || self.hx_unverified(&r.version_tuple()),
                        preset_k: r.offers_preset_k(),
                        vulkan: r.offers_vulkan(),
                    })
                    .collect(),
                false,
            ),
            Err(_) => self.helixsr_status_with(Vec::new(), true),
        }
    }

    /// Downloads a HelixSR release and builds it on this PC, chaining `hxsetup` and `toolchain`
    /// as their documentation says: release → Python → status → plan → Wine / DXC → build →
    /// use the folder → prune older downloads. Needs [`Confirmation::ThirdPartyDownloads`] for
    /// the downloads HelixSR's setup makes ([`hxsetup::downloads`] of the release's folder:
    /// NVIDIA's DLSS DLL and the shader compiler for 3.4, which has no frame generation build and
    /// no AMD download). That list depends on what is in the release, so the question is asked
    /// once the release is on this PC (it is kept for the next call; nothing is built before).
    pub fn build_helixsr(
        &mut self,
        request: &HelixSrBuildRequest,
        confirmations: &[Confirmation],
        progress: &mut dyn FnMut(&hxsetup::Progress),
    ) -> Result<HelixSrBuildResult, ScalerError> {
        let consented = confirmations
            .iter()
            .any(|c| matches!(c, Confirmation::ThirdPartyDownloads { .. }));
        let backends = self.scaler.backends.clone();
        let fetch = |url: &str| (backends.fetcher)(url);
        let recommended = self
            .scaler
            .manifest
            .components
            .get("helixsr")
            .map(|c| c.version.clone());
        let release = match &request.version {
            Some(version) => hxsetup::find_release(&fetch, version, recommended.as_deref()),
            None => hxsetup::latest_release(&fetch, recommended.as_deref()),
        }
        .map_err(setup_failure)?;
        let dest = self.helixsr_dest();
        let folder = hxsetup::install(&release, &dest, backends.opener.as_ref(), progress)
            .map_err(setup_failure)?;
        if !consented {
            return Err(ScalerError::NeedsConfirmation {
                next: Confirmation::ThirdPartyDownloads {
                    downloads: Some(helixsr_build_downloads(
                        &folder,
                        request.preset_k,
                        request.vulkan,
                    )),
                },
            });
        }
        let dirs = ToolDirs::new(self.data_dir().join("helixsr-tools"));
        let asset = |key: &str| {
            self.scaler
                .manifest
                .components
                .get(key)
                .and_then(|c| c.assets.first().cloned())
        };
        let python_asset =
            asset("python-portable").ok_or_else(|| ScalerError::UnknownComponent {
                key: "python-portable".to_owned(),
            })?;
        let timeouts = toolchain::Timeouts::default();
        let python = toolchain::ensure_python(
            &dirs,
            &self.env.dirs.data_home,
            &python_asset,
            backends.runner.as_ref(),
            backends.opener.as_ref(),
            &timeouts,
            progress,
        )
        .map_err(toolchain_failure)?;
        let mut tools = Tools::new(dirs.clone(), python);
        let options = BuildOptions {
            preset_k: request.preset_k,
            vulkan: request.vulkan,
            consent_third_party_downloads: true,
        };
        let status = hxsetup::status(&folder, &tools, backends.runner.as_ref());
        if let Some(plan) = hxsetup::plan_build(&folder, &options, &status) {
            let (common, compat) = toolchain::default_proton_dirs(&self.env.home);
            let wine = toolchain::find_wine(&common, &compat, &self.env.host).ok_or_else(|| {
                ScalerError::from(EngineFailure::new(
                    Engine::HelixSrSetup,
                    EngineCode::Run,
                    "wine not found",
                ))
            })?;
            let dxc = asset("dxc").ok_or_else(|| ScalerError::UnknownComponent {
                key: "dxc".to_owned(),
            })?;
            let dxc2609 = if plan.hlx_compilers {
                Some(
                    asset("dxc-2609").ok_or_else(|| ScalerError::UnknownComponent {
                        key: "dxc-2609".to_owned(),
                    })?,
                )
            } else {
                None
            };
            let build = toolchain::ensure_build_tools(
                &dirs,
                &wine,
                &dxc,
                dxc2609.as_ref(),
                backends.opener.as_ref(),
                progress,
            )
            .map_err(toolchain_failure)?;
            tools = tools.with_build(build);
        }
        let report = hxsetup::build(
            &folder,
            &options,
            &tools,
            backends.runner.as_ref(),
            progress,
        )
        .map_err(setup_failure)?;
        self.set_helixsr_folder(&folder)?;
        let pruned = hxsetup::prune_older(&dest, &folder);
        Ok(HelixSrBuildResult {
            version: release.version.clone(),
            folder,
            outcome: match report.outcome {
                BuildOutcome::UpToDate => HelixSrBuildOutcome::UpToDate,
                BuildOutcome::Built => HelixSrBuildOutcome::Built,
                BuildOutcome::HlxNotBuilt => HelixSrBuildOutcome::HlxNotBuilt,
                BuildOutcome::PresetKNotBuilt => HelixSrBuildOutcome::PresetKNotBuilt,
                BuildOutcome::Incomplete(_) => HelixSrBuildOutcome::Incomplete,
            },
            fg: report.fg_offered.then_some(report.status.fg),
            frame_gen: report
                .folder
                .as_ref()
                .map(HelixSrFolder::frame_gen_kind)
                .unwrap_or_default()
                .into(),
            vulkan: report.vulkan,
            preset_k: report.preset_k,
            pruned,
            lines: report.lines,
        })
    }

    // ---- other tools' installs ---------------------------------------------------------

    /// Undoes another tool's install so this tool can manage the game: its backups are put back,
    /// its files moved into `fgsa-takeover-backup/`, its `OptiScaler.ini` keys restored and its
    /// `WINEDLLOVERRIDES` entry removed through the launch layer. Other launch fragments (a
    /// wrapper, an environment variable) are stripped from the Steam or shortcut options with
    /// [`foreign::strip_fragment`] and the launch layer's raw write; they come back as
    /// [`ManualStep`]s only for Heroic and Lutris games (no options string) or when the write
    /// is refused.
    pub fn takeover(&mut self, id: &GameId) -> Result<TakeoverResult, ScalerError> {
        let (game, layout) = self.work_game(id)?;
        let found = match (&layout.exe_dir, &game.folder) {
            (Some(exe), Some(folder)) => foreign::detect_foreign(exe, folder),
            _ => Vec::new(),
        };
        let (install, plan) = found
            .iter()
            .map(|f| (f, foreign::takeover_plan(f)))
            .find(|(_, plan)| matches!(plan, TakeoverPlan::Steps { .. }))
            .ok_or(ScalerError::NothingToTakeOver)?;
        let install = install.clone();
        self.ensure_not_running(&game)?;
        let fragments: Vec<String> = plan
            .launch_fragments()
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let raw = self.launch_view(id).ok().and_then(|v| v.raw);
        let override_dlls: Vec<String> = fragments
            .iter()
            .flat_map(|f| foreign::launch_fragment_in(f))
            .filter(|f| f.kind == FragmentKind::WineDllOverride)
            .filter_map(|_| install.proxy_dll.clone())
            .collect();
        if !override_dlls.is_empty() {
            self.check_launch_writable(id)?;
        }
        self.set_working(
            id.clone(),
            Working {
                operation: WorkKind::TakingOver,
                progress: None,
            },
        );
        let result = (|| -> Result<TakeoverResult, ScalerError> {
            let moved = foreign::apply_takeover(&plan).map_err(|e| {
                let code = match &e {
                    ForeignError::PathOutside(_) | ForeignError::MissingBackup(_) => {
                        EngineCode::FilesMissing
                    }
                    _ => EngineCode::Io,
                };
                ScalerError::from(EngineFailure::new(Engine::Takeover, code, e))
            })?;
            let mut ini_restored = Vec::new();
            if let TakeoverPlan::Steps { steps, .. } = &plan {
                for step in steps {
                    if let TakeoverStep::RestoreIniKeys(restore) = step {
                        ini_restored.extend(restore_ini(restore)?);
                    }
                }
            }
            let mut launch_removed = Vec::new();
            let mut manual_steps = Vec::new();
            let mut others: Vec<String> = Vec::new();
            for fragment in &fragments {
                let is_override = foreign::launch_fragment_in(fragment)
                    .iter()
                    .any(|f| f.kind == FragmentKind::WineDllOverride);
                let removed = match (is_override, install.proxy_dll.as_deref()) {
                    (true, Some(dll)) => self
                        .apply_launch(
                            id,
                            LaunchChange::RemoveDllOverride {
                                dll: dll.to_owned(),
                            },
                        )
                        .is_ok_and(|r| {
                            matches!(
                                r.outcome,
                                crate::launch_apply::ApplyOutcome::Removed
                                    | crate::launch_apply::ApplyOutcome::Restored
                            )
                        }),
                    _ => false,
                };
                let still_there = raw
                    .as_deref()
                    .is_some_and(|r| r.contains(fragment.as_str()));
                if removed {
                    launch_removed.push(fragment.clone());
                } else if is_override {
                    if still_there || raw.is_none() {
                        manual_steps.push(ManualStep::RemoveLaunchFragment {
                            text: fragment.clone(),
                        });
                    }
                } else if raw.is_none() {
                    // Heroic and Lutris: no options string to edit.
                    manual_steps.push(ManualStep::RemoveLaunchFragment {
                        text: fragment.clone(),
                    });
                } else if still_there {
                    others.push(fragment.clone());
                }
            }
            // Wrappers and variables of the other tool: stripped from the options as they are
            // now (the override entry is out already) and written back exactly.
            if !others.is_empty() {
                let now = self.launch_view(id).ok().and_then(|v| v.raw);
                let mut text = now.clone().unwrap_or_default();
                let mut present = Vec::new();
                for fragment in &others {
                    let found = foreign::launch_fragment_in(&text)
                        .into_iter()
                        .find(|f| f.text == *fragment);
                    if let Some(found) = found {
                        text = foreign::strip_fragment(&text, &found);
                        present.push(fragment.clone());
                    }
                }
                if !present.is_empty() {
                    if self.set_launch_options_raw(id, &text).is_ok() {
                        launch_removed.extend(present);
                    } else {
                        manual_steps.extend(
                            present
                                .into_iter()
                                .map(|text| ManualStep::RemoveLaunchFragment { text }),
                        );
                    }
                }
            }
            Ok(TakeoverResult {
                game: id.clone(),
                tool: install.tool.into(),
                moved: moved.into_iter().map(|m| (m.from, m.to)).collect(),
                ini_restored,
                launch_removed,
                manual_steps,
                left_in_place: match &plan {
                    TakeoverPlan::Steps { left_in_place, .. } => left_in_place.clone(),
                    TakeoverPlan::Manual { .. } => Vec::new(),
                },
                suggested: match install.kind {
                    ForeignKind::OptiScaler => Some(combo::preferred(self.main_gpu().as_ref())),
                    ForeignKind::HelixSrDropIn => Some(BackendId::HelixSr(HxWay::Direct)),
                    ForeignKind::HelixSrScaler => Some(BackendId::HelixSr(HxWay::Scaler)),
                    ForeignKind::OptiHelix => Some(BackendId::OptiHelix),
                    ForeignKind::AnrFg => Some(BackendId::AnrFg),
                    ForeignKind::Fsr4Injector | ForeignKind::Unknown => None,
                },
            })
        })();
        self.clear_working(id);
        self.refresh_layout(id);
        self.save()?;
        result
    }

    /// Files other tools left in the game (what this tool's own install uses is never listed).
    pub fn leftovers(&self, id: &GameId) -> Result<Vec<LeftoverDto>, ScalerError> {
        Ok(self
            .leftover_items(id)?
            .into_iter()
            .map(|item| {
                let (kind, original) = match &item.reason {
                    LeftoverReason::StaleBackup { original } => {
                        (LeftoverKind::StaleBackup, Some(original.clone()))
                    }
                    LeftoverReason::BackupDiffers { original } => {
                        (LeftoverKind::BackupDiffers, Some(original.clone()))
                    }
                    LeftoverReason::BackupNeedsRestore => (LeftoverKind::BackupNeedsRestore, None),
                    LeftoverReason::EmptyFolder => (LeftoverKind::EmptyFolder, None),
                    LeftoverReason::Log => (LeftoverKind::Log, None),
                    LeftoverReason::OrphanedProxy => (LeftoverKind::OrphanedProxy, None),
                    LeftoverReason::OrphanedProxyWithBackup => {
                        (LeftoverKind::OrphanedProxyWithBackup, None)
                    }
                    LeftoverReason::OrphanedProxyWithConfig => {
                        (LeftoverKind::OrphanedProxyWithConfig, None)
                    }
                    LeftoverReason::ConfigFile => (LeftoverKind::ConfigFile, None),
                    LeftoverReason::ToolScript => (LeftoverKind::ToolScript, None),
                    LeftoverReason::PreviousStateArchive => {
                        (LeftoverKind::PreviousStateArchive, None)
                    }
                };
                LeftoverDto {
                    path: item.path,
                    tool: item.origin.into(),
                    safe_to_delete: item.safe_to_delete,
                    kind,
                    original,
                }
            })
            .collect())
    }

    fn leftover_items(&self, id: &GameId) -> Result<Vec<leftovers::Leftover>, ScalerError> {
        let (game, layout) = self.work_game(id)?;
        let (Some(exe), Some(folder)) = (layout.exe_dir.clone(), game.folder.clone()) else {
            return Ok(Vec::new());
        };
        let mut active = InstallMarkers::default();
        if let Some(current) = current_install(&layout) {
            active.proxy_dll = current.name.clone();
            match current.backend.family() {
                Family::Scaler => {
                    active.folders.push(PathBuf::from(SCALER_FOLDER));
                    active.files.push(PathBuf::from(OPTI_INI));
                    active.files.push(PathBuf::from(OPTI_LOG));
                }
                Family::HelixSr => {
                    let state = hx_install::hx_state(&layout, None);
                    active
                        .folders
                        .push(PathBuf::from(fgsa_scaler::layout::HX_FOLDER));
                    active
                        .folders
                        .push(PathBuf::from(fgsa_scaler::layout::HX_FSRFG));
                    active.files.extend(state.dll_files);
                    active.files.extend(state.helper_files);
                    active.files.extend(state.log_files);
                    active.files.push(PathBuf::from(OPTI_INI));
                }
                Family::Anr => active.folders.push(PathBuf::from("OptiScaler")),
                Family::Mako => {}
            }
        }
        Ok(leftovers::find_leftovers(&folder, &exe, &active))
    }

    /// Moves the listed leftovers at `paths` that are safe to delete (and unchanged since the
    /// scan) to the trash; everything else is reported as skipped, and items too large to copy
    /// across filesystems into the trash as `too_large` (nothing is deleted for good).
    pub fn remove_leftovers(
        &mut self,
        id: &GameId,
        paths: &[PathBuf],
    ) -> Result<LeftoverRemoval, ScalerError> {
        let game = self.scaler_game(id)?;
        self.ensure_not_running(&game)?;
        let items = self.leftover_items(id)?;
        let chosen: Vec<leftovers::Leftover> = items
            .into_iter()
            .filter(|i| paths.contains(&i.path) && i.safe_to_delete)
            .collect();
        let trash = leftovers::XdgTrash::new(&self.env.dirs.data_home);
        let report = leftovers::trash_leftovers(&chosen, &trash).map_err(|e| {
            let code = match &e {
                LeftoverError::PathOutside(_) => EngineCode::FilesMissing,
                LeftoverError::Io { .. } => EngineCode::Io,
            };
            ScalerError::from(EngineFailure::new(Engine::Leftovers, code, e))
        })?;
        let mut skipped = report.skipped;
        skipped.extend(
            paths
                .iter()
                .filter(|p| {
                    !report.removed.contains(p)
                        && !report.too_large.contains(p)
                        && !skipped.contains(p)
                })
                .cloned()
                .collect::<Vec<_>>(),
        );
        self.refresh_layout(id);
        Ok(LeftoverRemoval {
            removed: report.removed,
            skipped,
            too_large: report.too_large,
        })
    }

    // ---- live status ---------------------------------------------------------------------

    /// The live upscaler status of the running games with an install (for the poll).
    pub fn scaler_runtime(&self) -> Vec<ScalerRuntimeDto> {
        self.scaler_runtime_in(None)
    }

    /// MAKO's and the upscaler's live status of the running games from ONE process snapshot (the
    /// 3-second poll): [`Service::mako_runtime`] and [`Service::scaler_runtime`] give the same
    /// lists, each with a snapshot of its own.
    pub fn runtime(&self) -> RuntimeSnapshot {
        let Some(scan) = self.last_scan() else {
            return RuntimeSnapshot::default();
        };
        let extra: Vec<PathBuf> = scan
            .games
            .iter()
            .filter_map(|game| game.folder.clone())
            .collect();
        let processes = procscan::scan_with(&self.env.host, &self.env.proc_root, &extra);
        RuntimeSnapshot {
            mako: self.mako_runtime_in(&processes),
            upscaler: self.scaler_runtime_in(Some(&processes)),
        }
    }

    /// [`Service::scaler_runtime`] on a process snapshot taken by the caller (`None`: take one).
    fn scaler_runtime_in(&self, snapshot: Option<&[ProcessInfo]>) -> Vec<ScalerRuntimeDto> {
        let Some(scan) = self.last_scan() else {
            return Vec::new();
        };
        let mut watches = Vec::new();
        let mut installs = BTreeMap::new();
        let mut extra = Vec::new();
        for game in &scan.games {
            let (Some(layout), Some(folder)) = (&game.layout, &game.folder) else {
                continue;
            };
            let Some(current) = current_install(layout) else {
                continue;
            };
            let exe = layout.exe_dir.clone();
            let mut expected = Vec::new();
            let mut log = None;
            match current.backend.family() {
                Family::Scaler => {
                    if let (Some(exe), Some(name)) = (&exe, &current.name) {
                        expected.push(ExpectedDll {
                            role: DllRole::OptiScaler,
                            path: exe.join(name),
                        });
                        expected.push(ExpectedDll {
                            role: DllRole::FsrUpscaler,
                            path: records::scaler_dir(exe)
                                .join(records::FfxRole::Upscaler.file_name()),
                        });
                    }
                }
                Family::HelixSr => {
                    let state = hx_install::hx_state(layout, None);
                    expected.extend(state.dll_files.iter().map(|p| ExpectedDll {
                        role: DllRole::HelixSr,
                        path: p.clone(),
                    }));
                    expected.extend(state.helper_files.iter().map(|p| ExpectedDll {
                        role: if file_name(p).eq_ignore_ascii_case(helixsr::LOADER)
                            && current.backend == BackendId::HelixSr(HxWay::Dlss)
                        {
                            DllRole::DlssLoader
                        } else {
                            DllRole::OptiScaler
                        },
                        path: p.clone(),
                    }));
                    log = state.log_files.first().cloned();
                }
                Family::Anr => {
                    if let (Some(exe), Some(name)) = (&exe, &current.name) {
                        expected.push(ExpectedDll {
                            role: DllRole::AnrFg,
                            path: exe.join(name),
                        });
                    }
                }
                Family::Mako => {}
            }
            extra.push(folder.clone());
            watches.push(Watch {
                game_key: game.id.to_string(),
                app_id: game.steam_app_id(),
                install_dir: folder.clone(),
                exe_dir: exe,
                expected,
                log,
            });
            installs.insert(
                game.id.to_string(),
                (game.id.clone(), layout.clone(), current),
            );
        }
        if watches.is_empty() {
            return Vec::new();
        }
        let taken;
        let processes = match snapshot {
            Some(processes) => processes,
            None => {
                taken = procscan::scan_with(&self.env.host, &self.env.proc_root, &extra);
                &taken
            }
        };
        let running = runtime::detect_running(&watches, processes);
        let gpu = self.main_gpu();
        running
            .into_iter()
            .filter_map(|(key, game)| {
                let (id, layout, current) = installs.get(&key)?.clone();
                let state = issues::state(&layout);
                let issues = issues::issues(&state, &layout, None);
                let log = if game.log_fresh {
                    fgsa_scaler::hxlog::newest(hx_install::hx_state(&layout, None).log_files)
                } else {
                    None
                };
                Some(ScalerRuntimeDto {
                    game: id,
                    backend: Some(current.backend),
                    status: status::describe(
                        &state,
                        &issues,
                        Some(&game),
                        log.as_ref(),
                        gpu.as_ref(),
                    ),
                })
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------------------------

/// The files an asset puts into its component folder (its name for a plain file).
fn asset_files(asset: &Asset) -> Vec<String> {
    if asset.archive == ArchiveKind::None {
        vec![asset.name.clone()]
    } else {
        asset.members.clone()
    }
}

/// The first HelixSR version OptiScaler + HelixSR cannot use.
fn opti_helix_limit() -> &'static [u32] {
    &fgsa_scaler::opti_helix::FIRST_UNSUPPORTED
}

fn issues_present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok() && !helixsr::is_optiscaler(path)
}

fn api_of(api: fgsa_scaler::layout::Api) -> fgsa_core::pe::GraphicsApi {
    match api {
        fgsa_scaler::layout::Api::Dx12 => fgsa_core::pe::GraphicsApi::Dx12,
        fgsa_scaler::layout::Api::Dx11 => fgsa_core::pe::GraphicsApi::Dx11,
        fgsa_scaler::layout::Api::Vulkan => fgsa_core::pe::GraphicsApi::Vulkan,
    }
}

/// The game's folder scanned now (`None` without a folder).
pub(crate) fn fresh_layout(game: &Game) -> Option<GameLayout> {
    if !game.is_available() {
        return None;
    }
    let folder = game.folder.as_ref()?;
    Some(detect_layout(folder, &game.launch_entries))
}

/// The last `cap` bytes of a file as text, and whether the file is longer.
fn tail(path: &Path, cap: u64) -> std::io::Result<(String, bool)> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let start = len.saturating_sub(cap);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok((String::from_utf8_lossy(&bytes).into_owned(), start > 0))
}

/// Puts `OptiScaler.ini` keys back as they were before another tool changed them (only keys
/// whose value is still the tool's); returns the keys restored.
fn restore_ini(restore: &IniRestore) -> Result<Vec<String>, ScalerError> {
    let failure = |e: &dyn ToString| ScalerError::from(settings_failure(e.to_string()));
    let Ok(bytes) = fs::read(&restore.ini) else {
        return Ok(Vec::new());
    };
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    let mut done = Vec::new();
    for (key, previous) in &restore.previous {
        let Some((section, name)) = key.split_once('/') else {
            continue;
        };
        let current = ini::get_value(&ini::section_text(&text, section), name);
        let written = restore
            .set
            .get(key)
            .cloned()
            .unwrap_or_else(|| "auto".to_owned());
        if current.as_deref().map(str::trim) != Some(written.trim()) {
            continue;
        }
        let value = previous.clone().unwrap_or_else(|| "auto".to_owned());
        text = ini::set_value(&text, section, name, &value).map_err(|e| failure(&e))?;
        done.push(key.clone());
    }
    if !done.is_empty() {
        fgsa_core::fsx::write_with_backup(&restore.ini, text.as_bytes())
            .map_err(|e| failure(&e))?;
    }
    Ok(done)
}

/// Staging folders an interrupted install left behind (`ScalerAssistant/.fgsa-txn-*`, HelixSR's
/// `.fgsa-hx-txn-*` next to the `.exe`), as warnings with the game id. Nothing is deleted.
pub(crate) fn interrupted_installs(games: &[Game]) -> Vec<WarningDto> {
    let mut warnings = Vec::new();
    for game in games {
        let Some(exe) = game.layout.as_ref().and_then(|l| l.exe_dir.as_deref()) else {
            continue;
        };
        for (dir, prefix) in [
            (exe.join(SCALER_FOLDER), SCALER_TXN_PREFIX),
            (exe.to_path_buf(), HX_TXN_PREFIX),
        ] {
            let Ok(read) = fs::read_dir(&dir) else {
                continue;
            };
            let mut found: Vec<PathBuf> = read
                .filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
                .map(|e| e.path())
                .collect();
            found.sort();
            for path in found {
                warnings.push(
                    WarningDto::new(WarningCode::InterruptedInstall)
                        .game(&game.id)
                        .path(&path),
                );
            }
        }
    }
    warnings
}

impl Confirmation {
    /// The download confirmation for a list of components.
    pub fn download(components: Vec<ComponentNeed>) -> Self {
        Confirmation::Download {
            total_bytes: components.iter().map(|c| c.size).sum(),
            components,
        }
    }
}
