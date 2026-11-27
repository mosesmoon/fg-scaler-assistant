//! Read-only discovery of games installed through the Heroic Games Launcher.
//!
//! Every path and field below was checked against the Heroic sources
//! (`github.com/Heroic-Games-Launcher/HeroicGamesLauncher`, `src/backend` and `src/common`):
//!
//! * The config root is Electron's `appData/heroic` (`constants/paths.ts`: `appFolder`, also
//!   the `userData` folder that holds every `electron-store` file): `~/.config/heroic`, or
//!   `~/.var/app/com.heroicgameslauncher.hgl/config/heroic` for the Flatpak.
//! * Epic (legendary): `legendaryConfig/legendary/installed.json`, an object keyed by app name
//!   (`storeManagers/legendary/constants.ts`, `library.ts: refreshInstalled`) whose values are
//!   `InstalledJsonMetadata` (`common/types/legendary.ts`): `install_path`, `executable`
//!   (relative to `install_path`), `platform` (`Windows`, `Win32`, `Mac`, ...), `title`,
//!   `is_dlc`.
//! * GOG: `gog_store/installed.json`, an `electron-store` file `{"installed": [InstalledInfo]}`
//!   (`storeManagers/gog/electronStores.ts`, `library.ts: refreshInstalled`): `appName`,
//!   `install_path`, `executable`, `platform` (`windows`, `osx`, `linux`).
//! * Amazon (nile): `nile_config/nile/installed.json`, an array of `NileInstallMetadataInfo`
//!   `{id, version, path, size}` (`storeManagers/nile/constants.ts`, `library.ts:
//!   refreshInstalled`). The program is read from the game's own `<path>/fuel.json`
//!   (`FuelSchema.Main.Command`, `common/types/nile.ts`) when that file is plain JSON.
//! * Side-loaded apps: `sideload_apps/library.json`, `{"games": [GameInfo]}`
//!   (`storeManagers/sideload/electronStores.ts`, `library.ts`): `app_name`, `title`,
//!   `is_installed`, `install.executable` (absolute) and `install.platform`
//!   (`Windows`, `linux`, `Mac`, `Browser`).
//! * Titles come from the library caches in `store_cache/` (`cache.ts`: an `electron-store`
//!   file per cache with the list under one key): `legendary_library.json` (`library`),
//!   `gog_library.json` (`games`), `nile_library.json` (`library`); Amazon titles also from
//!   `nile_config/nile/library.json` (`NileGameInfo.product.title`).
//! * Per-game settings: `GamesConfig/<appName>.json` is `{"<appName>": GameSettings,
//!   "version": ..., "explicit": ...}` (`game_config.ts`). The `GameSettings` fields used are
//!   `winePrefix`, `wineVersion` (`WineInstallation`: `bin`, `name`, `type`),
//!   `enviromentOptions` (`[{key, value}]`, sic), `wrapperOptions` (`[{exe, args}]`),
//!   `launcherArgs` and `targetExe` (launch override, `storeManagers/storeManagerCommon/
//!   games.ts: launchGame`). A game without its own file inherits the global defaults of
//!   `config.json` (`defaultSettings`, `config.ts`); for Windows games `winePrefix` and
//!   `wineVersion` fall back to those.
//!
//! Heroic also manages Steam, Zoom and itch.io libraries; those are out of scope here.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::model::{
    Discovery, DiscoveryWarning, LauncherGame, LauncherKind, Platform, Store, WarningKind,
    expand_tilde, read_text,
};

const NATIVE_ROOT: &str = ".config/heroic";
const FLATPAK_ROOT: &str = ".var/app/com.heroicgameslauncher.hgl/config/heroic";

/// A Heroic config root found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroicRoot {
    /// The `heroic` config folder.
    pub path: PathBuf,
    /// Whether it is the Flatpak sandbox copy.
    pub flatpak: bool,
}

/// The Heroic config roots below `home` that exist (native first, then Flatpak).
pub fn config_roots(home: &Path) -> Vec<HeroicRoot> {
    [(NATIVE_ROOT, false), (FLATPAK_ROOT, true)]
        .into_iter()
        .map(|(relative, flatpak)| HeroicRoot {
            path: home.join(relative),
            flatpak,
        })
        .filter(|root| root.path.is_dir())
        .collect()
}

/// Installed games of every Heroic root below `home`.
pub fn discover(home: &Path) -> Discovery {
    let mut all = Discovery::default();
    for root in config_roots(home) {
        all.merge(discover_root(&root, home));
    }
    all
}

/// Installed games of one Heroic config root. `home` expands `~` in stored paths.
pub fn discover_root(root: &HeroicRoot, home: &Path) -> Discovery {
    let mut scan = Scan {
        root,
        home,
        out: Discovery::default(),
        global: None,
    };
    scan.epic();
    scan.gog();
    scan.amazon();
    scan.sideload();
    scan.out
}

// ---- file shapes -------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
struct EpicEntry {
    app_name: Option<String>,
    title: Option<String>,
    executable: Option<String>,
    install_path: Option<String>,
    platform: Option<String>,
    is_dlc: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct GogEntry {
    #[serde(rename = "appName")]
    app_name: Option<String>,
    executable: Option<String>,
    install_path: Option<String>,
    platform: Option<String>,
    is_dlc: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct NileEntry {
    id: Option<String>,
    path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct NileLibraryEntry {
    id: Option<String>,
    product: Option<NileProduct>,
}

#[derive(Debug, Default, Deserialize)]
struct NileProduct {
    id: Option<String>,
    title: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct SideloadEntry {
    app_name: Option<String>,
    title: Option<String>,
    is_installed: Option<bool>,
    #[serde(rename = "browserUrl")]
    browser_url: Option<String>,
    install: Option<SideloadInstall>,
}

#[derive(Debug, Default, Deserialize)]
struct SideloadInstall {
    executable: Option<String>,
    install_path: Option<String>,
    platform: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct CachedInfo {
    app_name: Option<String>,
    title: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    wine_prefix: Option<String>,
    wine_version: Option<WineVersion>,
    enviroment_options: Vec<EnvVar>,
    wrapper_options: Vec<Wrapper>,
    launcher_args: Option<String>,
    target_exe: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct WineVersion {
    bin: Option<String>,
    name: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct EnvVar {
    key: Option<String>,
    value: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Wrapper {
    exe: Option<String>,
    args: Option<String>,
}

/// An installed game as one store lists it, before per-game settings are joined.
struct Record {
    id: String,
    title: Option<String>,
    install_dir: PathBuf,
    executable: Option<PathBuf>,
    platform: Platform,
}

/// `config.json` `defaultSettings`, the fallback for a game without its own wine settings.
#[derive(Debug, Default, Clone)]
struct GlobalDefaults {
    wine_prefix: Option<String>,
    wine_version: Option<WineVersion>,
}

// ---- scanning ----------------------------------------------------------------------------

struct Scan<'a> {
    root: &'a HeroicRoot,
    home: &'a Path,
    out: Discovery,
    global: Option<GlobalDefaults>,
}

impl Scan<'_> {
    fn warn(&mut self, path: &Path, game_id: Option<String>, kind: WarningKind) {
        self.out.warnings.push(DiscoveryWarning {
            path: path.to_path_buf(),
            game_id,
            kind,
        });
    }

    /// Reads and parses a JSON file; a missing file is not a problem.
    fn json(&mut self, path: &Path) -> Option<Value> {
        let text = read_text(path, &mut self.out.warnings)?;
        match serde_json::from_str(&text) {
            Ok(value) => Some(value),
            Err(error) => {
                self.warn(
                    path,
                    None,
                    WarningKind::Malformed {
                        message: error.to_string(),
                    },
                );
                None
            }
        }
    }

    /// The entries of an installed-games file. Accepts a bare array, an object holding the
    /// array under `list_key`, or an object keyed by app name. A malformed entry is skipped
    /// with a warning; the others still load.
    fn entries<T: DeserializeOwned>(
        &mut self,
        path: &Path,
        list_key: Option<&str>,
    ) -> Vec<(Option<String>, T)> {
        let Some(value) = self.json(path) else {
            return Vec::new();
        };
        let raw: Vec<(Option<String>, Value)> = match value {
            Value::Array(items) => items.into_iter().map(|item| (None, item)).collect(),
            Value::Object(mut map) => match list_key.and_then(|key| map.remove(key)) {
                Some(Value::Array(items)) => items.into_iter().map(|item| (None, item)).collect(),
                _ => map
                    .into_iter()
                    .filter(|(_, item)| item.is_object())
                    .map(|(key, item)| (Some(key), item))
                    .collect(),
            },
            _ => {
                self.warn(
                    path,
                    None,
                    WarningKind::Malformed {
                        message: "expected a JSON array or object".to_string(),
                    },
                );
                return Vec::new();
            }
        };
        let mut entries = Vec::new();
        for (key, item) in raw {
            let hint = key.clone().or_else(|| {
                ["app_name", "appName", "id"]
                    .iter()
                    .find_map(|field| item.get(field).and_then(Value::as_str))
                    .map(str::to_string)
            });
            match serde_json::from_value::<T>(item) {
                Ok(entry) => entries.push((key, entry)),
                Err(error) => self.warn(
                    path,
                    hint,
                    WarningKind::Malformed {
                        message: error.to_string(),
                    },
                ),
            }
        }
        entries
    }

    /// `app name -> title` from a `store_cache/<file>.json` library cache.
    fn cached_titles(&mut self, file: &str, key: &str) -> HashMap<String, String> {
        let path = self.root.path.join("store_cache").join(file);
        let mut titles = HashMap::new();
        if let Some(Value::Object(mut map)) = self.json(&path)
            && let Some(Value::Array(items)) = map.remove(key)
        {
            for item in items {
                if let Ok(CachedInfo {
                    app_name: Some(app),
                    title: Some(title),
                }) = serde_json::from_value(item)
                {
                    titles.insert(app, title);
                }
            }
        }
        titles
    }

    fn epic(&mut self) {
        let legendary = self.root.path.join("legendaryConfig/legendary");
        let installed = legendary.join("installed.json");
        let entries = self.entries::<EpicEntry>(&installed, None);
        if entries.is_empty() {
            return;
        }
        let titles = self.cached_titles("legendary_library.json", "library");
        for (key, entry) in entries {
            let Some(id) = entry.app_name.clone().or(key) else {
                self.warn(
                    &installed,
                    None,
                    WarningKind::MissingField { field: "app_name" },
                );
                continue;
            };
            if entry.is_dlc == Some(true) {
                continue;
            }
            let Some(install_path) = non_empty(entry.install_path.as_deref()) else {
                self.warn(
                    &installed,
                    Some(id),
                    WarningKind::MissingField {
                        field: "install_path",
                    },
                );
                continue;
            };
            let install_dir = expand_tilde(install_path, self.home);
            let title = titles
                .get(&id)
                .cloned()
                .or_else(|| non_empty(entry.title.as_deref()).map(str::to_string))
                .or_else(|| legendary_metadata_title(&legendary, &id));
            self.finish(
                Store::Epic,
                Record {
                    executable: resolve_exe(&install_dir, entry.executable.as_deref()),
                    platform: parse_platform(entry.platform.as_deref()),
                    id,
                    title,
                    install_dir,
                },
            );
        }
    }

    fn gog(&mut self) {
        let installed = self.root.path.join("gog_store/installed.json");
        let entries = self.entries::<GogEntry>(&installed, Some("installed"));
        if entries.is_empty() {
            return;
        }
        let titles = self.cached_titles("gog_library.json", "games");
        for (key, entry) in entries {
            let Some(id) = entry.app_name.clone().or(key) else {
                self.warn(
                    &installed,
                    None,
                    WarningKind::MissingField { field: "appName" },
                );
                continue;
            };
            if entry.is_dlc == Some(true) {
                continue;
            }
            let Some(install_path) = non_empty(entry.install_path.as_deref()) else {
                self.warn(
                    &installed,
                    Some(id),
                    WarningKind::MissingField {
                        field: "install_path",
                    },
                );
                continue;
            };
            let install_dir = expand_tilde(install_path, self.home);
            self.finish(
                Store::Gog,
                Record {
                    executable: resolve_exe(&install_dir, entry.executable.as_deref()),
                    platform: parse_platform(entry.platform.as_deref()),
                    title: titles.get(&id).cloned(),
                    id,
                    install_dir,
                },
            );
        }
    }

    fn amazon(&mut self) {
        let nile = self.root.path.join("nile_config/nile");
        let installed = nile.join("installed.json");
        let entries = self.entries::<NileEntry>(&installed, Some("installed"));
        if entries.is_empty() {
            return;
        }
        let mut titles = self.cached_titles("nile_library.json", "library");
        let library = nile.join("library.json");
        for (_, entry) in self.entries::<NileLibraryEntry>(&library, Some("library")) {
            let product = entry.product.unwrap_or_default();
            if let (Some(id), Some(title)) = (product.id.or(entry.id), product.title) {
                titles.insert(id, title);
            }
        }
        for (key, entry) in entries {
            let Some(id) = entry.id.clone().or(key) else {
                self.warn(&installed, None, WarningKind::MissingField { field: "id" });
                continue;
            };
            let Some(path) = non_empty(entry.path.as_deref()) else {
                self.warn(
                    &installed,
                    Some(id),
                    WarningKind::MissingField { field: "path" },
                );
                continue;
            };
            let install_dir = expand_tilde(path, self.home);
            self.finish(
                Store::Amazon,
                Record {
                    executable: nile_executable(&install_dir),
                    platform: Platform::Windows,
                    title: titles.get(&id).cloned(),
                    id,
                    install_dir,
                },
            );
        }
    }

    fn sideload(&mut self) {
        let library = self.root.path.join("sideload_apps/library.json");
        for (_, entry) in self.entries::<SideloadEntry>(&library, Some("games")) {
            let Some(id) = non_empty(entry.app_name.as_deref()).map(str::to_string) else {
                self.warn(
                    &library,
                    None,
                    WarningKind::MissingField { field: "app_name" },
                );
                continue;
            };
            // `is_installed` defaults to true in Heroic (`SideloadLibraryManager.addNewApp`);
            // a browser game has nothing to patch.
            if entry.is_installed == Some(false)
                || non_empty(entry.browser_url.as_deref()).is_some()
            {
                continue;
            }
            let install = entry.install.unwrap_or_default();
            let executable = non_empty(install.executable.as_deref())
                .map(|exe| expand_tilde(exe, self.home))
                .filter(|exe| exe.is_absolute());
            let install_dir = non_empty(install.install_path.as_deref())
                .map(|dir| expand_tilde(dir, self.home))
                .or_else(|| {
                    executable
                        .as_deref()
                        .and_then(Path::parent)
                        .map(Path::to_path_buf)
                });
            let Some(install_dir) = install_dir else {
                self.warn(
                    &library,
                    Some(id),
                    WarningKind::MissingField {
                        field: "install.executable",
                    },
                );
                continue;
            };
            self.finish(
                Store::Sideload,
                Record {
                    // Heroic runs a side-loaded app without a platform through Wine
                    // (`SideloadGame.isNative`).
                    platform: parse_platform(install.platform.as_deref()),
                    title: non_empty(entry.title.as_deref()).map(str::to_string),
                    id,
                    install_dir,
                    executable,
                },
            );
        }
    }

    /// `config.json` `defaultSettings`, read once.
    fn global_defaults(&mut self) -> GlobalDefaults {
        if let Some(global) = &self.global {
            return global.clone();
        }
        let path = self.root.path.join("config.json");
        let global = match self.json(&path) {
            Some(mut value) => value
                .get_mut("defaultSettings")
                .map(Value::take)
                .and_then(|settings| serde_json::from_value::<Settings>(settings).ok())
                .map(|settings| GlobalDefaults {
                    wine_prefix: settings.wine_prefix,
                    wine_version: settings.wine_version,
                })
                .unwrap_or_default(),
            None => GlobalDefaults::default(),
        };
        self.global = Some(global.clone());
        global
    }

    /// The `<app>` entry of `GamesConfig/<app>.json`; defaults when absent or malformed.
    fn settings(&mut self, config_path: &Path, id: &str) -> Settings {
        let Some(mut value) = self.json(config_path) else {
            return Settings::default();
        };
        let Some(section) = value.get_mut(id).map(Value::take) else {
            return Settings::default();
        };
        match serde_json::from_value(section) {
            Ok(settings) => settings,
            Err(error) => {
                self.warn(
                    config_path,
                    Some(id.to_string()),
                    WarningKind::Malformed {
                        message: error.to_string(),
                    },
                );
                Settings::default()
            }
        }
    }

    /// Joins the per-game settings to a store record and keeps the game.
    fn finish(&mut self, store: Store, record: Record) {
        let Record {
            id,
            title,
            install_dir,
            executable,
            platform,
        } = record;
        let config_path = is_plain_name(&id).then(|| {
            self.root
                .path
                .join("GamesConfig")
                .join(format!("{id}.json"))
        });
        let settings = match &config_path {
            Some(path) => self.settings(path, &id),
            None => Settings::default(),
        };
        let mut wine_prefix = non_empty(settings.wine_prefix.as_deref()).map(str::to_string);
        let mut wine_version = settings.wine_version;
        if platform == Platform::Windows && (wine_prefix.is_none() || wine_version.is_none()) {
            let global = self.global_defaults();
            wine_prefix = wine_prefix
                .or_else(|| non_empty(global.wine_prefix.as_deref()).map(str::to_string));
            wine_version = wine_version.or(global.wine_version);
        }
        let wine_version = wine_version.unwrap_or_default();
        let executable = non_empty(settings.target_exe.as_deref())
            .and_then(|target| resolve_exe(&install_dir, Some(target)))
            .or(executable);
        // Later entries win, as in Heroic's `setupEnvVars`.
        let env: BTreeMap<String, String> = settings
            .enviroment_options
            .into_iter()
            .filter_map(|var| Some((var.key.filter(|key| !key.is_empty())?, var.value?)))
            .collect();
        let wrappers = settings
            .wrapper_options
            .into_iter()
            .filter_map(|wrapper| {
                let exe = wrapper.exe.filter(|exe| !exe.trim().is_empty())?;
                Some(match non_empty(wrapper.args.as_deref()) {
                    Some(args) => format!("{exe} {args}"),
                    None => exe,
                })
            })
            .collect();
        self.out.games.push(LauncherGame {
            launcher: LauncherKind::Heroic,
            store,
            title: title.unwrap_or_else(|| id.clone()),
            id,
            slug: None,
            install_dir,
            executable,
            platform,
            wine_prefix: wine_prefix.map(|prefix| expand_tilde(&prefix, self.home)),
            wine_binary: non_empty(wine_version.bin.as_deref()).map(PathBuf::from),
            runner_version: non_empty(wine_version.name.as_deref()).map(str::to_string),
            is_proton: wine_version.kind.as_deref() == Some("proton"),
            working_dir: None,
            config_path,
            env,
            wrappers,
            launcher_args: non_empty(settings.launcher_args.as_deref()).map(str::to_string),
            is_installed: true,
            flatpak: self.root.flatpak,
        });
    }
}

// ---- helpers -----------------------------------------------------------------------------

fn non_empty(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

/// An app name that is safe to use as a file stem below `GamesConfig`.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// Heroic platform names of all stores: `Windows`, `Win32`, `windows` are Windows, `linux` is
/// Linux, everything else (`Mac`, `osx`, `Browser`) is other. A missing platform runs through
/// Wine in Heroic, so it counts as Windows.
fn parse_platform(platform: Option<&str>) -> Platform {
    match non_empty(platform).map(str::to_lowercase).as_deref() {
        None | Some("windows" | "win32") => Platform::Windows,
        Some("linux") => Platform::Linux,
        Some(_) => Platform::Other,
    }
}

/// A store's executable (absolute, or relative to the install folder, possibly with Windows
/// separators) as an absolute path.
fn resolve_exe(install_dir: &Path, executable: Option<&str>) -> Option<PathBuf> {
    let executable = non_empty(executable)?;
    let path = Path::new(executable);
    if path.is_absolute() {
        return Some(path.to_path_buf());
    }
    Some(install_dir.join(executable.replace('\\', "/")))
}

/// Title from legendary's own `metadata/<app>.json` (`GameMetadata.metadata.title`).
fn legendary_metadata_title(legendary: &Path, id: &str) -> Option<String> {
    if !is_plain_name(id) {
        return None;
    }
    let text =
        std::fs::read_to_string(legendary.join("metadata").join(format!("{id}.json"))).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value
        .pointer("/metadata/title")
        .or_else(|| value.get("app_title"))
        .and_then(Value::as_str)
        .filter(|title| !title.trim().is_empty())
        .map(str::to_string)
}

/// `Main.Command` of an Amazon game's `fuel.json`, relative to its install folder.
fn nile_executable(install_dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(install_dir.join("fuel.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let command = value.pointer("/Main/Command")?.as_str()?;
    resolve_exe(install_dir, Some(command))
}
