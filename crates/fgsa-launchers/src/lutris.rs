//! Read-only discovery of games installed through Lutris.
//!
//! Paths and fields were checked against the Lutris sources (`github.com/lutris/lutris`):
//!
//! * `lutris/settings.py`: `DATA_DIR` is `~/.local/share/lutris` and `CONFIG_DIR` is
//!   `~/.config/lutris`, which falls back to `DATA_DIR` when it does not exist; the Flatpak
//!   (`net.lutris.Lutris`) keeps both below `~/.var/app/net.lutris.Lutris/{config,data}/lutris`.
//!   The database is `<DATA_DIR>/pga.db` and per-game files are `<CONFIG_DIR>/games/
//!   <configpath>.yml`; because the config directory can appear later than the files, both
//!   `games` folders are searched.
//! * `lutris/database/schema.py`: the `games` table (`id`, `name`, `slug`, `runner`,
//!   `directory`, `executable`, `installed`, `configpath`, ...). The file is opened read-only
//!   and immutable (`file:...?mode=ro&immutable=1`), so no lock, journal or WAL file is
//!   touched and a running Lutris is not disturbed. A change Lutris has not yet checkpointed
//!   out of a WAL file is not visible to an immutable reader.
//! * `lutris/config.py`: the game YAML has the sections `game`, `system` and one named after
//!   the runner. `lutris/runners/wine.py` and `linux.py` define `game.exe`, `game.args`,
//!   `game.prefix`, `game.working_dir` and `<runner>.version` / `custom_wine_path`;
//!   `lutris/runners/runner.py: game_path` shows a relative `exe` is joined to
//!   `games.directory`; `lutris/util/wine/prefix.py: find_prefix` finds a prefix by walking up
//!   from the executable. `lutris/sysoptions.py` defines `system.env` (a mapping) and
//!   `system.prefix_command` (a command line). Lutris' other cascade levels (`system.yml`,
//!   `runners/<runner>.yml`) are not read, except the Wine version of `runners/wine.yml`.
//! * Proton is a Wine version of the `wine` runner (`lutris/util/wine/proton.py`), not a runner
//!   of its own; a version name containing `proton` is classified as Proton.

use std::collections::BTreeMap;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row};
use serde_norway::Value;

use crate::model::{
    Discovery, DiscoveryWarning, LauncherGame, LauncherKind, Platform, Store, WarningKind,
    expand_tilde, fix_path_case, read_text,
};

/// Largest game YAML read (Lutris' own files are a few hundred bytes).
const MAX_YAML_BYTES: usize = 1024 * 1024;

/// One Lutris installation: its config and data directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LutrisRoot {
    /// `~/.config/lutris` (or the Flatpak equivalent); may not exist.
    pub config_dir: PathBuf,
    /// `~/.local/share/lutris` (or the Flatpak equivalent).
    pub data_dir: PathBuf,
    /// Whether this is the Flatpak sandbox copy.
    pub flatpak: bool,
}

impl LutrisRoot {
    /// The existing `pga.db`, preferring the data directory.
    pub fn db_path(&self) -> Option<PathBuf> {
        [&self.data_dir, &self.config_dir]
            .into_iter()
            .map(|dir| dir.join("pga.db"))
            .find(|path| path.is_file())
    }

    /// The folders that may hold `<configpath>.yml` files, most likely first.
    pub fn game_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.config_dir.join("games")];
        let data = self.data_dir.join("games");
        if !dirs.contains(&data) {
            dirs.push(data);
        }
        dirs
    }

    /// Where the YAML of `configpath` lives, or would be created: the folder that has it, else
    /// the first existing games folder, else the config folder.
    pub fn game_yaml_path(&self, configpath: &str) -> PathBuf {
        let dirs = self.game_dirs();
        let file = format!("{configpath}.yml");
        dirs.iter()
            .map(|dir| dir.join(&file))
            .find(|path| path.is_file())
            .unwrap_or_else(|| {
                let dir = dirs.iter().find(|dir| dir.is_dir()).unwrap_or(&dirs[0]);
                dir.join(file)
            })
    }
}

/// The Lutris installations below `home` that have a `pga.db` (native first, then Flatpak).
pub fn locations(home: &Path) -> Vec<LutrisRoot> {
    let flatpak = home.join(".var/app/net.lutris.Lutris");
    [
        LutrisRoot {
            config_dir: home.join(".config/lutris"),
            data_dir: home.join(".local/share/lutris"),
            flatpak: false,
        },
        LutrisRoot {
            config_dir: flatpak.join("config/lutris"),
            data_dir: flatpak.join("data/lutris"),
            flatpak: true,
        },
    ]
    .into_iter()
    .filter(|root| root.db_path().is_some())
    .collect()
}

/// Installed games of every Lutris installation below `home`.
pub fn discover(home: &Path) -> Discovery {
    let mut all = Discovery::default();
    for root in locations(home) {
        all.merge(discover_root(&root, home));
    }
    all
}

/// Installed games of one Lutris installation. `home` expands `~` in stored paths.
///
/// Only installed rows are returned. `steam` runner rows are skipped (the Steam scanner finds
/// those games); runners other than `wine` and `linux` come back as [`Platform::Other`].
pub fn discover_root(root: &LutrisRoot, home: &Path) -> Discovery {
    let mut out = Discovery::default();
    let Some(db_path) = root.db_path() else {
        return out;
    };
    let rows = match read_rows(&db_path) {
        Ok(rows) => rows,
        Err(error) => {
            out.warnings.push(DiscoveryWarning {
                path: db_path,
                game_id: None,
                kind: WarningKind::Database {
                    message: error.to_string(),
                },
            });
            return out;
        }
    };
    let wine_defaults = runner_level_wine(root);
    for row in rows {
        if !row.installed {
            continue;
        }
        let runner = row.runner.clone().unwrap_or_default();
        if runner.eq_ignore_ascii_case("steam") {
            continue;
        }
        build_game(root, home, &wine_defaults, row, runner, &mut out);
    }
    out
}

// ---- database ----------------------------------------------------------------------------

#[derive(Debug)]
struct DbRow {
    id: i64,
    name: Option<String>,
    slug: Option<String>,
    runner: Option<String>,
    directory: Option<String>,
    executable: Option<String>,
    configpath: Option<String>,
    installed: bool,
}

/// `file:<path>?mode=ro&immutable=1` with the path percent-encoded.
fn sqlite_uri(path: &Path) -> String {
    let mut uri = String::from("file:");
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                uri.push(char::from(byte));
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    uri
}

fn read_rows(db_path: &Path) -> rusqlite::Result<Vec<DbRow>> {
    let connection = Connection::open_with_flags(
        sqlite_uri(db_path),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut statement = connection.prepare("SELECT * FROM games ORDER BY id")?;
    let mut rows = statement.query([])?;
    let mut games = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(id) = integer(row, "id") else {
            continue;
        };
        games.push(DbRow {
            id,
            name: text(row, "name"),
            slug: text(row, "slug"),
            runner: text(row, "runner"),
            directory: text(row, "directory"),
            executable: text(row, "executable"),
            configpath: text(row, "configpath"),
            installed: integer(row, "installed").is_some_and(|installed| installed != 0),
        });
    }
    Ok(games)
}

/// A column as text; `None` for NULL, an empty value or a missing column.
fn text(row: &Row<'_>, column: &str) -> Option<String> {
    let value = match row.get_ref(column).ok()? {
        ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        ValueRef::Integer(number) => number.to_string(),
        _ => return None,
    };
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// A column as an integer (SQLite is loose: text digits count); `None` for NULL or missing.
fn integer(row: &Row<'_>, column: &str) -> Option<i64> {
    match row.get_ref(column).ok()? {
        ValueRef::Integer(number) => Some(number),
        ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).trim().parse().ok(),
        _ => None,
    }
}

// ---- YAML --------------------------------------------------------------------------------

/// A YAML scalar as text (numbers and booleans are legal values of a Lutris env variable).
fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn str_at(section: Option<&Value>, key: &str) -> Option<String> {
    let text = scalar(section?.get(key)?)?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The Wine `version` and `custom_wine_path` of `runners/wine.yml`, the level below a game.
fn runner_level_wine(root: &LutrisRoot) -> (Option<String>, Option<String>) {
    for dir in [&root.config_dir, &root.data_dir] {
        let Ok(text) = std::fs::read_to_string(dir.join("runners/wine.yml")) else {
            continue;
        };
        if text.len() > MAX_YAML_BYTES {
            continue;
        }
        if let Ok(doc) = serde_norway::from_str::<Value>(&text) {
            let wine = doc.get("wine");
            return (str_at(wine, "version"), str_at(wine, "custom_wine_path"));
        }
    }
    (None, None)
}

/// Reads and parses the per-game YAML; a missing file or malformed document yields `Null`.
fn read_game_yaml(path: &Path, game_id: &str, out: &mut Discovery) -> Value {
    let Some(text) = read_text(path, &mut out.warnings) else {
        return Value::Null;
    };
    let warning = |kind| DiscoveryWarning {
        path: path.to_path_buf(),
        game_id: Some(game_id.to_string()),
        kind,
    };
    if text.len() > MAX_YAML_BYTES {
        out.warnings.push(warning(WarningKind::TooLarge {
            bytes: text.len() as u64,
        }));
        return Value::Null;
    }
    match serde_norway::from_str::<Value>(&text) {
        Ok(value) => value,
        Err(error) => {
            out.warnings.push(warning(WarningKind::Malformed {
                message: error.to_string(),
            }));
            Value::Null
        }
    }
}

// ---- building games ----------------------------------------------------------------------

/// `exe` against the game folder as Lutris does (`runner.py: game_path`, `wine.py: game_exe`).
/// Tolerant additions: other bases (working directory, prefix) when the file is not in the game
/// folder, Windows separators, and case-insensitive component matching (`fix_path_case`).
/// Without any base the executable cannot be resolved (Lutris would search `PATH`).
fn resolve_exe(exe: &str, bases: &[&Path], home: &Path) -> Option<PathBuf> {
    let direct = expand_tilde(exe, home);
    if direct.is_absolute() {
        return Some(fix_path_case(&direct));
    }
    let relative = exe.replace('\\', "/");
    bases
        .iter()
        .map(|base| fix_path_case(&base.join(&relative)))
        .find(|candidate| candidate.is_file())
        .or_else(|| bases.first().map(|base| base.join(&relative)))
}

fn is_prefix(dir: &Path) -> bool {
    dir.join("drive_c").is_dir() && dir.join("user.reg").exists()
}

/// A prefix found by walking up from the executable (`prefix.py: find_prefix`).
fn find_prefix(exe: &Path) -> Option<PathBuf> {
    let mut dir = exe.parent()?;
    loop {
        if is_prefix(dir) {
            return Some(dir.to_path_buf());
        }
        for sub in ["prefix", "pfx"] {
            let candidate = dir.join(sub);
            if is_prefix(&candidate) {
                return Some(candidate);
            }
        }
        dir = dir.parent()?;
    }
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && name != ".." && !name.contains(['/', '\\', '\0'])
}

fn build_game(
    root: &LutrisRoot,
    home: &Path,
    wine_defaults: &(Option<String>, Option<String>),
    row: DbRow,
    runner: String,
    out: &mut Discovery,
) {
    let id = row.id.to_string();
    let lower = runner.to_lowercase();
    let platform = match lower.as_str() {
        "wine" | "proton" => Platform::Windows,
        "linux" => Platform::Linux,
        _ => Platform::Other,
    };
    let configpath = row.configpath.as_deref().filter(|name| is_plain_name(name));
    let config_path = configpath.map(|name| root.game_yaml_path(name));
    let doc = match &config_path {
        Some(path) => read_game_yaml(path, &id, out),
        None => Value::Null,
    };
    let game = doc.get("game");
    let system = doc.get("system");
    let runner_section = (!lower.is_empty())
        .then(|| doc.get(lower.as_str()))
        .flatten();

    let game_dir = row.directory.as_deref().map(|dir| expand_tilde(dir, home));
    let working_dir = str_at(game, "working_dir").map(|dir| expand_tilde(&dir, home));
    let configured_prefix = str_at(game, "prefix").map(|prefix| expand_tilde(&prefix, home));
    let exe_text = str_at(game, "exe")
        .or_else(|| str_at(game, "main_file"))
        .or_else(|| row.executable.clone());
    let mut bases: Vec<&Path> = Vec::new();
    bases.extend(game_dir.as_deref());
    bases.extend(working_dir.as_deref());
    bases.extend(configured_prefix.as_deref());
    let executable = exe_text
        .as_deref()
        .and_then(|exe| resolve_exe(exe, &bases, home));

    let install_dir = game_dir.clone().or_else(|| {
        executable
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    });
    let install_dir = match install_dir {
        Some(dir) => dir,
        None if platform == Platform::Other => PathBuf::new(),
        None => {
            out.warnings.push(DiscoveryWarning {
                path: config_path.unwrap_or_else(|| root.data_dir.join("pga.db")),
                game_id: Some(id),
                kind: WarningKind::MissingField { field: "directory" },
            });
            return;
        }
    };

    let (mut runner_version, mut custom_wine) = (None, None);
    let mut wine_prefix = None;
    if lower == "wine" {
        runner_version = str_at(runner_section, "version").or_else(|| wine_defaults.0.clone());
        custom_wine =
            str_at(runner_section, "custom_wine_path").or_else(|| wine_defaults.1.clone());
        wine_prefix = configured_prefix.clone().or_else(|| {
            executable
                .as_deref()
                .filter(|_| platform == Platform::Windows)
                .and_then(find_prefix)
        });
    }
    let is_proton = runner_version
        .as_deref()
        .is_some_and(|version| version.to_lowercase().contains("proton"));
    let wine_binary = match runner_version.as_deref() {
        Some("custom") => custom_wine.map(|path| expand_tilde(&path, home)),
        Some(version) if !is_proton && is_plain_name(version) => Some(
            root.data_dir
                .join("runners/wine")
                .join(version)
                .join("bin/wine"),
        )
        .filter(|path| path.is_file()),
        _ => None,
    };

    let env: BTreeMap<String, String> = system
        .and_then(|system| system.get("env"))
        .and_then(Value::as_mapping)
        .map(|mapping| {
            mapping
                .iter()
                .filter_map(|(key, value)| {
                    let key = scalar(key).filter(|key| !key.is_empty())?;
                    Some((key, scalar(value).unwrap_or_default()))
                })
                .collect()
        })
        .unwrap_or_default();

    let title = row
        .name
        .clone()
        .or_else(|| row.slug.clone())
        .unwrap_or_else(|| id.clone());
    out.games.push(LauncherGame {
        launcher: LauncherKind::Lutris,
        store: Store::LutrisRunner(runner),
        id,
        slug: row.slug,
        title,
        install_dir,
        executable,
        platform,
        wine_prefix,
        wine_binary,
        runner_version,
        is_proton,
        working_dir,
        config_path,
        env,
        wrappers: str_at(system, "prefix_command").into_iter().collect(),
        launcher_args: str_at(game, "args"),
        is_installed: true,
        flatpak: root.flatpak,
    });
}
