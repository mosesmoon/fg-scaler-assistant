//! The launch-settings layer: applies and removes this tool's two launch fragments (the MAKO
//! wrapper and a `WINEDLLOVERRIDES` entry) for games from Steam, Steam shortcuts, Heroic and
//! Lutris, behind one typed API.
//!
//! # API
//!
//! * [`apply`] changes the launch settings of the game's write target ([`LaunchChange`]) and
//!   returns an [`ApplyReport`]; [`current`] reads them ([`LaunchView`]).
//! * [`set_raw`] writes an exact options string for a Steam app or shortcut (the MAKO recording
//!   switch and the takeover of another tool's wrapper use it) and re-bases the records.
//! * [`check_writable`] says in advance whether [`apply`] could write (no Steam without a reachable
//!   client, no running launcher), so callers can refuse before they change anything else.
//! * [`shutdown_steam`], [`start_steam`] and [`close_steam_and_retry`] are the building blocks of
//!   the "close Steam and retry" flow; nothing here closes Steam implicitly.
//! * [`migrate_target`] moves this tool's fragments when the write target of a game changes.
//!
//! [`Service`] exposes the same operations (`apply_launch`, `launch_view`, ...) and saves the
//! state; the free functions take the pieces explicitly ([`LaunchContext`], [`AppState`]) so a
//! caller that already holds borrows of the service can use them.
//!
//! # How a change is written
//!
//! * **Steam app**: the launch-option string is edited with `fgsa_mako::launch` and
//!   `fgsa_scaler::dlloverride`. While Steam runs, the option goes through the client's CEF
//!   debugger ([`ApplyRoute::Live`]); while it is closed, `localconfig.vdf` is edited
//!   ([`ApplyRoute::File`]); a running Steam without a reachable client is
//!   [`LaunchError::SteamMustClose`], with nothing changed.
//! * **Steam shortcut**: Steam keeps a shortcut's options in `strShortcutLaunchOptions` and
//!   sets them with `SteamClient.Apps.SetShortcutLaunchOptions` (as Decky MultiFrameGen's
//!   `launchOptions.ts` does), with the 32-bit shortcut `appid` from `shortcuts.vdf`. While
//!   Steam runs and the client is reachable the option goes through that call and is read
//!   back from the client ([`ApplyRoute::Live`]; unverified against a live client, see
//!   `fgsa_steam::cef::SteamCef::set_shortcut_launch_options`). While Steam is closed
//!   `shortcuts.vdf` is edited ([`ApplyRoute::File`]); a running Steam rewrites that file, so a
//!   running Steam without a reachable client is [`LaunchError::SteamMustClose`].
//! * **Heroic / Lutris**: `fgsa_launchers::{heroic_write, lutris_write}`; a running launcher is
//!   [`LaunchError::LauncherMustClose`] (both rewrite their files while open).
//!
//! # Records
//!
//! What each add returned is kept in the state under the write target's source id
//! (`GameRecord::launch`), so a removal restores the user's own text exactly: the
//! [`SteamWrapperRecord`] (kind [`RecordKind::SteamWrapper`]) for the MAKO wrapper in Steam
//! options, `fgsa_scaler::dlloverride::OverrideRecord` for a Steam `WINEDLLOVERRIDES` entry,
//! `heroic_write` / `lutris_write` `WrapperRecord` and `EnvRecord` for the launchers. Without a
//! record (an install by the old Python tools or by hand) removal falls back to patterns:
//! `fgsa_mako::launch::remove_mako` for the wrapper, and for a DLL override only an entry that
//! is exactly `name=n,b`. Two records on one target are independent: the fragments commute, so
//! adding and removing them in either order leaves the settings as they started.
//!
//! For a Steam app whose `localconfig.vdf` had no `LaunchOptions` key (or no node at all), the
//! first added fragment also records what it created; when the options are empty again the key
//! (and a node it created) is removed through the file, so the file is byte-identical to the
//! original. Through the live Steam client the key cannot be removed: that route sets empty
//! options, and the key stays until Steam is closed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fgsa_core::hostenv::{HostEnv, HostError};
use fgsa_core::procscan;
use fgsa_launchers::heroic_write::{self, EnvRecord, RemoveOutcome, WriteError};
use fgsa_launchers::lutris_write;
use fgsa_launchers::model::{LauncherGame, LauncherKind};
use fgsa_mako::launch as mako_launch;
use fgsa_scaler::dlloverride::{self, OverrideRecord, RecordKind as OverrideKind};
use fgsa_steam::cef::{CefError, SteamCef};
use fgsa_steam::client::{ApplyMode, ClientError, SteamControl, decide_apply_mode};
use fgsa_steam::discover::SteamInstallation;
use fgsa_steam::localconfig::{self, LocalConfigError};
use fgsa_steam::shortcuts::{self, ShortcutError};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::dto::LauncherGroup;
use crate::games::{
    Game, GameId, GameSource, LaunchKind, LaunchReader, MAKO_LAUNCH_NAME, SourceDetail, SourceKind,
};
use crate::{AppState, RecordKind, Service, ServiceEnv, ServiceError, StoredRecord};

// ---------------------------------------------------------------------------------------------
// What the layer needs from the machine
// ---------------------------------------------------------------------------------------------

/// The actions on the running machine that launch-setting writes and game starts need, behind a
/// trait so tests never talk to a real Steam or start a real program.
/// [`RealActions`] is the production implementation.
pub trait SystemActions: Send + Sync {
    /// The Steam client's CEF debugger is reachable.
    fn cef_available(&self) -> bool;
    /// Launch options of Steam apps as the running client holds them (apps whose details did
    /// not arrive are absent).
    fn cef_get_launch_options(&self, app_ids: &[u32]) -> Result<BTreeMap<u32, String>, CefError>;
    /// Sets one app's launch options through the client and verifies them.
    fn cef_set_launch_options(&self, app_id: u32, options: &str) -> Result<(), CefError>;
    /// Launch options of non-Steam shortcuts (32-bit shortcut `appid`) as the running client
    /// holds them. The default is an "unsupported" error.
    fn cef_get_shortcut_launch_options(
        &self,
        _app_ids: &[u32],
    ) -> Result<BTreeMap<u32, String>, CefError> {
        Err(CefError::Rejected("unsupported".to_string()))
    }
    /// Sets one shortcut's launch options through the client and verifies them. The default is
    /// an "unsupported" error.
    fn cef_set_shortcut_launch_options(
        &self,
        _app_id: u32,
        _options: &str,
    ) -> Result<(), CefError> {
        Err(CefError::Rejected("unsupported".to_string()))
    }
    /// `steam -shutdown`; true when the client has exited (waits up to 90 seconds).
    fn shutdown_steam(&self) -> Result<bool, ClientError>;
    /// Starts the Steam client in the background.
    fn start_steam(&self) -> Result<(), ClientError>;
    /// Asks Steam to start a game (`steam://rungameid/<64-bit game id>`).
    fn launch_steam_game(&self, game_id: u64) -> Result<(), ClientError>;
    /// Starts a program on the host in the background.
    fn spawn(&self, argv: &[String]) -> Result<(), HostError>;
    /// The launch options this tool set through the running client and that `localconfig.vdf`
    /// does not hold yet (Steam writes the file when it exits). The cards show them instead of
    /// the file's text while Steam runs.
    fn recent_launch_options(&self) -> BTreeMap<u32, String> {
        BTreeMap::new()
    }
}

/// The real machine: Steam's CEF port, the Steam binary and the host bridge.
pub struct RealActions {
    cef: SteamCef,
    control: SteamControl,
    host: HostEnv,
    recent: Mutex<BTreeMap<u32, String>>,
}

impl RealActions {
    /// Actions for the environment: Steam's running state is read from its `proc_root`.
    pub fn new(env: &ServiceEnv) -> Self {
        let host = env.host.clone();
        let probe_host = env.host.clone();
        let proc_root = env.proc_root.clone();
        let control = SteamControl::with_running_check(
            env.host.clone(),
            env.steam().map(|s| s.root().join("steam.sh")),
            Box::new(move || procscan::steam_running(&probe_host, &proc_root)),
        );
        Self {
            cef: SteamCef::default(),
            control,
            host,
            recent: Mutex::new(BTreeMap::new()),
        }
    }
}

impl SystemActions for RealActions {
    fn cef_available(&self) -> bool {
        self.cef.available()
    }

    fn cef_get_launch_options(&self, app_ids: &[u32]) -> Result<BTreeMap<u32, String>, CefError> {
        self.cef.get_launch_options(app_ids)
    }

    fn cef_set_launch_options(&self, app_id: u32, options: &str) -> Result<(), CefError> {
        self.cef.set_launch_options(app_id, options)?;
        if let Ok(mut recent) = self.recent.lock() {
            recent.insert(app_id, options.to_owned());
        }
        Ok(())
    }

    fn cef_get_shortcut_launch_options(
        &self,
        app_ids: &[u32],
    ) -> Result<BTreeMap<u32, String>, CefError> {
        self.cef.get_shortcut_launch_options(app_ids)
    }

    fn cef_set_shortcut_launch_options(&self, app_id: u32, options: &str) -> Result<(), CefError> {
        self.cef.set_shortcut_launch_options(app_id, options)?;
        if let Ok(mut recent) = self.recent.lock() {
            recent.insert(app_id, options.to_owned());
        }
        Ok(())
    }

    fn shutdown_steam(&self) -> Result<bool, ClientError> {
        self.control.shutdown_steam()
    }

    fn start_steam(&self) -> Result<(), ClientError> {
        self.control.start_steam()
    }

    fn launch_steam_game(&self, game_id: u64) -> Result<(), ClientError> {
        self.control.launch_game(game_id)
    }

    fn spawn(&self, argv: &[String]) -> Result<(), HostError> {
        self.host.spawn(argv)
    }

    fn recent_launch_options(&self) -> BTreeMap<u32, String> {
        self.recent
            .lock()
            .map(|recent| recent.clone())
            .unwrap_or_default()
    }
}

/// Everything [`apply`] and its siblings read from the machine.
#[derive(Clone, Copy)]
pub struct LaunchContext<'a> {
    /// Home, process root, host bridge and Steam location.
    pub env: &'a ServiceEnv,
    /// Steam client and process actions.
    pub actions: &'a dyn SystemActions,
}

impl<'a> LaunchContext<'a> {
    /// A context from its parts.
    pub fn new(env: &'a ServiceEnv, actions: &'a dyn SystemActions) -> Self {
        Self { env, actions }
    }
}

// ---------------------------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------------------------

/// One change to a game's launch settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchChange {
    /// Put the MAKO wrapper (`mako-launch`) in front of the game command.
    AddMakoWrapper {
        /// The launcher script. Steam options spell it like MAKO's own UI when it is the
        /// installer's location; Heroic and Lutris get the absolute path.
        launcher_path: PathBuf,
    },
    /// Take the MAKO wrapper out again.
    RemoveMakoWrapper,
    /// Load this DLL native-first (`WINEDLLOVERRIDES=<dll>=n,b`).
    AddDllOverride {
        /// The DLL file name (`winmm.dll`; with or without the extension).
        dll: String,
    },
    /// Take the `WINEDLLOVERRIDES` entry for this DLL out again.
    RemoveDllOverride {
        /// The DLL file name.
        dll: String,
    },
}

impl LaunchChange {
    fn slot(&self) -> Slot {
        match self {
            LaunchChange::AddMakoWrapper { .. } | LaunchChange::RemoveMakoWrapper => Slot::Wrapper,
            LaunchChange::AddDllOverride { .. } | LaunchChange::RemoveDllOverride { .. } => {
                Slot::Dll
            }
        }
    }
}

/// The launch settings of a write target as they are now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchView {
    /// The MAKO wrapper is present (any spelling of its path).
    pub has_mako_wrapper: bool,
    /// DLL base name to mode of `WINEDLLOVERRIDES` (`n,b` for what this tool adds).
    pub dll_overrides: BTreeMap<String, String>,
    /// The raw launch options of a Steam app or shortcut; `None` for Heroic and Lutris.
    pub raw: Option<String>,
    /// [`single_command`] of [`LaunchView::raw`]: the options with one `%command%`, when they
    /// hold more than one.
    pub command_fix: Option<String>,
}

impl LaunchView {
    /// True when `WINEDLLOVERRIDES` loads this DLL native-first.
    pub fn has_dll_override(&self, dll: &str) -> bool {
        self.dll_overrides
            .get(&dlloverride::base(dll))
            .is_some_and(|mode| mode.starts_with('n'))
    }
}

/// How a change reached the launch settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ApplyRoute {
    /// Through the running Steam client.
    Live,
    /// By editing a Steam file while Steam is closed (`localconfig.vdf`, `shortcuts.vdf`).
    File,
    /// By editing the launcher's per-game configuration file.
    LauncherFile,
}

/// What an [`apply`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ApplyOutcome {
    /// The fragment was added and a record was kept.
    Added,
    /// The user already had it (or the wrapper was already there): nothing was written.
    AlreadyPresent,
    /// The settings are back exactly as they were before this tool added the fragment.
    Restored,
    /// Only this tool's text was taken out (the user changed the settings in between, or there
    /// was no record).
    Removed,
    /// There was nothing of this tool's to take out.
    NotPresent,
}

/// The result of one [`apply`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ApplyReport {
    /// The source whose settings were edited.
    pub target: GameId,
    /// How that source is written.
    pub launch: LaunchKind,
    /// What happened.
    pub outcome: ApplyOutcome,
    /// How the change was written; `None` when nothing was written.
    pub route: Option<ApplyRoute>,
    /// The launch options after the change (Steam apps and shortcuts only).
    pub options: Option<String>,
}

/// What [`migrate_target`] moved.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct TargetMigration {
    /// The MAKO wrapper was moved.
    pub mako_wrapper: bool,
    /// DLL names whose override entry was moved.
    pub dll_overrides: Vec<String>,
}

/// What [`RecordKind::SteamWrapper`] stores: how the MAKO wrapper was added to a Steam app's or
/// shortcut's launch options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamWrapperRecord {
    /// The wrapper text that was put in front of `%command%`.
    pub wrapper: String,
    /// The options before the change, exactly.
    pub before: String,
    /// The options right after the change.
    pub after: String,
}

impl SteamWrapperRecord {
    /// The record as it is kept in the state.
    pub fn stored(&self) -> Result<StoredRecord, serde_json::Error> {
        StoredRecord::encode(RecordKind::SteamWrapper, self)
    }
}

/// Why launch settings could not be read or changed. Nothing was changed when one is returned.
#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    /// No game with this id in the last scan.
    #[error("unknown game {0}")]
    UnknownGame(GameId),
    /// The game has no source whose settings can be edited (only remembered in the state).
    #[error("the game has no launch settings to write")]
    NoWriteTarget,
    /// The source is not one of the game's.
    #[error("{0} is not a source of the game")]
    UnknownTarget(GameId),
    /// Steam is not installed (or not found).
    #[error("Steam was not found")]
    SteamNotFound,
    /// Steam runs without a reachable client (or the game is a shortcut): close Steam first.
    #[error("Steam must be closed")]
    SteamMustClose,
    /// Steam was asked to close and is still running.
    #[error("Steam did not close")]
    SteamDidNotClose,
    /// This client cannot close Steam (the "Steam cannot be closed" mode).
    #[error("this client cannot close Steam")]
    SteamCloseUnsupported,
    /// Heroic or Lutris runs and would overwrite the change.
    #[error("{launcher:?} must be closed")]
    LauncherMustClose {
        /// The launcher.
        launcher: LauncherKind,
    },
    /// The user's `WINEDLLOVERRIDES` forces this DLL to something other than native.
    #[error("WINEDLLOVERRIDES already sets {dll} to something other than native")]
    DllConflict {
        /// DLL base name.
        dll: String,
    },
    /// The write target is a Heroic or Lutris game: it has no launch-options string.
    #[error("the write target has no launch-options string")]
    NoOptionsString,
    /// MAKO's launcher script could not be found (needed to move the wrapper).
    #[error("mako-launch was not found")]
    MakoLauncherMissing,
    /// `localconfig.vdf` could not be edited.
    #[error(transparent)]
    LocalConfig(#[from] LocalConfigError),
    /// `shortcuts.vdf` could not be edited.
    #[error(transparent)]
    Shortcuts(#[from] ShortcutError),
    /// A launcher's file could not be edited.
    #[error(transparent)]
    Launcher(WriteError),
    /// The Steam client could not be controlled.
    #[error(transparent)]
    Client(#[from] ClientError),
    /// A record could not be stored.
    #[error("cannot keep the launch record: {0}")]
    Record(#[from] serde_json::Error),
    /// The state file could not be written.
    #[error(transparent)]
    State(#[from] ServiceError),
}

impl From<WriteError> for LaunchError {
    fn from(error: WriteError) -> Self {
        match error {
            WriteError::DllConflict { dll } => LaunchError::DllConflict { dll },
            other => LaunchError::Launcher(other),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Wrapper,
    Dll,
}

/// What an operation does with the stored record of its slot.
enum RecordChange {
    Keep,
    Set(StoredRecord),
    Clear,
}

/// The stored records of one write target.
#[derive(Default, Clone)]
struct Records {
    wrapper: Option<StoredRecord>,
    dll: Option<StoredRecord>,
    /// What this tool created in `localconfig.vdf` when it first added a fragment to a Steam
    /// app that had no `LaunchOptions` key.
    key_added: Option<KeyAdded>,
}

fn records_of(state: &AppState, game: &Game, source: &GameSource) -> Records {
    state
        .record_for(game)
        .and_then(|record| record.launch_for(&source.id))
        .map(|launch| Records {
            wrapper: launch.mako_wrapper.clone(),
            dll: launch.dll_override.clone(),
            key_added: launch
                .extra
                .get(KEY_ADDED_FIELD)
                .and_then(|v| serde_json::from_value(v.clone()).ok()),
        })
        .unwrap_or_default()
}

fn store_records(
    state: &mut AppState,
    game: &Game,
    source: &GameSource,
    changes: Vec<(Slot, RecordChange)>,
    key_added: Option<KeyAdded>,
) {
    if key_added.is_none()
        && changes
            .iter()
            .all(|(_, change)| matches!(change, RecordChange::Keep))
    {
        return;
    }
    let record = state.record_for_mut(game);
    {
        let launch = record.launch_for_mut(&source.id);
        for (slot, change) in changes {
            let target = match slot {
                Slot::Wrapper => &mut launch.mako_wrapper,
                Slot::Dll => &mut launch.dll_override,
            };
            match change {
                RecordChange::Set(stored) => *target = Some(stored),
                RecordChange::Clear => *target = None,
                RecordChange::Keep => {}
            }
        }
        if let Some(added) = key_added
            && let Ok(value) = serde_json::to_value(added)
        {
            launch.extra.insert(KEY_ADDED_FIELD.to_owned(), value);
        }
        if launch.mako_wrapper.is_none() && launch.dll_override.is_none() {
            launch.extra.remove(KEY_ADDED_FIELD);
        }
    }
    if record
        .launch
        .get(&source.id)
        .is_some_and(crate::LaunchRecords::is_empty)
    {
        record.launch.remove(&source.id);
    }
    state.prune_empty();
}

fn decode<T: DeserializeOwned>(stored: Option<&StoredRecord>, kind: &RecordKind) -> Option<T> {
    let stored = stored?;
    (&stored.kind == kind)
        .then(|| stored.decode().ok())
        .flatten()
}

// ---------------------------------------------------------------------------------------------
// Steam
// ---------------------------------------------------------------------------------------------

enum SteamTarget {
    App(u32),
    Shortcut { app_id: u32, file: PathBuf },
}

impl SteamTarget {
    fn of(source: &GameSource) -> Result<Self, LaunchError> {
        match &source.detail {
            SourceDetail::Steam { game } => Ok(SteamTarget::App(game.app_id)),
            SourceDetail::Shortcut {
                shortcut,
                shortcuts_vdf,
                ..
            } => Ok(SteamTarget::Shortcut {
                app_id: shortcut.app_id,
                file: shortcuts_vdf.clone(),
            }),
            SourceDetail::Launcher { .. } => Err(LaunchError::UnknownTarget(source.id.clone())),
        }
    }
}

fn steam_running(env: &ServiceEnv) -> bool {
    procscan::steam_running(&env.host, &env.proc_root)
}

fn steam_mode(
    ctx: &LaunchContext<'_>,
    _target: &SteamTarget,
    running: bool,
) -> Result<ApplyMode, LaunchError> {
    let cef = running && ctx.actions.cef_available();
    decide_apply_mode(running, cef).map_err(|_| LaunchError::SteamMustClose)
}

fn steam_install(ctx: &LaunchContext<'_>) -> Result<SteamInstallation, LaunchError> {
    ctx.env.steam().ok_or(LaunchError::SteamNotFound)
}

/// The launch options of a target: from the running client when it can tell (apps only), else
/// from the files.
fn read_steam_options(
    ctx: &LaunchContext<'_>,
    target: &SteamTarget,
    running: bool,
) -> Result<String, LaunchError> {
    if running
        && ctx.actions.cef_available()
        && let Some(options) = live_options(ctx, target)
    {
        return Ok(options);
    }
    match target {
        SteamTarget::App(app_id) => {
            let steam = steam_install(ctx)?;
            Ok(localconfig::read_launch_options(&steam, *app_id).unwrap_or_default())
        }
        SteamTarget::Shortcut { app_id, file } => Ok(shortcuts::read_shortcuts(file)?
            .into_iter()
            .find(|s| s.app_id == *app_id)
            .map(|s| s.launch_options)
            .unwrap_or_default()),
    }
}

/// The target's options as the running client holds them, when it can tell.
fn live_options(ctx: &LaunchContext<'_>, target: &SteamTarget) -> Option<String> {
    let (app_id, live) = match target {
        SteamTarget::App(id) => (id, ctx.actions.cef_get_launch_options(&[*id]).ok()?),
        SteamTarget::Shortcut { app_id, .. } => (
            app_id,
            ctx.actions
                .cef_get_shortcut_launch_options(&[*app_id])
                .ok()?,
        ),
    };
    live.get(app_id).cloned()
}

fn write_steam_options(
    ctx: &LaunchContext<'_>,
    target: &SteamTarget,
    mode: ApplyMode,
    options: &str,
) -> Result<ApplyRoute, LaunchError> {
    match (target, mode) {
        (SteamTarget::App(app_id), ApplyMode::Live) => {
            ctx.actions
                .cef_set_launch_options(*app_id, options)
                .map_err(|error| {
                    log::warn!("Steam did not take the launch options live: {error}");
                    LaunchError::SteamMustClose
                })?;
            Ok(ApplyRoute::Live)
        }
        (SteamTarget::App(app_id), ApplyMode::File) => {
            let steam = steam_install(ctx)?;
            localconfig::write_launch_options_offline(&steam, *app_id, options)?;
            Ok(ApplyRoute::File)
        }
        (SteamTarget::Shortcut { app_id, .. }, ApplyMode::Live) => {
            ctx.actions
                .cef_set_shortcut_launch_options(*app_id, options)
                .map_err(|error| {
                    log::warn!("Steam did not take the shortcut launch options live: {error}");
                    LaunchError::SteamMustClose
                })?;
            Ok(ApplyRoute::Live)
        }
        (SteamTarget::Shortcut { app_id, file }, ApplyMode::File) => {
            shortcuts::set_launch_options(file, *app_id, options)?;
            Ok(ApplyRoute::File)
        }
    }
}

/// The new options, the record changes and the outcome of one change to Steam launch options.
struct SteamPlan {
    options: String,
    /// The change to the record of the slot the change is about.
    record: RecordChange,
    /// The change to the record of the other fragment, when taking one fragment out of the
    /// middle of the history rebased it (see [`rebase_dll`] and [`rebase_wrapper`]).
    other: Option<(Slot, RecordChange)>,
    outcome: ApplyOutcome,
}

impl SteamPlan {
    fn new(options: String, record: RecordChange, outcome: ApplyOutcome) -> Self {
        Self {
            options,
            record,
            other: None,
            outcome,
        }
    }
}

/// The options with this tool's MAKO wrapper taken out, by its record when `text` is exactly
/// what the record left and by pattern otherwise.
fn without_wrapper(text: &str, record: &SteamWrapperRecord) -> String {
    if text == record.after {
        record.before.clone()
    } else {
        mako_launch::remove_mako(text)
    }
}

/// The options with this tool's DLL entry taken out, by its record when `text` is exactly what
/// the record left and by pattern otherwise.
fn without_override(text: &str, record: &OverrideRecord) -> String {
    dlloverride::remove(text, record)
}

/// The two fragments are inserted independently of each other, so either can be taken out first.
/// A record keeps the options as they were when its fragment was added; when the *other*
/// fragment is taken out of the middle of the history, the options in the record no longer
/// match what is there. This updates the DLL record after the wrapper was taken out (`now` is
/// the options after that): the options before the DLL entry was added have the wrapper in
/// them too, so they are rebuilt without it, and the options after it are what is there now.
fn rebase_dll(wrapper: &SteamWrapperRecord, dll: &OverrideRecord, now: &str) -> OverrideRecord {
    OverrideRecord {
        before: without_wrapper(&dll.before, wrapper),
        after: now.to_owned(),
        ..dll.clone()
    }
}

/// [`rebase_dll`] the other way round: the wrapper record after the DLL entry was taken out.
fn rebase_wrapper(
    dll: &OverrideRecord,
    wrapper: &SteamWrapperRecord,
    now: &str,
) -> SteamWrapperRecord {
    SteamWrapperRecord {
        before: without_override(&wrapper.before, dll),
        after: now.to_owned(),
        ..wrapper.clone()
    }
}

/// Removes `WINEDLLOVERRIDES=""` left behind when the last entry of an assignment was taken
/// out without a record, and a `%command%` that is all that remains.
fn tidy_empty_assignment(options: &str) -> String {
    let mut text = options.to_owned();
    for empty in ["WINEDLLOVERRIDES=\"\"", "WINEDLLOVERRIDES=''"] {
        let found = text.match_indices(empty).find(|(at, _)| {
            let before_ok = text[..*at]
                .chars()
                .next_back()
                .is_none_or(char::is_whitespace);
            let after_ok = text[at + empty.len()..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace);
            before_ok && after_ok
        });
        if let Some((at, _)) = found {
            let mut end = at + empty.len();
            if text[end..].starts_with(' ') {
                end += 1;
            }
            text = format!("{}{}", &text[..at], &text[end..]);
        }
    }
    let text = text.trim();
    if text == "%command%" {
        String::new()
    } else {
        text.to_owned()
    }
}

fn plan_steam(
    home: &Path,
    change: &LaunchChange,
    current: &str,
    records: &Records,
) -> Result<SteamPlan, LaunchError> {
    match change {
        LaunchChange::AddMakoWrapper { launcher_path } => {
            if mako_launch::has_mako(current) {
                return Ok(SteamPlan::new(
                    current.to_owned(),
                    RecordChange::Keep,
                    ApplyOutcome::AlreadyPresent,
                ));
            }
            let wrapper = mako_launch::launch_option_wrapper(launcher_path, home);
            let options = mako_launch::add_mako(current, &wrapper);
            let record = SteamWrapperRecord {
                wrapper,
                before: current.to_owned(),
                after: options.clone(),
            };
            Ok(SteamPlan::new(
                options,
                RecordChange::Set(record.stored()?),
                ApplyOutcome::Added,
            ))
        }
        LaunchChange::RemoveMakoWrapper => {
            let record: Option<SteamWrapperRecord> =
                decode(records.wrapper.as_ref(), &RecordKind::SteamWrapper);
            let (options, outcome) = match &record {
                Some(record) if current == record.after => {
                    (record.before.clone(), ApplyOutcome::Restored)
                }
                _ if mako_launch::has_mako(current) => {
                    (mako_launch::remove_mako(current), ApplyOutcome::Removed)
                }
                _ => (current.to_owned(), ApplyOutcome::NotPresent),
            };
            let mut plan = SteamPlan::new(
                options,
                if records.wrapper.is_some() {
                    RecordChange::Clear
                } else {
                    RecordChange::Keep
                },
                outcome,
            );
            // Taken out of the middle of the history: the DLL record follows.
            let dll: Option<OverrideRecord> =
                decode(records.dll.as_ref(), &RecordKind::SteamOverride);
            if let (Some(wrapper), Some(dll)) = (&record, dll)
                && current != wrapper.after
            {
                let rebased = rebase_dll(wrapper, &dll, &plan.options);
                plan.other = Some((
                    Slot::Dll,
                    RecordChange::Set(StoredRecord::steam_override(&rebased)?),
                ));
            }
            Ok(plan)
        }
        LaunchChange::AddDllOverride { dll } => {
            let base = dlloverride::base(dll);
            let mut options = current.to_owned();
            let old: Option<OverrideRecord> =
                decode(records.dll.as_ref(), &RecordKind::SteamOverride);
            let mut record = RecordChange::Keep;
            if let Some(old) = old.filter(|old| old.dll != base) {
                // Switching to another proxy name: the old entry goes first.
                options = dlloverride::remove(&options, &old);
                record = RecordChange::Clear;
            }
            match dlloverride::add(&options, dll) {
                Err(conflict) => Err(LaunchError::DllConflict { dll: conflict.0 }),
                Ok((after, None)) => {
                    Ok(SteamPlan::new(after, record, ApplyOutcome::AlreadyPresent))
                }
                Ok((after, Some(added))) => Ok(SteamPlan::new(
                    after,
                    RecordChange::Set(StoredRecord::steam_override(&added)?),
                    ApplyOutcome::Added,
                )),
            }
        }
        LaunchChange::RemoveDllOverride { dll } => {
            let base = dlloverride::base(dll);
            let recorded: Option<OverrideRecord> =
                decode(records.dll.as_ref(), &RecordKind::SteamOverride)
                    .filter(|record: &OverrideRecord| record.dll == base);
            if let Some(record) = recorded {
                let options = dlloverride::remove(current, &record);
                let outcome = if current == record.after {
                    ApplyOutcome::Restored
                } else if options != current {
                    ApplyOutcome::Removed
                } else {
                    ApplyOutcome::NotPresent
                };
                let mut plan = SteamPlan::new(options, RecordChange::Clear, outcome);
                // Taken out of the middle of the history: the wrapper record follows.
                let wrapper: Option<SteamWrapperRecord> =
                    decode(records.wrapper.as_ref(), &RecordKind::SteamWrapper);
                if let Some(wrapper) = wrapper
                    && current != record.after
                {
                    let rebased = rebase_wrapper(&record, &wrapper, &plan.options);
                    plan.other = Some((Slot::Wrapper, RecordChange::Set(rebased.stored()?)));
                }
                return Ok(plan);
            }
            // No record: only an entry that is exactly `name=n,b` is ours to take out.
            let exact = dlloverride::current_overrides(current)
                .get(&base)
                .is_some_and(|mode| mode == "n,b");
            if !exact {
                return Ok(SteamPlan::new(
                    current.to_owned(),
                    RecordChange::Keep,
                    ApplyOutcome::NotPresent,
                ));
            }
            let pattern = OverrideRecord {
                dll: base,
                kind: OverrideKind::Entry,
                text: String::new(),
                before: String::new(),
                after: "\u{0}".to_owned(),
            };
            let options = tidy_empty_assignment(&dlloverride::remove(current, &pattern));
            let outcome = if options == current.trim() {
                ApplyOutcome::NotPresent
            } else {
                ApplyOutcome::Removed
            };
            Ok(SteamPlan::new(options, RecordChange::Keep, outcome))
        }
    }
}

/// What one change to Steam options produced.
struct SteamApplied {
    report: ApplyReport,
    changes: Vec<(Slot, RecordChange)>,
    /// What the change created in `localconfig.vdf`, when it was the first fragment added.
    key_added: Option<KeyAdded>,
}

fn apply_steam(
    ctx: &LaunchContext<'_>,
    source: &GameSource,
    change: &LaunchChange,
    records: &Records,
) -> Result<SteamApplied, LaunchError> {
    let target = SteamTarget::of(source)?;
    let running = steam_running(ctx.env);
    let current = read_steam_options(ctx, &target, running)?;
    let first_add = matches!(
        change,
        LaunchChange::AddMakoWrapper { .. } | LaunchChange::AddDllOverride { .. }
    ) && records.wrapper.is_none()
        && records.dll.is_none();
    let key_candidate = match &target {
        SteamTarget::App(app_id) if first_add => key_state(ctx, *app_id),
        _ => None,
    };
    let plan = plan_steam(&ctx.env.home, change, &current, records)?;
    let route = if plan.options != current {
        let mode = steam_mode(ctx, &target, running)?;
        Some(write_steam_options_keyed(
            ctx,
            &target,
            mode,
            &plan.options,
            records.key_added,
        )?)
    } else {
        None
    };
    let key_added = key_candidate.filter(|_| plan.outcome == ApplyOutcome::Added);
    let report = ApplyReport {
        target: source.id.clone(),
        launch: source.launch,
        outcome: plan.outcome,
        route,
        options: Some(plan.options),
    };
    let mut changes = vec![(change.slot(), plan.record)];
    changes.extend(plan.other);
    Ok(SteamApplied {
        report,
        changes,
        key_added,
    })
}

// ---------------------------------------------------------------------------------------------
// The `LaunchOptions` key of a Steam app
// ---------------------------------------------------------------------------------------------

/// The field of `LaunchRecords.extra` that remembers what this tool created in `localconfig.vdf`.
const KEY_ADDED_FIELD: &str = "steam_options_created";

/// What this tool created in `localconfig.vdf` when it first set launch options for an app, so
/// that taking its fragments out again leaves the file as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum KeyAdded {
    /// The app's node existed without a `LaunchOptions` key: only the key was added.
    Key,
    /// The app had no node at all: the node was added with the key in it.
    Node,
}

/// What a write of `LaunchOptions` would create for `app_id` (`None` when the key exists in some
/// user's `localconfig.vdf`, or there is no file to look at).
fn key_state(ctx: &LaunchContext<'_>, app_id: u32) -> Option<KeyAdded> {
    let steam = ctx.env.steam()?;
    let mut result = None;
    for path in steam.localconfig_paths() {
        let bytes = std::fs::read(&path).ok()?;
        let data = fgsa_steam::vdf::parse(&String::from_utf8_lossy(&bytes)).ok()?;
        let apps = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]
            .iter()
            .try_fold(&data, |node, key| fgsa_steam::vdf::child_ci(node, key));
        let node = apps.and_then(|apps| fgsa_steam::vdf::child_ci(apps, &app_id.to_string()));
        match node {
            Some(node) if fgsa_steam::vdf::get_ci(node, "LaunchOptions").is_some() => return None,
            Some(_) => result = Some(KeyAdded::Key),
            None => result = result.or(Some(KeyAdded::Node)),
        }
    }
    result
}

/// Writes the options; empty options for an app whose key (or node) this tool created remove
/// it again through the file. Through the live client the key cannot be removed: that route
/// sets empty options.
fn write_steam_options_keyed(
    ctx: &LaunchContext<'_>,
    target: &SteamTarget,
    mode: ApplyMode,
    options: &str,
    created: Option<KeyAdded>,
) -> Result<ApplyRoute, LaunchError> {
    if let (SteamTarget::App(app_id), ApplyMode::File, Some(created), true) =
        (target, mode, created, options.is_empty())
    {
        let steam = steam_install(ctx)?;
        remove_launch_options_offline(&steam, *app_id, created == KeyAdded::Node)?;
        return Ok(ApplyRoute::File);
    }
    write_steam_options(ctx, target, mode, options)
}

/// Removes the `LaunchOptions` key of `app_id` from every active user's `localconfig.vdf` (and
/// the app's node when it is left empty and `remove_node` is set). A file without the key is
/// handled by setting empty options instead; every other byte of a file stays as it was. Only
/// valid while Steam is closed.
fn remove_launch_options_offline(
    steam: &SteamInstallation,
    app_id: u32,
    remove_node: bool,
) -> Result<(), LaunchError> {
    let paths = steam.localconfig_paths();
    if paths.is_empty() {
        return Err(LocalConfigError::NotFound.into());
    }
    let mut edits = Vec::new();
    for path in &paths {
        let bytes = std::fs::read(path).map_err(LocalConfigError::from)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        edits.push(removed_key_text(&text, app_id, remove_node));
    }
    if edits.iter().any(Option::is_none) {
        return Ok(localconfig::write_launch_options_offline(
            steam, app_id, "",
        )?);
    }
    for (path, edit) in paths.iter().zip(edits.into_iter().flatten()) {
        fgsa_core::fsx::write_with_backup(path, edit.as_bytes()).map_err(LocalConfigError::from)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tok {
    Open,
    Close,
    Str,
}

/// Tokens of VDF text with their byte ranges (comments and `[...]` conditionals skipped).
fn vdf_tokens(text: &str) -> Option<Vec<(Tok, usize, usize)>> {
    let data = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        match data[i] {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'/' if data.get(i + 1) == Some(&b'/') => {
                while i < data.len() && data[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => {
                out.push((Tok::Open, i, i + 1));
                i += 1;
            }
            b'}' => {
                out.push((Tok::Close, i, i + 1));
                i += 1;
            }
            b'[' => i += data[i..].iter().position(|&b| b == b']')? + 1,
            b'"' => {
                let start = i;
                i += 1;
                while *data.get(i)? != b'"' {
                    i += if data[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
                out.push((Tok::Str, start, i));
            }
            _ => {
                let start = i;
                while i < data.len() && !b" \t\r\n{}\"".contains(&data[i]) {
                    i += 1;
                }
                out.push((Tok::Str, start, i));
            }
        }
    }
    Some(out)
}

/// The text without the `LaunchOptions` entry of `app_id` (and without the app's node when that
/// is left empty and `remove_node` is set). `None` when the key is not there or the text cannot
/// be read.
fn removed_key_text(text: &str, app_id: u32, remove_node: bool) -> Option<String> {
    const STORE: [&str; 5] = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"];
    let tokens = vdf_tokens(text)?;
    let unquote = |start: usize, end: usize| {
        let raw = &text[start..end];
        raw.strip_prefix('"')
            .and_then(|r| r.strip_suffix('"'))
            .unwrap_or(raw)
    };
    let app = app_id.to_string();
    let on_store = |stack: &[(String, usize, usize)]| {
        stack.len() >= STORE.len()
            && stack
                .iter()
                .zip(STORE)
                .all(|((key, _, _), want)| key.eq_ignore_ascii_case(want))
    };
    // (key, start of the key token, number of entries so far)
    let mut stack: Vec<(String, usize, usize)> = Vec::new();
    let mut pending: Option<(usize, usize)> = None;
    let mut entry: Option<(usize, usize)> = None;
    let mut node: Option<(usize, usize, usize)> = None; // start, end, entries
    for (tok, start, end) in tokens {
        match tok {
            Tok::Open => {
                let (key_start, key_end) = pending.take()?;
                if let Some(top) = stack.last_mut() {
                    top.2 += 1;
                }
                stack.push((unquote(key_start, key_end).to_owned(), key_start, 0));
            }
            Tok::Close => {
                let (key, key_start, entries) = stack.pop()?;
                if stack.len() == STORE.len() && on_store(&stack) && key == app {
                    node = Some((key_start, end, entries));
                }
            }
            Tok::Str => match pending.take() {
                None => pending = Some((start, end)),
                Some((key_start, key_end)) => {
                    if let Some(top) = stack.last_mut() {
                        top.2 += 1;
                    }
                    if stack.len() == STORE.len() + 1
                        && on_store(&stack)
                        && stack[STORE.len()].0 == app
                        && unquote(key_start, key_end).eq_ignore_ascii_case("LaunchOptions")
                    {
                        entry = Some((key_start, end));
                    }
                }
            },
        }
    }
    let (mut from, mut to) = entry?;
    if remove_node
        && let Some((node_start, node_end, 1)) = node
        && node_start < from
        && node_end > to
    {
        (from, to) = (node_start, node_end);
    }
    // Whole lines when the range is all that is on them.
    let line_start = text[..from].rfind('\n').map_or(0, |p| p + 1);
    let line_end = text[to..].find('\n').map_or(text.len(), |p| to + p + 1);
    let blank = |s: &str| s.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n'));
    if blank(&text[line_start..from]) && blank(&text[to..line_end]) {
        (from, to) = (line_start, line_end);
    }
    Some(format!("{}{}", &text[..from], &text[to..]))
}

// ---------------------------------------------------------------------------------------------
// Heroic and Lutris
// ---------------------------------------------------------------------------------------------

fn launcher_of(source: &GameSource) -> Result<&LauncherGame, LaunchError> {
    source
        .launcher_game()
        .ok_or_else(|| LaunchError::UnknownTarget(source.id.clone()))
}

fn ensure_launcher_closed(ctx: &LaunchContext<'_>, kind: LauncherKind) -> Result<(), LaunchError> {
    if heroic_write::launcher_running(kind, &ctx.env.processes()) {
        Err(LaunchError::LauncherMustClose { launcher: kind })
    } else {
        Ok(())
    }
}

fn outcome_of(outcome: RemoveOutcome) -> ApplyOutcome {
    match outcome {
        RemoveOutcome::Restored => ApplyOutcome::Restored,
        RemoveOutcome::Removed => ApplyOutcome::Removed,
        RemoveOutcome::NotFound => ApplyOutcome::NotPresent,
    }
}

fn is_mako_exe(exe: &str) -> bool {
    Path::new(exe).file_name().is_some_and(|name| {
        name.to_string_lossy()
            .eq_ignore_ascii_case(MAKO_LAUNCH_NAME)
    })
}

/// Which wrapper record kind belongs to a launcher.
fn wrapper_kind(kind: LauncherKind) -> RecordKind {
    match kind {
        LauncherKind::Heroic => RecordKind::HeroicWrapper,
        LauncherKind::Lutris => RecordKind::LutrisWrapper,
    }
}

fn remove_wrapper(
    game: &LauncherGame,
    stored: Option<&StoredRecord>,
) -> Result<ApplyOutcome, LaunchError> {
    let kind = wrapper_kind(game.launcher);
    let outcome = match game.launcher {
        LauncherKind::Heroic => {
            let record = decode::<heroic_write::WrapperRecord>(stored, &kind).or_else(|| {
                // No record: take out the entry for mako-launch, whoever added it.
                heroic_write::read_settings(game)
                    .wrappers
                    .into_iter()
                    .find(|w| is_mako_exe(&w.exe))
                    .map(|w| heroic_write::WrapperRecord {
                        exe: w.exe,
                        args: w.args,
                        already_present: false,
                        created_array: false,
                    })
            });
            match record {
                Some(record) => heroic_write::remove_wrapper(game, &record)?,
                None => RemoveOutcome::NotFound,
            }
        }
        LauncherKind::Lutris => {
            let record = decode::<lutris_write::WrapperRecord>(stored, &kind).or_else(|| {
                let prefix = lutris_write::read_settings(game).prefix_command?;
                if !mako_launch::has_mako(&prefix) {
                    return None;
                }
                let rest = mako_launch::remove_mako(&prefix);
                Some(lutris_write::WrapperRecord {
                    text: String::new(),
                    before: (!rest.is_empty()).then_some(rest),
                    after: prefix,
                    already_present: false,
                })
            });
            match record {
                Some(record) => lutris_write::remove_wrapper(game, &record)?,
                None => RemoveOutcome::NotFound,
            }
        }
    };
    Ok(outcome_of(outcome))
}

fn add_dll(game: &LauncherGame, dll: &str) -> Result<Option<EnvRecord>, LaunchError> {
    Ok(match game.launcher {
        LauncherKind::Heroic => heroic_write::add_dll_override(game, dll)?,
        LauncherKind::Lutris => lutris_write::add_dll_override(game, dll)?,
    })
}

fn remove_dll(game: &LauncherGame, record: &EnvRecord) -> Result<RemoveOutcome, LaunchError> {
    Ok(match game.launcher {
        LauncherKind::Heroic => heroic_write::remove_dll_override(game, record)?,
        LauncherKind::Lutris => lutris_write::remove_dll_override(game, record)?,
    })
}

fn launcher_env(game: &LauncherGame) -> BTreeMap<String, String> {
    match game.launcher {
        LauncherKind::Heroic => heroic_write::read_settings(game).env,
        LauncherKind::Lutris => lutris_write::read_settings(game).env,
    }
}

/// The name of the `WINEDLLOVERRIDES` variable in `env` (found without regard to case).
fn dll_var(env: &BTreeMap<String, String>) -> Option<(&String, &String)> {
    env.iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("WINEDLLOVERRIDES"))
}

fn apply_launcher(
    ctx: &LaunchContext<'_>,
    source: &GameSource,
    change: &LaunchChange,
    records: &Records,
) -> Result<(ApplyReport, Vec<(Slot, RecordChange)>), LaunchError> {
    let game = launcher_of(source)?;
    ensure_launcher_closed(ctx, game.launcher)?;
    let (outcome, record) = match change {
        LaunchChange::AddMakoWrapper { launcher_path } => match game.launcher {
            LauncherKind::Heroic => {
                let added = heroic_write::add_wrapper(game, launcher_path, "")?;
                if added.already_present {
                    (ApplyOutcome::AlreadyPresent, RecordChange::Keep)
                } else {
                    let stored = StoredRecord::heroic_wrapper(&added)?;
                    (ApplyOutcome::Added, RecordChange::Set(stored))
                }
            }
            LauncherKind::Lutris => {
                let added = lutris_write::add_wrapper(game, launcher_path, "")?;
                if added.already_present {
                    (ApplyOutcome::AlreadyPresent, RecordChange::Keep)
                } else {
                    let stored = StoredRecord::lutris_wrapper(&added)?;
                    (ApplyOutcome::Added, RecordChange::Set(stored))
                }
            }
        },
        LaunchChange::RemoveMakoWrapper => {
            let outcome = remove_wrapper(game, records.wrapper.as_ref())?;
            let record = if records.wrapper.is_some() {
                RecordChange::Clear
            } else {
                RecordChange::Keep
            };
            (outcome, record)
        }
        LaunchChange::AddDllOverride { dll } => {
            let base = dlloverride::base(dll);
            let mut record = RecordChange::Keep;
            if let Some(old) = decode::<EnvRecord>(records.dll.as_ref(), &RecordKind::LauncherEnv)
                && old.dll != base
            {
                // Switching to another proxy name: the old entry goes first.
                remove_dll(game, &old)?;
                record = RecordChange::Clear;
            }
            match add_dll(game, dll)? {
                None => (ApplyOutcome::AlreadyPresent, record),
                Some(added) => (
                    ApplyOutcome::Added,
                    RecordChange::Set(StoredRecord::launcher_env(&added)?),
                ),
            }
        }
        LaunchChange::RemoveDllOverride { dll } => {
            let base = dlloverride::base(dll);
            let recorded = decode::<EnvRecord>(records.dll.as_ref(), &RecordKind::LauncherEnv)
                .filter(|record| record.dll == base);
            if let Some(record) = recorded {
                let outcome = remove_dll(game, &record)?;
                (outcome_of(outcome), RecordChange::Clear)
            } else {
                // No record: only an entry that is exactly `name=n,b` is ours to take out.
                let env = launcher_env(game);
                let exact = dll_var(&env).and_then(|(key, value)| {
                    let overrides = dlloverride::current_overrides(&format!(
                        "WINEDLLOVERRIDES=\"{value}\" %command%"
                    ));
                    (overrides.get(&base).map(String::as_str) == Some("n,b")).then(|| key.clone())
                });
                match exact {
                    Some(key) => {
                        let pattern = EnvRecord {
                            key,
                            dll: base,
                            created_var: true,
                            created_container: false,
                            text: String::new(),
                            before: None,
                            after: "\u{0}".to_owned(),
                        };
                        (outcome_of(remove_dll(game, &pattern)?), RecordChange::Keep)
                    }
                    None => (ApplyOutcome::NotPresent, RecordChange::Keep),
                }
            }
        }
    };
    let report = ApplyReport {
        target: source.id.clone(),
        launch: source.launch,
        outcome,
        route: (outcome != ApplyOutcome::AlreadyPresent && outcome != ApplyOutcome::NotPresent)
            .then_some(ApplyRoute::LauncherFile),
        options: None,
    };
    Ok((report, vec![(change.slot(), record)]))
}

// ---------------------------------------------------------------------------------------------
// Public functions
// ---------------------------------------------------------------------------------------------

/// Applies one change to the launch settings of the game's write target and keeps or clears the
/// record in `state` (the caller saves the state). Nothing is changed when an error is returned.
pub fn apply(
    ctx: &LaunchContext<'_>,
    state: &mut AppState,
    game: &Game,
    change: LaunchChange,
) -> Result<ApplyReport, LaunchError> {
    let source = game.write_target().ok_or(LaunchError::NoWriteTarget)?;
    apply_to_source(ctx, state, game, source, change)
}

/// [`apply`] on a given source of the game instead of the write target (used when moving
/// fragments between sources).
pub fn apply_to_source(
    ctx: &LaunchContext<'_>,
    state: &mut AppState,
    game: &Game,
    source: &GameSource,
    change: LaunchChange,
) -> Result<ApplyReport, LaunchError> {
    let records = records_of(state, game, source);
    let (report, record_changes, key_added) = match source.launch {
        LaunchKind::SteamLaunchOptions | LaunchKind::ShortcutLaunchOptions => {
            let applied = apply_steam(ctx, source, &change, &records)?;
            (applied.report, applied.changes, applied.key_added)
        }
        LaunchKind::HeroicConfig | LaunchKind::LutrisConfig => {
            let (report, changes) = apply_launcher(ctx, source, &change, &records)?;
            (report, changes, None)
        }
    };
    store_records(state, game, source, record_changes, key_added);
    Ok(report)
}

/// The record changes after an exact options string was written: the records of fragments that
/// are still in `options` are re-based on it (kept in the order the fragments are normally added,
/// the wrapper first), the records of fragments that are gone are dropped.
fn rebase_for_raw(
    records: &Records,
    options: &str,
) -> Result<Vec<(Slot, RecordChange)>, LaunchError> {
    let wrapper: Option<SteamWrapperRecord> =
        decode(records.wrapper.as_ref(), &RecordKind::SteamWrapper);
    let dll: Option<OverrideRecord> = decode(records.dll.as_ref(), &RecordKind::SteamOverride);
    let mut changes = Vec::new();
    let pattern = |record: &OverrideRecord| OverrideRecord {
        before: String::new(),
        after: "\u{0}".to_owned(),
        ..record.clone()
    };
    let dll_present = dll.as_ref().is_some_and(|record| {
        dlloverride::current_overrides(options)
            .get(&record.dll)
            .is_some_and(|mode| mode == "n,b")
    });
    let wrapper_present = wrapper.is_some() && mako_launch::has_mako(options);
    let without_dll = match (&dll, dll_present) {
        (Some(record), true) => {
            tidy_empty_assignment(&dlloverride::remove(options, &pattern(record)))
        }
        _ => options.to_owned(),
    };
    if let Some(record) = wrapper.filter(|_| wrapper_present) {
        let rebased = SteamWrapperRecord {
            before: mako_launch::remove_mako(&without_dll),
            after: without_dll.clone(),
            ..record
        };
        changes.push((Slot::Wrapper, RecordChange::Set(rebased.stored()?)));
    } else if records.wrapper.is_some() {
        changes.push((Slot::Wrapper, RecordChange::Clear));
    }
    if let Some(record) = dll.filter(|_| dll_present) {
        let rebased = OverrideRecord {
            before: without_dll,
            after: options.to_owned(),
            ..record
        };
        changes.push((
            Slot::Dll,
            RecordChange::Set(StoredRecord::steam_override(&rebased)?),
        ));
    } else if records.dll.is_some() {
        changes.push((Slot::Dll, RecordChange::Clear));
    }
    Ok(changes)
}

/// Writes `options` exactly as the launch options of a Steam app or Steam shortcut, by the
/// routes and with the refusals of [`apply`] (live through the client while Steam runs and the
/// client can be reached, the file while Steam is closed, [`LaunchError::SteamMustClose`]
/// otherwise). Heroic and Lutris games have no options string: [`LaunchError::NoOptionsString`].
///
/// The stored records of this tool's two fragments for the target are re-based on the new text
/// when the fragment is still in it and dropped when it is not, so a later removal still works.
/// The report's outcome is [`ApplyOutcome::Added`] when the text changed and
/// [`ApplyOutcome::AlreadyPresent`] when the options already were exactly this.
pub fn set_raw(
    ctx: &LaunchContext<'_>,
    state: &mut AppState,
    game: &Game,
    options: &str,
) -> Result<ApplyReport, LaunchError> {
    let source = game.write_target().ok_or(LaunchError::NoWriteTarget)?;
    if !matches!(
        source.launch,
        LaunchKind::SteamLaunchOptions | LaunchKind::ShortcutLaunchOptions
    ) {
        return Err(LaunchError::NoOptionsString);
    }
    let records = records_of(state, game, source);
    let target = SteamTarget::of(source)?;
    let running = steam_running(ctx.env);
    let current = read_steam_options(ctx, &target, running)?;
    let changes = rebase_for_raw(&records, options)?;
    let route = if options != current {
        let mode = steam_mode(ctx, &target, running)?;
        Some(write_steam_options_keyed(
            ctx,
            &target,
            mode,
            options,
            records.key_added,
        )?)
    } else {
        None
    };
    store_records(state, game, source, changes, None);
    Ok(ApplyReport {
        target: source.id.clone(),
        launch: source.launch,
        outcome: if route.is_some() {
            ApplyOutcome::Added
        } else {
            ApplyOutcome::AlreadyPresent
        },
        route,
        options: Some(options.to_owned()),
    })
}

/// Checks that [`apply`] could write to the game's write target right now, without changing
/// anything: [`LaunchError::SteamMustClose`] for a running Steam without a reachable client and [`LaunchError::LauncherMustClose`] for a running launcher.
/// Callers use it to refuse before they change anything else.
pub fn check_writable(ctx: &LaunchContext<'_>, game: &Game) -> Result<(), LaunchError> {
    let source = game.write_target().ok_or(LaunchError::NoWriteTarget)?;
    check_source_writable(ctx, source)
}

/// [`check_writable`] for one source.
pub fn check_source_writable(
    ctx: &LaunchContext<'_>,
    source: &GameSource,
) -> Result<(), LaunchError> {
    match source.launch {
        LaunchKind::SteamLaunchOptions | LaunchKind::ShortcutLaunchOptions => {
            let target = SteamTarget::of(source)?;
            steam_mode(ctx, &target, steam_running(ctx.env)).map(|_| ())
        }
        LaunchKind::HeroicConfig | LaunchKind::LutrisConfig => {
            ensure_launcher_closed(ctx, launcher_of(source)?.launcher)
        }
    }
}

fn dll_overrides_of(
    options: Option<&str>,
    env: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    match options {
        Some(options) => dlloverride::current_overrides(options),
        None => dll_var(env)
            .map(|(_, value)| {
                dlloverride::current_overrides(&format!("WINEDLLOVERRIDES=\"{value}\" %command%"))
            })
            .unwrap_or_default(),
    }
}

/// The launch settings of one source as they are now: through the running Steam client when it
/// can tell (apps), else from the files.
pub fn current_of(ctx: &LaunchContext<'_>, game: &Game, source: &GameSource) -> LaunchView {
    let snapshot = LaunchReader::new(ctx.env, std::slice::from_ref(game)).snapshot(source);
    let mut options = snapshot.options.clone();
    if steam_running(ctx.env)
        && ctx.actions.cef_available()
        && let Ok(target) = SteamTarget::of(source)
        && let Some(live) = live_options(ctx, &target)
    {
        options = Some(live);
    }
    let has_mako_wrapper = match &options {
        Some(options) => mako_launch::has_mako(options),
        None => snapshot.mako_wrapper,
    };
    LaunchView {
        has_mako_wrapper,
        dll_overrides: dll_overrides_of(options.as_deref(), &snapshot.env),
        command_fix: options.as_deref().and_then(single_command),
        raw: options,
    }
}

const COMMAND: &str = "%command%";

/// The words of `text` as byte ranges; quotes (`"`, `'`) keep spaces inside a word.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    let mut quote = None;
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => {
                quote = Some(c);
                start.get_or_insert(i);
            }
            (None, c) if c.is_whitespace() => {
                if let Some(s) = start.take() {
                    out.push((s, i));
                }
            }
            (None, _) => {
                start.get_or_insert(i);
            }
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

/// Steam options that name `%command%` more than once, rewritten with exactly one; `None` when
/// they hold at most one.
///
/// Steam replaces every `%command%` with the game's command, so `A %command% B %command% C`
/// starts the game twice over (the second copy as arguments of the first). The words between
/// the first and the last `%command%` belong in front of the game when they are wrappers or
/// variables (`~/.local/bin/mako-launch`, `FOO=1`, `--`) and after it when they are game
/// arguments (starting with `-`). Everything before the first and after the last stays as it
/// is: `WINEDLLOVERRIDES="x=n,b" %command% ~/.local/bin/mako-launch %command%` becomes
/// `WINEDLLOVERRIDES="x=n,b" ~/.local/bin/mako-launch %command%`.
pub fn single_command(options: &str) -> Option<String> {
    let all = words(options);
    let commands: Vec<usize> = all
        .iter()
        .enumerate()
        .filter(|(_, (s, e))| &options[*s..*e] == COMMAND)
        .map(|(i, _)| i)
        .collect();
    let (&first, &last) = (commands.first()?, commands.last()?);
    if first == last {
        return None;
    }
    let mut front = Vec::new();
    let mut args = Vec::new();
    for &(s, e) in &all[first + 1..last] {
        let word = &options[s..e];
        if word == COMMAND {
            continue;
        }
        if word.starts_with('-') && word != "--" {
            args.push(word);
        } else {
            front.push(word);
        }
    }
    let before = options[..all[first].0].trim();
    let after = options[all[last].1..].trim();
    let parts: Vec<&str> = std::iter::once(before)
        .chain(front)
        .chain(std::iter::once(COMMAND))
        .chain(args)
        .chain(std::iter::once(after))
        .filter(|p| !p.is_empty())
        .collect();
    Some(parts.join(" "))
}

/// Rewrites the write target's Steam options with one `%command%` ([`single_command`]) through
/// [`set_raw`]. Options that already hold at most one are left alone
/// ([`ApplyOutcome::AlreadyPresent`]).
pub fn fix_command(
    ctx: &LaunchContext<'_>,
    state: &mut AppState,
    game: &Game,
) -> Result<ApplyReport, LaunchError> {
    let view = current(ctx, game)?;
    let raw = view.raw.ok_or(LaunchError::NoOptionsString)?;
    let options = view.command_fix.unwrap_or(raw);
    set_raw(ctx, state, game, &options)
}

/// The launch settings of the game's write target as they are now.
pub fn current(ctx: &LaunchContext<'_>, game: &Game) -> Result<LaunchView, LaunchError> {
    let source = game.write_target().ok_or(LaunchError::NoWriteTarget)?;
    Ok(current_of(ctx, game, source))
}

/// Asks Steam to close and waits for it (up to 90 seconds). `Ok(true)` when it has exited (or
/// was not running).
pub fn shutdown_steam(ctx: &LaunchContext<'_>) -> Result<bool, LaunchError> {
    if !steam_running(ctx.env) {
        return Ok(true);
    }
    Ok(ctx.actions.shutdown_steam()?)
}

/// Starts the Steam client in the background.
pub fn start_steam(ctx: &LaunchContext<'_>) -> Result<(), LaunchError> {
    Ok(ctx.actions.start_steam()?)
}

/// The "close Steam and retry" flow, composed explicitly: closes Steam when it runs
/// ([`LaunchError::SteamDidNotClose`] when it does not exit), applies the change, and starts
/// Steam again when this call closed it (also when the change failed). The UI calls this only
/// after the user agreed to close Steam.
pub fn close_steam_and_retry(
    ctx: &LaunchContext<'_>,
    state: &mut AppState,
    game: &Game,
    change: LaunchChange,
) -> Result<ApplyReport, LaunchError> {
    let was_running = steam_running(ctx.env);
    if was_running && !shutdown_steam(ctx)? {
        return Err(LaunchError::SteamDidNotClose);
    }
    let result = apply(ctx, state, game, change);
    if was_running && let Err(error) = start_steam(ctx) {
        log::warn!("Steam could not be started again: {error}");
        if result.is_ok() {
            return Err(error);
        }
    }
    result
}

/// Moves this tool's fragments from the write target `old` to `new` (both sources of `game`)
/// when the write target of a game changes: the fragments recorded for `old` (and the MAKO
/// wrapper of a game this tool manages) are removed from `old` using their records and applied
/// to `new`. Both targets are checked for writability first; the fragments are added to `new`
/// before they are taken out of `old`, so a failure never loses a fragment.
pub fn migrate_target(
    ctx: &LaunchContext<'_>,
    state: &mut AppState,
    game: &Game,
    old: &GameId,
    new: &GameId,
) -> Result<TargetMigration, LaunchError> {
    let old_source = game
        .source(old)
        .ok_or_else(|| LaunchError::UnknownTarget(old.clone()))?;
    let new_source = game
        .source(new)
        .ok_or_else(|| LaunchError::UnknownTarget(new.clone()))?;
    let mut migration = TargetMigration::default();
    if old == new {
        return Ok(migration);
    }
    let records = records_of(state, game, old_source);
    let managed = state.record_for(game).is_some_and(|r| r.mako.is_some());
    let moves_wrapper = records.wrapper.is_some()
        || (managed && current_of(ctx, game, old_source).has_mako_wrapper);
    let dll = [
        decode::<OverrideRecord>(records.dll.as_ref(), &RecordKind::SteamOverride).map(|r| r.dll),
        decode::<EnvRecord>(records.dll.as_ref(), &RecordKind::LauncherEnv).map(|r| r.dll),
    ]
    .into_iter()
    .flatten()
    .next();
    if !moves_wrapper && dll.is_none() {
        return Ok(migration);
    }
    check_source_writable(ctx, old_source)?;
    check_source_writable(ctx, new_source)?;
    let launcher = if moves_wrapper {
        let path_dirs = path_dirs(ctx.env);
        Some(
            mako_launch::find_mako_launch(&ctx.env.home, &path_dirs)
                .ok_or(LaunchError::MakoLauncherMissing)?,
        )
    } else {
        None
    };
    if let Some(launcher_path) = launcher {
        apply_to_source(
            ctx,
            state,
            game,
            new_source,
            LaunchChange::AddMakoWrapper { launcher_path },
        )?;
    }
    if let Some(dll) = &dll {
        apply_to_source(
            ctx,
            state,
            game,
            new_source,
            LaunchChange::AddDllOverride { dll: dll.clone() },
        )?;
    }
    if moves_wrapper {
        apply_to_source(
            ctx,
            state,
            game,
            old_source,
            LaunchChange::RemoveMakoWrapper,
        )?;
        migration.mako_wrapper = true;
    }
    if let Some(dll) = dll {
        apply_to_source(
            ctx,
            state,
            game,
            old_source,
            LaunchChange::RemoveDllOverride { dll: dll.clone() },
        )?;
        migration.dll_overrides.push(dll);
    }
    Ok(migration)
}

/// The directories of the host's `PATH`.
pub(crate) fn path_dirs(env: &ServiceEnv) -> Vec<PathBuf> {
    env.host
        .vars
        .get("PATH")
        .map(|path| {
            path.split(':')
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Service
// ---------------------------------------------------------------------------------------------

impl Service {
    /// Replaces the machine actions (Steam client, program starts); tests inject fakes.
    pub fn set_actions(&mut self, actions: Arc<dyn SystemActions>) {
        self.actions = actions;
    }

    /// The machine actions in use.
    pub fn actions(&self) -> &Arc<dyn SystemActions> {
        &self.actions
    }

    /// The launch options of Steam apps this tool set live, for the cards: only while Steam
    /// runs (afterwards `localconfig.vdf` holds them).
    pub(crate) fn live_launch_options(&self) -> BTreeMap<u32, String> {
        if steam_running(&self.env) {
            self.actions.recent_launch_options()
        } else {
            BTreeMap::new()
        }
    }

    /// Runs `f` with a [`LaunchContext`] and the state for changing (the caller saves).
    pub(crate) fn with_launch<R>(
        &mut self,
        f: impl FnOnce(&LaunchContext<'_>, &mut AppState) -> R,
    ) -> R {
        let ctx = LaunchContext::new(&self.env, self.actions.as_ref());
        f(&ctx, &mut self.state)
    }

    fn launch_game_of(&self, id: &GameId) -> Result<Game, LaunchError> {
        self.game(id)
            .cloned()
            .ok_or_else(|| LaunchError::UnknownGame(id.clone()))
    }

    /// [`apply`] on a game of the last scan; saves the state. See the
    /// [module documentation](self) for the routes and the records.
    pub fn apply_launch(
        &mut self,
        id: &GameId,
        change: LaunchChange,
    ) -> Result<ApplyReport, LaunchError> {
        let game = self.launch_game_of(id)?;
        let report = self.with_launch(|ctx, state| apply(ctx, state, &game, change))?;
        self.save()?;
        Ok(report)
    }

    /// [`set_raw`] on a game of the last scan; saves the state. Writes an exact options string
    /// for a Steam app or shortcut target.
    pub fn set_launch_options_raw(
        &mut self,
        id: &GameId,
        options: &str,
    ) -> Result<ApplyReport, LaunchError> {
        let game = self.launch_game_of(id)?;
        let report = self.with_launch(|ctx, state| set_raw(ctx, state, &game, options))?;
        self.save()?;
        Ok(report)
    }

    /// [`fix_command`] on a game of the last scan; saves the state.
    pub fn fix_launch_command(&mut self, id: &GameId) -> Result<ApplyReport, LaunchError> {
        let game = self.launch_game_of(id)?;
        let report = self.with_launch(|ctx, state| fix_command(ctx, state, &game))?;
        self.save()?;
        Ok(report)
    }

    /// [`current`] for a game of the last scan.
    pub fn launch_view(&self, id: &GameId) -> Result<LaunchView, LaunchError> {
        let game = self.launch_game_of(id)?;
        current(&LaunchContext::new(&self.env, self.actions.as_ref()), &game)
    }

    /// [`check_writable`] for a game of the last scan.
    pub fn check_launch_writable(&self, id: &GameId) -> Result<(), LaunchError> {
        let game = self.launch_game_of(id)?;
        check_writable(&LaunchContext::new(&self.env, self.actions.as_ref()), &game)
    }

    /// [`shutdown_steam`]: closes Steam and waits for it.
    pub fn shutdown_steam(&self) -> Result<bool, LaunchError> {
        if !self.steam_close_allowed {
            return Err(LaunchError::SteamCloseUnsupported);
        }
        shutdown_steam(&LaunchContext::new(&self.env, self.actions.as_ref()))
    }

    /// [`start_steam`].
    pub fn start_steam(&self) -> Result<(), LaunchError> {
        start_steam(&LaunchContext::new(&self.env, self.actions.as_ref()))
    }

    /// [`close_steam_and_retry`] for a game of the last scan; saves the state.
    pub fn close_steam_and_retry(
        &mut self,
        id: &GameId,
        change: LaunchChange,
    ) -> Result<ApplyReport, LaunchError> {
        if !self.steam_close_allowed {
            return Err(LaunchError::SteamCloseUnsupported);
        }
        let game = self.launch_game_of(id)?;
        let result =
            self.with_launch(|ctx, state| close_steam_and_retry(ctx, state, &game, change));
        if result.is_ok() {
            self.save()?;
        }
        result
    }

    /// [`migrate_target`] after the write target of a game changed: `old` is the target the
    /// fragments are on now, the game's current write target (after the rescan) is where they go.
    /// Saves the state.
    pub fn migrate_write_target(
        &mut self,
        id: &GameId,
        old: &GameId,
    ) -> Result<TargetMigration, LaunchError> {
        let game = self.launch_game_of(id)?;
        let new = game
            .write_target()
            .map(|s| s.id.clone())
            .ok_or(LaunchError::NoWriteTarget)?;
        let migration =
            self.with_launch(|ctx, state| migrate_target(ctx, state, &game, old, &new))?;
        self.save()?;
        Ok(migration)
    }
}

// ---------------------------------------------------------------------------------------------
// Launcher status (the top bar)
// ---------------------------------------------------------------------------------------------

/// How launch settings of a launcher's games would be written right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum WriteMode {
    /// Through the running Steam client (no restart needed).
    Live,
    /// By editing the launcher's files (it is not running).
    File,
    /// The launcher is running and cannot be written through: it must be closed first.
    MustClose,
    /// The launcher is not installed.
    NotApplicable,
}

/// One launcher in the top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LauncherStatusDto {
    /// The launcher.
    pub launcher: LauncherGroup,
    /// Its data folder exists.
    pub found: bool,
    /// It is the Flatpak build.
    pub flatpak: bool,
    /// It is running now.
    pub running: bool,
    /// How launch settings are written right now.
    pub write_mode: WriteMode,
    /// Games of the last scan with an entry of it.
    pub games: u32,
}

/// The write mode of a launcher from what is known about it.
fn write_mode_of(
    group: LauncherGroup,
    found: bool,
    running: bool,
    steam_client_reachable: bool,
) -> WriteMode {
    if !found {
        return WriteMode::NotApplicable;
    }
    match (group, running) {
        (_, false) => WriteMode::File,
        (LauncherGroup::Steam, true) if steam_client_reachable => WriteMode::Live,
        (_, true) => WriteMode::MustClose,
    }
}

impl Service {
    /// Per launcher (Steam, Heroic, Lutris): found, Flatpak, running now, how launch settings
    /// would be written now, and the number of games of the last scan. Process checks use the
    /// environment's `/proc`; the Steam client's reachability comes from the injected
    /// [`SystemActions`].
    pub fn launchers_status(&self) -> Vec<LauncherStatusDto> {
        let env = &self.env;
        let processes = env.processes();
        let steam = env.steam();
        let heroic_roots = fgsa_launchers::heroic::config_roots(&env.home);
        let lutris_roots = fgsa_launchers::lutris::locations(&env.home);
        let steam_running = procscan::steam_running(&env.host, &env.proc_root);
        let steam_flatpak = steam.as_ref().is_some_and(|s| {
            s.root()
                .to_string_lossy()
                .contains("com.valvesoftware.Steam")
        });
        let reachable = steam_running && self.actions.cef_available();

        let count = |kinds: &[SourceKind]| -> u32 {
            let games = self.scan.as_ref().map_or(&[][..], |s| s.games.as_slice());
            let n = games
                .iter()
                .filter(|g| g.sources.iter().any(|s| kinds.contains(&s.kind)))
                .count();
            u32::try_from(n).unwrap_or(u32::MAX)
        };
        let heroic_running = heroic_write::launcher_running(LauncherKind::Heroic, &processes);
        let lutris_running = heroic_write::launcher_running(LauncherKind::Lutris, &processes);
        let rows = [
            (
                LauncherGroup::Steam,
                steam.is_some(),
                steam_flatpak,
                steam_running,
                count(&[SourceKind::Steam, SourceKind::Shortcut]),
            ),
            (
                LauncherGroup::Heroic,
                !heroic_roots.is_empty(),
                heroic_roots.iter().any(|r| r.flatpak),
                heroic_running,
                count(&[SourceKind::Heroic]),
            ),
            (
                LauncherGroup::Lutris,
                !lutris_roots.is_empty(),
                lutris_roots.iter().any(|r| r.flatpak),
                lutris_running,
                count(&[SourceKind::Lutris]),
            ),
        ];
        rows.into_iter()
            .map(
                |(launcher, found, flatpak, running, games)| LauncherStatusDto {
                    launcher,
                    found,
                    flatpak,
                    running,
                    write_mode: write_mode_of(launcher, found, running, reachable),
                    games,
                },
            )
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Game details
// ---------------------------------------------------------------------------------------------

/// One source of a game with its own launch settings, for the details view.
#[derive(Debug, Clone)]
pub struct SourceDetails {
    /// The source's id.
    pub id: GameId,
    /// What the launcher badge shows.
    pub badge: crate::dto::BadgeKind,
    /// The source's folder (install folder; a shortcut's start folder).
    pub folder: Option<PathBuf>,
    /// Launch settings are written here.
    pub write_target: bool,
    /// Found in a Flatpak launcher.
    pub flatpak: bool,
    /// The launch settings of this source as they are now.
    pub launch: LaunchView,
}

/// The MAKO profile of a managed game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MakoDetails {
    /// The profile's name in `conf.toml`.
    pub profile: Option<String>,
    /// The executables the profile was made for.
    pub executables: Vec<PathBuf>,
}

/// Where a game lives and how each of its sources is launched.
#[derive(Debug, Clone)]
pub struct GameDetails {
    /// The game.
    pub id: GameId,
    /// The folder of the main executable.
    pub exe_dir: Option<PathBuf>,
    /// The main executable.
    pub exe: Option<PathBuf>,
    /// The Wine prefix (the folder that holds `drive_c`), when known and present.
    pub wine_prefix: Option<PathBuf>,
    /// Every source, the primary first.
    pub sources: Vec<SourceDetails>,
    /// The MAKO profile when this tool manages the game.
    pub mako: Option<MakoDetails>,
}

fn source_folder(source: &GameSource) -> Option<PathBuf> {
    let non_empty = |path: &Path| (!path.as_os_str().is_empty()).then(|| path.to_path_buf());
    match &source.detail {
        crate::games::SourceDetail::Steam { game } => non_empty(&game.install_dir),
        crate::games::SourceDetail::Shortcut { shortcut, .. } => {
            let start = shortcut.start_dir.trim_matches('"');
            non_empty(Path::new(start)).or_else(|| {
                let exe = shortcut.exe.trim_matches('"');
                Path::new(exe).parent().and_then(non_empty)
            })
        }
        crate::games::SourceDetail::Launcher { game } => non_empty(&game.install_dir),
    }
}

impl Service {
    /// The folders, prefix, per-source launch settings and MAKO profile of a game of the last
    /// scan.
    pub fn game_details(&self, id: &GameId) -> Result<GameDetails, LaunchError> {
        let game = self.launch_game_of(id)?;
        let ctx = LaunchContext::new(&self.env, self.actions.as_ref());
        let steam = self.env.steam();
        let prefix = game
            .write_target()
            .and_then(|s| crate::games::prefix_of(s, steam.as_ref()))
            .or_else(|| {
                game.sources
                    .iter()
                    .find_map(|s| crate::games::prefix_of(s, steam.as_ref()))
            })
            .filter(|dir| dir.join("drive_c").is_dir());
        let sources = game
            .sources
            .iter()
            .map(|source| SourceDetails {
                id: source.id.clone(),
                badge: crate::dto::BadgeKind::of(source),
                folder: source_folder(source),
                write_target: source.write_target,
                flatpak: source.flatpak,
                launch: current_of(&ctx, &game, source),
            })
            .collect();
        let mako = self
            .state
            .record_for(&game)
            .and_then(|record| record.mako.as_ref())
            .map(|managed| MakoDetails {
                profile: managed.profile.clone(),
                executables: managed.executables.clone(),
            });
        let layout = game.layout.as_ref();
        Ok(GameDetails {
            id: game.id.clone(),
            exe_dir: layout.and_then(|l| l.exe_dir.clone()),
            exe: layout.and_then(|l| l.exe.clone()),
            wine_prefix: prefix,
            sources,
            mako,
        })
    }
}
