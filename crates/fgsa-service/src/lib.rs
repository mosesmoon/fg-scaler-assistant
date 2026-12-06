//! The application service: one list of games from Steam (with non-Steam shortcuts), Heroic and
//! Lutris, the persisted application state, the import of the two predecessor tools' state and
//! the data-transfer types the user interfaces receive.
//!
//! Layout of the crate:
//!
//! * this file: [`ServiceEnv`] (every input from the machine, injectable), [`AppState`] (the one
//!   persisted state file and its records) and [`Service`] (the read side that later operation
//!   modules extend);
//! * [`games`]: the unified game model ([`games::Game`]), the scan and the merge rule, search,
//!   filter and sort;
//! * [`migrate`]: the one-time import of `mako-assistant` and `scaler-assistant` state;
//! * [`dto`]: the serialisable types sent to the UIs (TypeScript bindings via `ts-rs`);
//! * [`launch_apply`]: the launch-settings layer (MAKO wrapper and `WINEDLLOVERRIDES` entry on
//!   Steam, shortcut, Heroic and Lutris targets) and the machine actions behind it;
//! * [`mako_ops`]: the MAKO operations of the service (status, install, enable, disable, import,
//!   path sync, settings, live state, game start);
//! * [`combo`]: the combination rules of frame generation and upscaling and the options offered
//!   for a game;
//! * [`confirm`]: the plan → confirm → apply flow of an upscaling choice;
//! * [`scaler_ops`]: the upscaler operations (apply, remove, repair, update, downloads, HelixSR
//!   build, takeover, leftovers, live status).

pub mod combo;
pub mod confirm;
pub mod dto;
pub mod games;
pub mod launch_apply;
pub mod mako_extra;
pub mod mako_ops;
pub mod migrate;
pub mod scaler_ops;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use fgsa_core::gpu::{self, Fsr4Pack, Gpu, LegacyFsr4Setting};
use fgsa_core::hostenv::HostEnv;
use fgsa_core::procscan::{self, ProcessInfo};
use fgsa_core::state::{APP_DIR, Dirs, StateError, StateStore};
use fgsa_launchers::heroic_write::EnvRecord;
use fgsa_launchers::{heroic_write, lutris_write};
use fgsa_mako::install::{HostArch, MakoEnv};
use fgsa_scaler::dlloverride::OverrideRecord;
use fgsa_scaler::helixsr::{self, SearchRoot};
use fgsa_steam::discover::SteamInstallation;
use fgsa_updater::manifest::{CompatDb, ComponentEntry};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::dto::{GameDto, ScanSummaryDto, SettingsDto, WarningCode, WarningDto, Working};
use crate::games::{Game, GameId, ScanResult};
use crate::migrate::MigrationReport;

// ---------------------------------------------------------------------------------------------
// Environment
// ---------------------------------------------------------------------------------------------

/// Every input the service reads from the machine. Production code uses
/// [`ServiceEnv::from_system`]; tests point all of it at a temporary folder with
/// [`ServiceEnv::under`].
#[derive(Debug, Clone)]
pub struct ServiceEnv {
    /// The user's home directory (Steam, Heroic and Lutris are found below it).
    pub home: PathBuf,
    /// Flatpak host bridge and environment variables.
    pub host: HostEnv,
    /// XDG config and data homes (`<config>/fg-scaler-assistant`, the old tools' folders, MAKO's
    /// `mako-render`).
    pub dirs: Dirs,
    /// `/proc` (process scan, running games).
    pub proc_root: PathBuf,
    /// `/sys` (GPU detection).
    pub sys_root: PathBuf,
    /// `/` (system files such as `/usr` and `/etc`, used by MAKO detection).
    pub root: PathBuf,
    /// A Steam root to use instead of searching below [`ServiceEnv::home`].
    pub steam_root: Option<PathBuf>,
}

impl ServiceEnv {
    /// The real machine: environment variables, `HOME`, `/proc`, `/sys` and `/`.
    pub fn from_system() -> Self {
        let host = HostEnv::detect();
        let vars: HashMap<String, String> = host.vars.clone();
        let home = vars
            .get("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from("/"));
        Self {
            dirs: Dirs::from_map(&vars, &home),
            home,
            host,
            proc_root: PathBuf::from("/proc"),
            sys_root: PathBuf::from("/sys"),
            root: PathBuf::from("/"),
            steam_root: None,
        }
    }

    /// Everything below `root`: home `root/home` (config `~/.config`, data `~/.local/share`),
    /// `root/proc`, `root/sys` and system root `root/system`; no Flatpak, no variables.
    pub fn under(root: &Path) -> Self {
        let home = root.join("home");
        Self {
            dirs: Dirs::from_map(&HashMap::new(), &home),
            home,
            host: HostEnv::default(),
            proc_root: root.join("proc"),
            sys_root: root.join("sys"),
            root: root.join("system"),
            steam_root: None,
        }
    }

    /// `<config>/fg-scaler-assistant/state.json`.
    pub fn state_path(&self) -> PathBuf {
        self.dirs.app_config().join(STATE_FILE)
    }

    /// The Steam installation: [`ServiceEnv::steam_root`] when set, else the first candidate
    /// below the home directory. `None` when Steam is not installed.
    pub fn steam(&self) -> Option<SteamInstallation> {
        match &self.steam_root {
            Some(root) => root
                .join("steamapps")
                .is_dir()
                .then(|| SteamInstallation::at(root)),
            None => SteamInstallation::discover(&self.home).ok(),
        }
    }

    /// A snapshot of the user's processes.
    pub fn processes(&self) -> Vec<ProcessInfo> {
        procscan::scan(&self.host, &self.proc_root)
    }

    /// The GPUs of the machine.
    pub fn gpus(&self) -> Vec<Gpu> {
        gpu::detect(&self.sys_root)
    }

    /// The environment the MAKO modules read.
    pub fn mako_env(&self) -> MakoEnv {
        let mut env = MakoEnv::new(&self.home);
        env.config_home = self.dirs.config_home.clone();
        env.root = self.root.clone();
        env.host_arch = HostArch::detect(
            &self.proc_root.join("1/exe"),
            &self.root.join("usr/libexec/armada/device-env"),
        );
        env
    }

    /// MAKO's configuration directory (`<config>/mako-render`).
    pub fn mako_config_dir(&self) -> PathBuf {
        fgsa_mako::config::default_config_dir(&self.dirs.config_home)
    }
}

/// The manifest component of MAKO Renderer.
pub const MAKO_COMPONENT: &str = "mako-renderer";

/// Seconds since the Unix epoch (0 when the clock is before it).
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

// ---------------------------------------------------------------------------------------------
// Persisted state
// ---------------------------------------------------------------------------------------------

/// File name of the state inside `<config>/fg-scaler-assistant`.
pub const STATE_FILE: &str = "state.json";
/// Version of the [`AppState`] layout written by this build.
pub const STATE_SCHEMA: u32 = 1;

/// One-time warning: the retrained FSR 4.1 Lossy build changes the picture
/// (Scaler Assistant's `lossy_r2_accepted`).
pub const WARN_FSR4_LOSSY: &str = "fsr4_lossy_r2";
/// One-time warning: FSR 4.1.2 Lite Lossy changes the picture (`lite_lossy_accepted`).
pub const WARN_FSR4_LITE_LOSSY: &str = "fsr4_lite_lossy";

fn current_schema() -> u32 {
    STATE_SCHEMA
}

fn yes() -> bool {
    true
}

/// Deserialises `T`, falling back to its default when the stored value does not fit (used for
/// caches, which must never make the whole state unreadable).
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// True when the state file at `path` has `settings.first_run_done` (a missing or unreadable
/// file does not).
fn state_file_has_first_run_flag(path: &Path) -> bool {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|value| value.pointer("/settings/first_run_done").is_some())
}

/// True when a game is managed or any game has a record: the user has used this tool (or the
/// old ones, whose state was imported).
fn state_is_in_use(state: &AppState) -> bool {
    state
        .games
        .values()
        .any(|record| record.has_managed_content() || !record.is_empty())
}

/// The application state, persisted at `<config>/fg-scaler-assistant/state.json` through
/// [`StateStore`].
///
/// Every struct of the state keeps the fields it does not know in an `extra` map, so a file
/// written by a newer build survives a load and save by this one. Fields added later must have
/// a serde default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppState {
    /// [`STATE_SCHEMA`] of the build that wrote the file.
    #[serde(default = "current_schema")]
    pub schema: u32,
    /// Global settings.
    #[serde(default)]
    pub settings: Settings,
    /// Per-game records, keyed by the game's primary [`GameId`].
    #[serde(default)]
    pub games: BTreeMap<GameId, GameRecord>,
    /// Extra folders to search for downloaded components and HelixSR builds.
    #[serde(default)]
    pub search_roots: SearchRoots,
    /// Scanned game layouts (see [`LayoutCacheEntry`]); dropped when unreadable.
    #[serde(default, deserialize_with = "lenient")]
    pub layout_cache: BTreeMap<GameId, LayoutCacheEntry>,
    /// When the last scan finished (seconds since the epoch).
    #[serde(default)]
    pub last_scan: Option<u64>,
    /// Set once the old tools' state has been imported (or found absent).
    #[serde(default)]
    pub legacy_import: Option<LegacyImport>,
    /// Fields this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            schema: STATE_SCHEMA,
            settings: Settings::default(),
            games: BTreeMap::new(),
            search_roots: SearchRoots::default(),
            layout_cache: BTreeMap::new(),
            last_scan: None,
            legacy_import: None,
            extra: Map::new(),
        }
    }
}

impl AppState {
    /// The record stored under exactly this id.
    pub fn record(&self, id: &GameId) -> Option<&GameRecord> {
        self.games.get(id)
    }

    /// The record under exactly this id, created empty when missing.
    pub fn record_mut(&mut self, id: &GameId) -> &mut GameRecord {
        self.games.entry(id.clone()).or_default()
    }

    /// The record of a game: under its primary id, else under the id of one of its sources (a
    /// game whose primary id changed, e.g. a shortcut that is now merged with a Heroic game).
    pub fn record_for(&self, game: &Game) -> Option<&GameRecord> {
        game.ids().find_map(|id| self.games.get(id))
    }

    /// The record of a game for writing. A record found under a source id is moved to the
    /// primary id first, so writes always land under [`Game::id`].
    pub fn record_for_mut(&mut self, game: &Game) -> &mut GameRecord {
        if !self.games.contains_key(&game.id)
            && let Some(alias) = game
                .ids()
                .skip(1)
                .find(|id| self.games.contains_key(*id))
                .cloned()
            && let Some(record) = self.games.remove(&alias)
        {
            self.games.insert(game.id.clone(), record);
        }
        self.games.entry(game.id.clone()).or_default()
    }

    /// Removes records that hold nothing.
    pub fn prune_empty(&mut self) {
        self.games.retain(|_, record| !record.is_empty());
    }

    /// True when the file was written by a newer build (its unknown fields are kept).
    pub fn is_newer_schema(&self) -> bool {
        self.schema > STATE_SCHEMA
    }
}

/// Interface theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Theme {
    /// Follow the desktop.
    #[default]
    Auto,
    /// Dark.
    Dark,
    /// Light.
    Light,
}

impl Theme {
    /// The stored name (`auto`, `dark`, `light`).
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Auto => "auto",
            Theme::Dark => "dark",
            Theme::Light => "light",
        }
    }

    /// A stored name; `None` for anything else.
    pub fn parse(text: &str) -> Option<Theme> {
        match text {
            "auto" => Some(Theme::Auto),
            "dark" => Some(Theme::Dark),
            "light" => Some(Theme::Light),
            _ => None,
        }
    }
}

impl From<String> for Theme {
    fn from(text: String) -> Self {
        Theme::parse(&text).unwrap_or_default()
    }
}

impl From<Theme> for String {
    fn from(theme: Theme) -> Self {
        theme.as_str().to_owned()
    }
}

/// Which FSR 4.1 build to use: automatic by GPU, a fixed pack, AMD's own DLL, or one of the
/// two-way choices of older Scaler Assistant releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Fsr4PackSetting {
    /// Chosen by GPU.
    #[default]
    Auto,
    /// A fixed modified-DLL pack.
    Pack(Fsr4Pack),
    /// AMD's own FSR 4.1 (RDNA 4).
    Native,
    /// An old two-way choice, resolved against the GPU when used.
    Legacy(LegacyFsr4Setting),
}

impl Fsr4PackSetting {
    /// The stored name (`auto`, `rx7000`, ..., `native`, `dgpu`, `igpu`).
    pub fn as_str(self) -> &'static str {
        match self {
            Fsr4PackSetting::Auto => "auto",
            Fsr4PackSetting::Pack(pack) => pack.as_str(),
            Fsr4PackSetting::Native => "native",
            Fsr4PackSetting::Legacy(LegacyFsr4Setting::Dgpu) => "dgpu",
            Fsr4PackSetting::Legacy(LegacyFsr4Setting::Igpu) => "igpu",
        }
    }

    /// A stored name; `None` for anything else.
    pub fn parse(text: &str) -> Option<Fsr4PackSetting> {
        let pack = |p| Some(Fsr4PackSetting::Pack(p));
        match text {
            "auto" => Some(Fsr4PackSetting::Auto),
            "rx7000" => pack(Fsr4Pack::Rx7000),
            "rx6000" => pack(Fsr4Pack::Rx6000),
            "igpu_rdna2" => pack(Fsr4Pack::IgpuRdna2),
            "igpu_rdna3" => pack(Fsr4Pack::IgpuRdna3),
            "native" => Some(Fsr4PackSetting::Native),
            "dgpu" => Some(Fsr4PackSetting::Legacy(LegacyFsr4Setting::Dgpu)),
            "igpu" => Some(Fsr4PackSetting::Legacy(LegacyFsr4Setting::Igpu)),
            _ => None,
        }
    }

    /// The pack to use on this GPU; `None` means AMD's own DLL (RDNA 4 or [`Self::Native`]).
    pub fn resolve(self, gpu: Option<&Gpu>) -> Option<Fsr4Pack> {
        match self {
            Fsr4PackSetting::Auto => gpu::fsr4_pack(gpu),
            Fsr4PackSetting::Pack(pack) => Some(pack),
            Fsr4PackSetting::Native => None,
            Fsr4PackSetting::Legacy(setting) => Some(gpu::legacy_fsr4_pack(setting, gpu)),
        }
    }
}

impl From<String> for Fsr4PackSetting {
    fn from(text: String) -> Self {
        Fsr4PackSetting::parse(&text).unwrap_or_default()
    }
}

impl From<Fsr4PackSetting> for String {
    fn from(setting: Fsr4PackSetting) -> Self {
        setting.as_str().to_owned()
    }
}

/// The key of a one-time warning the user accepted (see [`WARN_FSR4_LOSSY`] and friends; later
/// tasks add their own keys). Kept as text so keys of newer builds survive.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WarningKey(pub String);

impl WarningKey {
    /// A key from text.
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    /// The key text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Global settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// UI language code (`zh_TW`, `en`, ...); `None` follows the system.
    #[serde(default)]
    pub language: Option<String>,
    /// Interface theme.
    #[serde(default)]
    pub theme: Theme,
    /// Show the game-start overlay.
    #[serde(default = "yes")]
    pub overlay: bool,
    /// The HelixSR folder in use.
    #[serde(default)]
    pub helixsr_folder: Option<PathBuf>,
    /// FSR 4.1 build override.
    #[serde(default)]
    pub fsr4_pack: Fsr4PackSetting,
    /// One-time warnings accepted for every game.
    #[serde(default)]
    pub accepted_warnings: BTreeSet<WarningKey>,
    /// The first-run guide has been finished (or skipped). A state file written before this
    /// field existed counts as "done" when a game is managed or any game record exists, so
    /// users of an older state do not see the guide ([`Service::open`]).
    #[serde(default)]
    pub first_run_done: bool,
    /// Fields this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            theme: Theme::Auto,
            overlay: true,
            helixsr_folder: None,
            fsr4_pack: Fsr4PackSetting::Auto,
            accepted_warnings: BTreeSet::new(),
            first_run_done: false,
            extra: Map::new(),
        }
    }
}

/// Folders searched in addition to this tool's own download folders (e.g. the old Scaler
/// Assistant's, registered by the import instead of moving files).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchRoots {
    /// Extra component libraries (`<data>/scaler-assistant/components`).
    #[serde(default)]
    pub components: Vec<PathBuf>,
    /// Extra HelixSR download folders (`<data>/scaler-assistant/helixsr`).
    #[serde(default)]
    pub helixsr: Vec<PathBuf>,
    /// Fields this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The state's record of the one-time import of the old tools' state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyImport {
    /// When it ran (seconds since the epoch).
    pub at: u64,
    /// A MAKO Assistant state file was found.
    #[serde(default)]
    pub mako_assistant: bool,
    /// A Scaler Assistant state file was found.
    #[serde(default)]
    pub scaler_assistant: bool,
    /// Fields this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What the user and the operations keep for one game.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GameRecord {
    /// Last known title (shown while the game cannot be found).
    #[serde(default)]
    pub title: Option<String>,
    /// Last known install folder.
    #[serde(default)]
    pub install_dir: Option<PathBuf>,
    /// Set while this tool manages MAKO for the game.
    #[serde(default)]
    pub mako: Option<MakoManaged>,
    /// Launch-setting changes made by this tool, keyed by the write target's source id
    /// (`steam:..`, `shortcut:..`, `heroic:..`, `lutris:..`).
    #[serde(default)]
    pub launch: BTreeMap<GameId, LaunchRecords>,
    /// The OptiScaler file name the user picked (`None`: automatic).
    #[serde(default)]
    pub optiscaler_name: Option<String>,
    /// The source the user chose as write target (`None`: the default rule, see
    /// [`games`](crate::games#merging-and-the-write-target)).
    #[serde(default)]
    pub write_target: Option<GameId>,
    /// The game folder the user picked (wins over the detected one).
    #[serde(default)]
    pub manual_folder: Option<PathBuf>,
    /// One-time warnings accepted for this game.
    #[serde(default)]
    pub accepted_warnings: BTreeSet<WarningKey>,
    /// Fields this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl GameRecord {
    /// True when the record holds nothing worth keeping.
    pub fn is_empty(&self) -> bool {
        self.mako.is_none()
            && self.launch.values().all(LaunchRecords::is_empty)
            && self.optiscaler_name.is_none()
            && self.write_target.is_none()
            && self.manual_folder.is_none()
            && self.accepted_warnings.is_empty()
            && self.extra.is_empty()
    }

    /// True when this tool changed something for the game that may need undoing (MAKO managed
    /// or a launch-setting record), so the game stays listed even when it cannot be found.
    pub fn has_managed_content(&self) -> bool {
        self.mako.is_some() || self.launch.values().any(|r| !r.is_empty())
    }

    /// The launch records of a write target.
    pub fn launch_for(&self, target: &GameId) -> Option<&LaunchRecords> {
        self.launch.get(target)
    }

    /// The launch records of a write target, created empty when missing.
    pub fn launch_for_mut(&mut self, target: &GameId) -> &mut LaunchRecords {
        self.launch.entry(target.clone()).or_default()
    }
}

/// MAKO managed by this tool for a game (MAKO Assistant's `managed[appid]`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MakoManaged {
    /// The game's profile in `conf.toml` (`None` when no executable was found).
    #[serde(default)]
    pub profile: Option<String>,
    /// The executables the profile was made for.
    #[serde(default)]
    pub executables: Vec<PathBuf>,
    /// The install folder at the time.
    #[serde(default)]
    pub install_dir: Option<PathBuf>,
    /// Fields this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The launch-setting changes made on one write target.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LaunchRecords {
    /// How the MAKO wrapper was added.
    #[serde(default)]
    pub mako_wrapper: Option<StoredRecord>,
    /// How the `WINEDLLOVERRIDES` entry for OptiScaler (or another proxy DLL) was added.
    #[serde(default)]
    pub dll_override: Option<StoredRecord>,
    /// Fields this build does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl LaunchRecords {
    /// True when no record is kept.
    pub fn is_empty(&self) -> bool {
        self.mako_wrapper.is_none() && self.dll_override.is_none() && self.extra.is_empty()
    }
}

/// What kind of record a [`StoredRecord`] holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum RecordKind {
    /// [`fgsa_scaler::dlloverride::OverrideRecord`]: a `WINEDLLOVERRIDES` change in Steam or
    /// shortcut launch options.
    SteamOverride,
    /// A wrapper change in Steam or shortcut launch options (MAKO; the format is defined by the
    /// operation that writes it).
    SteamWrapper,
    /// [`fgsa_launchers::heroic_write::EnvRecord`]: a `WINEDLLOVERRIDES` change in a Heroic or
    /// Lutris game's environment.
    LauncherEnv,
    /// [`fgsa_launchers::heroic_write::WrapperRecord`].
    HeroicWrapper,
    /// [`fgsa_launchers::lutris_write::WrapperRecord`].
    LutrisWrapper,
    /// A kind written by a newer build, kept as it is.
    Other(String),
}

impl RecordKind {
    /// The stored name.
    pub fn as_str(&self) -> &str {
        match self {
            RecordKind::SteamOverride => "steam_override",
            RecordKind::SteamWrapper => "steam_wrapper",
            RecordKind::LauncherEnv => "launcher_env",
            RecordKind::HeroicWrapper => "heroic_wrapper",
            RecordKind::LutrisWrapper => "lutris_wrapper",
            RecordKind::Other(text) => text,
        }
    }
}

impl From<String> for RecordKind {
    fn from(text: String) -> Self {
        match text.as_str() {
            "steam_override" => RecordKind::SteamOverride,
            "steam_wrapper" => RecordKind::SteamWrapper,
            "launcher_env" => RecordKind::LauncherEnv,
            "heroic_wrapper" => RecordKind::HeroicWrapper,
            "lutris_wrapper" => RecordKind::LutrisWrapper,
            _ => RecordKind::Other(text),
        }
    }
}

impl From<RecordKind> for String {
    fn from(kind: RecordKind) -> Self {
        kind.as_str().to_owned()
    }
}

/// A launch-setting record kept opaque in the state, with a typed tag saying how to read it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredRecord {
    /// What `value` is.
    pub kind: RecordKind,
    /// The record as JSON.
    pub value: Value,
}

impl StoredRecord {
    /// Wraps any serialisable record.
    pub fn encode<T: Serialize>(kind: RecordKind, record: &T) -> Result<Self, serde_json::Error> {
        Ok(Self {
            kind,
            value: serde_json::to_value(record)?,
        })
    }

    /// Reads the record back as `T`.
    pub fn decode<T: DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_value(self.value.clone())
    }

    /// A Steam / shortcut launch-option `WINEDLLOVERRIDES` record.
    pub fn steam_override(record: &OverrideRecord) -> Result<Self, serde_json::Error> {
        Self::encode(RecordKind::SteamOverride, record)
    }

    /// A Heroic / Lutris environment record.
    pub fn launcher_env(record: &EnvRecord) -> Result<Self, serde_json::Error> {
        Self::encode(RecordKind::LauncherEnv, record)
    }

    /// A Heroic wrapper record.
    pub fn heroic_wrapper(record: &heroic_write::WrapperRecord) -> Result<Self, serde_json::Error> {
        Self::encode(RecordKind::HeroicWrapper, record)
    }

    /// A Lutris wrapper record.
    pub fn lutris_wrapper(record: &lutris_write::WrapperRecord) -> Result<Self, serde_json::Error> {
        Self::encode(RecordKind::LutrisWrapper, record)
    }
}

/// Modification time of one folder at the time a layout was scanned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirStamp {
    /// The folder.
    pub path: PathBuf,
    /// Nanoseconds since the epoch; `None` when the folder could not be read.
    pub mtime_ns: Option<u64>,
}

impl DirStamp {
    /// The current stamp of `path`.
    pub fn of(path: &Path) -> Self {
        let mtime_ns = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| u64::try_from(d.as_nanos()).ok());
        Self {
            path: path.to_path_buf(),
            mtime_ns,
        }
    }

    /// True when the folder still has the recorded modification time.
    pub fn is_current(&self) -> bool {
        self.mtime_ns.is_some() && *self == DirStamp::of(&self.path)
    }
}

/// A cached scan of one game folder: the layout and the other tools' installs found in it.
///
/// It is valid while the layout version, the detection version, the folder and every stamp are
/// unchanged. The stamps
/// cover the game folder, the `.exe` folder and the folders of the game's FSR 3.1 DLLs (where
/// installs place or replace files).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutCacheEntry {
    /// `fgsa_scaler::layout::LAYOUT_VERSION` of the scan.
    pub version: u32,
    /// The folder scanned.
    pub folder: PathBuf,
    /// Modification times at scan time.
    pub stamps: Vec<DirStamp>,
    /// The `GameLayout` as JSON.
    pub layout: Value,
    /// The `Vec<ForeignInstall>` as JSON.
    #[serde(default)]
    pub foreign: Value,
    /// `fgsa_scaler::foreign::DETECTION_VERSION` the installs were detected with (0 in entries
    /// written before the field existed).
    #[serde(default)]
    pub foreign_version: u32,
}

// ---------------------------------------------------------------------------------------------
// Service
// ---------------------------------------------------------------------------------------------

/// Errors of the service.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// The state file could not be read or written.
    #[error(transparent)]
    State(#[from] StateError),
    /// No game with this id in the last scan.
    #[error("unknown game {0}")]
    UnknownGame(GameId),
    /// The write target is not one of the game's sources.
    #[error("{target} is not a source of {game}")]
    InvalidWriteTarget {
        /// The game.
        game: GameId,
        /// The requested target.
        target: GameId,
    },
    /// The folder does not exist.
    #[error("folder not found: {0}")]
    FolderMissing(PathBuf),
}

/// Why [`Service::change_write_target`] did not change the write target.
#[derive(Debug, thiserror::Error)]
pub enum TargetChangeError {
    /// The game or the target is not known, or the state could not be saved.
    #[error(transparent)]
    Service(#[from] ServiceError),
    /// A target's launch settings cannot be written now, or moving the fragments failed.
    #[error(transparent)]
    Launch(#[from] launch_apply::LaunchError),
}

/// What [`Service::change_write_target`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct TargetChange {
    /// The game.
    pub game: GameId,
    /// The write target before.
    pub old: GameId,
    /// The write target now.
    pub new: GameId,
    /// What moved from the old target to the new one.
    pub migration: launch_apply::TargetMigration,
}

/// The application service: holds the environment, the state and the last scan.
///
/// Operation modules extend it with their own `impl Service` blocks; they read and write
/// per-game data through [`Service::state_mut`] / [`AppState::record_for_mut`] and persist with
/// [`Service::save`] (or [`Service::update_state`]).
pub struct Service {
    env: ServiceEnv,
    store: StateStore<AppState>,
    state: AppState,
    compat: CompatDb,
    scan: Option<ScanResult>,
    migration: Option<MigrationReport>,
    notices: Vec<WarningDto>,
    working: BTreeMap<GameId, Working>,
    actions: Arc<dyn launch_apply::SystemActions>,
    mako_backends: mako_ops::MakoBackends,
    mako_component: Option<ComponentEntry>,
    scaler: scaler_ops::ScalerState,
    mako_sync: Vec<mako_ops::MakoSyncChange>,
    steam_close_allowed: bool,
}

impl Service {
    /// Loads the state (a corrupt file is moved aside and reported), imports the old tools'
    /// state once, and saves when the import ran.
    pub fn open(env: ServiceEnv) -> Result<Self, ServiceError> {
        let store: StateStore<AppState> = StateStore::new(env.state_path());
        let loaded = store.load()?;
        let mut notices = Vec::new();
        if loaded.was_corrupt {
            notices.push(WarningDto::new(WarningCode::StateWasReset).path(store.path()));
        }
        let mut state = loaded.value;
        let mut migration = None;
        let had_first_run_field = state_file_has_first_run_flag(store.path());
        if state.legacy_import.is_none() {
            migration = Some(migrate::import_legacy(&env, &mut state));
            store.save(&state)?;
        }
        if !had_first_run_field && !state.settings.first_run_done && state_is_in_use(&state) {
            // A state from before the flag with a game managed or recorded: not a first run.
            state.settings.first_run_done = true;
            store.save(&state)?;
        }
        // The bundled manifest and compatibility database are what `refresh_manifests` falls back
        // to; using them from the start means the MAKO Renderer component is known before the
        // first refresh.
        let scaler = scaler_ops::ScalerState::system(&env);
        Ok(Self {
            actions: Arc::new(launch_apply::RealActions::new(&env)),
            mako_backends: mako_ops::MakoBackends::system(&env),
            mako_component: scaler.manifest.components.get(MAKO_COMPONENT).cloned(),
            compat: CompatDb::parse(scaler_ops::BUNDLED_COMPAT).unwrap_or_default(),
            scaler,
            env,
            store,
            state,
            scan: None,
            migration,
            notices,
            working: BTreeMap::new(),
            mako_sync: Vec::new(),
            steam_close_allowed: true,
        })
    }

    /// Whether this client may close Steam (default `true`). With `false` (Game Mode, where
    /// the Steam client is the shell) the service never plans or asks for a Steam close:
    /// plans omit the `CloseSteam` step and confirmation, operations that would need Steam
    /// closed fail up front with the launch layer's "Steam must be closed" error, and
    /// [`Service::shutdown_steam`] and [`Service::close_steam_and_retry`] are refused.
    pub fn set_steam_close_allowed(&mut self, allowed: bool) {
        self.steam_close_allowed = allowed;
    }

    /// See [`Service::set_steam_close_allowed`].
    pub fn steam_close_allowed(&self) -> bool {
        self.steam_close_allowed
    }

    /// The environment.
    pub fn env(&self) -> &ServiceEnv {
        &self.env
    }

    /// The state.
    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// The state for changing; call [`Service::save`] afterwards.
    pub fn state_mut(&mut self) -> &mut AppState {
        &mut self.state
    }

    /// Writes the state file.
    pub fn save(&self) -> Result<(), ServiceError> {
        Ok(self.store.save(&self.state)?)
    }

    /// Changes the state and saves it.
    pub fn update_state<R>(
        &mut self,
        change: impl FnOnce(&mut AppState) -> R,
    ) -> Result<R, ServiceError> {
        let result = change(&mut self.state);
        self.save()?;
        Ok(result)
    }

    /// The compatibility database used by scans.
    pub fn compat(&self) -> &CompatDb {
        &self.compat
    }

    /// Replaces the compatibility database (takes effect with the next scan).
    pub fn set_compat(&mut self, compat: CompatDb) {
        self.compat = compat;
    }

    /// What the one-time import did when this service was opened (`None` when it had already
    /// run before).
    pub fn migration_report(&self) -> Option<&MigrationReport> {
        self.migration.as_ref()
    }

    /// Scans every launcher, updates the layout cache and the scan time, and saves the state.
    /// Afterwards the executables of the games MAKO is managed for are synced
    /// ([`Service::mako_sync_paths`]; nothing happens without MAKO's configuration or managed
    /// games); what that changed is in [`Service::summary`]'s `mako_sync`. A failure of that
    /// sync does not fail the scan.
    pub fn scan(&mut self) -> Result<&ScanResult, ServiceError> {
        self.scan_with_progress(&mut |_| {})
    }

    /// [`Service::scan`], reporting each phase to `progress`: Steam, Heroic, Lutris, one
    /// `Layouts` report per game inspected, then `Done`.
    pub fn scan_with_progress(
        &mut self,
        progress: &mut dyn FnMut(games::ScanStage),
    ) -> Result<&ScanResult, ServiceError> {
        let result = self.scan_games(progress)?;
        self.mako_sync = match self.sync_paths_in(Some(&result)) {
            Ok(changes) => changes,
            Err(error) => {
                log::warn!("MAKO's executables could not be synced after the scan: {error}");
                Vec::new()
            }
        };
        progress(games::ScanStage::Done);
        Ok(self.scan.insert(result))
    }

    /// The last scan, if any.
    pub fn last_scan(&self) -> Option<&ScanResult> {
        self.scan.as_ref()
    }

    /// A game of the last scan.
    pub fn game(&self, id: &GameId) -> Option<&Game> {
        self.scan.as_ref()?.games.iter().find(|g| &g.id == id)
    }

    /// The games of the last scan for the UI, with their current status (launch settings, MAKO
    /// profiles, installs and running state are read fresh; folders are not rescanned). Empty
    /// before the first scan. Sorted in the default order ([`games::sort_default`]).
    pub fn games(&self) -> Vec<GameDto> {
        let Some(scan) = &self.scan else {
            return Vec::new();
        };
        let ctx = dto::DtoContext::gather(&self.env, &self.state, &scan.games)
            .with_live_options(self.live_launch_options())
            .with_scaler(self.scaler_dto_data());
        let mut list: Vec<GameDto> = scan
            .games
            .iter()
            .map(|game| dto::game_dto(game, &ctx, &self.state, self.working.get(&game.id)))
            .collect();
        games::sort_default(&mut list);
        list
    }

    /// One game for the UI.
    pub fn game_dto(&self, id: &GameId) -> Option<GameDto> {
        let game = self.game(id)?;
        let ctx = dto::DtoContext::gather(&self.env, &self.state, std::slice::from_ref(game))
            .with_live_options(self.live_launch_options())
            .with_scaler(self.scaler_dto_data());
        Some(dto::game_dto(game, &ctx, &self.state, self.working.get(id)))
    }

    /// Counts, launcher presence and warnings of the last scan for the list header.
    pub fn summary(&self) -> ScanSummaryDto {
        let games = self.games();
        let mut warnings = self.notices.clone();
        if let Some(scan) = &self.scan {
            warnings.extend(scan.warnings.iter().cloned());
        }
        let mut summary = dto::summary(
            self.scan.as_ref(),
            &games,
            warnings,
            dto::mako_installed(&self.env),
        );
        summary.mako_sync.clone_from(&self.mako_sync);
        summary
    }

    /// The settings for the UI.
    pub fn settings(&self) -> SettingsDto {
        SettingsDto::from_state(&self.state)
    }

    /// Marks a game as busy (installing, removing, ...); its card shows
    /// [`dto::CardStatus::Working`] until [`Service::clear_working`].
    pub fn set_working(&mut self, id: GameId, working: Working) {
        self.working.insert(id, working);
    }

    /// Ends a busy state.
    pub fn clear_working(&mut self, id: &GameId) {
        self.working.remove(id);
    }

    /// Sets (or with `None` clears) the folder the user picked for a game, and saves. Takes
    /// effect with the next scan.
    pub fn set_manual_folder(
        &mut self,
        id: &GameId,
        folder: Option<PathBuf>,
    ) -> Result<(), ServiceError> {
        if let Some(folder) = &folder
            && !folder.is_dir()
        {
            return Err(ServiceError::FolderMissing(folder.clone()));
        }
        let game = self.game(id).cloned();
        let record = match &game {
            Some(game) => self.state.record_for_mut(game),
            None => self.state.record_mut(id),
        };
        record.manual_folder = folder;
        self.state.prune_empty();
        self.save()
    }

    /// Sets (or with `None` resets to the default rule) the write target of a game, and saves.
    /// The target must be one of the game's sources in the last scan. Takes effect with the next
    /// scan.
    pub fn set_write_target(
        &mut self,
        id: &GameId,
        target: Option<GameId>,
    ) -> Result<(), ServiceError> {
        let game = self
            .game(id)
            .cloned()
            .ok_or_else(|| ServiceError::UnknownGame(id.clone()))?;
        if let Some(target) = &target
            && !game.sources.iter().any(|s| &s.id == target)
        {
            return Err(ServiceError::InvalidWriteTarget {
                game: id.clone(),
                target: target.clone(),
            });
        }
        self.state.record_for_mut(&game).write_target = target;
        self.state.prune_empty();
        self.save()
    }

    /// Changes the write target of a game in one operation: refuses at once when the launch
    /// settings of the old or the new target cannot be written now (Steam without a reachable
    /// client, a running Heroic or Lutris), then records the choice, scans again, and moves this
    /// tool's launch fragments (the MAKO wrapper, the `WINEDLLOVERRIDES` entry) from the old
    /// target to the new one ([`Service::migrate_write_target`]). A refusal changes nothing; if
    /// moving the fragments fails after that, the choice stays (and the error says what
    /// failed: `launch.migrate_target` with the old target can be tried again).
    ///
    /// `games.set_write_target` and `launch.migrate_target` still do the two halves alone.
    pub fn change_write_target(
        &mut self,
        id: &GameId,
        new_target: &GameId,
    ) -> Result<TargetChange, TargetChangeError> {
        let game = self
            .game(id)
            .cloned()
            .ok_or_else(|| ServiceError::UnknownGame(id.clone()))?;
        let new_source =
            game.source(new_target)
                .ok_or_else(|| ServiceError::InvalidWriteTarget {
                    game: id.clone(),
                    target: new_target.clone(),
                })?;
        let old_source = game
            .write_target()
            .ok_or(launch_apply::LaunchError::NoWriteTarget)?;
        let old = old_source.id.clone();
        {
            let ctx = launch_apply::LaunchContext::new(&self.env, self.actions.as_ref());
            launch_apply::check_source_writable(&ctx, old_source)?;
            launch_apply::check_source_writable(&ctx, new_source)?;
        }
        self.set_write_target(id, Some(new_target.clone()))?;
        self.rescan_keeping_sync()?;
        let migration = self.migrate_write_target(id, &old)?;
        Ok(TargetChange {
            game: id.clone(),
            old,
            new: new_target.clone(),
            migration,
        })
    }

    /// The scan itself: every launcher, the layout cache, the warnings; the state is saved.
    fn scan_games(
        &mut self,
        progress: &mut dyn FnMut(games::ScanStage),
    ) -> Result<ScanResult, ServiceError> {
        let mut result =
            games::scan_with_progress(&self.env, &mut self.state, &self.compat, progress);
        result
            .warnings
            .extend(scaler_ops::interrupted_installs(&result.games));
        self.save()?;
        Ok(result)
    }

    /// A scan of every launcher that leaves the MAKO sync changes of the last full scan alone.
    fn rescan_keeping_sync(&mut self) -> Result<(), ServiceError> {
        self.scan = Some(self.scan_games(&mut |_| {})?);
        Ok(())
    }

    /// Where to look for HelixSR folders: the usual places plus the registered extra roots.
    pub fn helixsr_roots(&self) -> Vec<SearchRoot> {
        let mut roots = helixsr::default_roots(&self.env.home, &self.env.dirs.data_home);
        roots.extend(
            self.state
                .search_roots
                .helixsr
                .iter()
                .map(|path| SearchRoot {
                    path: path.clone(),
                    depth: 1,
                }),
        );
        roots
    }

    /// This tool's own data folder (`<data>/fg-scaler-assistant`).
    pub fn data_dir(&self) -> PathBuf {
        self.env.dirs.data_home.join(APP_DIR)
    }
}
