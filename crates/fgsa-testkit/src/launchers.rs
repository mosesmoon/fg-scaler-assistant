//! Builders for fake Heroic Games Launcher and Lutris data directories.
//!
//! The formats were taken from the upstream sources (shallow clones of
//! `github.com/Heroic-Games-Launcher/HeroicGamesLauncher` and `github.com/lutris/lutris`).
//!
//! # Heroic (`src/backend/...`)
//!
//! Config root `appFolder` is `<appData>/heroic`: `~/.config/heroic` natively and
//! `~/.var/app/com.heroicgameslauncher.hgl/config/heroic` for the Flatpak
//! (`constants/paths.ts`). Below it:
//!
//! * Epic (legendary): `legendaryConfig/legendary/installed.json`, an object keyed by app name
//!   whose values follow `InstalledJsonMetadata` (`common/types/legendary.ts`: `app_name`,
//!   `title`, `executable` relative to `install_path`, `install_path`, `platform`, `version`,
//!   `launch_parameters`, ...). Titles also live in `legendaryConfig/legendary/metadata/<app>.json`
//!   (`{app_name, metadata: {title, categories, releaseInfo, customAttributes}}`, read by
//!   `storeManagers/legendary/library.ts`).
//! * GOG: `gog_store/installed.json`, an electron-store file `{"installed": [...]}` of
//!   `InstalledInfo` (`appName`, `executable`, `install_path`, `platform`, `version`, ...)
//!   (`storeManagers/gog/electronStores.ts`, `constants.ts`).
//! * Amazon (nile): `nile_config/nile/installed.json`, an array of
//!   `NileInstallMetadataInfo` `{id, version, path, size}`; titles in
//!   `nile_config/nile/library.json` (array of `{id, product: {id, title, ...}}`)
//!   (`storeManagers/nile/constants.ts`, `common/types/nile.ts`).
//! * Library caches (`cache.ts`, electron-store with `cwd: 'store_cache'`): the cached store
//!   libraries that hold titles are `store_cache/legendary_library.json` (`{"library": [GameInfo]}`),
//!   `store_cache/gog_library.json` (`{"games": [GameInfo]}`) and `store_cache/nile_library.json`
//!   (`{"library": [GameInfo]}`), each with a `__timestamp.<key>` sibling.
//! * Side-loaded apps: `sideload_apps/library.json`, `{"games": [GameInfo]}` with
//!   `runner: "sideload"`, `title`, `install.executable` (absolute), `folder_name`
//!   (`storeManagers/sideload/electronStores.ts`, `library.ts`).
//! * Per-game settings: `GamesConfig/<appName>.json` is
//!   `{"<appName>": GameSettings, "version": "v0", "explicit": true}` (`game_config.ts`);
//!   `GameSettings` (`common/types.ts`) has `winePrefix`, `wineVersion` `{bin, name, type}`,
//!   `enviromentOptions` `[{key, value}]` (sic), `wrapperOptions` `[{exe, args}]` and
//!   `launcherArgs`.
//!
//! # Lutris (`lutris/settings.py`, `database/schema.py`, `config.py`)
//!
//! `DATA_DIR` is `~/.local/share/lutris` (Flatpak: `~/.var/app/net.lutris.Lutris/data/lutris`);
//! `CONFIG_DIR` is `~/.config/lutris` (Flatpak: `.../config/lutris`) and falls back to `DATA_DIR`
//! when it does not exist, so per-game files are in either `<config>/games/<configpath>.yml` or
//! `<data>/games/<configpath>.yml` ([`LutrisLayout`]). The database is `<data>/pga.db`
//! (SQLite) with a `games` table (`id, name, sortname, slug, installer_slug, parent_slug,
//! platform, runner, executable, directory, updated, lastplayed, installed, installed_at, year,
//! configpath, has_custom_banner, has_custom_icon, has_custom_coverart_big, playtime, service,
//! service_id, discord_id`). The game YAML has the sections `game` (`exe`, `prefix`, ...), the
//! runner's own section (`wine: {version: ...}`) and `system` (`env`, `prefix_command`, ...).

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::{fake_dll, mkdir, write};

/// Heroic's native config root below a home directory.
pub fn heroic_native_root(home: &Path) -> PathBuf {
    home.join(".config").join("heroic")
}

/// Heroic's Flatpak config root below a home directory.
pub fn heroic_flatpak_root(home: &Path) -> PathBuf {
    home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic")
}

/// Which Heroic store (runner) a game belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroicStore {
    /// Epic Games (legendary).
    Epic,
    /// GOG (gogdl).
    Gog,
    /// Amazon Games (nile).
    Amazon,
    /// Side-loaded app.
    Sideload,
}

impl HeroicStore {
    /// Heroic's runner name.
    pub fn runner(self) -> &'static str {
        match self {
            HeroicStore::Epic => "legendary",
            HeroicStore::Gog => "gog",
            HeroicStore::Amazon => "nile",
            HeroicStore::Sideload => "sideload",
        }
    }
}

/// One fake Heroic game.
#[derive(Debug, Clone)]
pub struct HeroicGame {
    /// Store-specific app name.
    pub app_name: String,
    /// Title shown in the library.
    pub title: String,
    /// Store.
    pub store: HeroicStore,
    /// Install folder (created).
    pub install_dir: PathBuf,
    /// Executable relative to `install_dir` (created).
    pub exe: String,
    /// Write `GamesConfig/<appName>.json`.
    pub write_config: bool,
    /// `winePrefix`.
    pub wine_prefix: Option<PathBuf>,
    /// `wineVersion`: (name, bin, type such as `wine` or `proton`).
    pub wine_version: Option<(String, String, String)>,
    /// `enviromentOptions` (key, value).
    pub env: Vec<(String, String)>,
    /// `wrapperOptions` (exe, args).
    pub wrappers: Vec<(String, String)>,
    /// `launcherArgs`.
    pub launcher_args: String,
}

impl HeroicGame {
    /// A game with a settings file and no options.
    pub fn new(store: HeroicStore, app_name: &str, title: &str, install_dir: &Path) -> Self {
        Self {
            app_name: app_name.to_string(),
            title: title.to_string(),
            store,
            install_dir: install_dir.to_path_buf(),
            exe: "game.exe".to_string(),
            write_config: true,
            wine_prefix: None,
            wine_version: None,
            env: Vec::new(),
            wrappers: Vec::new(),
            launcher_args: String::new(),
        }
    }

    /// Sets the executable (relative to the install folder).
    pub fn exe(mut self, relative: &str) -> Self {
        self.exe = relative.to_string();
        self
    }

    /// Sets the wine prefix.
    pub fn prefix(mut self, prefix: &Path) -> Self {
        self.wine_prefix = Some(prefix.to_path_buf());
        self
    }

    /// Sets the wine version.
    pub fn wine(mut self, name: &str, bin: &str, kind: &str) -> Self {
        self.wine_version = Some((name.to_string(), bin.to_string(), kind.to_string()));
        self
    }

    /// Adds an environment option.
    pub fn env(mut self, key: &str, value: &str) -> Self {
        self.env.push((key.to_string(), value.to_string()));
        self
    }

    /// Adds a wrapper.
    pub fn wrapper(mut self, exe: &str, args: &str) -> Self {
        self.wrappers.push((exe.to_string(), args.to_string()));
        self
    }

    /// Sets `launcherArgs`.
    pub fn launcher_args(mut self, args: &str) -> Self {
        self.launcher_args = args.to_string();
        self
    }

    /// Skips the `GamesConfig` file.
    pub fn without_config(mut self) -> Self {
        self.write_config = false;
        self
    }

    fn exe_path(&self) -> PathBuf {
        self.install_dir.join(&self.exe)
    }

    fn game_info(&self) -> Value {
        let executable = match self.store {
            HeroicStore::Epic => self.exe.clone(),
            _ => self.exe_path().to_string_lossy().into_owned(),
        };
        json!({
            "runner": self.store.runner(),
            "app_name": self.app_name,
            "title": self.title,
            "art_cover": "",
            "art_square": "",
            "folder_name": self.install_dir.file_name().map(|n| n.to_string_lossy().into_owned()),
            "is_installed": true,
            "canRunOffline": true,
            "install": {
                "executable": executable,
                "install_path": self.install_dir,
                "platform": "windows",
                "is_dlc": false,
                "version": "1.0",
            },
        })
    }

    fn settings(&self) -> Value {
        let mut settings = json!({
            "autoInstallDxvk": true,
            "enableEsync": true,
            "enableFsync": true,
            "targetExe": "",
            "launcherArgs": self.launcher_args,
            "enviromentOptions": self.env.iter()
                .map(|(key, value)| json!({"key": key, "value": value})).collect::<Vec<_>>(),
            "wrapperOptions": self.wrappers.iter()
                .map(|(exe, args)| json!({"exe": exe, "args": args})).collect::<Vec<_>>(),
        });
        if let Some(prefix) = &self.wine_prefix {
            settings["winePrefix"] = json!(prefix);
        }
        if let Some((name, bin, kind)) = &self.wine_version {
            settings["wineVersion"] = json!({"name": name, "bin": bin, "type": kind});
        }
        settings
    }
}

/// A Heroic config root being assembled; [`FakeHeroic::build`] writes it.
#[derive(Debug, Clone)]
pub struct FakeHeroic {
    root: PathBuf,
    games: Vec<HeroicGame>,
}

impl FakeHeroic {
    /// A Heroic config root (see [`heroic_native_root`], [`heroic_flatpak_root`]).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            games: Vec::new(),
        }
    }

    /// The config root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Adds a game.
    pub fn add_game(&mut self, game: HeroicGame) -> &mut Self {
        self.games.push(game);
        self
    }

    /// Path of a game's `GamesConfig/<appName>.json`.
    pub fn game_config_path(&self, app_name: &str) -> PathBuf {
        self.root
            .join("GamesConfig")
            .join(format!("{app_name}.json"))
    }

    fn of(&self, store: HeroicStore) -> Vec<&HeroicGame> {
        self.games.iter().filter(|g| g.store == store).collect()
    }

    fn cache(&self, name: &str, key: &str, games: &[&HeroicGame]) {
        let infos: Vec<Value> = games.iter().map(|g| g.game_info()).collect();
        write(
            self.root.join("store_cache").join(format!("{name}.json")),
            pretty(&json!({
                key: infos,
                format!("__timestamp.{key}"): "Mon Jan 01 2024 00:00:00 GMT+0000",
            })),
        );
    }

    /// Writes everything to disk.
    pub fn build(&self) -> &Self {
        mkdir(&self.root);
        for game in &self.games {
            mkdir(&game.install_dir);
            write(game.exe_path(), fake_dll(&["heroic", "game"]));
            if game.write_config {
                write(
                    self.game_config_path(&game.app_name),
                    pretty(&json!({
                        game.app_name.as_str(): game.settings(),
                        "version": "v0",
                        "explicit": true,
                    })),
                );
            }
        }
        let epic = self.of(HeroicStore::Epic);
        if !epic.is_empty() {
            let legendary = self.root.join("legendaryConfig/legendary");
            let mut installed = serde_json::Map::new();
            for game in &epic {
                installed.insert(
                    game.app_name.clone(),
                    json!({
                        "app_name": game.app_name,
                        "base_urls": [],
                        "can_run_offline": true,
                        "egl_guid": "",
                        "executable": game.exe,
                        "install_path": game.install_dir,
                        "install_size": 1024,
                        "install_tags": [],
                        "is_dlc": false,
                        "launch_parameters": "",
                        "needs_verification": false,
                        "platform": "Windows",
                        "prereq_info": null,
                        "requires_ot": false,
                        "title": game.title,
                        "version": "1.0",
                    }),
                );
                write(
                    legendary
                        .join("metadata")
                        .join(format!("{}.json", game.app_name)),
                    pretty(&json!({
                        "app_name": game.app_name,
                        "app_title": game.title,
                        "asset_infos": {},
                        "metadata": {
                            "title": game.title,
                            "namespace": game.app_name,
                            "categories": [{"path": "games"}],
                            "releaseInfo": [{"appId": game.app_name, "platform": ["Windows"]}],
                            "customAttributes": {"FolderName": {"value": game.install_dir.file_name()
                                .map(|n| n.to_string_lossy().into_owned())}},
                        },
                    })),
                );
            }
            write(
                legendary.join("installed.json"),
                pretty(&Value::Object(installed)),
            );
            self.cache("legendary_library", "library", &epic);
        }
        let gog = self.of(HeroicStore::Gog);
        if !gog.is_empty() {
            let installed: Vec<Value> = gog
                .iter()
                .map(|g| {
                    json!({
                        "platform": "windows",
                        "executable": g.exe_path(),
                        "install_path": g.install_dir,
                        "version": "1.0",
                        "appName": g.app_name,
                        "installedWithDLCs": false,
                        "language": "en-US",
                        "versionEtag": "etag",
                        "buildId": "1",
                        "pending_updates": false,
                    })
                })
                .collect();
            write(
                self.root.join("gog_store/installed.json"),
                pretty(&json!({"installed": installed})),
            );
            self.cache("gog_library", "games", &gog);
        }
        let amazon = self.of(HeroicStore::Amazon);
        if !amazon.is_empty() {
            let nile = self.root.join("nile_config/nile");
            let installed: Vec<Value> = amazon
                .iter()
                .map(|g| json!({"id": g.app_name, "version": "1.0", "path": g.install_dir, "size": 1024}))
                .collect();
            let library: Vec<Value> = amazon
                .iter()
                .map(|g| {
                    json!({"id": g.app_name, "product": {
                        "id": g.app_name, "title": g.title, "productDetail": {}}})
                })
                .collect();
            write(
                nile.join("installed.json"),
                pretty(&Value::Array(installed)),
            );
            write(nile.join("library.json"), pretty(&Value::Array(library)));
            self.cache("nile_library", "library", &amazon);
        }
        let sideload = self.of(HeroicStore::Sideload);
        if !sideload.is_empty() {
            let games: Vec<Value> = sideload.iter().map(|g| g.game_info()).collect();
            write(
                self.root.join("sideload_apps/library.json"),
                pretty(&json!({"games": games})),
            );
        }
        self
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// Which of Lutris' two config locations holds the per-game YAML files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LutrisLayout {
    /// `~/.config/lutris/games/<configpath>.yml` (the classic location).
    ConfigDir,
    /// `~/.local/share/lutris/games/<configpath>.yml` (used when `~/.config/lutris` is absent).
    DataDir,
}

/// One fake Lutris game.
#[derive(Debug, Clone)]
pub struct LutrisGame {
    /// `games.id`.
    pub id: i64,
    /// `games.name`.
    pub name: String,
    /// `games.slug`.
    pub slug: String,
    /// `games.runner` (`wine`, `linux`, ...).
    pub runner: String,
    /// Install directory (`games.directory`, created).
    pub directory: PathBuf,
    /// Executable (`game.exe`, created); empty for none.
    pub exe: PathBuf,
    /// `games.installed`.
    pub installed: bool,
    /// `games.configpath` (also the YAML file stem).
    pub configpath: String,
    /// `games.service` (`steam`, `gog`, `epic`, ...).
    pub service: Option<String>,
    /// `games.service_id`.
    pub service_id: Option<String>,
    /// `game.prefix`.
    pub prefix: Option<PathBuf>,
    /// Runner section options, e.g. `("version", "wine-ge-8")`, written under the runner key.
    pub runner_options: Vec<(String, String)>,
    /// `system.env`.
    pub env: Vec<(String, String)>,
    /// `system.prefix_command`.
    pub prefix_command: Option<String>,
    /// Write the YAML file.
    pub write_config: bool,
}

impl LutrisGame {
    /// An installed game of this runner with a config file named `<slug>-<id>`.
    pub fn new(id: i64, name: &str, runner: &str, directory: &Path) -> Self {
        let slug = name.to_lowercase().replace(' ', "-");
        Self {
            id,
            name: name.to_string(),
            configpath: format!("{slug}-1700000000"),
            slug,
            runner: runner.to_string(),
            directory: directory.to_path_buf(),
            exe: directory.join("game.exe"),
            installed: true,
            service: None,
            service_id: None,
            prefix: None,
            runner_options: Vec::new(),
            env: Vec::new(),
            prefix_command: None,
            write_config: true,
        }
    }

    /// Sets the executable.
    pub fn exe(mut self, exe: &Path) -> Self {
        self.exe = exe.to_path_buf();
        self
    }

    /// Sets the service and its id.
    pub fn service(mut self, service: &str, service_id: &str) -> Self {
        self.service = Some(service.to_string());
        self.service_id = Some(service_id.to_string());
        self
    }

    /// Sets the wine prefix.
    pub fn prefix(mut self, prefix: &Path) -> Self {
        self.prefix = Some(prefix.to_path_buf());
        self
    }

    /// Adds an option to the runner section.
    pub fn runner_option(mut self, key: &str, value: &str) -> Self {
        self.runner_options
            .push((key.to_string(), value.to_string()));
        self
    }

    /// Adds an environment variable.
    pub fn env(mut self, key: &str, value: &str) -> Self {
        self.env.push((key.to_string(), value.to_string()));
        self
    }

    /// Sets `system.prefix_command`.
    pub fn prefix_command(mut self, command: &str) -> Self {
        self.prefix_command = Some(command.to_string());
        self
    }

    /// Marks the game not installed.
    pub fn uninstalled(mut self) -> Self {
        self.installed = false;
        self
    }

    /// Skips the YAML file (the database row keeps its `configpath`).
    pub fn without_config(mut self) -> Self {
        self.write_config = false;
        self
    }

    /// The per-game YAML text.
    pub fn yaml(&self) -> String {
        let mut text = String::from("game:\n");
        if !self.exe.as_os_str().is_empty() {
            text.push_str(&format!("  exe: {}\n", yq(&self.exe.to_string_lossy())));
        }
        if let Some(prefix) = &self.prefix {
            text.push_str(&format!("  prefix: {}\n", yq(&prefix.to_string_lossy())));
        }
        if !self.runner_options.is_empty() {
            text.push_str(&format!("{}:\n", self.runner));
            for (key, value) in &self.runner_options {
                text.push_str(&format!("  {}: {}\n", yk(key), yq(value)));
            }
        }
        if !self.env.is_empty() || self.prefix_command.is_some() {
            text.push_str("system:\n");
            if !self.env.is_empty() {
                text.push_str("  env:\n");
                for (key, value) in &self.env {
                    text.push_str(&format!("    {}: {}\n", yk(key), yq(value)));
                }
            }
            if let Some(command) = &self.prefix_command {
                text.push_str(&format!("  prefix_command: {}\n", yq(command)));
            }
        }
        text
    }
}

/// A YAML mapping key: plain when it is a simple word, quoted otherwise.
fn yk(key: &str) -> String {
    let plain = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
    if plain { key.to_string() } else { yq(key) }
}

/// A YAML double-quoted scalar (JSON string syntax is valid YAML).
fn yq(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// A Lutris config and data directory pair being assembled.
#[derive(Debug, Clone)]
pub struct FakeLutris {
    config_dir: PathBuf,
    data_dir: PathBuf,
    games: Vec<LutrisGame>,
}

impl FakeLutris {
    /// Native directories below `home`: data `.local/share/lutris`, config `.config/lutris`
    /// ([`LutrisLayout::ConfigDir`]) or the data directory ([`LutrisLayout::DataDir`]).
    pub fn native(home: &Path, layout: LutrisLayout) -> Self {
        let data = home.join(".local/share/lutris");
        let config = match layout {
            LutrisLayout::ConfigDir => home.join(".config/lutris"),
            LutrisLayout::DataDir => data.clone(),
        };
        Self::with_dirs(config, data)
    }

    /// Flatpak directories below `home` (`~/.var/app/net.lutris.Lutris/{config,data}/lutris`).
    pub fn flatpak(home: &Path, layout: LutrisLayout) -> Self {
        let base = home.join(".var/app/net.lutris.Lutris");
        let data = base.join("data/lutris");
        let config = match layout {
            LutrisLayout::ConfigDir => base.join("config/lutris"),
            LutrisLayout::DataDir => data.clone(),
        };
        Self::with_dirs(config, data)
    }

    /// Explicit directories.
    pub fn with_dirs(config_dir: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            config_dir,
            data_dir,
            games: Vec::new(),
        }
    }

    /// The config directory.
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// The data directory.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The `pga.db` path.
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("pga.db")
    }

    /// Path of a game's YAML file.
    pub fn game_yaml_path(&self, configpath: &str) -> PathBuf {
        self.config_dir
            .join("games")
            .join(format!("{configpath}.yml"))
    }

    /// Adds a game.
    pub fn add_game(&mut self, game: LutrisGame) -> &mut Self {
        self.games.push(game);
        self
    }

    /// Writes `pga.db`, the YAML files and the game folders.
    pub fn build(&self) -> &Self {
        mkdir(&self.data_dir);
        mkdir(&self.config_dir);
        let connection = Connection::open(self.db_path()).unwrap();
        connection.execute_batch(GAMES_SCHEMA).unwrap();
        for game in &self.games {
            connection
                .execute(
                    "INSERT INTO games (id, name, sortname, slug, installer_slug, platform, runner, \
                     executable, directory, installed, installed_at, configpath, playtime, service, \
                     service_id) VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1700000000, ?10, 0.0, ?11, ?12)",
                    params![
                        game.id,
                        game.name,
                        game.slug,
                        format!("{}-windows", game.slug),
                        if game.runner == "wine" { "Windows" } else { "Linux" },
                        game.runner,
                        game.exe.to_string_lossy(),
                        game.directory.to_string_lossy(),
                        i64::from(game.installed),
                        game.configpath,
                        game.service,
                        game.service_id,
                    ],
                )
                .unwrap();
            if game.installed {
                mkdir(&game.directory);
                if !game.exe.as_os_str().is_empty() {
                    write(&game.exe, fake_dll(&["lutris", "game"]));
                }
            }
            if game.write_config {
                write(self.game_yaml_path(&game.configpath), game.yaml());
            }
        }
        self
    }
}

/// The `games` table exactly as `lutris/database/schema.py` declares it.
const GAMES_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS games (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT, sortname TEXT, slug TEXT,
    installer_slug TEXT, parent_slug TEXT, platform TEXT, runner TEXT, executable TEXT,
    directory TEXT, updated DATETIME, lastplayed INTEGER, installed INTEGER, installed_at INTEGER,
    year INTEGER, configpath TEXT, has_custom_banner INTEGER, has_custom_icon INTEGER,
    has_custom_coverart_big INTEGER, playtime REAL, service TEXT, service_id TEXT,
    discord_id TEXT);";
