//! Discover the local Steam installation, its libraries, games and users.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fgsa_core::executables::LaunchEntry;

use crate::appinfo::{Node, read_appinfo};
use crate::vdf::{self, Value};

/// Offset between a 64-bit SteamID and the account id used for `userdata/<id>`.
pub const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

/// Steam root locations relative to the home directory, in preference order.
const ROOT_CANDIDATES: &[&str] = &[
    ".local/share/Steam",
    ".steam/steam",
    ".steam/root",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    "snap/steam/common/.local/share/Steam",
];

/// Lower-case name prefixes of library entries that are never real games; used only when
/// appinfo does not say what the app is.
const TOOL_NAME_PREFIXES: &[&str] = &[
    "proton",
    "steam linux runtime",
    "steamworks common redistributables",
    "steamvr",
    "steam audio",
];

/// UI language code to Steam's `name_localized` language keys, in preference order.
/// Steam has no Malay or Hindi store names, so those map to nothing.
pub const STEAM_LANGUAGES: &[(&str, &[&str])] = &[
    ("zh_TW", &["tchinese"]),
    ("zh_CN", &["schinese"]),
    ("en", &["english"]),
    ("ja", &["japanese"]),
    ("de", &["german"]),
    ("fr", &["french"]),
    ("es", &["spanish", "latam"]),
    ("it", &["italian"]),
    ("th", &["thai"]),
    ("vi", &["vietnamese"]),
    ("ms", &[]),
    ("hi", &[]),
];

/// Steam language keys to try, in order, for a UI language code (empty when unknown).
pub fn steam_language_keys(ui_code: &str) -> &'static [&'static str] {
    STEAM_LANGUAGES
        .iter()
        .find(|(code, _)| *code == ui_code)
        .map_or(&[], |(_, keys)| keys)
}

/// Error locating Steam.
#[derive(Debug, thiserror::Error)]
pub enum DiscoverError {
    /// None of the candidate folders contains `steamapps`.
    #[error("steam installation not found")]
    NotFound,
}

/// An installed Steam game (tools and other non-games are excluded by [`SteamInstallation::scan_games`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamGame {
    /// Steam app id.
    pub app_id: u32,
    /// Display name (appinfo `common.name` when present, else the manifest's `name`).
    pub name: String,
    /// `<library>/steamapps/common/<installdir>`.
    pub install_dir: PathBuf,
    /// The library folder holding the manifest.
    pub library: PathBuf,
    /// Lower-cased appinfo `common.type`, empty when unknown.
    pub app_type: String,
    /// Steam language key (`tchinese`, `japanese`, ...) to localized store name.
    pub names: BTreeMap<String, String>,
    /// `config.launch` entries ordered by launch key (compared as strings).
    pub launch_entries: Vec<LaunchEntry>,
}

impl SteamGame {
    /// The game's store name in the UI language, else its original name.
    pub fn localized_name(&self, ui_code: &str) -> &str {
        steam_language_keys(ui_code)
            .iter()
            .find_map(|key| self.names.get(*key))
            .map_or(self.name.as_str(), String::as_str)
    }

    /// True when the install folder exists.
    pub fn installed(&self) -> bool {
        self.install_dir.is_dir()
    }
}

/// Where a compatibility tool lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatToolKind {
    /// `steamapps/common/Proton*` of a library.
    Official,
    /// A folder of `compatibilitytools.d`.
    Custom,
}

/// A Proton-style compatibility tool (a folder holding a `proton` script).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatTool {
    /// Folder name.
    pub name: String,
    /// The tool folder.
    pub path: PathBuf,
    /// Official or custom.
    pub kind: CompatToolKind,
}

/// The first Steam root under `home` that contains `steamapps` (canonicalised).
pub fn find_root(home: &Path) -> Option<PathBuf> {
    ROOT_CANDIDATES
        .iter()
        .map(|c| home.join(c))
        .find(|p| p.join("steamapps").is_dir())
        .map(|p| fs::canonicalize(&p).unwrap_or(p))
}

/// A Steam installation rooted at a folder holding `steamapps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamInstallation {
    root: PathBuf,
}

fn read_vdf(path: &Path) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    vdf::parse(&String::from_utf8_lossy(&bytes)).ok()
}

fn str_of<'a>(map: &'a Value, key: &str) -> Option<&'a str> {
    vdf::get_ci(map, key).and_then(Value::as_str)
}

impl SteamInstallation {
    /// Use `root` as the Steam folder without checking it.
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Find Steam from the candidates under `home`.
    pub fn discover(home: &Path) -> Result<Self, DiscoverError> {
        find_root(home).map(Self::at).ok_or(DiscoverError::NotFound)
    }

    /// The Steam root folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The root plus every library in `libraryfolders.vdf` that exists (unmounted ones are dropped).
    pub fn library_folders(&self) -> Vec<PathBuf> {
        let mut folders = vec![self.root.clone()];
        if let Some(data) = read_vdf(&self.root.join("steamapps").join("libraryfolders.vdf"))
            && let Some(Value::Map(entries)) = vdf::get_ci(&data, "libraryfolders")
        {
            for (_, value) in entries {
                let path = match value {
                    Value::Map(_) => str_of(value, "path"),
                    Value::Str(s) => Some(s.as_str()),
                };
                if let Some(path) = path.filter(|p| !p.is_empty()) {
                    folders.push(PathBuf::from(path));
                }
            }
        }
        let mut seen: Vec<PathBuf> = Vec::new();
        let mut unique = Vec::new();
        for folder in folders {
            let key = fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone());
            if !seen.contains(&key) && folder.join("steamapps").is_dir() {
                seen.push(key);
                unique.push(folder);
            }
        }
        unique
    }

    fn manifests(&self) -> Vec<SteamGame> {
        let mut games: Vec<SteamGame> = Vec::new();
        for library in self.library_folders() {
            let steamapps = library.join("steamapps");
            let Ok(dir) = fs::read_dir(&steamapps) else {
                continue;
            };
            let mut files: Vec<PathBuf> = dir
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("appmanifest_") && n.ends_with(".acf"))
                })
                .collect();
            files.sort();
            for file in files {
                let Some(data) = read_vdf(&file) else {
                    continue;
                };
                let Some(state) = vdf::get_ci(&data, "AppState") else {
                    continue;
                };
                let Some(app_id) =
                    str_of(state, "appid").and_then(|s| s.trim().parse::<u32>().ok())
                else {
                    continue;
                };
                let install = str_of(state, "installdir").unwrap_or("");
                if install.is_empty() {
                    continue;
                }
                let name = str_of(state, "name")
                    .filter(|n| !n.is_empty())
                    .map_or_else(|| app_id.to_string(), str::to_owned);
                let game = SteamGame {
                    app_id,
                    name,
                    install_dir: steamapps.join("common").join(install),
                    library: library.clone(),
                    app_type: String::new(),
                    names: BTreeMap::new(),
                    launch_entries: Vec::new(),
                };
                match games.iter_mut().find(|g| g.app_id == app_id) {
                    Some(existing) => *existing = game,
                    None => games.push(game),
                }
            }
        }
        games
    }

    /// Installed games from every online library, sorted by name (case-insensitive).
    ///
    /// Tools (Proton, runtimes, ...) are dropped: by appinfo `common.type` when known
    /// (only `game`, `demo` and `mod` stay), otherwise by name prefix.
    pub fn scan_games(&self) -> Vec<SteamGame> {
        let games = self.manifests();
        let ids: Vec<u32> = games.iter().map(|g| g.app_id).collect();
        let mut infos =
            read_appinfo(&self.root.join("appcache").join("appinfo.vdf"), &ids).unwrap_or_default();
        let mut result = Vec::new();
        for mut game in games {
            if let Some(info) = infos.remove(&game.app_id) {
                apply_appinfo(&mut game, &info);
            }
            let tool = if game.app_type.is_empty() {
                let lower = game.name.to_lowercase();
                TOOL_NAME_PREFIXES.iter().any(|p| lower.starts_with(p))
            } else {
                !matches!(game.app_type.as_str(), "game" | "demo" | "mod")
            };
            if !tool && game.installed() {
                result.push(game);
            }
        }
        result.sort_by_key(|g| g.name.to_lowercase());
        result
    }

    /// Per-user data folders to edit: the most recent login's, else every numeric folder.
    pub fn active_user_dirs(&self) -> Vec<PathBuf> {
        let userdata = self.root.join("userdata");
        let Ok(dir) = fs::read_dir(&userdata) else {
            return Vec::new();
        };
        let mut users: Vec<(u64, PathBuf)> = dir
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_owned();
                let id = name.parse::<u64>().ok()?;
                let digits = name.bytes().all(|b| b.is_ascii_digit());
                (id != 0 && digits).then(|| (id, e.path()))
            })
            .collect();
        users.sort();
        let users: Vec<PathBuf> = users.into_iter().map(|(_, p)| p).collect();
        match self.most_recent_user() {
            Some(id) => {
                let preferred = userdata.join(id.to_string());
                if preferred.is_dir() {
                    vec![preferred]
                } else {
                    users
                }
            }
            None => users,
        }
    }

    /// Account id of the `loginusers.vdf` entry ranked by (MostRecent, Timestamp).
    fn most_recent_user(&self) -> Option<u64> {
        let login = read_vdf(&self.root.join("config").join("loginusers.vdf"))?;
        let Some(Value::Map(entries)) = vdf::get_ci(&login, "users") else {
            return None;
        };
        let mut best: Option<((bool, u64), u64)> = None;
        for (steam_id, info) in entries {
            if !matches!(info, Value::Map(_))
                || steam_id.is_empty()
                || !steam_id.bytes().all(|b| b.is_ascii_digit())
            {
                continue;
            }
            let stamp = match str_of(info, "Timestamp").filter(|s| !s.is_empty()) {
                Some(s) => s.trim().parse::<u64>().ok()?,
                None => 0,
            };
            let rank = (str_of(info, "MostRecent") == Some("1"), stamp);
            if best.is_none_or(|(r, _)| rank > r) {
                let account = steam_id.parse::<u64>().ok()?.checked_sub(STEAM_ID64_BASE)?;
                best = Some((rank, account));
            }
        }
        best.map(|(_, account)| account)
    }

    /// `config/localconfig.vdf` files of the active users that exist.
    pub fn localconfig_paths(&self) -> Vec<PathBuf> {
        self.active_user_dirs()
            .into_iter()
            .map(|d| d.join("config").join("localconfig.vdf"))
            .filter(|p| p.is_file())
            .collect()
    }

    /// The library header image Steam cached for `app_id`, if any.
    pub fn header_image(&self, app_id: u32) -> Option<PathBuf> {
        let cache = self.root.join("appcache").join("librarycache");
        let folder = cache.join(app_id.to_string());
        if folder.is_dir() {
            let mut files = Vec::new();
            walk_files(&folder, 0, &mut files);
            files.sort();
            let find = |prefix: &str, top_only: bool| {
                files
                    .iter()
                    .find(|p| {
                        let named = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".jpg"));
                        named && (!top_only || p.parent() == Some(folder.as_path()))
                    })
                    .cloned()
            };
            if let Some(found) = find("library_header", false)
                .or_else(|| find("header", true))
                .or_else(|| find("library_capsule", false))
            {
                return Some(found);
            }
        }
        let legacy = cache.join(format!("{app_id}_header.jpg"));
        legacy.is_file().then_some(legacy)
    }

    /// Proton folders of every library plus the custom ones in `compatibilitytools.d`.
    pub fn compat_tools(&self) -> Vec<CompatTool> {
        let mut tools = Vec::new();
        for library in self.library_folders() {
            collect_tools(
                &library.join("steamapps").join("common"),
                |n| n.starts_with("Proton"),
                CompatToolKind::Official,
                &mut tools,
            );
        }
        collect_tools(
            &self.root.join("compatibilitytools.d"),
            |_| true,
            CompatToolKind::Custom,
            &mut tools,
        );
        tools
    }
}

fn collect_tools(
    base: &Path,
    accept: impl Fn(&str) -> bool,
    kind: CompatToolKind,
    out: &mut Vec<CompatTool>,
) {
    let Ok(dir) = fs::read_dir(base) else {
        return;
    };
    let mut found: Vec<CompatTool> = dir
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            let path = e.path();
            (accept(&name) && path.join("proton").is_file()).then_some(CompatTool {
                name,
                path,
                kind,
            })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(found);
}

fn walk_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if depth < 4 {
                walk_files(&path, depth + 1, out);
            }
        } else {
            out.push(path);
        }
    }
}

fn node_text(node: &Node) -> Option<String> {
    node.as_str().map(str::to_owned)
}

fn apply_appinfo(game: &mut SteamGame, info: &Node) {
    let text = |path: &[&str]| info.get_path(path).and_then(node_text);
    game.app_type = text(&["appinfo", "common", "type"])
        .unwrap_or_default()
        .to_lowercase();
    if let Some(name) = text(&["appinfo", "common", "name"]).filter(|n| !n.is_empty()) {
        game.name = name;
    }
    if let Some(entries) = info
        .get_path(&["appinfo", "common", "name_localized"])
        .and_then(Node::entries)
    {
        game.names = entries
            .iter()
            .filter_map(|(k, v)| {
                let name = v.as_str()?.trim();
                (!name.is_empty()).then(|| (k.clone(), name.to_owned()))
            })
            .collect();
    }
    if let Some(entries) = info
        .get_path(&["appinfo", "config", "launch"])
        .and_then(Node::entries)
    {
        let mut sorted: Vec<&(String, Node)> = entries
            .iter()
            .filter(|(_, v)| matches!(v, Node::Map(_)))
            .collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        game.launch_entries = sorted
            .into_iter()
            .map(|(_, entry)| LaunchEntry {
                executable: entry
                    .get("executable")
                    .and_then(node_text)
                    .unwrap_or_default(),
                launch_type: entry.get("type").and_then(node_text),
                oslist: entry.get_path(&["config", "oslist"]).and_then(node_text),
                beta_key: entry.get_path(&["config", "betakey"]).and_then(node_text),
            })
            .collect();
    }
}
