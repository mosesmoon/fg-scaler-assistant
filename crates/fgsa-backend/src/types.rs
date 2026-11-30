//! The parameter and result types of the methods that the service does not already provide.
//!
//! Service DTOs (`GameDto`, `ApplyResult`, ...) are used as they are. What lives here are
//! (a) the parameter structs of every method, (b) wrappers for service values that have no
//! `Deserialize` or no TypeScript binding (`LaunchChange`, `LaunchView`, MAKO's settings and
//! runtime summaries, the upscaler card status), and (c) the runtime poll. Types that cross the
//! wire are exported to `packages/ui/src/generated/` by `cargo test -p fgsa-backend`.
//!
//! The deep, serialize-only structures of `fgsa-mako` and `fgsa-scaler` (the settings schema, the
//! live summary of MAKO, the upscaler card status) are carried as JSON values here and typed by
//! hand in `packages/ui/src/api/runtime-types.ts`; the conversion tests in `tests/types.rs`
//! serialise real values to keep both in step.

use std::collections::BTreeMap;
use std::path::PathBuf;

use fgsa_mako::settings::{PowerSet, SettingValue};
use fgsa_service::combo::BackendId;
use fgsa_service::confirm::Confirmation;
use fgsa_service::dto::{Fsr4PackName, GameFilter, ThemeName};
use fgsa_service::games::GameId;
use fgsa_service::launch_apply::{LaunchChange, LaunchView};
use fgsa_service::mako_extra::RecordingMode;
use fgsa_service::mako_ops::{MakoCapabilities, MakoGeneration};
use fgsa_service::scaler_ops::{
    AnrModelSize, HelixSrBuildRequest, HxFgConfig, HxUpscalerName, LogKind,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Where `ts-rs` writes the bindings (relative to `crates/fgsa-backend/bindings`).
macro_rules! wire {
    ($(#[$meta:meta])* $vis:vis struct $name:ident $body:tt) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[ts(export, export_to = "../../../packages/ui/src/generated/")]
        $(#[$meta])*
        $vis struct $name $body
    };
    ($(#[$meta:meta])* $vis:vis enum $name:ident $body:tt) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[ts(export, export_to = "../../../packages/ui/src/generated/")]
        $(#[$meta])*
        $vis enum $name $body
    };
}

/// A parameter struct of a long-running method: it carries the client's task id.
pub trait TaskParams {
    /// The task id the client chose.
    fn task_id(&self) -> &str;
}

macro_rules! task_params {
    ($($ty:ty),* $(,)?) => {
        $(impl TaskParams for $ty {
            fn task_id(&self) -> &str {
                &self.task_id
            }
        })*
    };
}

// ---------------------------------------------------------------------------------------------
// Parameters
// ---------------------------------------------------------------------------------------------

wire! {
    /// No parameters (`{}`; `null` and a missing `params` are accepted too).
    #[derive(Default)]
    pub struct Empty {}
}

wire! {
    /// A game of the last scan.
    pub struct GameRef {
        /// The game's id.
        pub id: GameId,
    }
}

wire! {
    /// A call that only needs a task id.
    pub struct TaskOnly {
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `games.list`.
    #[derive(Default)]
    pub struct GamesListParams {
        /// Status, launchers and search text; everything when absent.
        #[serde(default)]
        #[ts(optional)]
        pub filter: Option<GameFilter>,
    }
}

wire! {
    /// `games.set_write_target`.
    pub struct SetWriteTargetParams {
        /// The game.
        pub id: GameId,
        /// The source to write launch settings to; `null` restores the default rule.
        pub target: Option<GameId>,
    }
}

wire! {
    /// `games.change_write_target`.
    pub struct ChangeWriteTargetParams {
        /// The game.
        pub id: GameId,
        /// The source that receives the launch settings from now on (one of the game's sources).
        pub target: GameId,
    }
}

wire! {
    /// `games.set_manual_folder`.
    pub struct SetManualFolderParams {
        /// The game.
        pub id: GameId,
        /// The folder the user picked; `null` forgets it.
        pub folder: Option<PathBuf>,
    }
}

wire! {
    /// `settings.set`: only the keys present are changed.
    #[derive(Default)]
    pub struct SettingsPatch {
        /// UI language code; an empty string follows the system.
        #[serde(default)]
        #[ts(optional)]
        pub language: Option<String>,
        /// Theme.
        #[serde(default)]
        #[ts(optional)]
        pub theme: Option<ThemeName>,
        /// Show the game-start overlay.
        #[serde(default)]
        #[ts(optional)]
        pub overlay: Option<bool>,
        /// FSR 4.1 build override.
        #[serde(default)]
        #[ts(optional)]
        pub fsr4_pack: Option<Fsr4PackName>,
        /// The HelixSR folder to use (checked like `helixsr.set_folder`); an empty path forgets it.
        #[serde(default)]
        #[ts(optional)]
        pub helixsr_folder: Option<PathBuf>,
    }
}

wire! {
    /// A change of a game's launch settings (the wire form of `LaunchChange`).
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum LaunchChangeParam {
        /// Put the MAKO wrapper in front of the game command.
        AddMakoWrapper {
            /// The `mako-launch` script.
            launcher_path: PathBuf,
        },
        /// Take the MAKO wrapper out again.
        RemoveMakoWrapper,
        /// Load this DLL native-first.
        AddDllOverride {
            /// The DLL file name.
            dll: String,
        },
        /// Take the `WINEDLLOVERRIDES` entry for this DLL out again.
        RemoveDllOverride {
            /// The DLL file name.
            dll: String,
        },
    }
}

impl From<LaunchChangeParam> for LaunchChange {
    fn from(change: LaunchChangeParam) -> Self {
        match change {
            LaunchChangeParam::AddMakoWrapper { launcher_path } => {
                LaunchChange::AddMakoWrapper { launcher_path }
            }
            LaunchChangeParam::RemoveMakoWrapper => LaunchChange::RemoveMakoWrapper,
            LaunchChangeParam::AddDllOverride { dll } => LaunchChange::AddDllOverride { dll },
            LaunchChangeParam::RemoveDllOverride { dll } => LaunchChange::RemoveDllOverride { dll },
        }
    }
}

wire! {
    /// `launch.apply`.
    pub struct LaunchApplyParams {
        /// The game.
        pub id: GameId,
        /// What to change.
        pub change: LaunchChangeParam,
    }
}

wire! {
    /// `launch.close_steam_and_retry`.
    pub struct LaunchRetryParams {
        /// The game.
        pub id: GameId,
        /// What to change once Steam is closed.
        pub change: LaunchChangeParam,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `launch.migrate_target`.
    pub struct MigrateTargetParams {
        /// The game.
        pub id: GameId,
        /// The target the fragments are on now.
        pub old: GameId,
    }
}

wire! {
    /// `mako.uninstall`.
    pub struct MakoUninstallParams {
        /// Also delete MAKO's configuration folder.
        #[serde(default)]
        pub purge_configuration: bool,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `mako.disable`.
    pub struct MakoDisableParams {
        /// The game.
        pub id: GameId,
        /// Also delete the game's profile.
        #[serde(default)]
        pub remove_profile: bool,
    }
}

wire! {
    /// `mako.settings`.
    pub struct MakoSettingsParams {
        /// The game.
        pub id: GameId,
        /// The power set to show; the one in use by default.
        #[serde(default)]
        #[ts(optional, type = "\"base\" | \"handheld\" | \"docked\"")]
        pub power_set: Option<PowerSet>,
    }
}

wire! {
    /// `mako.apply_settings`.
    pub struct MakoApplySettingsParams {
        /// The game.
        pub id: GameId,
        /// The power set the values belong to.
        #[ts(type = "\"base\" | \"handheld\" | \"docked\"")]
        pub power_set: PowerSet,
        /// The edited control values by profile key.
        #[ts(type = "Record<string, boolean | number | string>")]
        pub values: BTreeMap<String, SettingValue>,
    }
}

wire! {
    /// `mako.set_shaders`.
    pub struct SetShadersParams {
        /// The game.
        pub id: GameId,
        /// The shader names to enable, in order.
        pub enabled: Vec<String>,
    }
}

wire! {
    /// `mako.set_shader_params`.
    pub struct SetShaderParamsParams {
        /// The game.
        pub id: GameId,
        /// Parameter key to new value; `null` restores the default.
        pub changes: BTreeMap<String, Option<f64>>,
    }
}

wire! {
    /// `flatpak.setup`.
    pub struct FlatpakSetupParams {
        /// The Flatpak app id.
        pub app_id: String,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `flatpak.undo`.
    pub struct FlatpakUndoParams {
        /// The Flatpak app id.
        pub app_id: String,
    }
}

wire! {
    /// `recording.set`.
    pub struct RecordingSetParams {
        /// The game.
        pub id: GameId,
        /// The recording mode; `null` removes the toggle.
        pub mode: Option<RecordingMode>,
    }
}

wire! {
    /// `diagnostics.run`.
    pub struct DiagnosticsParams {
        /// The folder the report is written to.
        pub out_dir: PathBuf,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `scaler.plan`.
    pub struct ScalerPlanParams {
        /// The game.
        pub id: GameId,
        /// The choice to plan.
        pub backend: BackendId,
    }
}

wire! {
    /// `scaler.apply`.
    pub struct ScalerApplyParams {
        /// The game.
        pub id: GameId,
        /// The choice to install.
        pub backend: BackendId,
        /// Answers to the confirmations `scaler.plan` listed.
        #[serde(default)]
        pub confirmations: Vec<Confirmation>,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `scaler.uninstall`.
    pub struct ScalerUninstallParams {
        /// The game.
        pub id: GameId,
        /// Also remove the settings files this tool wrote.
        #[serde(default)]
        pub remove_settings: bool,
        /// Answers to confirmations.
        #[serde(default)]
        pub confirmations: Vec<Confirmation>,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `scaler.repair` and `scaler.update`.
    pub struct ScalerConfirmedParams {
        /// The game.
        pub id: GameId,
        /// Answers to confirmations.
        #[serde(default)]
        pub confirmations: Vec<Confirmation>,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `scaler.update_all`.
    pub struct UpdateAllParams {
        /// Answers to confirmations (one for the whole batch).
        #[serde(default)]
        pub confirmations: Vec<Confirmation>,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `scaler.set_opti_name`.
    pub struct SetOptiNameParams {
        /// The game.
        pub id: GameId,
        /// The OptiScaler file name; `null` restores the automatic choice.
        pub name: Option<String>,
        /// Answers to confirmations.
        #[serde(default)]
        pub confirmations: Vec<Confirmation>,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `scaler.hx_set_upscaler`.
    pub struct HxUpscalerParams {
        /// The game.
        pub id: GameId,
        /// The upscaler HelixSR uses.
        pub value: HxUpscalerName,
    }
}

wire! {
    /// `scaler.hx_set_frame_generation`.
    pub struct HxFrameGenerationParams {
        /// The game.
        pub id: GameId,
        /// Frame generation on or off.
        pub on: bool,
    }
}

wire! {
    /// `scaler.hx_set_frame_generation_config`.
    pub struct HxFrameGenerationConfigParams {
        /// The game.
        pub id: GameId,
        /// The frame generation settings (HelixSR 3.4); every value is checked before anything
        /// is written.
        pub config: HxFgConfig,
    }
}

wire! {
    /// `scaler.hx_set_settings`.
    pub struct HxSetSettingsParams {
        /// The game.
        pub id: GameId,
        /// Key (`Section.Key`) to new value; `null` removes the key.
        pub values: BTreeMap<String, Option<String>>,
    }
}

wire! {
    /// `scaler.set_anr_model_size`.
    pub struct AnrSizeParams {
        /// The game.
        pub id: GameId,
        /// The model size.
        pub size: AnrModelSize,
    }
}

wire! {
    /// `scaler.log`.
    pub struct LogParams {
        /// The game.
        pub id: GameId,
        /// Which log.
        pub which: LogKind,
    }
}

wire! {
    /// Component keys (`components.remove`).
    pub struct KeysParams {
        /// The store keys.
        pub keys: Vec<String>,
    }
}

wire! {
    /// `components.download`.
    pub struct DownloadParams {
        /// The store keys to download (`fsr4-dll` means the pack for this GPU).
        pub keys: Vec<String>,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `components.decide_unverified`.
    pub struct UnverifiedParams {
        /// The store key.
        pub key: String,
        /// The SHA-256 the decision is for.
        pub sha256: String,
        /// Keep (true) or discard (false) the file.
        pub accept: bool,
    }
}

wire! {
    /// `helixsr.set_folder`.
    pub struct HelixSrFolderParams {
        /// The folder.
        pub path: PathBuf,
    }
}

wire! {
    /// `helixsr.build`.
    pub struct HelixSrBuildParams {
        /// Version and options.
        pub request: HelixSrBuildRequest,
        /// Answers to confirmations (the third-party downloads one is required).
        #[serde(default)]
        pub confirmations: Vec<Confirmation>,
        /// Client-chosen id that the progress events of this call carry.
        pub task_id: String,
    }
}

wire! {
    /// `tools.remove_leftovers`.
    pub struct RemoveLeftoversParams {
        /// The game.
        pub id: GameId,
        /// The leftovers to remove (paths from `tools.leftovers`).
        pub paths: Vec<PathBuf>,
    }
}

task_params!(
    TaskOnly,
    LaunchRetryParams,
    MakoUninstallParams,
    FlatpakSetupParams,
    DiagnosticsParams,
    ScalerApplyParams,
    ScalerUninstallParams,
    ScalerConfirmedParams,
    UpdateAllParams,
    SetOptiNameParams,
    DownloadParams,
    HelixSrBuildParams,
);

// ---------------------------------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------------------------------

wire! {
    /// `app.info`.
    pub struct AppInfo {
        /// The backend's version.
        pub version: String,
        /// The state file.
        pub state_path: PathBuf,
        /// Number of methods in the table.
        pub methods: u32,
    }
}

wire! {
    /// The launch settings of a game's write target as they are now.
    pub struct LaunchViewDto {
        /// The MAKO wrapper is present.
        pub has_mako_wrapper: bool,
        /// DLL base name to override mode.
        pub dll_overrides: BTreeMap<String, String>,
        /// The raw launch options (Steam apps and shortcuts only).
        pub raw: Option<String>,
    }
}

impl From<LaunchView> for LaunchViewDto {
    fn from(view: LaunchView) -> Self {
        Self {
            has_mako_wrapper: view.has_mako_wrapper,
            dll_overrides: view.dll_overrides,
            raw: view.raw,
        }
    }
}

wire! {
    /// The settings panel of a game's MAKO profile.
    pub struct MakoSettingsView {
        /// The game.
        pub game: GameId,
        /// Its profile.
        pub profile: String,
        /// The renderer generation the schema was filtered for.
        pub generation: MakoGeneration,
        /// What the renderer supports.
        pub capabilities: MakoCapabilities,
        /// The schema (`MakoSection[]`, see `runtime-types.ts`).
        #[ts(type = "Array<import(\"../api/runtime-types\").MakoSection>")]
        pub sections: Value,
        /// The values shown.
        #[ts(type = "Record<string, boolean | number | string>")]
        pub values: BTreeMap<String, SettingValue>,
        /// The set `values` shows.
        #[ts(type = "\"base\" | \"handheld\" | \"docked\"")]
        pub power_set: PowerSet,
        /// The sets the profile has.
        #[ts(type = "Array<\"base\" | \"handheld\" | \"docked\">")]
        pub power_sets: Vec<PowerSet>,
        /// The set MAKO uses right now.
        #[ts(type = "\"base\" | \"handheld\" | \"docked\"")]
        pub active_power: PowerSet,
    }
}

wire! {
    /// What MAKO is doing in one running game.
    pub struct MakoRuntimeView {
        /// The game.
        pub game: GameId,
        /// The processes the state was read from.
        pub pids: Vec<u32>,
        /// The live summary (`MakoRuntimeSummary`, see `runtime-types.ts`).
        #[ts(type = "import(\"../api/runtime-types\").MakoRuntimeSummary")]
        pub summary: Value,
    }
}

wire! {
    /// What the upscaler layer is doing in one running game.
    pub struct ScalerRuntimeView {
        /// The game.
        pub game: GameId,
        /// The installed backend.
        pub backend: Option<BackendId>,
        /// The card status (`ScalerCardStatus`, see `runtime-types.ts`).
        #[ts(type = "import(\"../api/runtime-types\").ScalerCardStatus")]
        pub status: Value,
    }
}

wire! {
    /// `runtime.poll`: MAKO and the upscaler layer in every running game, in one call.
    pub struct RuntimePoll {
        /// MAKO in running games.
        pub mako: Vec<MakoRuntimeView>,
        /// Upscalers in running games.
        pub upscaler: Vec<ScalerRuntimeView>,
        /// A long write holds the service: this is the previous answer.
        pub stale: bool,
    }
}
