//! MAKO's `conf.toml` and the profiles this tool manages in it.
//!
//! Conventions follow the MAKO Decky plugin so MAKO UI and Decky recognise the
//! profiles created here: one `[[profile]]` per game, matched by `active_in`,
//! with the owning game recorded in `profile-metadata.json` (see
//! [`crate::metadata`]). The TOML is edited in place with `toml_edit`, so
//! comments, key order and keys this tool does not know survive a save.
//!
//! Saving writes through [`fgsa_core::fsx::write_validated`] with a validator
//! that runs `mako-cli validate -c <conf>`; when MAKO rejects the result the
//! previous content is restored.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fgsa_core::fsx::{self, FsError, ValidatedWriteError};
use fgsa_core::hostenv::{CommandOutput, HostEnv, HostError};
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, TableLike, Value};

use crate::metadata::{METADATA_FILE, Metadata, MetadataError, ProfileKind, ProfileMeta};

/// Name of the default profile created by MAKO's installer and Decky.
pub const DEFAULT_PROFILE_NAME: &str = "mako";
/// File name of the configuration inside the MAKO config directory.
pub const CONF_FILE: &str = "conf.toml";

const INVALID_NAME_CHARS: &str = "\t\n\r'\"\\/$|&;()<>{}[]`*?";
const ACTIVE_IN: &str = "active_in";
const NAME: &str = "name";

/// The MAKO config directory below an XDG config home (`<config_home>/mako-render`).
pub fn default_config_dir(config_home: &Path) -> PathBuf {
    config_home.join("mako-render")
}

/// Identity of a game a profile belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GameKey {
    /// A Steam game, by app id.
    Steam(u64),
    /// A non-Steam game (Heroic, Lutris): an opaque key chosen by the caller.
    Other(String),
}

impl GameKey {
    fn matches(&self, meta: &ProfileMeta) -> bool {
        match self {
            Self::Steam(id) => meta.steam_app_id.as_deref() == Some(id.to_string().as_str()),
            Self::Other(key) => meta.fgsa_game_key.as_deref() == Some(key.as_str()),
        }
    }

    fn record(&self, meta: &mut ProfileMeta) {
        match self {
            Self::Steam(id) => {
                meta.steam_app_id = Some(id.to_string());
                meta.fgsa_game_key = None;
            }
            Self::Other(key) => {
                meta.steam_app_id = None;
                meta.fgsa_game_key = Some(key.clone());
            }
        }
    }

    fn fallback_profile_name(&self) -> String {
        match self {
            Self::Steam(id) => format!("game-{id}"),
            Self::Other(key) => {
                let clean: String = key
                    .chars()
                    .map(|c| {
                        if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                            c
                        } else {
                            '-'
                        }
                    })
                    .collect();
                let clean = clean.trim_matches('-');
                if clean.is_empty() {
                    "game".to_string()
                } else {
                    format!("game-{clean}")
                }
            }
        }
    }
}

impl From<u64> for GameKey {
    fn from(app_id: u64) -> Self {
        Self::Steam(app_id)
    }
}

/// Which settings table of a profile is meant (MAKO 4.5+ power sets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerSet {
    /// The profile table itself.
    Base,
    /// `[profile.handheld]`: on battery.
    Handheld,
    /// `[profile.docked]`: on mains.
    Docked,
}

impl PowerSet {
    /// The sub-table key, `None` for [`PowerSet::Base`].
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Base => None,
            Self::Handheld => Some("handheld"),
            Self::Docked => Some("docked"),
        }
    }
}

/// A TOML scalar or string list, for callers that do not want to use `toml_edit` types.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfValue {
    /// Boolean.
    Bool(bool),
    /// Integer.
    Int(i64),
    /// Float.
    Float(f64),
    /// String.
    Str(String),
    /// Array of strings.
    StrList(Vec<String>),
}

impl From<ConfValue> for Value {
    fn from(value: ConfValue) -> Self {
        match value {
            ConfValue::Bool(b) => Value::from(b),
            ConfValue::Int(i) => Value::from(i),
            ConfValue::Float(f) => Value::from(f),
            ConfValue::Str(s) => Value::from(s),
            ConfValue::StrList(list) => Value::Array(list.iter().map(String::as_str).collect()),
        }
    }
}

/// Runs a command line (used for `mako-cli validate`); injected so tests can fake it.
pub trait CommandRunner {
    /// Runs `argv` to completion and returns its captured output.
    fn run(&self, argv: &[String]) -> Result<CommandOutput, HostError>;
}

impl<F> CommandRunner for F
where
    F: Fn(&[String]) -> Result<CommandOutput, HostError>,
{
    fn run(&self, argv: &[String]) -> Result<CommandOutput, HostError> {
        self(argv)
    }
}

/// Runs commands through the host bridge (Flatpak-aware) with a timeout.
pub struct HostRunner {
    /// The host environment.
    pub host: HostEnv,
    /// Kill the command after this long.
    pub timeout: Duration,
}

impl HostRunner {
    /// A runner with the 30 second timeout MAKO validation has always used.
    pub fn new(host: HostEnv) -> Self {
        Self {
            host,
            timeout: Duration::from_secs(30),
        }
    }
}

impl CommandRunner for HostRunner {
    fn run(&self, argv: &[String]) -> Result<CommandOutput, HostError> {
        self.host.run(argv, self.timeout)
    }
}

/// Errors of the MAKO configuration store.
#[derive(Debug, thiserror::Error)]
pub enum MakoConfigError {
    /// `conf.toml` does not exist (MAKO installed but never started).
    #[error("MAKO configuration not found: {0}")]
    ConfMissing(PathBuf),
    /// `mako-launch` does not exist or is not executable.
    #[error("mako-launch not found: {0}")]
    LauncherMissing(PathBuf),
    /// Reading `conf.toml` failed.
    #[error("cannot read {path}: {source}")]
    Read {
        /// File that could not be read.
        path: PathBuf,
        /// Underlying error.
        source: std::io::Error,
    },
    /// `conf.toml` is not valid TOML.
    #[error("invalid {path}: {source}")]
    Parse {
        /// File that failed to parse.
        path: PathBuf,
        /// Parser error.
        source: toml_edit::TomlError,
    },
    /// `profile` exists but is not an array of tables.
    #[error("conf.toml: 'profile' is not an array of tables")]
    ProfilesNotArray,
    /// The configuration has no profile to copy new game profiles from.
    #[error("conf.toml has no profiles")]
    NoProfiles,
    /// The named profile does not exist.
    #[error("no profile named {0}")]
    NoSuchProfile(String),
    /// The profile has no `handheld`/`docked` tables.
    #[error("profile {profile} has no separate power settings")]
    NoPowerSets {
        /// Profile name.
        profile: String,
    },
    /// The key may not be written through this API.
    #[error("{0}: key cannot be set here")]
    ReservedKey(String),
    /// `mako-cli validate` rejected the new configuration; the old one was restored.
    #[error("MAKO rejected the configuration: {details}")]
    Rejected {
        /// What `mako-cli` printed.
        details: String,
    },
    /// `mako-cli validate` could not be run; the old configuration was restored.
    #[error("cannot run mako-cli: {0}")]
    ValidatorFailed(#[source] HostError),
    /// A file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// The metadata sidecar could not be read or written.
    #[error(transparent)]
    Metadata(#[from] MetadataError),
}

/// A profile as seen by callers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSummary {
    /// Profile name.
    pub name: String,
    /// Processes in `active_in`.
    pub processes: Vec<String>,
    /// Whether it has both `handheld` and `docked` tables.
    pub has_power_sets: bool,
}

/// The profile belonging to a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameProfile {
    /// Profile name.
    pub name: String,
    /// Display name from the metadata.
    pub display_name: String,
    /// Processes in `active_in` (automatic ones and user aliases).
    pub processes: Vec<String>,
    /// The automatically detected subset recorded in the metadata.
    pub captured: Vec<String>,
}

/// A profile name that is safe for MAKO and shell use.
///
/// Characters MAKO Decky rejects are dropped, whitespace becomes `-`; reserved
/// or empty results fall back to `game-<id>`.
pub fn safe_profile_name(display_name: &str, key: &GameKey) -> String {
    let filtered: String = display_name
        .chars()
        .filter(|c| !INVALID_NAME_CHARS.contains(*c))
        .collect();
    let joined = filtered.split_whitespace().collect::<Vec<_>>().join("-");
    let name = joined.trim_matches('-');
    let lower = name.to_lowercase();
    if name.is_empty() || ["global", "profile", DEFAULT_PROFILE_NAME].contains(&lower.as_str()) {
        key.fallback_profile_name()
    } else {
        name.to_string()
    }
}

fn name_of(table: &Table) -> Option<&str> {
    table.get(NAME).and_then(Item::as_str)
}

/// Processes of a profile's `active_in` (comma-separated string or array).
fn processes_of(table: &Table) -> Vec<String> {
    let clean = |s: &str| {
        let s = s.trim();
        (!s.is_empty()).then(|| s.to_string())
    };
    match table.get(ACTIVE_IN) {
        Some(Item::Value(Value::String(s))) => s.value().split(',').filter_map(clean).collect(),
        Some(Item::Value(Value::Array(a))) => a
            .iter()
            .filter_map(Value::as_str)
            .filter_map(clean)
            .collect(),
        _ => Vec::new(),
    }
}

fn has_power_sets(table: &Table) -> bool {
    ["handheld", "docked"]
        .iter()
        .all(|k| table.get(k).is_some_and(|i| i.as_table_like().is_some()))
}

/// Writes `active_in` (string for one process, array otherwise, removed when empty).
fn set_active_in(table: &mut Table, processes: &[String]) {
    if processes.is_empty() {
        table.remove(ACTIVE_IN);
        return;
    }
    let is_array = matches!(table.get(ACTIVE_IN), Some(Item::Value(Value::Array(_))));
    if processes_of(table) == processes && is_array == (processes.len() != 1) {
        return; // already as wanted: keep the user's formatting
    }
    let value: Value = if let [only] = processes {
        Value::from(only.as_str())
    } else {
        Value::Array(processes.iter().map(String::as_str).collect::<Array>())
    };
    replace_value(table, ACTIVE_IN, value);
}

/// Sets `key`, keeping the decoration (spacing, trailing comment) of an old value.
fn replace_value(table: &mut dyn TableLike, key: &str, mut value: Value) {
    match table.get_mut(key) {
        Some(Item::Value(old)) => {
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        _ => {
            table.insert(key, Item::Value(value));
        }
    }
}

/// Moves `name` first and `active_in` second, like MAKO UI writes them.
fn normalize_order(table: &mut Table) {
    let keys: Vec<String> = table.iter().map(|(k, _)| k.to_string()).collect();
    let mut wanted: Vec<String> = [NAME, ACTIVE_IN]
        .iter()
        .filter(|k| keys.iter().any(|x| x == *k))
        .map(|k| k.to_string())
        .collect();
    wanted.extend(
        keys.iter()
            .filter(|k| *k != NAME && *k != ACTIVE_IN)
            .cloned(),
    );
    if wanted == keys {
        return;
    }
    let mut entries: BTreeMap<String, (toml_edit::Key, Item)> = keys
        .iter()
        .filter_map(|k| table.remove_entry(k).map(|e| (k.clone(), e)))
        .collect();
    for key in wanted {
        if let Some((k, item)) = entries.remove(&key) {
            table.insert_formatted(&k, item);
        }
    }
}

/// Forgets document positions so a copied table is rendered where it is inserted.
fn reset_positions(table: &mut Table) {
    table.set_position(None);
    for (_, item) in table.iter_mut() {
        if let Some(sub) = item.as_table_mut() {
            reset_positions(sub);
        }
    }
}

/// A copy of `value` without its surrounding whitespace and comments.
fn plain_value(value: &Value) -> Value {
    let mut value = value.clone();
    value.decor_mut().clear();
    value
}

fn values_equal(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a.to_string().trim() == b.to_string().trim(),
    }
}

struct Validator {
    cli: PathBuf,
    runner: Box<dyn CommandRunner>,
}

impl Validator {
    fn check(&self, conf: &Path) -> Result<(), MakoConfigError> {
        let argv = [
            self.cli.to_string_lossy().into_owned(),
            "validate".to_string(),
            "-c".to_string(),
            conf.to_string_lossy().into_owned(),
        ];
        let out = self
            .runner
            .run(&argv)
            .map_err(MakoConfigError::ValidatorFailed)?;
        if out.success() {
            return Ok(());
        }
        let details = if out.stderr.trim().is_empty() {
            out.stdout.trim()
        } else {
            out.stderr.trim()
        };
        Err(MakoConfigError::Rejected {
            details: details.to_string(),
        })
    }
}

/// Checks that `launcher` exists and is executable.
pub fn require_launcher(launcher: &Path) -> Result<(), MakoConfigError> {
    use std::os::unix::fs::PermissionsExt;
    let ok = launcher
        .metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    if ok {
        Ok(())
    } else {
        Err(MakoConfigError::LauncherMissing(launcher.to_path_buf()))
    }
}

/// MAKO's configuration, bound to its config directory.
///
/// Mutating methods change the in-memory document; call [`MakoConfig::save`]
/// to write it. After a failed save the in-memory state still holds the
/// rejected changes: reopen the configuration to start over.
pub struct MakoConfig {
    dir: PathBuf,
    doc: DocumentMut,
    metadata: Metadata,
    validator: Option<Validator>,
}

impl MakoConfig {
    /// Loads `conf.toml` and the metadata sidecar from `dir`.
    ///
    /// Fails with [`MakoConfigError::ConfMissing`] when `conf.toml` does not exist.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, MakoConfigError> {
        let dir = dir.into();
        let (doc, metadata) = Self::read_files(&dir)?;
        Ok(Self {
            dir,
            doc,
            metadata,
            validator: None,
        })
    }

    /// Refuses (before anything is written) when `mako-launch` or `conf.toml` is
    /// missing, otherwise opens the configuration.
    pub fn require_mako(dir: impl Into<PathBuf>, launcher: &Path) -> Result<Self, MakoConfigError> {
        require_launcher(launcher)?;
        Self::open(dir)
    }

    fn read_files(dir: &Path) -> Result<(DocumentMut, Metadata), MakoConfigError> {
        let conf = dir.join(CONF_FILE);
        let text = match std::fs::read_to_string(&conf) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(MakoConfigError::ConfMissing(conf));
            }
            Err(source) => return Err(MakoConfigError::Read { path: conf, source }),
        };
        let doc: DocumentMut = text
            .parse()
            .map_err(|source| MakoConfigError::Parse { path: conf, source })?;
        if doc
            .get("profile")
            .is_some_and(|p| p.as_array_of_tables().is_none())
        {
            return Err(MakoConfigError::ProfilesNotArray);
        }
        let metadata = Metadata::read(&dir.join(METADATA_FILE))?;
        Ok((doc, metadata))
    }

    /// Re-reads both files, discarding in-memory changes.
    pub fn reload(&mut self) -> Result<(), MakoConfigError> {
        let (doc, metadata) = Self::read_files(&self.dir)?;
        self.doc = doc;
        self.metadata = metadata;
        Ok(())
    }

    /// Validates every save with `<cli> validate -c <conf>` run through `runner`.
    /// Without a validator, saves are not validated (MAKO's CLI is not installed).
    pub fn with_validator(mut self, cli: PathBuf, runner: impl CommandRunner + 'static) -> Self {
        self.validator = Some(Validator {
            cli,
            runner: Box::new(runner),
        });
        self
    }

    /// The config directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Path of `conf.toml`.
    pub fn conf_path(&self) -> PathBuf {
        self.dir.join(CONF_FILE)
    }

    /// Path of `profile-metadata.json`.
    pub fn metadata_path(&self) -> PathBuf {
        self.dir.join(METADATA_FILE)
    }

    /// The metadata sidecar as loaded or last saved.
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// The configuration text as it would be written.
    pub fn to_toml(&self) -> String {
        self.doc.to_string()
    }

    // ---- save ----

    /// Writes `conf.toml` (validated, with backup) and then the metadata sidecar.
    ///
    /// If `mako-cli validate` fails the previous `conf.toml` is restored and
    /// the metadata is left alone.
    pub fn save(&mut self) -> Result<(), MakoConfigError> {
        let text = self.doc.to_string();
        let conf = self.conf_path();
        let validator = self.validator.as_ref();
        fsx::write_validated(&conf, text.as_bytes(), |path| match validator {
            Some(v) => v.check(path),
            None => Ok(()),
        })
        .map_err(|e| match e {
            ValidatedWriteError::Fs(e) => MakoConfigError::Fs(e),
            ValidatedWriteError::Invalid(e) => e,
        })?;
        self.sync_metadata();
        self.metadata.write(&self.metadata_path())?;
        Ok(())
    }

    /// Keeps the metadata in step with the profiles that exist (like Decky does).
    fn sync_metadata(&mut self) {
        let mut old = std::mem::take(&mut self.metadata.profiles);
        let mut synced = BTreeMap::new();
        for table in self.tables() {
            let Some(name) = name_of(table) else { continue };
            let mut entry = old.remove(name).unwrap_or_default();
            if entry.display_name.as_deref().is_none_or(str::is_empty) {
                entry.display_name = Some(if name == DEFAULT_PROFILE_NAME {
                    "Default".to_string()
                } else {
                    name.to_string()
                });
            }
            if entry.kind.is_none() {
                entry.kind = Some(if name == DEFAULT_PROFILE_NAME {
                    ProfileKind::Default
                } else if !processes_of(table).is_empty() {
                    ProfileKind::Process
                } else {
                    ProfileKind::Manual
                });
            }
            synced.insert(name.to_string(), entry);
        }
        self.metadata.profiles = synced;
    }

    // ---- queries ----

    fn tables(&self) -> impl Iterator<Item = &Table> {
        self.doc
            .get("profile")
            .and_then(Item::as_array_of_tables)
            .into_iter()
            .flat_map(ArrayOfTables::iter)
    }

    fn table(&self, name: &str) -> Option<&Table> {
        self.tables().find(|t| name_of(t) == Some(name))
    }

    fn table_mut(&mut self, name: &str) -> Option<&mut Table> {
        self.doc
            .get_mut("profile")
            .and_then(Item::as_array_of_tables_mut)?
            .iter_mut()
            .find(|t| name_of(t) == Some(name))
    }

    /// All profiles in file order.
    pub fn profiles(&self) -> Vec<ProfileSummary> {
        self.tables()
            .filter_map(|t| {
                Some(ProfileSummary {
                    name: name_of(t)?.to_string(),
                    processes: processes_of(t),
                    has_power_sets: has_power_sets(t),
                })
            })
            .collect()
    }

    /// The profile of a game, found through the metadata sidecar (Steam app id).
    pub fn profile_for_app(&self, app_id: u64) -> Option<GameProfile> {
        self.profile_for_game(&GameKey::Steam(app_id))
    }

    /// The profile of a game (Steam or non-Steam), found through the metadata sidecar.
    pub fn profile_for_game(&self, key: &GameKey) -> Option<GameProfile> {
        self.metadata
            .profiles
            .iter()
            .filter(|(_, meta)| key.matches(meta))
            .find_map(|(name, meta)| {
                let table = self.table(name)?;
                Some(GameProfile {
                    name: name.clone(),
                    display_name: meta
                        .display_name
                        .clone()
                        .filter(|d| !d.is_empty())
                        .unwrap_or_else(|| name.clone()),
                    processes: processes_of(table),
                    captured: meta.captured_processes.clone(),
                })
            })
    }

    /// An unowned, non-default profile that already matches one of `processes`.
    fn profile_matching_processes(&self, processes: &[String]) -> Option<String> {
        let wanted: Vec<String> = processes.iter().map(|p| p.to_lowercase()).collect();
        self.tables().find_map(|t| {
            let name = name_of(t)?;
            if name == DEFAULT_PROFILE_NAME {
                return None;
            }
            if self
                .metadata
                .profiles
                .get(name)
                .is_some_and(|m| m.steam_app_id.is_some() || m.fgsa_game_key.is_some())
            {
                return None;
            }
            processes_of(t)
                .iter()
                .any(|p| wanted.contains(&p.to_lowercase()))
                .then(|| name.to_string())
        })
    }

    /// Other non-default profiles that also match one of this game's processes,
    /// with the overlapping process names.
    pub fn shared_with_other_profiles(&self, key: &GameKey) -> Vec<(String, Vec<String>)> {
        let Some(game) = self.profile_for_game(key) else {
            return Vec::new();
        };
        let owned: Vec<String> = game.processes.iter().map(|p| p.to_lowercase()).collect();
        self.tables()
            .filter_map(|t| {
                let name = name_of(t)?;
                if name == game.name || name == DEFAULT_PROFILE_NAME {
                    return None;
                }
                let overlap: Vec<String> = processes_of(t)
                    .into_iter()
                    .filter(|p| owned.contains(&p.to_lowercase()))
                    .collect();
                (!overlap.is_empty()).then(|| (name.to_string(), overlap))
            })
            .collect()
    }

    // ---- mutations (call save() afterwards) ----

    /// Creates or refreshes the game's profile. Returns (profile name, created).
    ///
    /// A new profile is a deep copy of the template (including `handheld`/`docked`
    /// tables): the profile named by `template` when given and present, else the
    /// default profile `mako`, else the first profile. A configuration written by
    /// MAKO's own UI has no `mako`; `crate::update::ensure_default_profile` names the
    /// profile to copy then. The automatically detected processes are replaced by
    /// `processes`; user-added aliases in `active_in` are kept.
    pub fn upsert_game(
        &mut self,
        key: &GameKey,
        display_name: &str,
        processes: &[String],
        template: Option<&str>,
    ) -> Result<(String, bool), MakoConfigError> {
        if self.tables().next().is_none() {
            return Err(MakoConfigError::NoProfiles);
        }
        let existing = self.profile_for_game(key).map(|g| g.name);
        let found = existing.or_else(|| self.profile_matching_processes(processes));
        let created = found.is_none();
        let name = match found {
            Some(name) => name,
            None => self.create_profile(&safe_profile_name(display_name, key), template)?,
        };

        let previous_captured: Vec<String> = self
            .metadata
            .profiles
            .get(&name)
            .map(|m| {
                m.captured_processes
                    .iter()
                    .map(|p| p.to_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        let table = self
            .table_mut(&name)
            .ok_or_else(|| MakoConfigError::NoSuchProfile(name.clone()))?;
        let mut merged: Vec<String> = processes_of(table)
            .into_iter()
            .filter(|p| !previous_captured.contains(&p.to_lowercase()))
            .collect();
        for process in processes {
            if !merged
                .iter()
                .any(|m| m.to_lowercase() == process.to_lowercase())
            {
                merged.push(process.clone());
            }
        }
        set_active_in(table, &merged);
        normalize_order(table);

        let entry = self.metadata.profiles.entry(name.clone()).or_default();
        entry.captured_processes = processes.to_vec();
        if created || entry.display_name.as_deref().is_none_or(str::is_empty) {
            entry.display_name = Some(display_name.to_string());
        }
        entry.kind = Some(ProfileKind::Game);
        key.record(entry);
        Ok((name, created))
    }

    /// Appends a copy of the template profile under a unique name derived from `base`.
    fn create_profile(
        &mut self,
        base: &str,
        template: Option<&str>,
    ) -> Result<String, MakoConfigError> {
        let source = template
            .and_then(|name| self.table(name))
            .or_else(|| self.table(DEFAULT_PROFILE_NAME))
            .or_else(|| self.tables().next())
            .ok_or(MakoConfigError::NoProfiles)?;
        let mut copy = source.clone();
        copy.remove(NAME);
        copy.remove(ACTIVE_IN);
        copy.decor_mut().clear();
        reset_positions(&mut copy);

        let mut name = base.to_string();
        let mut suffix = 2;
        while self.table(&name).is_some() {
            name = format!("{base}-{suffix}");
            suffix += 1;
        }
        copy.insert(NAME, Item::Value(Value::from(name.as_str())));
        normalize_order(&mut copy);
        self.doc
            .get_mut("profile")
            .and_then(Item::as_array_of_tables_mut)
            .ok_or(MakoConfigError::NoProfiles)?
            .push(copy);
        Ok(name)
    }

    /// Drops the game's processes from the default profile's `active_in`.
    ///
    /// The game's own profile starts as a copy of the default one, so once it
    /// exists the default should no longer claim the same executable; two
    /// profiles matching one process leave MAKO's choice undefined. Returns the
    /// process names removed from the default profile.
    pub fn release_default_matches(&mut self, key: &GameKey) -> Vec<String> {
        let Some(game) = self.profile_for_game(key) else {
            return Vec::new();
        };
        if game.name == DEFAULT_PROFILE_NAME {
            return Vec::new();
        }
        let owned: Vec<String> = game.processes.iter().map(|p| p.to_lowercase()).collect();
        let Some(default) = self.table_mut(DEFAULT_PROFILE_NAME) else {
            return Vec::new();
        };
        let current = processes_of(default);
        let (released, kept): (Vec<String>, Vec<String>) = current
            .into_iter()
            .partition(|p| owned.contains(&p.to_lowercase()));
        if released.is_empty() {
            return Vec::new();
        }
        set_active_in(default, &kept);
        released
    }

    /// Removes the game's profile and metadata entry. Returns the removed
    /// profile name; the default profile is never removed.
    pub fn remove_game(&mut self, key: &GameKey) -> Option<String> {
        let game = self.profile_for_game(key)?;
        if game.name == DEFAULT_PROFILE_NAME {
            return None;
        }
        let array = self
            .doc
            .get_mut("profile")
            .and_then(Item::as_array_of_tables_mut)?;
        let index = array.iter().position(|t| name_of(t) == Some(&game.name))?;
        array.remove(index);
        self.metadata.profiles.remove(&game.name);
        Some(game.name)
    }

    // ---- raw field access (for the settings layer) ----

    fn settings_table(
        &self,
        profile: &str,
        power_set: PowerSet,
    ) -> Result<Option<&dyn TableLike>, MakoConfigError> {
        let table = self
            .table(profile)
            .ok_or_else(|| MakoConfigError::NoSuchProfile(profile.to_string()))?;
        Ok(match power_set.key() {
            None => Some(table),
            Some(key) => table.get(key).and_then(Item::as_table_like),
        })
    }

    /// Whether the profile has both `handheld` and `docked` tables.
    pub fn has_power_sets(&self, profile: &str) -> bool {
        self.table(profile).is_some_and(has_power_sets)
    }

    /// The value of `key` in the profile's table for `power_set` (no inheritance).
    /// `None` when the profile, the table or the key does not exist.
    pub fn get_value(&self, profile: &str, power_set: PowerSet, key: &str) -> Option<Value> {
        self.settings_table(profile, power_set)
            .ok()??
            .get(key)
            .and_then(Item::as_value)
            .map(plain_value)
    }

    /// All plain values (no sub-tables) of the profile's table for `power_set`, in file order.
    pub fn values(&self, profile: &str, power_set: PowerSet) -> Vec<(String, Value)> {
        match self.settings_table(profile, power_set) {
            Ok(Some(table)) => table
                .iter()
                .filter_map(|(k, item)| Some((k.to_string(), plain_value(item.as_value()?))))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The value of `key` in the `[global]` table. `None` when the table or the key does not
    /// exist.
    pub fn get_global(&self, key: &str) -> Option<Value> {
        self.doc
            .get("global")
            .and_then(Item::as_table_like)?
            .get(key)
            .and_then(Item::as_value)
            .map(plain_value)
    }

    /// Sets `key` in the `[global]` table (created when missing; a `global` entry that is not
    /// a table is replaced by one). Comments, key order and other keys are kept; the new value
    /// reuses the old one's spacing and trailing comment. In memory only: call
    /// [`MakoConfig::save`] to validate and write.
    pub fn set_global(&mut self, key: &str, value: ConfValue) {
        let is_table = self.doc.get("global").is_some_and(Item::is_table_like);
        if !is_table {
            self.doc.insert("global", Item::Table(Table::new()));
        }
        if let Some(table) = self.doc.get_mut("global").and_then(Item::as_table_like_mut) {
            replace_value(table, key, value.into());
        }
    }

    /// Writes `changes` into the profile's table for `power_set`, leaving every
    /// other key, comment and table untouched. Returns the keys whose value
    /// changed or that were newly added, in the order given.
    ///
    /// `name`, `handheld` and `docked` cannot be written; neither can
    /// `active_in` in a power table (the profile identity is shared). The
    /// profile must exist and, for a power set, have both power tables.
    /// Nothing is modified when an error is returned.
    pub fn set_values<K, V>(
        &mut self,
        profile: &str,
        power_set: PowerSet,
        changes: impl IntoIterator<Item = (K, V)>,
    ) -> Result<Vec<String>, MakoConfigError>
    where
        K: AsRef<str>,
        V: Into<Value>,
    {
        let changes: Vec<(String, Value)> = changes
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.into()))
            .collect();
        for (key, _) in &changes {
            let reserved = matches!(key.as_str(), NAME | "handheld" | "docked")
                || (power_set != PowerSet::Base && key == ACTIVE_IN);
            if reserved {
                return Err(MakoConfigError::ReservedKey(key.clone()));
            }
        }
        let table = self
            .table_mut(profile)
            .ok_or_else(|| MakoConfigError::NoSuchProfile(profile.to_string()))?;
        let power_ok = has_power_sets(table);
        let target: &mut dyn TableLike = match power_set.key() {
            None => table,
            Some(_) if !power_ok => {
                return Err(MakoConfigError::NoPowerSets {
                    profile: profile.to_string(),
                });
            }
            Some(key) => table
                .get_mut(key)
                .and_then(Item::as_table_like_mut)
                .ok_or_else(|| MakoConfigError::NoPowerSets {
                    profile: profile.to_string(),
                })?,
        };
        let mut changed = Vec::new();
        for (key, value) in changes {
            let same = target
                .get(&key)
                .and_then(Item::as_value)
                .is_some_and(|old| values_equal(old, &value));
            if !same {
                replace_value(target, &key, value);
                changed.push(key);
            }
        }
        Ok(changed)
    }

    /// Puts a profile back to the given default values: each of `defaults` is written into the
    /// profile's own table (only when it differs), and the separate `handheld`/`docked` tables
    /// are removed. The profile's `name` and `active_in`, every key not in `defaults`
    /// (including keys this tool does not know), comments and other profiles stay.
    ///
    /// `defaults` may not name `name`, `handheld` or `docked`. Nothing is modified when an
    /// error is returned. In memory only: call [`MakoConfig::save`] to validate and write.
    pub fn reset_profile<K, V>(
        &mut self,
        profile: &str,
        defaults: impl IntoIterator<Item = (K, V)>,
    ) -> Result<ProfileReset, MakoConfigError>
    where
        K: AsRef<str>,
        V: Into<Value>,
    {
        let changed = self.set_values(profile, PowerSet::Base, defaults)?;
        let table = self
            .table_mut(profile)
            .ok_or_else(|| MakoConfigError::NoSuchProfile(profile.to_string()))?;
        let mut removed_power_sets = false;
        for key in ["handheld", "docked"] {
            removed_power_sets |= table.remove(key).is_some();
        }
        Ok(ProfileReset {
            changed,
            removed_power_sets,
        })
    }
}

/// What [`MakoConfig::reset_profile`] did to a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileReset {
    /// The keys whose value changed or that were added, in the order given.
    pub changed: Vec<String>,
    /// The profile had separate power settings and they were removed.
    pub removed_power_sets: bool,
}
