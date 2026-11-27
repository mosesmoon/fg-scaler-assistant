//! Writing per-game launch settings of Heroic games: a wrapper command and a
//! `WINEDLLOVERRIDES` entry, the structured equivalent of a Steam launch-option string.
//!
//! Checked against the Heroic sources (`github.com/Heroic-Games-Launcher/HeroicGamesLauncher`,
//! `src/backend`):
//!
//! * `game_config.ts`: `GamesConfig/<appName>.json` is `{"<appName>": GameSettings, "version":
//!   "v0", "explicit": true}`, written with `JSON.stringify(config, null, 2)` (two-space indent,
//!   no trailing newline). `getSettings` returns `{...defaultSettings, ...gameSettings}`: a key
//!   missing from the game's object inherits the global default of `config.json`
//!   (`defaultSettings`, `config.ts`), and an array in the game file replaces the global array
//!   as a whole. The writers here therefore seed a missing array from the global one before
//!   adding to it (as Heroic itself does when the user edits the setting), so a global wrapper
//!   or variable is not silently dropped for this game.
//! * `common/types.ts`: `enviromentOptions: [{key, value}]` (Heroic's spelling) and
//!   `wrapperOptions: [{exe, args}]`.
//! * `launcher.ts: setupWrappers`: each entry puts `exe` as one argument in front of the game
//!   command, followed by `shlex.split(args)`. `exe` is not shell-parsed, so a path with spaces
//!   is stored as it is, without quotes.
//! * `launcher.ts: setupEnvVars`: entries are applied in order (later wins, surrounding double
//!   quotes of the value are stripped); on Wine the variable `WINEDLLOVERRIDES` is found
//!   case-insensitively and Heroic appends `;winemenubuilder.exe=d` to it.
//!
//! Only the two arrays are touched. Every other key keeps its value and its position
//! (`serde_json` with `preserve_order`), the file's indentation and trailing newline are kept,
//! and every write goes through [`fgsa_core::fsx::write_with_backup`]. Numbers are re-printed in
//! `serde_json`'s canonical form (`1e5` becomes `100000.0`), which is semantically identical.
//!
//! **Heroic rewrites these files while it runs** (any change made in its settings dialog
//! flushes the whole file from its in-memory copy), so an edit made behind its back can be
//! lost or can overwrite the user's newer change. The functions here do not check; call
//! [`launcher_running`] first and let the caller decide.
//!
//! This module also holds the pieces shared with [`crate::lutris_write`]: [`WriteError`],
//! [`EnvRecord`], [`RemoveOutcome`], the value-level `WINEDLLOVERRIDES` logic and
//! [`launcher_running`].

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use fgsa_core::fsx::{self, FsError};
use fgsa_core::procscan::ProcessInfo;
use serde::{Deserialize, Serialize};
use serde_json::ser::PrettyFormatter;
use serde_json::{Map, Value, json};

use crate::model::{LauncherGame, LauncherKind, MAX_FILE_BYTES};

const ENV_KEY: &str = "enviromentOptions";
const WRAPPER_KEY: &str = "wrapperOptions";
/// The Wine variable both launchers' DLL override edits operate on.
pub(crate) const DLL_VAR: &str = "WINEDLLOVERRIDES";

// ---- shared types ------------------------------------------------------------------------

/// Why a launch setting could not be changed.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// The game belongs to the other launcher.
    #[error("the game does not belong to this launcher")]
    WrongLauncher,
    /// The game has no per-game settings file path (Lutris game without `configpath`).
    #[error("the game has no per-game settings file")]
    NoConfigPath,
    /// A path that has to be written into the settings is not valid UTF-8.
    #[error("the path is not valid UTF-8")]
    NonUtf8Path,
    /// The settings file could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file.
        path: PathBuf,
        /// The OS error.
        source: io::Error,
    },
    /// The settings file is larger than this crate is willing to rewrite.
    #[error("{path} is too large ({bytes} bytes)")]
    TooLarge {
        /// The file.
        path: PathBuf,
        /// Its size.
        bytes: u64,
    },
    /// The file is not valid JSON.
    #[error("{path} is not valid JSON: {source}")]
    Json {
        /// The file.
        path: PathBuf,
        /// The parser error.
        source: serde_json::Error,
    },
    /// The file is not valid YAML.
    #[error("{path} is not valid YAML: {source}")]
    Yaml {
        /// The file.
        path: PathBuf,
        /// The parser error.
        source: serde_norway::Error,
    },
    /// The file parses but a part this code has to edit has an unexpected shape.
    #[error("{path}: unexpected structure ({what})")]
    Malformed {
        /// The file.
        path: PathBuf,
        /// The part that is wrong, e.g. `wrapperOptions`.
        what: &'static str,
    },
    /// The user forces this DLL to something other than native (`name=d`, `name=b`, ...).
    #[error("WINEDLLOVERRIDES already sets {dll} to something other than native")]
    DllConflict {
        /// DLL base name (lower case, no `.dll`).
        dll: String,
    },
    /// Writing or deleting the file failed.
    #[error(transparent)]
    Fs(#[from] FsError),
}

/// What a `remove_*` call did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveOutcome {
    /// The setting is back exactly as it was before it was added.
    Restored,
    /// The user changed the setting in between; only our part was taken out.
    Removed,
    /// There was nothing of ours left to take out (or the record was `already_present`).
    NotFound,
}

/// What [`add_dll_override`] (either launcher) changed; keep it to undo the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvRecord {
    /// The variable name as written in the file (`WINEDLLOVERRIDES` unless Heroic's user spelled
    /// it differently).
    pub key: String,
    /// DLL base name (lower case, no `.dll`).
    pub dll: String,
    /// The variable did not exist in the game's settings and was created.
    pub created_var: bool,
    /// The container of the variable (Heroic: the `enviromentOptions` array; Lutris: the
    /// `system.env` mapping) was created too.
    #[serde(default)]
    pub created_container: bool,
    /// The inserted text (`;name=n,b` or `name=n,b`).
    pub text: String,
    /// The value before the change (`None` when the variable did not exist).
    pub before: Option<String>,
    /// The value right after the change.
    pub after: String,
}

/// Whether the launcher is running, judged from a process snapshot. Heroic: an Electron process
/// that is Heroic (native, AppImage or Flatpak). Lutris: the `lutris` Python process.
///
/// Both launchers rewrite their per-game files while running, so callers should ask the user to
/// close the launcher before a write.
pub fn launcher_running(kind: LauncherKind, processes: &[ProcessInfo]) -> bool {
    processes.iter().any(|process| match kind {
        LauncherKind::Heroic => is_heroic(process),
        LauncherKind::Lutris => is_lutris(process),
    })
}

fn lower_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn exe_name(process: &ProcessInfo) -> String {
    process
        .exe
        .as_deref()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

const HEROIC_FLATPAK_ID: &str = "com.heroicgameslauncher.hgl";

/// Heroic's Electron binary is called `heroic` (`/opt/Heroic/heroic`, an AppImage mount,
/// `/app/bin/heroic/heroic` in the Flatpak); distribution packages that use the system Electron
/// run `electron <path containing heroic>`. A `flatpak run` of the app id counts as well.
fn is_heroic(process: &ProcessInfo) -> bool {
    let argv0 = process.cmdline.first().map(String::as_str).unwrap_or("");
    let argv0_name = lower_name(argv0);
    if process.comm.eq_ignore_ascii_case("heroic")
        || exe_name(process) == "heroic"
        || argv0_name == "heroic"
    {
        return true;
    }
    if argv0_name.starts_with("electron") || exe_name(process).starts_with("electron") {
        return process
            .cmdline
            .iter()
            .skip(1)
            .filter(|arg| !arg.starts_with("--"))
            .any(|arg| arg.to_lowercase().contains("heroic"));
    }
    argv0_name == "flatpak"
        && process.cmdline.iter().any(|arg| arg == "run")
        && process.cmdline.iter().any(|arg| arg == HEROIC_FLATPAK_ID)
}

/// Lutris is a Python program: `python3 /usr/bin/lutris`, `/app/bin/lutris` in the Flatpak, or
/// the `lutris` launcher script itself. `lutris-wrapper` (the game runner) does not count.
fn is_lutris(process: &ProcessInfo) -> bool {
    let argv0_name = lower_name(process.cmdline.first().map(String::as_str).unwrap_or(""));
    if process.comm == "lutris" || argv0_name == "lutris" {
        return true;
    }
    if !argv0_name.starts_with("python") && !exe_name(process).starts_with("python") {
        return false;
    }
    process
        .cmdline
        .iter()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .is_some_and(|script| lower_name(script) == "lutris")
}

// ---- WINEDLLOVERRIDES value logic --------------------------------------------------------

/// DLL base name: lower case without `.dll`.
pub(crate) fn dll_base(dll_name: &str) -> String {
    let lower = dll_name.to_lowercase();
    lower.strip_suffix(".dll").unwrap_or(&lower).to_owned()
}

fn is_quote(c: char) -> bool {
    c == '"' || c == '\''
}

fn is_quoted(value: &str) -> bool {
    value.len() >= 2
        && value.starts_with(is_quote)
        && value.chars().next() == value.chars().next_back()
}

fn unquote(value: &str) -> &str {
    if is_quoted(value) {
        &value[1..value.len() - 1]
    } else {
        value
    }
}

/// DLL base name to mode of a `WINEDLLOVERRIDES` value.
fn current_overrides(value: &str) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    for part in unquote(value.trim()).split(';') {
        let (names, mode) = part.split_once('=').unwrap_or((part, ""));
        let mode = mode.trim().replace(' ', "");
        for name in names.split(',') {
            if !name.trim().is_empty() {
                result.insert(name.trim().to_lowercase(), mode.clone());
            }
        }
    }
    result
}

/// The new value and inserted text for adding `dll_name=n,b` to `existing` (the current value,
/// `None` when the variable does not exist). `Ok(None)`: the user already loads the DLL
/// native-first, nothing to change. `Err`: the user forces it to something else.
pub(crate) fn add_to_value(
    existing: Option<&str>,
    dll_name: &str,
) -> Result<Option<(String, String)>, WriteError> {
    let dll = dll_base(dll_name);
    let token = format!("{dll}=n,b");
    let Some(value) = existing else {
        return Ok(Some((token.clone(), token)));
    };
    if let Some(mode) = current_overrides(value).get(&dll) {
        return if mode.starts_with('n') {
            Ok(None)
        } else {
            Err(WriteError::DllConflict { dll })
        };
    }
    let inner = unquote(value);
    let text = if !inner.trim().is_empty() && !inner.ends_with(';') {
        format!(";{token}")
    } else {
        token
    };
    let insert_at = value.len() - usize::from(is_quoted(value));
    let new = format!("{}{}{}", &value[..insert_at], text, &value[insert_at..]);
    Ok(Some((new, text)))
}

/// What to do with the variable when taking an override out again.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ValueEdit {
    /// Nothing of ours is in the value.
    Keep,
    /// Set the variable to this value.
    Set(String),
    /// Delete the variable.
    Delete,
}

/// Removes exactly the first `dll=n,b` entry (a whole `;`-separated part) from the value; the
/// value is returned unchanged when there is none.
fn drop_entry(value: &str, dll: &str) -> String {
    let target = format!("{dll}=n,b");
    let quoted = is_quoted(value);
    let inner = unquote(value);
    let mut parts: Vec<&str> = inner.split(';').collect();
    let Some(index) = parts
        .iter()
        .position(|part| part.replace(' ', "").to_lowercase() == target)
    else {
        return value.to_owned();
    };
    parts.remove(index);
    let joined = parts.join(";");
    match (quoted, value.chars().next()) {
        (true, Some(quote)) => format!("{quote}{joined}{quote}"),
        _ => joined,
    }
}

/// Undoes [`add_to_value`] on the variable's `current` value. The exact previous state comes
/// back when the value is still what was written; otherwise only the inserted text goes. A
/// variable we created is deleted once it is empty, or (`inherited`) equals the value it
/// inherits from a lower configuration level anyway.
pub(crate) fn remove_from_value(
    current: &str,
    record: &EnvRecord,
    inherited: Option<&str>,
) -> ValueEdit {
    if current == record.after {
        return if record.created_var {
            ValueEdit::Delete
        } else {
            ValueEdit::Set(record.before.clone().unwrap_or_default())
        };
    }
    let result = drop_entry(current, &record.dll);
    if result == current {
        return ValueEdit::Keep;
    }
    if record.created_var && (unquote(result.trim()).is_empty() || inherited == Some(&result)) {
        return ValueEdit::Delete;
    }
    ValueEdit::Set(result)
}

// ---- public API --------------------------------------------------------------------------

/// One entry of Heroic's `wrapperOptions`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Wrapper {
    /// The executable (one argument, not shell-parsed).
    pub exe: String,
    /// Its arguments (shell-split by Heroic).
    pub args: String,
}

/// A game's effective environment variables and wrappers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchSettings {
    /// `enviromentOptions` (later entries win).
    pub env: BTreeMap<String, String>,
    /// `wrapperOptions`, in order.
    pub wrappers: Vec<Wrapper>,
}

/// What [`add_wrapper`] did; keep it to undo the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrapperRecord {
    /// The `exe` that was added.
    pub exe: String,
    /// The `args` that were added.
    pub args: String,
    /// An entry for the same executable file name already existed; nothing was written and
    /// [`remove_wrapper`] leaves the user's entry alone.
    pub already_present: bool,
    /// The `wrapperOptions` array did not exist in the game's file and was created (seeded
    /// from the global default).
    pub created_array: bool,
}

/// The game's launch settings as Heroic would apply them: the arrays of the per-game file, or
/// the global defaults of `config.json` for an array the file does not have. An unreadable or
/// malformed file reads as empty.
pub fn read_settings(game: &LauncherGame) -> LaunchSettings {
    let Some(path) = game.config_path.as_deref() else {
        return LaunchSettings::default();
    };
    let Ok(loaded) = load(path) else {
        return LaunchSettings::default();
    };
    LaunchSettings {
        env: env_map(&effective(&loaded, game, ENV_KEY)),
        wrappers: effective(&loaded, game, WRAPPER_KEY)
            .iter()
            .filter_map(wrapper_of)
            .collect(),
    }
}

/// Whether the game has a wrapper whose executable file name is `exe_name` (compared without
/// regard to case).
pub fn has_wrapper(game: &LauncherGame, file_name: &str) -> bool {
    read_settings(game)
        .wrappers
        .iter()
        .any(|wrapper| lower_name(&wrapper.exe) == file_name.to_lowercase())
}

/// Appends `{exe, args}` to the game's `wrapperOptions`. When an entry for the same executable
/// file name exists nothing is written and the record is marked `already_present`.
pub fn add_wrapper(
    game: &LauncherGame,
    exe_path: &Path,
    args: &str,
) -> Result<WrapperRecord, WriteError> {
    let path = config_path(game)?;
    let exe = exe_path.to_str().ok_or(WriteError::NonUtf8Path)?.to_owned();
    let mut loaded = load(path)?;
    let current = effective(&loaded, game, WRAPPER_KEY);
    let name = lower_name(&exe);
    let mut record = WrapperRecord {
        exe: exe.clone(),
        args: args.to_owned(),
        already_present: current
            .iter()
            .filter_map(wrapper_of)
            .any(|wrapper| lower_name(&wrapper.exe) == name),
        created_array: false,
    };
    if record.already_present {
        return Ok(record);
    }
    let (array, created) = array_mut(&mut loaded, game, path, WRAPPER_KEY)?;
    array.push(json!({"exe": exe, "args": args}));
    record.created_array = created;
    store(path, &loaded)?;
    Ok(record)
}

/// Takes the entry [`add_wrapper`] appended out of `wrapperOptions` again; everything else the
/// user has in the file stays. A per-game file that holds nothing but the blank structure
/// Heroic writes for a new game, and that [`add_wrapper`] created, is deleted again.
pub fn remove_wrapper(
    game: &LauncherGame,
    record: &WrapperRecord,
) -> Result<RemoveOutcome, WriteError> {
    if record.already_present {
        return Ok(RemoveOutcome::NotFound);
    }
    let path = config_path(game)?;
    let Some(mut loaded) = load_existing(path)? else {
        return Ok(RemoveOutcome::NotFound);
    };
    let Some(array) = existing_array_mut(&mut loaded, game, WRAPPER_KEY) else {
        return Ok(RemoveOutcome::NotFound);
    };
    let Some(index) = array.iter().rposition(|entry| {
        wrapper_of(entry).is_some_and(|w| w.exe == record.exe && w.args == record.args)
    }) else {
        return Ok(RemoveOutcome::NotFound);
    };
    array.remove(index);
    finish_removal(game, path, &mut loaded, WRAPPER_KEY, record.created_array)?;
    Ok(RemoveOutcome::Removed)
}

/// Adds `dll_name=n,b` to the game's `WINEDLLOVERRIDES` variable: appended (`;name=n,b`) to an
/// existing value, otherwise the variable is created. `Ok(None)`: the user already has
/// `name=n,b`, nothing was changed. [`WriteError::DllConflict`]: the user forces the DLL to
/// something else.
pub fn add_dll_override(
    game: &LauncherGame,
    dll_name: &str,
) -> Result<Option<EnvRecord>, WriteError> {
    let path = config_path(game)?;
    let mut loaded = load(path)?;
    let current = effective(&loaded, game, ENV_KEY);
    let index = env_index(&current, DLL_VAR);
    let (key, existing) = match index {
        Some(i) => {
            let (key, value) = env_entry(&current[i]);
            let value = value.ok_or_else(|| WriteError::Malformed {
                path: path.to_path_buf(),
                what: ENV_KEY,
            })?;
            (key, Some(value))
        }
        None => (DLL_VAR.to_owned(), None),
    };
    let Some((after, text)) = add_to_value(existing.as_deref(), dll_name)? else {
        return Ok(None);
    };
    let (array, created_container) = array_mut(&mut loaded, game, path, ENV_KEY)?;
    match index.and_then(|i| array.get_mut(i)) {
        Some(entry) => entry["value"] = Value::String(after.clone()),
        None => array.push(json!({"key": key, "value": after})),
    }
    let record = EnvRecord {
        key,
        dll: dll_base(dll_name),
        created_var: index.is_none(),
        created_container,
        text,
        before: existing,
        after,
    };
    store(path, &loaded)?;
    Ok(Some(record))
}

/// Undoes [`add_dll_override`]: the exact previous value comes back when the value is still what
/// was written, otherwise only our `name=n,b` entry is taken out. A variable we created is
/// deleted once it is empty, and a per-game file we created is deleted once it holds nothing but
/// Heroic's blank structure.
pub fn remove_dll_override(
    game: &LauncherGame,
    record: &EnvRecord,
) -> Result<RemoveOutcome, WriteError> {
    let path = config_path(game)?;
    let Some(mut loaded) = load_existing(path)? else {
        return Ok(RemoveOutcome::NotFound);
    };
    let Some(array) = existing_array_mut(&mut loaded, game, ENV_KEY) else {
        return Ok(RemoveOutcome::NotFound);
    };
    let Some(index) = array.iter().rposition(|entry| {
        let key = env_entry(entry).0;
        key == record.key || key.eq_ignore_ascii_case(&record.key)
    }) else {
        return Ok(RemoveOutcome::NotFound);
    };
    let (_, current) = env_entry(&array[index]);
    let current = current.unwrap_or_default();
    let (edit, outcome) = match remove_from_value(&current, record, None) {
        ValueEdit::Keep => return Ok(RemoveOutcome::NotFound),
        edit if current == record.after => (edit, RemoveOutcome::Restored),
        edit => (edit, RemoveOutcome::Removed),
    };
    match edit {
        ValueEdit::Set(value) => array[index]["value"] = Value::String(value),
        _ => {
            array.remove(index);
        }
    }
    finish_removal(game, path, &mut loaded, ENV_KEY, record.created_container)?;
    Ok(outcome)
}

// ---- file handling -----------------------------------------------------------------------

struct Loaded {
    root: Map<String, Value>,
    /// Indentation unit of the file (Heroic writes two spaces).
    indent: Vec<u8>,
    /// Whether the file ended with a newline (Heroic's own writes do not).
    newline: bool,
    existed: bool,
}

fn config_path(game: &LauncherGame) -> Result<&Path, WriteError> {
    if game.launcher != LauncherKind::Heroic {
        return Err(WriteError::WrongLauncher);
    }
    game.config_path.as_deref().ok_or(WriteError::NoConfigPath)
}

/// The file's text, `None` when it does not exist.
pub(crate) fn read_limited(path: &Path) -> Result<Option<String>, WriteError> {
    let read_error = |source| WriteError::Read {
        path: path.to_path_buf(),
        source,
    };
    match fs::metadata(path) {
        Ok(meta) if meta.len() > MAX_FILE_BYTES => {
            return Err(WriteError::TooLarge {
                path: path.to_path_buf(),
                bytes: meta.len(),
            });
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(read_error(error)),
    }
    fs::read_to_string(path).map(Some).map_err(read_error)
}

fn load(path: &Path) -> Result<Loaded, WriteError> {
    let Some(text) = read_limited(path)? else {
        return Ok(Loaded {
            root: Map::new(),
            indent: b"  ".to_vec(),
            newline: false,
            existed: false,
        });
    };
    let value: Value = serde_json::from_str(&text).map_err(|source| WriteError::Json {
        path: path.to_path_buf(),
        source,
    })?;
    let Value::Object(root) = value else {
        return Err(WriteError::Malformed {
            path: path.to_path_buf(),
            what: "top level",
        });
    };
    let indent = text
        .lines()
        .skip(1)
        .find(|line| line.starts_with([' ', '\t']))
        .map(|line| {
            line.bytes()
                .take_while(|byte| matches!(byte, b' ' | b'\t'))
                .collect()
        })
        .unwrap_or_else(|| b"  ".to_vec());
    Ok(Loaded {
        root,
        indent,
        newline: text.ends_with('\n'),
        existed: true,
    })
}

/// Deletes a settings file this crate created (nothing of the user's is in it).
pub(crate) fn remove_file(path: &Path) -> Result<(), WriteError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(source) => Err(WriteError::Fs(FsError::Io {
            path: path.to_path_buf(),
            source,
        })),
    }
}

fn load_existing(path: &Path) -> Result<Option<Loaded>, WriteError> {
    Ok(Some(load(path)?).filter(|loaded| loaded.existed))
}

fn store(path: &Path, loaded: &Loaded) -> Result<(), WriteError> {
    use serde::Serialize as _;
    let mut buffer = Vec::new();
    let formatter = PrettyFormatter::with_indent(&loaded.indent);
    let mut serializer = serde_json::Serializer::with_formatter(&mut buffer, formatter);
    loaded
        .root
        .serialize(&mut serializer)
        .map_err(|source| WriteError::Json {
            path: path.to_path_buf(),
            source,
        })?;
    let mut text = String::from_utf8_lossy(&buffer).into_owned();
    if loaded.newline {
        text.push('\n');
    }
    fsx::write_with_backup(path, text.as_bytes())?;
    Ok(())
}

/// The game's own object in the file, created (in the shape Heroic writes) when missing.
fn section_mut<'a>(
    loaded: &'a mut Loaded,
    game: &LauncherGame,
    path: &Path,
) -> Result<&'a mut Map<String, Value>, WriteError> {
    if !loaded.root.contains_key(&game.id) {
        let fresh_file = loaded.root.is_empty();
        loaded.root.insert(game.id.clone(), json!({}));
        if fresh_file {
            loaded.root.insert("version".into(), json!("v0"));
            loaded.root.insert("explicit".into(), json!(true));
        }
    }
    loaded
        .root
        .get_mut(&game.id)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| WriteError::Malformed {
            path: path.to_path_buf(),
            what: "game section",
        })
}

/// The global default array (`config.json` `defaultSettings.<key>`), empty when unknown. The
/// file is found from the game's `GamesConfig/<app>.json` path.
fn global_array(game: &LauncherGame, key: &str) -> Vec<Value> {
    let Some(root) = game
        .config_path
        .as_deref()
        .and_then(Path::parent)
        .filter(|dir| dir.file_name().is_some_and(|name| name == "GamesConfig"))
        .and_then(Path::parent)
    else {
        return Vec::new();
    };
    let Ok(Some(text)) = read_limited(&root.join("config.json")) else {
        return Vec::new();
    };
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|doc| doc.pointer(&format!("/defaultSettings/{key}")).cloned())
        .and_then(|value| match value {
            Value::Array(items) => Some(items),
            _ => None,
        })
        .unwrap_or_default()
}

/// The array Heroic applies: the game's own, or the global default when the game has none.
fn effective(loaded: &Loaded, game: &LauncherGame, key: &str) -> Vec<Value> {
    match loaded
        .root
        .get(&game.id)
        .and_then(|section| section.get(key))
    {
        Some(Value::Array(items)) => items.clone(),
        Some(_) => Vec::new(),
        None => global_array(game, key),
    }
}

/// The game's own array for writing, created (seeded from the global default) when missing.
/// The flag says whether it was created.
fn array_mut<'a>(
    loaded: &'a mut Loaded,
    game: &LauncherGame,
    path: &Path,
    key: &'static str,
) -> Result<(&'a mut Vec<Value>, bool), WriteError> {
    let seed = global_array(game, key);
    let section = section_mut(loaded, game, path)?;
    let created = !section.contains_key(key);
    if created {
        section.insert(key.to_owned(), Value::Array(seed));
    }
    match section.get_mut(key) {
        Some(Value::Array(items)) => Ok((items, created)),
        _ => Err(WriteError::Malformed {
            path: path.to_path_buf(),
            what: key,
        }),
    }
}

fn existing_array_mut<'a>(
    loaded: &'a mut Loaded,
    game: &LauncherGame,
    key: &str,
) -> Option<&'a mut Vec<Value>> {
    match loaded.root.get_mut(&game.id)?.get_mut(key)? {
        Value::Array(items) => Some(items),
        _ => None,
    }
}

/// After an entry was taken out: when we created the array, drop it again if it is back to the
/// global default, drop a game section that became empty, and delete the file when only
/// Heroic's blank structure is left; otherwise write the file.
fn finish_removal(
    game: &LauncherGame,
    path: &Path,
    loaded: &mut Loaded,
    key: &str,
    created: bool,
) -> Result<(), WriteError> {
    if created {
        let seed = global_array(game, key);
        if let Some(section) = loaded.root.get_mut(&game.id).and_then(Value::as_object_mut) {
            if section.get(key).and_then(Value::as_array) == Some(&seed) {
                section.shift_remove(key);
            }
            if section.is_empty() {
                loaded.root.shift_remove(&game.id);
            }
        }
        if loaded
            .root
            .keys()
            .all(|name| name == "version" || name == "explicit")
        {
            return remove_file(path);
        }
    }
    store(path, loaded)
}

// ---- JSON entries ------------------------------------------------------------------------

fn wrapper_of(entry: &Value) -> Option<Wrapper> {
    let exe = entry.get("exe")?.as_str()?;
    (!exe.trim().is_empty()).then(|| Wrapper {
        exe: exe.to_owned(),
        args: entry
            .get("args")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    })
}

/// `(key, value)` of an `enviromentOptions` entry; the value is `None` when it is not text.
fn env_entry(entry: &Value) -> (String, Option<String>) {
    (
        entry
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        entry
            .get("value")
            .and_then(Value::as_str)
            .map(str::to_owned),
    )
}

fn env_index(entries: &[Value], name: &str) -> Option<usize> {
    entries
        .iter()
        .rposition(|entry| env_entry(entry).0.eq_ignore_ascii_case(name))
}

fn env_map(entries: &[Value]) -> BTreeMap<String, String> {
    entries
        .iter()
        .filter_map(|entry| {
            let (key, value) = env_entry(entry);
            (!key.is_empty()).then_some((key, value?))
        })
        .collect()
}
