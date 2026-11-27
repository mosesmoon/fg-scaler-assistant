//! Writing per-game launch settings of Lutris games: a command prefix (the wrapper) and a
//! `WINEDLLOVERRIDES` entry, the structured equivalent of a Steam launch-option string.
//!
//! Checked against the Lutris sources (`github.com/lutris/lutris`):
//!
//! * `lutris/config.py`: the per-game file `<CONFIG_DIR>/games/<configpath>.yml` has the
//!   sections `game`, `system` and one named after the runner. `update_cascaded_config` builds
//!   the effective `system` options from `system.yml`, then `runners/<runner>.yml`, then the
//!   game file; `merge_to_system_config` merges `system.env` key by key, every other option
//!   (`prefix_command` included) is replaced by the more specific level. When Lutris saves a
//!   file it writes `yaml.safe_dump(config, default_flow_style=False)` of the dictionary
//!   without empty values (`lutris/util/yaml.py`), so empty sections are never kept.
//! * `lutris/sysoptions.py`: `system.prefix_command` is a string, `system.env` a mapping.
//! * `lutris/runner_interpreter.py: get_launch_parameters`: the game command becomes
//!   `shlex.split(os.path.expandvars(prefix_command)) + command`; the prefix is therefore
//!   shell-quoted text, and `$NAME` in it is expanded even inside quotes (a wrapper path that
//!   contains a `$` is not safe).
//! * `lutris/runners/runner.py: get_env`: `system.env` becomes the game's environment.
//!
//! Because the settings cascade, a game file without `prefix_command` (or without the variable)
//! inherits the value of `runners/<runner>.yml` / `system.yml`. The writers seed a missing
//! value from there before adding to it, so an inherited prefix or `WINEDLLOVERRIDES` is not
//! dropped for this game, and removal deletes a value again once it is back to what is
//! inherited.
//!
//! Only `system.prefix_command` and `system.env` are touched; every other key keeps its value
//! and position, and writes go through [`fgsa_core::fsx::write_with_backup`]. **Comments cannot
//! survive**: the file is parsed into `serde_norway` values and written back, so comments,
//! anchors and the original quoting style of a hand-written file are lost on the first write
//! (the data and the key order are kept). A file this module wrote stays stable across further
//! round trips.
//!
//! **Lutris rewrites these files while it runs** (saving a game's options dialog writes the
//! whole file), so an edit made behind its back can be lost. The functions do not check; call
//! [`launcher_running`] first and let the caller decide.
//!
//! The shared error, record and outcome types live in [`crate::heroic_write`].

use std::collections::BTreeMap;
use std::path::Path;

use fgsa_core::fsx;
use serde::{Deserialize, Serialize};
use serde_norway::{Mapping, Value};

use crate::heroic_write::{
    DLL_VAR, ValueEdit, add_to_value, dll_base, read_limited, remove_file, remove_from_value,
};
pub use crate::heroic_write::{EnvRecord, RemoveOutcome, WriteError, launcher_running};
use crate::model::{LauncherGame, LauncherKind, Store};

/// A game's effective launch settings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchSettings {
    /// `system.env` merged over the runner and system levels.
    pub env: BTreeMap<String, String>,
    /// `system.prefix_command`: the game file's, else the runner or system level's.
    pub prefix_command: Option<String>,
}

/// What [`add_wrapper`] did; keep it to undo the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrapperRecord {
    /// The inserted text, including the separating space after it when other text follows.
    pub text: String,
    /// `prefix_command` of the game file before the change (`None`: the key did not exist).
    pub before: Option<String>,
    /// `prefix_command` right after the change.
    pub after: String,
    /// A command with the same executable file name was already in the prefix; nothing was
    /// written and [`remove_wrapper`] leaves it alone.
    pub already_present: bool,
}

// ---- public API --------------------------------------------------------------------------

/// The game's launch settings as Lutris applies them. An unreadable or malformed file reads as
/// empty.
pub fn read_settings(game: &LauncherGame) -> LaunchSettings {
    let Some(path) = game.config_path.as_deref() else {
        return LaunchSettings::default();
    };
    let Ok(loaded) = load(path) else {
        return LaunchSettings::default();
    };
    let inherited = inherited(game);
    let mut env = inherited.env;
    env.extend(env_map(system_of(&loaded.root).and_then(|s| s.get("env"))));
    LaunchSettings {
        env,
        prefix_command: effective_prefix(&loaded.root, &inherited.prefix),
    }
}

/// Whether the effective command prefix contains a command whose file name is `file_name`
/// (compared without regard to case).
pub fn has_wrapper(game: &LauncherGame, file_name: &str) -> bool {
    read_settings(game)
        .prefix_command
        .is_some_and(|prefix| prefix_has(&prefix, file_name))
}

/// Puts `exe_path` (quoted for the shell when needed) and `args` in front of the game's
/// `system.prefix_command`, keeping whatever the user already has after it. When the prefix
/// already contains a command with the same file name nothing is written and the record is
/// marked `already_present`.
pub fn add_wrapper(
    game: &LauncherGame,
    exe_path: &Path,
    args: &str,
) -> Result<WrapperRecord, WriteError> {
    let path = config_path(game)?;
    let exe = exe_path.to_str().ok_or(WriteError::NonUtf8Path)?;
    let mut loaded = load(path)?;
    let inherited = inherited(game);
    let before = own_prefix(&loaded, path)?;
    let current = before.clone().or(inherited.prefix);
    let name = exe_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let already_present = current
        .as_deref()
        .is_some_and(|prefix| prefix_has(prefix, &name));
    let mut text = shell_quote(exe);
    if !args.trim().is_empty() {
        text.push(' ');
        text.push_str(args.trim());
    }
    let rest = current.filter(|prefix| !prefix.trim().is_empty());
    if rest.is_some() {
        text.push(' ');
    }
    let after = format!("{text}{}", rest.unwrap_or_default());
    let record = WrapperRecord {
        text,
        before,
        after,
        already_present,
    };
    if already_present {
        return Ok(WrapperRecord {
            text: String::new(),
            ..record
        });
    }
    let system = system_mut(&mut loaded.root, path)?;
    system.insert(key("prefix_command"), Value::String(record.after.clone()));
    store(path, &loaded)?;
    Ok(record)
}

/// Takes the text [`add_wrapper`] inserted out of `prefix_command`; what the user has around it
/// stays. When the prefix is still as `add_wrapper` left it, the previous state comes back
/// exactly (the key is deleted again if it did not exist). A game file that [`add_wrapper`]
/// created is deleted once nothing is left in it.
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
    let Some(current) = own_prefix(&loaded, path)? else {
        return Ok(RemoveOutcome::NotFound);
    };
    let created = record.before.is_none();
    let (new, outcome) = if current == record.after {
        (record.before.clone(), RemoveOutcome::Restored)
    } else if !record.text.is_empty() && current.contains(&record.text) {
        (
            Some(current.replacen(&record.text, "", 1)),
            RemoveOutcome::Removed,
        )
    } else {
        return Ok(RemoveOutcome::NotFound);
    };
    let inherited = inherited(game).prefix;
    let new = new.filter(|value| {
        !(created && (value.trim().is_empty() || Some(value) == inherited.as_ref()))
    });
    if let Some(system) = system_of_mut(&mut loaded.root) {
        match new {
            Some(value) => {
                system.insert(key("prefix_command"), Value::String(value));
            }
            None => {
                system.shift_remove("prefix_command");
            }
        }
    }
    finish_removal(path, &mut loaded, created)?;
    Ok(outcome)
}

/// Adds `dll_name=n,b` to the game's `system.env.WINEDLLOVERRIDES`: appended (`;name=n,b`) to an
/// existing value, otherwise the variable is created. `Ok(None)`: the user already has
/// `name=n,b`, nothing was changed. [`WriteError::DllConflict`]: the user forces the DLL to
/// something else.
pub fn add_dll_override(
    game: &LauncherGame,
    dll_name: &str,
) -> Result<Option<EnvRecord>, WriteError> {
    let path = config_path(game)?;
    let mut loaded = load(path)?;
    let own = own_var(&loaded, path)?;
    let inherited = inherited(game).env.get(DLL_VAR).cloned();
    let existing = own.clone().or(inherited);
    let Some((after, text)) = add_to_value(existing.as_deref(), dll_name)? else {
        return Ok(None);
    };
    let system = system_mut(&mut loaded.root, path)?;
    let created_container = !matches!(system.get("env"), Some(Value::Mapping(_)));
    let env = mapping_mut(system, "env", path)?;
    env.insert(key(DLL_VAR), Value::String(after.clone()));
    let record = EnvRecord {
        key: DLL_VAR.to_owned(),
        dll: dll_base(dll_name),
        created_var: own.is_none(),
        created_container,
        text,
        before: own,
        after,
    };
    store(path, &loaded)?;
    Ok(Some(record))
}

/// Undoes [`add_dll_override`]: the exact previous value comes back when the value is still what
/// was written, otherwise only our `name=n,b` entry is taken out. A variable we created is
/// deleted once it is empty (or equals what the runner or system level gives anyway), and so are
/// the `env` and `system` sections and the game file when we created them and nothing is left.
pub fn remove_dll_override(
    game: &LauncherGame,
    record: &EnvRecord,
) -> Result<RemoveOutcome, WriteError> {
    let path = config_path(game)?;
    let Some(mut loaded) = load_existing(path)? else {
        return Ok(RemoveOutcome::NotFound);
    };
    let Some(current) = own_var(&loaded, path)? else {
        return Ok(RemoveOutcome::NotFound);
    };
    let inherited = inherited(game).env.get(&record.key).cloned();
    let edit = remove_from_value(&current, record, inherited.as_deref());
    let outcome = if current == record.after {
        RemoveOutcome::Restored
    } else {
        RemoveOutcome::Removed
    };
    let Some(env) = system_of_mut(&mut loaded.root).and_then(|s| match s.get_mut("env") {
        Some(Value::Mapping(env)) => Some(env),
        _ => None,
    }) else {
        return Ok(RemoveOutcome::NotFound);
    };
    match edit {
        ValueEdit::Keep => return Ok(RemoveOutcome::NotFound),
        ValueEdit::Set(value) => {
            env.insert(key(&record.key), Value::String(value));
        }
        ValueEdit::Delete => {
            env.shift_remove(record.key.as_str());
        }
    }
    finish_removal(
        path,
        &mut loaded,
        record.created_var || record.created_container,
    )?;
    Ok(outcome)
}

// ---- file handling -----------------------------------------------------------------------

struct Loaded {
    root: Mapping,
    existed: bool,
}

fn config_path(game: &LauncherGame) -> Result<&Path, WriteError> {
    if game.launcher != LauncherKind::Lutris {
        return Err(WriteError::WrongLauncher);
    }
    game.config_path.as_deref().ok_or(WriteError::NoConfigPath)
}

fn key(name: &str) -> Value {
    Value::String(name.to_owned())
}

fn parse_mapping(path: &Path, text: &str) -> Result<Mapping, WriteError> {
    match serde_norway::from_str::<Value>(text) {
        Ok(Value::Mapping(mapping)) => Ok(mapping),
        Ok(Value::Null) => Ok(Mapping::new()),
        Ok(_) => Err(WriteError::Malformed {
            path: path.to_path_buf(),
            what: "top level",
        }),
        Err(source) => Err(WriteError::Yaml {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn load(path: &Path) -> Result<Loaded, WriteError> {
    Ok(match read_limited(path)? {
        Some(text) => Loaded {
            root: parse_mapping(path, &text)?,
            existed: true,
        },
        None => Loaded {
            root: Mapping::new(),
            existed: false,
        },
    })
}

fn load_existing(path: &Path) -> Result<Option<Loaded>, WriteError> {
    Ok(Some(load(path)?).filter(|loaded| loaded.existed))
}

fn store(path: &Path, loaded: &Loaded) -> Result<(), WriteError> {
    let text = serde_norway::to_string(&Value::Mapping(loaded.root.clone())).map_err(|source| {
        WriteError::Yaml {
            path: path.to_path_buf(),
            source,
        }
    })?;
    fsx::write_with_backup(path, text.as_bytes())?;
    Ok(())
}

fn system_of(root: &Mapping) -> Option<&Mapping> {
    root.get("system").and_then(Value::as_mapping)
}

fn system_of_mut(root: &mut Mapping) -> Option<&mut Mapping> {
    match root.get_mut("system") {
        Some(Value::Mapping(system)) => Some(system),
        _ => None,
    }
}

/// The mapping under `name`, replacing a missing or empty (`null`) value with a new one.
fn mapping_mut<'a>(
    parent: &'a mut Mapping,
    name: &'static str,
    path: &Path,
) -> Result<&'a mut Mapping, WriteError> {
    let slot = parent.entry(key(name)).or_insert(Value::Null);
    if !slot.is_mapping() {
        *slot = Value::Mapping(Mapping::new());
    }
    slot.as_mapping_mut().ok_or_else(|| WriteError::Malformed {
        path: path.to_path_buf(),
        what: name,
    })
}

/// The `system` mapping for writing; a `system:` with no value is replaced, any other
/// non-mapping value is an error.
fn system_mut<'a>(root: &'a mut Mapping, path: &Path) -> Result<&'a mut Mapping, WriteError> {
    match root.get("system") {
        None | Some(Value::Null | Value::Mapping(_)) => mapping_mut(root, "system", path),
        Some(_) => Err(WriteError::Malformed {
            path: path.to_path_buf(),
            what: "system",
        }),
    }
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn env_map(env: Option<&Value>) -> BTreeMap<String, String> {
    env.and_then(Value::as_mapping)
        .map(|mapping| {
            mapping
                .iter()
                .filter_map(|(name, value)| {
                    let name = text_of(name).filter(|name| !name.is_empty())?;
                    Some((name, text_of(value).unwrap_or_default()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `system.prefix_command` of the game file itself.
fn own_prefix(loaded: &Loaded, path: &Path) -> Result<Option<String>, WriteError> {
    match system_of(&loaded.root).and_then(|system| system.get("prefix_command")) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(WriteError::Malformed {
            path: path.to_path_buf(),
            what: "prefix_command",
        }),
    }
}

/// `system.env.WINEDLLOVERRIDES` of the game file itself.
fn own_var(loaded: &Loaded, path: &Path) -> Result<Option<String>, WriteError> {
    let env = match system_of(&loaded.root).and_then(|system| system.get("env")) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Mapping(env)) => env,
        Some(_) => {
            return Err(WriteError::Malformed {
                path: path.to_path_buf(),
                what: "env",
            });
        }
    };
    match env.get(DLL_VAR) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => text_of(value)
            .map(Some)
            .ok_or_else(|| WriteError::Malformed {
                path: path.to_path_buf(),
                what: "env",
            }),
    }
}

fn effective_prefix(root: &Mapping, inherited: &Option<String>) -> Option<String> {
    match system_of(root).and_then(|system| system.get("prefix_command")) {
        Some(Value::String(text)) => Some(text.clone()),
        _ => inherited.clone(),
    }
    .filter(|prefix| !prefix.trim().is_empty())
}

/// After text was taken out: when we created something, drop `env` and `system` sections that
/// became empty and delete the file when nothing is left; otherwise write it.
fn finish_removal(path: &Path, loaded: &mut Loaded, created: bool) -> Result<(), WriteError> {
    if created {
        if let Some(system) = system_of_mut(&mut loaded.root) {
            if matches!(system.get("env"), Some(Value::Mapping(env)) if env.is_empty()) {
                system.shift_remove("env");
            }
            if system.is_empty() {
                loaded.root.shift_remove("system");
            }
        }
        if loaded.root.is_empty() {
            return remove_file(path);
        }
    }
    store(path, loaded)
}

// ---- inherited levels --------------------------------------------------------------------

#[derive(Default)]
struct Inherited {
    env: BTreeMap<String, String>,
    prefix: Option<String>,
}

/// `system` options of `system.yml` and `runners/<runner>.yml` next to the game's `games`
/// folder, merged the way `update_cascaded_config` does (env key by key, the rest replaced).
fn inherited(game: &LauncherGame) -> Inherited {
    let mut result = Inherited::default();
    let Some(config_dir) = game
        .config_path
        .as_deref()
        .and_then(Path::parent)
        .filter(|dir| dir.file_name().is_some_and(|name| name == "games"))
        .and_then(Path::parent)
    else {
        return result;
    };
    let mut files = vec![config_dir.join("system.yml")];
    if let Store::LutrisRunner(runner) = &game.store
        && !runner.is_empty()
        && !runner.contains(['/', '\\'])
    {
        files.push(config_dir.join("runners").join(format!("{runner}.yml")));
    }
    for file in files {
        let Ok(Some(text)) = read_limited(&file) else {
            continue;
        };
        let Ok(doc) = parse_mapping(&file, &text) else {
            continue;
        };
        let Some(system) = system_of(&doc) else {
            continue;
        };
        result.env.extend(env_map(system.get("env")));
        if let Some(Value::String(prefix)) = system.get("prefix_command")
            && !prefix.is_empty()
        {
            result.prefix = Some(prefix.clone());
        }
    }
    result
}

// ---- shell text --------------------------------------------------------------------------

/// `text` as one shell word for Python's `shlex.split`: plain when it only has safe characters,
/// otherwise in single quotes.
fn shell_quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    if plain {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// `shlex.split`-like word splitting (POSIX rules: single quotes, double quotes with backslash
/// escapes, backslash outside quotes).
fn shell_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    word.push(q);
                }
            }
            '"' => {
                started = true;
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some(e @ ('"' | '\\' | '$' | '`')) => word.push(e),
                            Some(e) => {
                                word.push('\\');
                                word.push(e);
                            }
                            None => word.push('\\'),
                        },
                        q => word.push(q),
                    }
                }
            }
            '\\' => {
                started = true;
                if let Some(e) = chars.next() {
                    word.push(e);
                }
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

fn prefix_has(prefix: &str, file_name: &str) -> bool {
    shell_words(prefix).iter().any(|word| {
        Path::new(word)
            .file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(file_name))
    })
}
