//! One-time import of the predecessor tools' state.
//!
//! [`import_legacy`] reads, when present, `<config>/mako-assistant/state.json` (MAKO Assistant)
//! and `<config>/scaler-assistant/state.json` (Scaler Assistant; when it is missing, its former
//! name `<config>/helixsr-assistant/state.json`, as Scaler Assistant's own `_migrate` does).
//! The old files are only read, never changed. The import runs once: it records
//! [`AppState::legacy_import`] and does nothing while that is set.
//!
//! Shapes read (both tools are Steam-only; app ids become `steam:<appid>`):
//!
//! * MAKO Assistant: `managed: {"<appid>": {name, install_dir, executables: [..], profile}}`,
//!   `language`, `theme` (`auto`/`dark`/`light`), `overlay` (bool). `games` and `scanned` are
//!   caches.
//! * Scaler Assistant: `language`, `theme`, `overlay`, `helixsr_folder`, `fsr4_build`
//!   (`auto`, a pack name, `native`, or the old `dgpu`/`igpu`), `opti_names: {"<appid>": name}`,
//!   `launch: {"<appid>": OverrideRecord}`, `lossy_r2_accepted`, `lite_lossy_accepted`.
//!   `games`, `scanned`, `layout_version`, `helixsr_searched`, `offered_folders` and the
//!   superseded `lossy_accepted` are not needed.
//!
//! When both tools set a preference (language, theme, overlay) the more recently modified file
//! wins (MAKO Assistant on a tie). The old download folders `<data>/scaler-assistant/components`
//! and `<data>/scaler-assistant/helixsr` are registered as extra search roots instead of moving
//! files.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use fgsa_scaler::dlloverride::OverrideRecord;
use fgsa_scaler::naming;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

use crate::games::GameId;
use crate::{
    AppState, Fsr4PackSetting, LegacyImport, MakoManaged, ServiceEnv, StoredRecord, Theme,
    WARN_FSR4_LITE_LOSSY, WARN_FSR4_LOSSY, WarningKey, unix_now,
};

/// A predecessor tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum LegacyTool {
    /// MAKO Assistant.
    MakoAssistant,
    /// Scaler Assistant.
    ScalerAssistant,
}

/// What became of an old state file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum SourceStatus {
    /// Not present.
    Missing,
    /// Read.
    Read,
    /// Present but could not be read.
    Unreadable,
    /// Not a JSON object.
    Malformed,
}

/// One old state file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct LegacySource {
    /// The tool.
    pub tool: LegacyTool,
    /// The file.
    pub path: PathBuf,
    /// What became of it.
    pub status: SourceStatus,
}

/// One thing the import looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum ImportItem {
    /// UI language.
    Language,
    /// Theme.
    Theme,
    /// Game-start overlay.
    Overlay,
    /// HelixSR folder.
    HelixSrFolder,
    /// FSR 4.1 build choice.
    Fsr4Pack,
    /// A game whose MAKO setup the tool managed.
    MakoGame {
        /// The game.
        game: GameId,
    },
    /// A game's OptiScaler file name.
    OptiScalerName {
        /// The game.
        game: GameId,
    },
    /// A game's `WINEDLLOVERRIDES` launch-option record.
    LaunchRecord {
        /// The game.
        game: GameId,
    },
    /// An accepted one-time warning.
    AcceptedWarning {
        /// The warning key.
        key: String,
    },
    /// A component folder registered as search root.
    ComponentRoot {
        /// The folder.
        path: PathBuf,
    },
    /// A HelixSR folder registered as search root.
    HelixSrRoot {
        /// The folder.
        path: PathBuf,
    },
    /// Any other field of the old file.
    Field {
        /// The field name.
        name: String,
    },
}

/// Why something was not imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum SkipReason {
    /// The other tool's newer value was used.
    Superseded {
        /// The tool whose value won.
        by: LegacyTool,
    },
    /// The new state already has a value.
    AlreadySet,
    /// The value has the wrong type or an unknown value.
    InvalidValue,
    /// The folder it names does not exist.
    PathMissing,
    /// A cache or flag the new tool does not need.
    NotNeeded,
    /// A field the import does not know.
    UnknownField,
}

/// Something imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct ImportedItem {
    /// Where it came from.
    pub tool: LegacyTool,
    /// What.
    pub item: ImportItem,
}

/// Something not imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct SkippedItem {
    /// Where it came from.
    pub tool: LegacyTool,
    /// What.
    pub item: ImportItem,
    /// Why not.
    pub reason: SkipReason,
}

/// What [`import_legacy`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct MigrationReport {
    /// The import had already run; nothing was looked at.
    pub already_done: bool,
    /// The old state files.
    pub sources: Vec<LegacySource>,
    /// What was imported.
    pub imported: Vec<ImportedItem>,
    /// What was not, and why.
    pub skipped: Vec<SkippedItem>,
}

impl MigrationReport {
    fn imported(&mut self, tool: LegacyTool, item: ImportItem) {
        self.imported.push(ImportedItem { tool, item });
    }

    fn skipped(&mut self, tool: LegacyTool, item: ImportItem, reason: SkipReason) {
        self.skipped.push(SkippedItem { tool, item, reason });
    }

    /// True when nothing was imported.
    pub fn nothing_imported(&self) -> bool {
        self.imported.is_empty()
    }
}

/// An old state file that was read.
struct Legacy {
    tool: LegacyTool,
    data: Map<String, Value>,
    modified: u128,
}

fn read_legacy(tool: LegacyTool, path: &Path, report: &mut MigrationReport) -> Option<Legacy> {
    let status = |status| LegacySource {
        tool,
        path: path.to_path_buf(),
        status,
    };
    if !path.is_file() {
        report.sources.push(status(SourceStatus::Missing));
        return None;
    }
    let Ok(bytes) = std::fs::read(path) else {
        report.sources.push(status(SourceStatus::Unreadable));
        return None;
    };
    let Ok(Value::Object(data)) = serde_json::from_slice::<Value>(&bytes) else {
        report.sources.push(status(SourceStatus::Malformed));
        return None;
    };
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    report.sources.push(status(SourceStatus::Read));
    Some(Legacy {
        tool,
        data,
        modified,
    })
}

/// The tools' files, the most recently modified first (MAKO Assistant first on a tie).
fn by_recency<'a>(files: &[&'a Legacy]) -> Vec<&'a Legacy> {
    let mut sorted = files.to_vec();
    sorted.sort_by_key(|f| std::cmp::Reverse(f.modified));
    sorted
}

/// Imports one preference set by possibly both tools: the newest valid value wins.
fn import_preference<T>(
    files: &[&Legacy],
    key: &str,
    item: ImportItem,
    parse: impl Fn(&Value) -> Option<T>,
    mut apply: impl FnMut(T),
    report: &mut MigrationReport,
) {
    let mut winner: Option<LegacyTool> = None;
    for file in by_recency(files) {
        let Some(value) = file.data.get(key) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        match (winner, parse(value)) {
            (_, None) => report.skipped(file.tool, item.clone(), SkipReason::InvalidValue),
            (Some(by), Some(_)) => {
                report.skipped(file.tool, item.clone(), SkipReason::Superseded { by })
            }
            (None, Some(parsed)) => {
                apply(parsed);
                winner = Some(file.tool);
                report.imported(file.tool, item.clone());
            }
        }
    }
}

fn steam_id(key: &str) -> Option<GameId> {
    key.trim()
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .map(GameId::steam)
}

fn path_list(value: Option<&Value>) -> Vec<PathBuf> {
    value
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

fn import_managed(file: &Legacy, state: &mut AppState, report: &mut MigrationReport) {
    let tool = file.tool;
    let Some(managed) = file.data.get("managed") else {
        return;
    };
    let Some(managed) = managed.as_object() else {
        report.skipped(
            tool,
            ImportItem::Field {
                name: "managed".into(),
            },
            SkipReason::InvalidValue,
        );
        return;
    };
    for (key, value) in managed {
        let Some(game) = steam_id(key) else {
            report.skipped(
                tool,
                ImportItem::Field {
                    name: format!("managed.{key}"),
                },
                SkipReason::InvalidValue,
            );
            continue;
        };
        let item = ImportItem::MakoGame { game: game.clone() };
        let Some(entry) = value.as_object() else {
            report.skipped(tool, item, SkipReason::InvalidValue);
            continue;
        };
        let record = state.record_mut(&game);
        if record.mako.is_some() {
            report.skipped(tool, item, SkipReason::AlreadySet);
            continue;
        }
        let install_dir = entry
            .get("install_dir")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        record.mako = Some(MakoManaged {
            profile: entry
                .get("profile")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            executables: path_list(entry.get("executables")),
            install_dir: install_dir.clone(),
            extra: Map::new(),
        });
        if record.title.is_none() {
            record.title = entry
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        if record.install_dir.is_none() {
            record.install_dir = install_dir;
        }
        report.imported(tool, item);
    }
}

fn import_opti_names(file: &Legacy, state: &mut AppState, report: &mut MigrationReport) {
    let tool = file.tool;
    let Some(names) = file.data.get("opti_names").and_then(Value::as_object) else {
        return;
    };
    for (key, value) in names {
        let Some(game) = steam_id(key) else {
            report.skipped(
                tool,
                ImportItem::Field {
                    name: format!("opti_names.{key}"),
                },
                SkipReason::InvalidValue,
            );
            continue;
        };
        let item = ImportItem::OptiScalerName { game: game.clone() };
        let Some(name) = value.as_str().and_then(naming::canonical_name) else {
            report.skipped(tool, item, SkipReason::InvalidValue);
            continue;
        };
        let record = state.record_mut(&game);
        if record.optiscaler_name.is_some() {
            report.skipped(tool, item, SkipReason::AlreadySet);
            continue;
        }
        record.optiscaler_name = Some(name.to_owned());
        report.imported(tool, item);
    }
}

fn import_launch(file: &Legacy, state: &mut AppState, report: &mut MigrationReport) {
    let tool = file.tool;
    let Some(records) = file.data.get("launch").and_then(Value::as_object) else {
        return;
    };
    for (key, value) in records {
        let Some(game) = steam_id(key) else {
            report.skipped(
                tool,
                ImportItem::Field {
                    name: format!("launch.{key}"),
                },
                SkipReason::InvalidValue,
            );
            continue;
        };
        let item = ImportItem::LaunchRecord { game: game.clone() };
        if serde_json::from_value::<OverrideRecord>(value.clone()).is_err() {
            report.skipped(tool, item, SkipReason::InvalidValue);
            continue;
        }
        let launch = state.record_mut(&game).launch_for_mut(&game);
        if launch.dll_override.is_some() {
            report.skipped(tool, item, SkipReason::AlreadySet);
            continue;
        }
        // The original JSON is kept as it is (it is a valid OverrideRecord).
        launch.dll_override = Some(StoredRecord {
            kind: crate::RecordKind::SteamOverride,
            value: value.clone(),
        });
        report.imported(tool, item);
    }
}

fn import_scaler_settings(file: &Legacy, state: &mut AppState, report: &mut MigrationReport) {
    let tool = file.tool;
    if let Some(value) = file.data.get("helixsr_folder").filter(|v| !v.is_null()) {
        let item = ImportItem::HelixSrFolder;
        match value.as_str().filter(|s| !s.is_empty()).map(PathBuf::from) {
            None => report.skipped(tool, item, SkipReason::InvalidValue),
            Some(_) if state.settings.helixsr_folder.is_some() => {
                report.skipped(tool, item, SkipReason::AlreadySet);
            }
            Some(path) if !path.is_dir() => report.skipped(tool, item, SkipReason::PathMissing),
            Some(path) => {
                state.settings.helixsr_folder = Some(path);
                report.imported(tool, item);
            }
        }
    }
    if let Some(value) = file.data.get("fsr4_build").filter(|v| !v.is_null()) {
        match value.as_str().and_then(Fsr4PackSetting::parse) {
            Some(setting) => {
                state.settings.fsr4_pack = setting;
                report.imported(tool, ImportItem::Fsr4Pack);
            }
            None => report.skipped(tool, ImportItem::Fsr4Pack, SkipReason::InvalidValue),
        }
    }
    for (key, warning) in [
        ("lossy_r2_accepted", WARN_FSR4_LOSSY),
        ("lite_lossy_accepted", WARN_FSR4_LITE_LOSSY),
    ] {
        let Some(value) = file.data.get(key) else {
            continue;
        };
        let item = ImportItem::AcceptedWarning {
            key: warning.to_owned(),
        };
        match value.as_bool() {
            Some(true) => {
                state
                    .settings
                    .accepted_warnings
                    .insert(WarningKey::new(warning));
                report.imported(tool, item);
            }
            Some(false) => {}
            None => report.skipped(tool, item, SkipReason::InvalidValue),
        }
    }
}

const MAKO_KEYS: &[&str] = &["managed", "language", "theme", "overlay"];
const MAKO_CACHES: &[&str] = &["games", "scanned"];
const SCALER_KEYS: &[&str] = &[
    "language",
    "theme",
    "overlay",
    "helixsr_folder",
    "fsr4_build",
    "opti_names",
    "launch",
    "lossy_r2_accepted",
    "lite_lossy_accepted",
];
const SCALER_CACHES: &[&str] = &[
    "games",
    "scanned",
    "layout_version",
    "helixsr_searched",
    "offered_folders",
    "lossy_accepted",
];

fn report_other_fields(file: &Legacy, report: &mut MigrationReport) {
    let (known, caches) = match file.tool {
        LegacyTool::MakoAssistant => (MAKO_KEYS, MAKO_CACHES),
        LegacyTool::ScalerAssistant => (SCALER_KEYS, SCALER_CACHES),
    };
    for key in file.data.keys() {
        if known.contains(&key.as_str()) {
            continue;
        }
        let reason = if caches.contains(&key.as_str()) {
            SkipReason::NotNeeded
        } else {
            SkipReason::UnknownField
        };
        report.skipped(file.tool, ImportItem::Field { name: key.clone() }, reason);
    }
}

fn register_roots(env: &ServiceEnv, state: &mut AppState, report: &mut MigrationReport) {
    let old = env.dirs.data_home.join("scaler-assistant");
    let components = old.join("components");
    if components.is_dir() && !state.search_roots.components.contains(&components) {
        state.search_roots.components.push(components.clone());
        report.imported(
            LegacyTool::ScalerAssistant,
            ImportItem::ComponentRoot { path: components },
        );
    }
    let helixsr = old.join("helixsr");
    if helixsr.is_dir() && !state.search_roots.helixsr.contains(&helixsr) {
        state.search_roots.helixsr.push(helixsr.clone());
        report.imported(
            LegacyTool::ScalerAssistant,
            ImportItem::HelixSrRoot { path: helixsr },
        );
    }
}

/// `<config>/mako-assistant/state.json`.
pub fn mako_state_path(env: &ServiceEnv) -> PathBuf {
    env.dirs
        .config_home
        .join("mako-assistant")
        .join("state.json")
}

/// `<config>/scaler-assistant/state.json`, or its former name
/// `<config>/helixsr-assistant/state.json` when only that exists.
pub fn scaler_state_path(env: &ServiceEnv) -> PathBuf {
    let current = env
        .dirs
        .config_home
        .join("scaler-assistant")
        .join("state.json");
    let former = env
        .dirs
        .config_home
        .join("helixsr-assistant")
        .join("state.json");
    if !current.exists() && former.is_file() {
        former
    } else {
        current
    }
}

/// Imports the old tools' state into `state` once (see the [module documentation](self)).
/// The caller saves `state`.
pub fn import_legacy(env: &ServiceEnv, state: &mut AppState) -> MigrationReport {
    let mut report = MigrationReport::default();
    if state.legacy_import.is_some() {
        report.already_done = true;
        return report;
    }
    let mako = read_legacy(
        LegacyTool::MakoAssistant,
        &mako_state_path(env),
        &mut report,
    );
    let scaler = read_legacy(
        LegacyTool::ScalerAssistant,
        &scaler_state_path(env),
        &mut report,
    );
    let files: Vec<&Legacy> = mako.iter().chain(scaler.iter()).collect();

    if state.settings.language.is_some() {
        for file in files.iter().filter(|f| f.data.contains_key("language")) {
            report.skipped(file.tool, ImportItem::Language, SkipReason::AlreadySet);
        }
    } else {
        import_preference(
            &files,
            "language",
            ImportItem::Language,
            |v| {
                v.as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
            },
            |v| state.settings.language = Some(v),
            &mut report,
        );
    }
    import_preference(
        &files,
        "theme",
        ImportItem::Theme,
        |v| v.as_str().and_then(Theme::parse),
        |v| state.settings.theme = v,
        &mut report,
    );
    import_preference(
        &files,
        "overlay",
        ImportItem::Overlay,
        Value::as_bool,
        |v| state.settings.overlay = v,
        &mut report,
    );
    if let Some(file) = &mako {
        import_managed(file, state, &mut report);
        report_other_fields(file, &mut report);
    }
    if let Some(file) = &scaler {
        import_scaler_settings(file, state, &mut report);
        import_opti_names(file, state, &mut report);
        import_launch(file, state, &mut report);
        report_other_fields(file, &mut report);
    }
    register_roots(env, state, &mut report);
    state.prune_empty();
    state.legacy_import = Some(LegacyImport {
        at: unix_now(),
        mako_assistant: mako.is_some(),
        scaler_assistant: scaler.is_some(),
        extra: Map::new(),
    });
    report
}
