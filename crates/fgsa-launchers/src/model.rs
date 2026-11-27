//! Launcher-neutral types shared by the Heroic and Lutris discovery modules.
//!
//! Discovery is strictly read-only: nothing here writes to a launcher's files. Individual
//! unreadable or malformed files never abort a scan; they are collected as
//! [`DiscoveryWarning`]s next to the games that could be read ([`Discovery`]).

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

/// Largest launcher file discovery will read (library caches are a few MiB at most).
pub(crate) const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// Which launcher manages a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LauncherKind {
    /// Heroic Games Launcher.
    Heroic,
    /// Lutris.
    Lutris,
}

impl LauncherKind {
    /// Stable lower-case name used as the first segment of [`LauncherGame::key`].
    pub fn as_str(self) -> &'static str {
        match self {
            LauncherKind::Heroic => "heroic",
            LauncherKind::Lutris => "lutris",
        }
    }
}

/// The store (Heroic runner) or Lutris runner a game comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Store {
    /// Epic Games (legendary).
    Epic,
    /// GOG (gogdl).
    Gog,
    /// Amazon Games (nile).
    Amazon,
    /// Heroic side-loaded app.
    Sideload,
    /// A Lutris runner name such as `wine`, `linux` or `dosbox` (`games.runner`).
    LutrisRunner(String),
}

impl Store {
    /// Stable lower-case name (the Lutris runner name for [`Store::LutrisRunner`]).
    pub fn as_str(&self) -> &str {
        match self {
            Store::Epic => "epic",
            Store::Gog => "gog",
            Store::Amazon => "amazon",
            Store::Sideload => "sideload",
            Store::LutrisRunner(runner) => runner,
        }
    }
}

/// What kind of program a game is, as far as the launcher knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// A Windows game (run through Wine or Proton).
    Windows,
    /// A native Linux game.
    Linux,
    /// Anything else: macOS builds, browser games, emulator runners, unknown.
    Other,
}

/// One installed game found in a launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherGame {
    /// The launcher.
    pub launcher: LauncherKind,
    /// The store or runner.
    pub store: Store,
    /// The launcher's own id: Heroic's app name, or Lutris' `games.id` as decimal text.
    pub id: String,
    /// Lutris `games.slug` (`None` for Heroic).
    pub slug: Option<String>,
    /// Display title.
    pub title: String,
    /// Install folder. Empty only for a [`Platform::Other`] Lutris game that has no folder.
    pub install_dir: PathBuf,
    /// The program the launcher starts (Heroic: `targetExe` when set, else the store's
    /// executable; Lutris: `game.exe`), absolute when it could be resolved.
    pub executable: Option<PathBuf>,
    /// Windows, Linux or other.
    pub platform: Platform,
    /// Wine prefix as the launcher stores it (Heroic `winePrefix`, Lutris `game.prefix`).
    /// For Proton this is the compat-data folder; see [`LauncherGame::prefix_dir`].
    pub wine_prefix: Option<PathBuf>,
    /// The wine (or Proton) executable when known.
    pub wine_binary: Option<PathBuf>,
    /// The wine / Proton version name when known (Heroic `wineVersion.name`, Lutris `wine.version`).
    pub runner_version: Option<String>,
    /// Whether the selected wine version is a Proton build.
    pub is_proton: bool,
    /// Working directory the launcher was told to use (Lutris `game.working_dir`).
    pub working_dir: Option<PathBuf>,
    /// The per-game settings file a later task edits: Heroic `GamesConfig/<app>.json`, Lutris
    /// `games/<configpath>.yml`. It may not exist (Heroic creates it on first change).
    pub config_path: Option<PathBuf>,
    /// The per-game environment variables currently configured.
    pub env: BTreeMap<String, String>,
    /// The per-game wrapper commands currently configured, one command line per entry (Heroic
    /// `wrapperOptions` as `exe args`, Lutris `system.prefix_command`). Edit through
    /// [`LauncherGame::config_path`], not through this lossy view.
    pub wrappers: Vec<String>,
    /// Per-game launcher arguments (Heroic `launcherArgs`, Lutris `game.args`).
    pub launcher_args: Option<String>,
    /// Always true for games returned by discovery.
    pub is_installed: bool,
    /// Found below a Flatpak sandbox directory instead of the native one.
    pub flatpak: bool,
}

impl LauncherGame {
    /// A stable key unique across launchers, e.g. `heroic:epic:<app>` or `lutris:<id>`. A game
    /// found in a Flatpak sandbox gets the suffix `@flatpak`, so a game installed in both the
    /// native and the Flatpak launcher does not collide.
    pub fn key(&self) -> String {
        let suffix = if self.flatpak { "@flatpak" } else { "" };
        match self.launcher {
            LauncherKind::Heroic => format!(
                "{}:{}:{}{suffix}",
                self.launcher.as_str(),
                self.store.as_str(),
                self.id
            ),
            LauncherKind::Lutris => format!("{}:{}{suffix}", self.launcher.as_str(), self.id),
        }
    }

    /// The directory that holds `drive_c`: [`LauncherGame::wine_prefix`] itself, or its `pfx`
    /// subfolder when that is where a Proton compat-data folder keeps the prefix. `None` when
    /// there is no prefix or neither folder contains `drive_c`.
    pub fn prefix_dir(&self) -> Option<PathBuf> {
        let prefix = self.wine_prefix.as_ref()?;
        [prefix.clone(), prefix.join("pfx")]
            .into_iter()
            .find(|dir| dir.join("drive_c").is_dir())
    }
}

/// Why a launcher file or entry was skipped or only partly used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarningKind {
    /// The file exists but could not be read.
    Unreadable {
        /// The OS error text.
        message: String,
    },
    /// The file is larger than discovery is willing to read.
    TooLarge {
        /// File size in bytes.
        bytes: u64,
    },
    /// The file (or one entry of it) is not valid JSON/YAML of the expected shape.
    Malformed {
        /// The parser error text.
        message: String,
    },
    /// An installed entry lacks a field discovery needs, so the entry was skipped.
    MissingField {
        /// The field name as the launcher spells it.
        field: &'static str,
    },
    /// The SQLite database could not be opened or queried.
    Database {
        /// The SQLite error text.
        message: String,
    },
}

/// A problem found during discovery; the scan continues without the affected file or entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryWarning {
    /// The file concerned.
    pub path: PathBuf,
    /// The game concerned, when the problem belongs to one game.
    pub game_id: Option<String>,
    /// What went wrong.
    pub kind: WarningKind,
}

/// Result of a discovery scan: the games that could be read and what had to be skipped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discovery {
    /// Installed games.
    pub games: Vec<LauncherGame>,
    /// Problems found on the way.
    pub warnings: Vec<DiscoveryWarning>,
}

impl Discovery {
    /// Appends everything of `other`.
    pub fn merge(&mut self, other: Discovery) {
        self.games.extend(other.games);
        self.warnings.extend(other.warnings);
    }
}

/// Reads a text file, recording a warning for anything but "does not exist".
pub(crate) fn read_text(path: &Path, warnings: &mut Vec<DiscoveryWarning>) -> Option<String> {
    let warn = |warnings: &mut Vec<DiscoveryWarning>, kind| {
        warnings.push(DiscoveryWarning {
            path: path.to_path_buf(),
            game_id: None,
            kind,
        });
    };
    match fs::metadata(path) {
        Ok(meta) if meta.len() > MAX_FILE_BYTES => {
            warn(warnings, WarningKind::TooLarge { bytes: meta.len() });
            return None;
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            warn(
                warnings,
                WarningKind::Unreadable {
                    message: error.to_string(),
                },
            );
            return None;
        }
    }
    match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(error) => {
            warn(
                warnings,
                WarningKind::Unreadable {
                    message: error.to_string(),
                },
            );
            None
        }
    }
}

/// `~` and `~/...` expanded against `home`; any other text unchanged.
pub(crate) fn expand_tilde(text: &str, home: &Path) -> PathBuf {
    if text == "~" {
        home.to_path_buf()
    } else if let Some(rest) = text.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(text)
    }
}

/// `path` with each component matched case-insensitively against the disk when the exact
/// spelling does not exist (Lutris' `fix_path_case`, for Windows-style casing). Returns the
/// input unchanged when nothing matches.
pub(crate) fn fix_path_case(path: &Path) -> PathBuf {
    if path.exists() {
        return path.to_path_buf();
    }
    let mut fixed = PathBuf::new();
    for component in path.components() {
        let Component::Normal(name) = component else {
            fixed.push(component.as_os_str());
            continue;
        };
        let exact = fixed.join(name);
        if exact.exists() {
            fixed = exact;
            continue;
        }
        let wanted = name.to_string_lossy().to_lowercase();
        let found = fs::read_dir(&fixed).ok().and_then(|entries| {
            entries
                .flatten()
                .find(|entry| entry.file_name().to_string_lossy().to_lowercase() == wanted)
        });
        match found {
            Some(entry) => fixed.push(entry.file_name()),
            None => fixed.push(name),
        }
    }
    fixed
}
