//! The method table: the one place that names every RPC method.
//!
//! An entry gives the method name (`area.verb`), what kind of call it is, what it does to the
//! UI (its [`Effect`]), the parameter and result types and the handler. The dispatcher
//! ([`Backend::call`](crate::Backend::call)), the stdio transport, the smoke tests and the
//! TypeScript generator all read this table, so a method cannot exist in one and not in another.
//!
//! Kinds
//!
//! * `read`: does not change the application; runs under the service lock only.
//! * `write`: changes state or files; takes the write gate first, so a second mutating call
//!   while one runs gets a `busy` error instead of queueing.
//! * `long`: a `write` that also runs on a worker thread, needs a client `task_id`, and reports
//!   `progress` events and `task_finished`.
//! * `poll`: a `read` that answers from its last result (marked `stale`) instead of waiting
//!   when a long write holds the service.
//!
//! # Locking
//!
//! The service is one value behind a mutex. Every `Service` operation that changes anything
//! takes `&mut self`, and the service has no way to do its slow part (downloads, installer runs,
//! waiting for Steam to close, the scan) outside that borrow, so a `long` method holds the
//! service lock for its whole duration; other calls wait for it, except `runtime.poll`, which
//! answers from its cache. The progress callbacks of the service run inside the lock; the events
//! they produce are delivered to the sinks at once, without taking any lock of this crate.

use std::collections::BTreeSet;

use fgsa_mako::update::UpdateProgress;
use fgsa_scaler::hxsetup::Stage;
use fgsa_service::Service;
use fgsa_service::dto::SettingsUpdate;
use fgsa_service::games::{self as service_games, GameId, ScanStage};
use fgsa_service::mako_extra::FlatpakProgress;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use ts_rs::{Config, TS};

use crate::errors::RpcError;
use crate::events::{Event, EventHub, EventSink};
use crate::keys;
use crate::types::*;

// ---------------------------------------------------------------------------------------------
// Table machinery
// ---------------------------------------------------------------------------------------------

/// What a successful mutating call tells the UI to refetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing beyond the call's own result.
    None,
    /// The game named by the `id` parameter changed (`game_changed`).
    Game,
    /// The list was rebuilt (`games_rescanned`).
    Rescan,
}

/// A TypeScript type of the table and the generated files it needs imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TsRef {
    /// The type expression (`GameDto`, `Array<GameDto>`, `null`, ...).
    pub name: String,
    /// Names of types in `packages/ui/src/generated/` that the expression uses.
    pub imports: BTreeSet<String>,
}

pub fn identifiers(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut current = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            current.push(ch);
        } else if !current.is_empty() {
            if current.starts_with(|c: char| c.is_ascii_uppercase()) {
                found.insert(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    found
}

/// TypeScript built-ins that can appear in a type expression and are not generated files.
const TS_BUILTINS: &[&str] = &[
    "Array", "Record", "Partial", "Readonly", "Promise", "Map", "Set",
];

/// The TypeScript name of `T` and the generated types it refers to. (Every capitalised name in
/// the expression other than a built-in is a type `ts-rs` exports to `packages/ui/src/generated/`;
/// `TS::dependencies` is not used because it leaves out the elements of `Vec` and `Option`.)
pub fn ts_of<T: TS + 'static + ?Sized>() -> TsRef {
    let name = T::name(&Config::default());
    let imports = identifiers(&name)
        .into_iter()
        .filter(|ident| !TS_BUILTINS.contains(&ident.as_str()))
        .collect();
    TsRef { name, imports }
}

/// What a handler gets: the service (locked by the dispatcher) and the way to report.
pub struct CallCtx<'a> {
    /// The service. Only mutating methods may change it.
    pub service: &'a mut Service,
    /// Progress and change reports of this call.
    pub report: Reporter<'a>,
}

/// Reports progress and changes of one call to the event sinks.
pub struct Reporter<'a> {
    task_id: Option<&'a str>,
    hub: &'a EventHub,
}

impl<'a> Reporter<'a> {
    /// A reporter for a call; `task_id` is set for long-running methods.
    pub fn new(task_id: Option<&'a str>, hub: &'a EventHub) -> Self {
        Self { task_id, hub }
    }

    /// A progress event of the call's task (nothing for a call without task id).
    pub fn progress(&self, stage: &str, done: u64, total: u64, text_key: &str, item: Option<&str>) {
        if let Some(task_id) = self.task_id {
            self.hub.emit(Event::Progress {
                task_id: task_id.to_owned(),
                stage: stage.to_owned(),
                done,
                total,
                text_key: text_key.to_owned(),
                item: item.map(str::to_owned),
            });
        }
    }

    /// `game_changed` for a game.
    pub fn game_changed(&self, id: &GameId) {
        self.hub.emit(Event::GameChanged { id: id.clone() });
    }
}

/// One entry of the table.
pub struct MethodSpec {
    /// `area.verb`.
    pub name: &'static str,
    /// One line: what it does.
    pub doc: &'static str,
    /// Changes the application (takes the write gate).
    pub mutates: bool,
    /// Runs as a task: needs a `task_id`, reports progress, ends with `task_finished`.
    pub long_running: bool,
    /// Answers from its last result when a long write holds the service.
    pub stale_ok: bool,
    /// What the UI should refetch after a success.
    pub effect: Effect,
    /// The parameter type for TypeScript.
    pub params_ts: fn() -> TsRef,
    /// The result type for TypeScript.
    pub result_ts: fn() -> TsRef,
    /// The task id of a long-running call's parameters.
    pub task_id: fn(&Value) -> Option<String>,
    /// The handler.
    pub call: fn(&mut CallCtx<'_>, Value) -> Result<Value, RpcError>,
}

/// Reads a parameter object. `null` and a missing `params` count as `{}`.
pub fn parse_params<P: DeserializeOwned>(raw: Value) -> Result<P, RpcError> {
    let raw = match raw {
        Value::Null => Value::Object(Map::new()),
        // Positional parameters are not part of the protocol (serde would take an array for a
        // struct, mapping it by field order).
        Value::Object(_) => raw,
        _ => {
            return Err(RpcError::invalid_params(
                None,
                "params must be an object (or absent)",
            ));
        }
    };
    serde_json::from_value(raw).map_err(|error| {
        let text = error.to_string();
        let field = ["missing field `", "unknown field `", "invalid type"]
            .iter()
            .take(2)
            .find_map(|marker| {
                let rest = text.split_once(marker)?.1;
                Some(rest.split('`').next()?.to_owned())
            });
        RpcError::invalid_params(field.as_deref(), text)
    })
}

fn encode<T: Serialize>(value: T) -> Result<Value, RpcError> {
    serde_json::to_value(value)
        .map_err(|error| RpcError::internal(format!("cannot serialise the result: {error}")))
}

fn json<T: Serialize>(value: &T) -> Result<Value, RpcError> {
    encode(value)
}

macro_rules! mutates {
    (read) => {
        false
    };
    (poll) => {
        false
    };
    (write) => {
        true
    };
    (long) => {
        true
    };
}

macro_rules! is_long {
    (long) => {
        true
    };
    ($other:ident) => {
        false
    };
}

macro_rules! is_stale_ok {
    (poll) => {
        true
    };
    ($other:ident) => {
        false
    };
}

macro_rules! task_id_of {
    (long, $P:ty) => {
        |raw: &Value| {
            parse_params::<$P>(raw.clone())
                .ok()
                .map(|params| TaskParams::task_id(&params).to_owned())
        }
    };
    ($other:ident, $P:ty) => {
        |_: &Value| None
    };
}

macro_rules! table {
    ($(
        $name:literal, $kind:ident, $effect:ident, $doc:literal,
        |$svc:ident, $rep:ident, $p:ident : $P:ty| -> $R:ty $body:block
    )*) => {
        static TABLE: &[MethodSpec] = &[$(
            MethodSpec {
                name: $name,
                doc: $doc,
                mutates: mutates!($kind),
                long_running: is_long!($kind),
                stale_ok: is_stale_ok!($kind),
                effect: Effect::$effect,
                params_ts: ts_of::<$P>,
                result_ts: ts_of::<$R>,
                task_id: task_id_of!($kind, $P),
                call: |ctx: &mut CallCtx<'_>, raw: Value| -> Result<Value, RpcError> {
                    let $p: $P = parse_params(raw)?;
                    let $svc: &mut Service = &mut *ctx.service;
                    let $rep: &Reporter<'_> = &ctx.report;
                    // The closure gives `$body` its own `?` and `Ok` of the result type.
                    #[allow(clippy::redundant_closure_call)]
                    let out: Result<$R, RpcError> =
                        (|| -> Result<$R, RpcError> { $body })();
                    encode(out?)
                },
            },
        )*];
    };
}

/// The whole method table, in the order it is documented.
pub fn table() -> &'static [MethodSpec] {
    TABLE
}

/// The entry of a method.
pub fn lookup(name: &str) -> Option<&'static MethodSpec> {
    TABLE.iter().find(|spec| spec.name == name)
}

fn game_or_404(svc: &Service, id: &GameId) -> Result<fgsa_service::dto::GameDto, RpcError> {
    svc.game_dto(id)
        .ok_or_else(|| RpcError::not_found("game", id))
}

fn mako_runtime_views(
    dtos: Vec<fgsa_service::mako_ops::MakoRuntimeDto>,
) -> Result<Vec<MakoRuntimeView>, RpcError> {
    dtos.into_iter()
        .map(|dto| {
            Ok(MakoRuntimeView {
                game: dto.game,
                pids: dto.pids,
                summary: json(&dto.summary)?,
            })
        })
        .collect()
}

fn scaler_runtime_views(
    dtos: Vec<fgsa_service::scaler_ops::ScalerRuntimeDto>,
) -> Result<Vec<ScalerRuntimeView>, RpcError> {
    dtos.into_iter()
        .map(|dto| {
            Ok(ScalerRuntimeView {
                game: dto.game,
                backend: dto.backend,
                status: json(&dto.status)?,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------------------------

table! {
    // ---- app -------------------------------------------------------------------------------
    "app.info", read, None, "Backend version, state file and size of the method table.",
    |svc, rep, p: Empty| -> AppInfo {
        let _ = (&p, rep);
        Ok(AppInfo {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            state_path: svc.env().state_path(),
            methods: u32::try_from(table().len()).unwrap_or(u32::MAX),
            steam_close_allowed: Some(svc.steam_close_allowed()),
        })
    }

    "app.migration", read, None, "What the one-time import of the old tools' state did at start-up.",
    |svc, rep, p: Empty| -> Option<fgsa_service::migrate::MigrationReport> {
        let _ = (&p, rep);
        Ok(svc.migration_report().cloned())
    }

    "app.gpu", read, None, "The GPUs of the machine and the main one: vendor, family, name, APU and the FSR 4 build that fits.",
    |svc, rep, p: Empty| -> GpuReport {
        let _ = (&p, rep);
        Ok(GpuReport::of(&svc.env().gpus()))
    }

    // ---- games -----------------------------------------------------------------------------
    "games.scan", long, Rescan, "Scans Steam, Heroic and Lutris and rebuilds the game list (holds the service for the whole scan).",
    |svc, rep, p: TaskOnly| -> fgsa_service::dto::ScanSummaryDto {
        let _ = &p;
        svc.scan_with_progress(&mut |stage| {
            let (name, done, total) = match stage {
                ScanStage::Steam => ("steam", 0, 0),
                ScanStage::Heroic => ("heroic", 0, 0),
                ScanStage::Lutris => ("lutris", 0, 0),
                ScanStage::Layouts { done, total } => (
                    "layouts",
                    u64::try_from(done).unwrap_or(u64::MAX),
                    u64::try_from(total).unwrap_or(u64::MAX),
                ),
                ScanStage::Done => ("done", 0, 0),
            };
            if let Some((_, key)) = keys::SCAN_STAGES.iter().find(|(stage, _)| *stage == name) {
                rep.progress(name, done, total, key, None);
            }
        })?;
        Ok(svc.summary())
    }

    "games.summary", read, None, "Counts, launcher presence and warnings of the last scan.",
    |svc, rep, p: Empty| -> fgsa_service::dto::ScanSummaryDto {
        let _ = (&p, rep);
        Ok(svc.summary())
    }

    "games.list", read, None, "The games of the last scan, filtered by status, launcher and search text.",
    |svc, rep, p: GamesListParams| -> Vec<fgsa_service::dto::GameDto> {
        let _ = rep;
        let all = svc.games();
        Ok(match &p.filter {
            Some(filter) => service_games::filter_games(&all, filter),
            None => all,
        })
    }

    "games.counts", read, None, "Counts for the filter chips (over the whole list).",
    |svc, rep, p: Empty| -> fgsa_service::dto::FilterCounts {
        let _ = (&p, rep);
        Ok(service_games::filter_counts(&svc.games()))
    }

    "games.get", read, None, "One game of the last scan.",
    |svc, rep, p: GameRef| -> fgsa_service::dto::GameDto {
        let _ = rep;
        game_or_404(svc, &p.id)
    }

    "games.details", read, None, "Where a game lives: executable and folders, Wine prefix, each source with its launch settings, and the MAKO profile.",
    |svc, rep, p: GameRef| -> GameDetailsDto {
        let _ = rep;
        Ok(svc.game_details(&p.id)?.into())
    }

    "games.set_write_target", write, Game, "Chooses which source of a merged game receives launch settings (applies at the next scan).",
    |svc, rep, p: SetWriteTargetParams| -> () {
        let _ = rep;
        Ok(svc.set_write_target(&p.id, p.target)?)
    }

    "games.change_write_target", write, Game, "Changes the write target of a merged game in one step: checks both targets are writable, records the choice, rescans and moves this tool's launch fragments.",
    |svc, rep, p: ChangeWriteTargetParams| -> fgsa_service::TargetChange {
        let _ = rep;
        Ok(svc.change_write_target(&p.id, &p.target)?)
    }

    "games.set_manual_folder", write, Game, "Sets or clears the game folder the user picked (applies at the next scan).",
    |svc, rep, p: SetManualFolderParams| -> () {
        let _ = rep;
        Ok(svc.set_manual_folder(&p.id, p.folder)?)
    }

    // ---- settings --------------------------------------------------------------------------
    "settings.get", read, None, "The global settings.",
    |svc, rep, p: Empty| -> fgsa_service::dto::SettingsDto {
        let _ = (&p, rep);
        Ok(svc.settings())
    }

    "settings.set", write, None, "Changes the global settings that are present in the patch; returns the settings after.",
    |svc, rep, p: SettingsPatch| -> fgsa_service::dto::SettingsDto {
        let _ = rep;
        Ok(svc.update_settings(SettingsUpdate {
            language: p.language,
            theme: p.theme,
            overlay: p.overlay,
            fsr4_pack: p.fsr4_pack,
            helixsr_folder: p.helixsr_folder,
            first_run_done: p.first_run_done,
        })?)
    }

    // ---- launch ----------------------------------------------------------------------------
    "launch.start", read, None, "Starts a game through the launcher of its write target.",
    |svc, rep, p: GameRef| -> () {
        let _ = rep;
        Ok(svc.launch_game(&p.id)?)
    }

    "launch.launchers", read, None, "Per launcher: installed, running now, and how launch settings would be written right now.",
    |svc, rep, p: Empty| -> Vec<fgsa_service::launch_apply::LauncherStatusDto> {
        let _ = (&p, rep);
        Ok(svc.launchers_status())
    }

    "launch.view", read, None, "The launch settings of a game's write target as they are now.",
    |svc, rep, p: GameRef| -> LaunchViewDto {
        let _ = rep;
        Ok(svc.launch_view(&p.id)?.into())
    }

    "launch.check_writable", read, None, "Fails with the reason when the launch settings cannot be written right now.",
    |svc, rep, p: GameRef| -> () {
        let _ = rep;
        Ok(svc.check_launch_writable(&p.id)?)
    }

    "launch.apply", write, Game, "Adds or removes the MAKO wrapper or a WINEDLLOVERRIDES entry in a game's launch settings.",
    |svc, rep, p: LaunchApplyParams| -> fgsa_service::launch_apply::ApplyReport {
        let _ = rep;
        Ok(svc.apply_launch(&p.id, p.change.into())?)
    }

    "launch.fix_command", write, Game, "Rewrites a game's Steam launch options that name %command% more than once with a single %command%.",
    |svc, rep, p: GameRef| -> fgsa_service::launch_apply::ApplyReport {
        let _ = rep;
        Ok(svc.fix_launch_command(&p.id)?)
    }

    "launch.close_steam_and_retry", long, Game, "Closes Steam (waits up to 90 seconds), applies the change and starts Steam again.",
    |svc, rep, p: LaunchRetryParams| -> fgsa_service::launch_apply::ApplyReport {
        let _ = rep;
        Ok(svc.close_steam_and_retry(&p.id, p.change.into())?)
    }

    "launch.migrate_target", write, Game, "Moves this tool's launch fragments after the write target changed.",
    |svc, rep, p: MigrateTargetParams| -> fgsa_service::launch_apply::TargetMigration {
        let _ = rep;
        Ok(svc.migrate_write_target(&p.id, &p.old)?)
    }

    "steam.shutdown", long, None, "Asks Steam to exit and waits for it (up to 90 seconds); true when it has exited.",
    |svc, rep, p: TaskOnly| -> bool {
        let _ = (&p, rep);
        Ok(svc.shutdown_steam()?)
    }

    "steam.start", write, None, "Starts the Steam client in the background.",
    |svc, rep, p: Empty| -> () {
        let _ = (&p, rep);
        Ok(svc.start_steam()?)
    }

    // ---- MAKO ------------------------------------------------------------------------------
    "mako.status", read, None, "MAKO Renderer: detection, version, update, configuration and Lossless Scaling.",
    |svc, rep, p: Empty| -> fgsa_service::mako_ops::MakoStatusDto {
        let _ = (&p, rep);
        Ok(svc.mako_status())
    }

    "mako.install", long, None, "Installs or updates MAKO Renderer to the manifest's version (holds the service while it runs).",
    |svc, rep, p: TaskOnly| -> fgsa_service::mako_ops::MakoInstallReport {
        let _ = &p;
        Ok(svc.mako_install_or_update(&mut |progress| match progress {
            UpdateProgress::Downloading { done, total } => {
                let (stage, key) = keys::MAKO_STAGES[0];
                rep.progress(stage, done, total, key, None);
            }
            UpdateProgress::Installing => {
                let (stage, key) = keys::MAKO_STAGES[1];
                rep.progress(stage, 0, 0, key, None);
            }
            UpdateProgress::Configuring => {
                let (stage, key) = keys::MAKO_STAGES[2];
                rep.progress(stage, 0, 0, key, None);
            }
        })?)
    }

    "mako.uninstall", long, None, "Removes the standalone MAKO Renderer with its own uninstaller.",
    |svc, rep, p: MakoUninstallParams| -> fgsa_service::mako_ops::MakoUninstallReport {
        let _ = rep;
        Ok(svc.mako_uninstall(p.purge_configuration)?)
    }

    "mako.fg_shaders", read, None, "The saved preparation of MAKO FG's shaders (Renderer 5.5+): state and progress.",
    |svc, rep, p: Empty| -> fgsa_service::mako_ops::MakoFgShadersDto {
        let _ = (&p, rep);
        Ok(svc.mako_fg_shaders())
    }

    "mako.prepare_fg_shaders", write, None, "Starts the preparation of MAKO FG's shaders in the background (Renderer 5.5+).",
    |svc, rep, p: Empty| -> fgsa_service::mako_ops::MakoFgShaderStart {
        let _ = (&p, rep);
        Ok(svc.mako_prepare_fg_shaders()?)
    }

    "mako.enable", write, Game, "Enables MAKO for a game: profile, wrapper in the launch settings, managed record.",
    |svc, rep, p: GameRef| -> fgsa_service::mako_ops::MakoEnableReport {
        let _ = rep;
        Ok(svc.mako_enable(&p.id)?)
    }

    "mako.disable", write, Game, "Disables MAKO for a game (optionally deleting its profile).",
    |svc, rep, p: MakoDisableParams| -> fgsa_service::mako_ops::MakoDisableReport {
        let _ = rep;
        Ok(svc.mako_disable(&p.id, p.remove_profile)?)
    }

    "mako.import", write, Game, "Takes over a game whose launch settings already contain the MAKO wrapper.",
    |svc, rep, p: GameRef| -> fgsa_service::mako_ops::MakoImportReport {
        let _ = rep;
        Ok(svc.mako_import(&p.id)?)
    }

    "mako.sync", write, None, "After a scan: refreshes the executables of every managed game's profile.",
    |svc, rep, p: Empty| -> Vec<fgsa_service::mako_ops::MakoSyncChange> {
        let _ = &p;
        let changes = svc.mako_sync_paths()?;
        for change in &changes {
            rep.game_changed(&change.game);
        }
        Ok(changes)
    }

    "mako.settings", read, None, "The settings panel of a game's MAKO profile (schema, values, power sets).",
    |svc, rep, p: MakoSettingsParams| -> MakoSettingsView {
        let _ = rep;
        let dto = svc.mako_settings(&p.id, p.power_set)?;
        Ok(MakoSettingsView {
            game: dto.game,
            profile: dto.profile,
            generation: dto.generation.into(),
            capabilities: dto.capabilities.into(),
            sections: json(&dto.sections)?,
            values: dto.values,
            power_set: dto.power_set,
            power_sets: dto.power_sets,
            active_power: dto.active_power,
        })
    }

    "mako.apply_settings", write, Game, "Writes edited settings into the game's own MAKO profile.",
    |svc, rep, p: MakoApplySettingsParams| -> fgsa_service::mako_ops::MakoSettingsApplied {
        let _ = rep;
        Ok(svc.mako_apply_settings(&p.id, p.power_set, &p.values)?)
    }

    "mako.reset_settings", write, Game, "Puts the game's own MAKO profile back to the defaults (keeps its name, process matches and shader registrations).",
    |svc, rep, p: GameRef| -> fgsa_service::mako_ops::MakoSettingsReset {
        let _ = rep;
        Ok(svc.mako_reset_settings(&p.id)?)
    }

    "mako.runtime", read, None, "What MAKO is doing in each running game.",
    |svc, rep, p: Empty| -> Vec<MakoRuntimeView> {
        let _ = (&p, rep);
        mako_runtime_views(svc.mako_runtime())
    }

    // ---- MAKO extras -----------------------------------------------------------------------
    "mako.shaders", read, None, "The shaders and parameters of a game's MAKO profile.",
    |svc, rep, p: GameRef| -> fgsa_service::mako_extra::ShadersDto {
        let _ = rep;
        Ok(svc.mako_shaders(&p.id)?)
    }

    "mako.set_shaders", write, Game, "Enables the listed shaders for a game.",
    |svc, rep, p: SetShadersParams| -> fgsa_service::mako_extra::ShadersDto {
        let _ = rep;
        Ok(svc.mako_set_shaders(&p.id, &p.enabled)?)
    }

    "mako.set_shader_params", write, Game, "Changes shader parameters of a game's profile.",
    |svc, rep, p: SetShaderParamsParams| -> fgsa_service::mako_extra::ShadersDto {
        let _ = rep;
        Ok(svc.mako_set_shader_params(&p.id, &p.changes)?)
    }

    "flatpak.status", read, None, "Installed Flatpak apps and their MAKO extension and override state.",
    |svc, rep, p: Empty| -> fgsa_service::mako_extra::FlatpakDto {
        let _ = (&p, rep);
        Ok(svc.flatpak_status())
    }

    "flatpak.setup", long, None, "Installs the MAKO extension and overrides for a Flatpak app.",
    |svc, rep, p: FlatpakSetupParams| -> fgsa_service::mako_extra::FlatpakSetupReport {
        Ok(svc.flatpak_setup(&p.app_id, &mut |progress| match progress {
            FlatpakProgress::Downloading { done, total } => {
                let (stage, key) = keys::FLATPAK_STAGES[0];
                rep.progress(stage, done, total, key, Some(&p.app_id));
            }
            FlatpakProgress::InstallingExtension => {
                let (stage, key) = keys::FLATPAK_STAGES[1];
                rep.progress(stage, 0, 0, key, Some(&p.app_id));
            }
            FlatpakProgress::ApplyingOverrides => {
                let (stage, key) = keys::FLATPAK_STAGES[2];
                rep.progress(stage, 0, 0, key, Some(&p.app_id));
            }
        })?)
    }

    "flatpak.undo", write, None, "Removes the overrides this tool made for a Flatpak app.",
    |svc, rep, p: FlatpakUndoParams| -> fgsa_service::mako_extra::FlatpakUndoReport {
        let _ = rep;
        Ok(svc.flatpak_undo(&p.app_id)?)
    }

    "remote_play.status", read, None, "Whether MAKO's Remote Play override can be, or is, set up.",
    |svc, rep, p: Empty| -> fgsa_service::mako_extra::RemotePlayDto {
        let _ = (&p, rep);
        Ok(svc.remote_play_status())
    }

    "remote_play.enable", write, None, "Installs the Remote Play override.",
    |svc, rep, p: Empty| -> fgsa_service::mako_extra::RemotePlayEnabled {
        let _ = (&p, rep);
        Ok(svc.remote_play_enable()?)
    }

    "remote_play.reapply", write, None, "Moves the Remote Play override to Steam's newer client, or installs it again after Steam replaced the client.",
    |svc, rep, p: Empty| -> fgsa_service::mako_extra::RemotePlayReapplied {
        let _ = (&p, rep);
        Ok(svc.remote_play_reapply()?)
    }

    "remote_play.disable", write, None, "Removes the Remote Play override.",
    |svc, rep, p: Empty| -> fgsa_service::mako_extra::RemotePlayDisabled {
        let _ = (&p, rep);
        Ok(svc.remote_play_disable()?)
    }

    "recording.get", read, None, "A game's frame-recording mode.",
    |svc, rep, p: GameRef| -> Option<fgsa_service::mako_extra::RecordingMode> {
        let _ = rep;
        Ok(svc.recording_mode(&p.id)?)
    }

    "recording.set", write, Game, "Sets or removes a game's frame-recording toggle.",
    |svc, rep, p: RecordingSetParams| -> () {
        let _ = rep;
        Ok(svc.set_recording(&p.id, p.mode)?)
    }

    "diagnostics.run", long, None, "Runs MAKO's diagnostics helper and writes its report to a folder.",
    |svc, rep, p: DiagnosticsParams| -> fgsa_service::mako_extra::DiagnosticsDto {
        let _ = rep;
        Ok(svc.mako_diagnostics(&p.out_dir)?)
    }

    "lossless.status", read, None, "Whether Lossless Scaling is installed and configured for MAKO.",
    |svc, rep, p: Empty| -> fgsa_service::mako_extra::LosslessScalingStatus {
        let _ = (&p, rep);
        Ok(svc.lossless_scaling_status())
    }

    "lossless.configure", write, None, "Points MAKO's configuration at Lossless Scaling's DLL.",
    |svc, rep, p: Empty| -> fgsa_service::mako_extra::LosslessScalingConfigured {
        let _ = (&p, rep);
        Ok(svc.configure_lossless_scaling()?)
    }

    // ---- upscalers -------------------------------------------------------------------------
    "scaler.options", read, None, "The upscaling and frame-generation choices offered for a game.",
    |svc, rep, p: GameRef| -> Vec<fgsa_service::combo::BackendOption> {
        let _ = rep;
        Ok(svc.backend_options(&p.id)?)
    }

    "scaler.plan", read, None, "What choosing a backend will do and which confirmations are still needed.",
    |svc, rep, p: ScalerPlanParams| -> fgsa_service::confirm::ChoicePlan {
        let _ = rep;
        Ok(svc.plan(&p.id, p.backend)?)
    }

    "scaler.warning_text", read, None, "The upstream WARNING.txt of a one-time warning (by the key of the confirmation); empty until the component is downloaded.",
    |svc, rep, p: WarningTextParams| -> fgsa_service::scaler_ops::WarningText {
        let _ = rep;
        Ok(svc.warning_text(&p.key))
    }

    "scaler.apply", long, Game, "Installs, switches to, updates or repairs a backend once every confirmation is given.",
    |svc, rep, p: ScalerApplyParams| -> fgsa_service::scaler_ops::ApplyResult {
        Ok(svc.apply_with_progress(&p.id, p.backend, &p.confirmations, &mut |progress| {
            rep.progress(
                "download",
                progress.done,
                progress.total,
                keys::DOWNLOAD,
                Some(&progress.key),
            );
        })?)
    }

    "scaler.uninstall", long, Game, "Removes the upscaler from a game and restores its files.",
    |svc, rep, p: ScalerUninstallParams| -> fgsa_service::scaler_ops::UninstallResult {
        let _ = rep;
        Ok(svc.uninstall(&p.id, p.remove_settings, &p.confirmations)?)
    }

    "scaler.repair", long, Game, "Puts a damaged install back.",
    |svc, rep, p: ScalerConfirmedParams| -> fgsa_service::scaler_ops::ApplyResult {
        Ok(svc.repair_with_progress(&p.id, &p.confirmations, &mut |progress| {
            rep.progress(
                "download",
                progress.done,
                progress.total,
                keys::DOWNLOAD,
                Some(&progress.key),
            );
        })?)
    }

    "scaler.update", long, Game, "Updates a game's install to the manifest's version.",
    |svc, rep, p: ScalerConfirmedParams| -> fgsa_service::scaler_ops::ApplyResult {
        Ok(svc.update_with_progress(&p.id, &p.confirmations, &mut |progress| {
            rep.progress(
                "download",
                progress.done,
                progress.total,
                keys::DOWNLOAD,
                Some(&progress.key),
            );
        })?)
    }

    "scaler.update_all", long, None, "Updates every outdated install (one download confirmation for the batch).",
    |svc, rep, p: UpdateAllParams| -> Vec<fgsa_service::scaler_ops::GameUpdate> {
        let updates = svc.update_all(&p.confirmations)?;
        for update in &updates {
            if matches!(update.outcome, fgsa_service::scaler_ops::UpdateOutcome::Updated { .. }) {
                rep.game_changed(&update.game);
            }
        }
        Ok(updates)
    }

    "scaler.opti_names", read, None, "OptiScaler's file name for a game: installed, chosen, automatic, and the options.",
    |svc, rep, p: GameRef| -> fgsa_service::scaler_ops::OptiNames {
        let _ = rep;
        Ok(svc.optiscaler_names(&p.id)?)
    }

    "scaler.set_opti_name", long, Game, "Picks OptiScaler's file name (reinstalls under the new name when installed).",
    |svc, rep, p: SetOptiNameParams| -> Option<fgsa_service::scaler_ops::ApplyResult> {
        Ok(svc.set_optiscaler_name_with_progress(
            &p.id,
            p.name.as_deref(),
            &p.confirmations,
            &mut |progress| {
                rep.progress(
                    "download",
                    progress.done,
                    progress.total,
                    keys::DOWNLOAD,
                    Some(&progress.key),
                );
            },
        )?)
    }

    "scaler.hx_set_upscaler", write, Game, "Picks the upscaler of a HelixSR install.",
    |svc, rep, p: HxUpscalerParams| -> () {
        let _ = rep;
        Ok(svc.set_hx_upscaler(&p.id, p.value)?)
    }

    "scaler.hx_frame_generation", read, None, "HelixSR's frame generation in a game: kind, state, settings, what can be set and the known issues.",
    |svc, rep, p: GameRef| -> fgsa_service::scaler_ops::HxFrameGenDto {
        let _ = rep;
        Ok(svc.helixsr_frame_generation(&p.id)?)
    }

    "scaler.hx_set_frame_generation", write, Game, "Switches HelixSR's frame generation; the answer is the warning when MAKO generates frames for the game too.",
    |svc, rep, p: HxFrameGenerationParams| -> Option<fgsa_service::combo::ComboWarning> {
        let _ = rep;
        Ok(svc.set_hx_frame_generation(&p.id, p.on)?)
    }

    "scaler.hx_set_frame_generation_config", write, Game, "Writes HelixSR 3.4's frame generation settings (multiplier, dynamic mode, cap, scene change, latency pacing, pause in menu); returns the state after.",
    |svc, rep, p: HxFrameGenerationConfigParams| -> fgsa_service::scaler_ops::HxFrameGenDto {
        let _ = rep;
        Ok(svc.set_hx_frame_generation_config(&p.id, &p.config)?)
    }

    "scaler.hx_settings", read, None, "The editable settings of a HelixSR install.",
    |svc, rep, p: GameRef| -> fgsa_service::scaler_ops::HxSettings {
        let _ = rep;
        Ok(svc.hx_settings(&p.id)?)
    }

    "scaler.hx_set_settings", write, Game, "Changes settings of a HelixSR install; returns them after.",
    |svc, rep, p: HxSetSettingsParams| -> fgsa_service::scaler_ops::HxSettings {
        let _ = rep;
        Ok(svc.set_hx_settings(&p.id, &p.values)?)
    }

    "scaler.anr_model_size", read, None, "The model size of an ANR FG install.",
    |svc, rep, p: GameRef| -> Option<fgsa_service::scaler_ops::AnrModelSize> {
        let _ = rep;
        Ok(svc.anr_model_size(&p.id)?)
    }

    "scaler.set_anr_model_size", write, Game, "Sets the model size of an ANR FG install.",
    |svc, rep, p: AnrSizeParams| -> () {
        let _ = rep;
        Ok(svc.set_anr_model_size(&p.id, p.size)?)
    }

    "scaler.log", read, None, "The end of an upscaler's log file.",
    |svc, rep, p: LogParams| -> Option<fgsa_service::scaler_ops::LogText> {
        let _ = rep;
        Ok(svc.log_text(&p.id, p.which)?)
    }

    "scaler.info", read, None, "What is installed in a game: backend, version, issues, update, HelixSR options.",
    |svc, rep, p: GameRef| -> fgsa_service::scaler_ops::UpscaleInfo {
        let _ = rep;
        Ok(svc.upscale_info(&p.id)?)
    }

    "scaler.runtime", read, None, "What the upscaler layer is doing in each running game.",
    |svc, rep, p: Empty| -> Vec<ScalerRuntimeView> {
        let _ = (&p, rep);
        scaler_runtime_views(svc.scaler_runtime())
    }

    // ---- components ------------------------------------------------------------------------
    "components.status", read, None, "Every component of the library: installed versions, manifest version, state, size.",
    |svc, rep, p: Empty| -> Vec<fgsa_service::scaler_ops::ComponentDto> {
        let _ = (&p, rep);
        Ok(svc.components_status())
    }

    "components.download", long, None, "Downloads components (the call is the consent) and prunes stale folders.",
    |svc, rep, p: DownloadParams| -> fgsa_service::scaler_ops::DownloadReport {
        Ok(svc.download(&p.keys, &mut |progress| {
            rep.progress(
                "download",
                progress.done,
                progress.total,
                keys::DOWNLOAD,
                Some(&progress.key),
            );
        })?)
    }

    "components.remove", write, None, "Deletes downloaded components; returns the folders removed.",
    |svc, rep, p: KeysParams| -> Vec<std::path::PathBuf> {
        let _ = rep;
        Ok(svc.remove_downloads(&p.keys)?)
    }

    "components.prune", write, None, "Removes component folders nothing uses; returns them.",
    |svc, rep, p: Empty| -> Vec<std::path::PathBuf> {
        let _ = (&p, rep);
        Ok(svc.prune_components())
    }

    "components.refresh_manifests", long, None, "Fetches the manifest and compatibility data (cache and bundled copies as fallback).",
    |svc, rep, p: TaskOnly| -> fgsa_service::scaler_ops::ManifestStatus {
        let _ = (&p, rep);
        Ok(svc.refresh_manifests())
    }

    "components.manifest_status", read, None, "Where the manifest and compatibility data in use came from.",
    |svc, rep, p: Empty| -> fgsa_service::scaler_ops::ManifestStatus {
        let _ = (&p, rep);
        Ok(svc.manifest_status())
    }

    "components.decide_unverified", write, None, "Accepts or discards a downloaded file whose hash no source records.",
    |svc, rep, p: UnverifiedParams| -> () {
        let _ = rep;
        Ok(svc.decide_unverified(&p.key, &p.sha256, p.accept)?)
    }

    // ---- HelixSR ---------------------------------------------------------------------------
    "helixsr.status", read, None, "The HelixSR folder in use, what it has built and the releases on offer.",
    |svc, rep, p: Empty| -> fgsa_service::scaler_ops::HelixSrStatus {
        let _ = (&p, rep);
        Ok(svc.helixsr_status())
    }

    "helixsr.set_folder", write, None, "Uses a HelixSR folder the user picked.",
    |svc, rep, p: HelixSrFolderParams| -> fgsa_service::scaler_ops::HelixSrStatus {
        let _ = rep;
        Ok(svc.set_helixsr_folder(&p.path)?)
    }

    "helixsr.build", long, None, "Downloads and builds HelixSR on this PC (needs the third-party-downloads confirmation).",
    |svc, rep, p: HelixSrBuildParams| -> fgsa_service::scaler_ops::HelixSrBuildResult {
        Ok(svc.build_helixsr(&p.request, &p.confirmations, &mut |progress| {
            let stage = match progress.stage {
                Stage::Release => "release",
                Stage::Python => "python",
                Stage::Numpy => "numpy",
                Stage::Dxc => "dxc",
                Stage::Build => "build",
                Stage::Done => "done",
            };
            let item = Some(progress.text.as_str()).filter(|text| !text.is_empty());
            rep.progress(
                stage,
                progress.done.unwrap_or(0),
                progress.total,
                &keys::helixsr_key(stage),
                item,
            );
        })?)
    }

    // ---- foreign tools ---------------------------------------------------------------------
    "tools.takeover", write, Game, "Undoes another tool's install so this tool can install fresh.",
    |svc, rep, p: GameRef| -> fgsa_service::scaler_ops::TakeoverResult {
        let _ = rep;
        Ok(svc.takeover(&p.id)?)
    }

    "tools.leftovers", read, None, "Files other tools left in a game folder.",
    |svc, rep, p: GameRef| -> Vec<fgsa_service::scaler_ops::LeftoverDto> {
        let _ = rep;
        Ok(svc.leftovers(&p.id)?)
    }

    "tools.remove_leftovers", write, Game, "Moves chosen leftovers to the trash (items too large to move across filesystems are left in place and reported).",
    |svc, rep, p: RemoveLeftoversParams| -> fgsa_service::scaler_ops::LeftoverRemoval {
        let _ = rep;
        Ok(svc.remove_leftovers(&p.id, &p.paths)?)
    }

    // ---- runtime ---------------------------------------------------------------------------
    "runtime.poll", poll, None, "MAKO and the upscaler layer in every running game, in one call (for the 3-second poll).",
    |svc, rep, p: Empty| -> RuntimePoll {
        let _ = (&p, rep);
        let snapshot = svc.runtime();
        Ok(RuntimePoll {
            mako: mako_runtime_views(snapshot.mako)?,
            upscaler: scaler_runtime_views(snapshot.upscaler)?,
            stale: false,
        })
    }
}
