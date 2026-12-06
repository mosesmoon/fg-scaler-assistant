//! The unified game model: one list of games from Steam (with non-Steam shortcuts), Heroic and
//! Lutris, with duplicates merged; the scan that builds it; and search, filter and sort over
//! the UI list.
//!
//! # Identity
//!
//! Every entry has a [`GameId`]: `steam:<appid>`, `shortcut:<appid>`,
//! `heroic:<store>:<id>[@flatpak]` or `lutris:<id>[@flatpak]` (the last two are
//! [`LauncherGame::key`]). A merged [`Game`] has one [`GameSource`] per entry point and takes
//! the id of its launcher source as its primary id, because the launcher entry identifies the
//! game while a shortcut is only a way to start it.
//!
//! # Merging and the write target
//!
//! A non-Steam shortcut and a Heroic or Lutris game are **the same game** (one [`Game`], two
//! sources) when the shortcut is linked to that game ([`ShortcutLink`]) in one of these ways,
//! checked in this order:
//!
//! 1. **The shortcut starts the launcher for this game id** ([`ShortcutLink::ViaLauncher`]),
//!    the shapes the launchers' own "Add to Steam" writes:
//!    * Heroic: launch options holding `heroic://launch?appName=<id>&runner=<runner>` (older
//!      forms `heroic://launch/<runner>/<id>` and `heroic://launch/<id>`), with the executable
//!      being Heroic, its AppImage or `flatpak` (`run com.heroicgameslauncher.hgl ...`); or an
//!      executable `~/.local/share/applications/heroic-steam-shortcuts/<runner>-<id>.desktop`
//!      (Heroic's URL-handler fallback). Runners map to stores: `legendary` Epic, `gog` GOG,
//!      `nile` Amazon, `sideload` side-loaded.
//!    * Lutris: launch options holding `lutris:rungameid/<id>` (or `lutris:rungame/<slug>`),
//!      the executable being `lutris` or `flatpak` (`run net.lutris.Lutris ...`).
//! 2. **The shortcut runs Lutris' standalone script for the game** (`lutris-<slug>.sh`,
//!    "Create Steam shortcut (standalone)") ([`ShortcutLink::LutrisScript`]).
//! 3. **The shortcut starts the game's program directly** ([`ShortcutLink::Direct`]): its
//!    executable is the launcher game's executable, or lies inside the game's install folder,
//!    or its start folder lies inside the install folder (in that order of strength).
//!
//! When the best match is not unique (two launcher games qualify equally) nothing is merged and
//! a [`WarningCode::AmbiguousShortcut`] is reported. A launcher game takes at most one shortcut
//! (the strongest link, then the lowest app id); other shortcuts stay separate entries. Entries
//! that merely share an install folder (a Heroic and a Lutris game in one folder, a Steam game
//! and a shortcut, the native and the Flatpak copy of a launcher) are **not** merged.
//!
//! The **write target** is the source whose launch settings are edited. By default it is the
//! shortcut when the shortcut starts the game itself (rules 2 and 3: Steam passes its launch
//! options to the game) and the launcher's configuration when the shortcut merely starts the
//! launcher (rule 1: the launcher's per-game settings are what applies). The user can choose
//! another source ([`GameRecord::write_target`]); an unknown choice falls back to the default
//! with a [`WarningCode::WriteTargetMissing`].
//!
//! # Folders
//!
//! The game folder is the launcher's install folder, or for a shortcut of its own the folder of
//! its `.exe` (or its start folder holding `.exe` files), reduced to the game's top folder for
//! Unreal (`<game>/<project>/Binaries/Win64`) and Digital Extremes layouts. A folder the user
//! picked ([`GameRecord::manual_folder`]) always wins; it is how a shortcut to a store client
//! (EA app, Battle.net, ...) gets a folder at all.
//!
//! A shortcut that is not merged is listed when it has a folder, stands for a game
//! ([`ShortcutTarget::stands_for_a_game`]: a store client, or a launcher shortcut naming a game
//! that is not installed there), or has a record in the state (a picked folder, or something
//! this tool changed). Other shortcuts (a browser, the Heroic app itself, a native program
//! without `.exe`) are not games and are left out.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

use fgsa_core::executables::LaunchEntry;
use fgsa_launchers::model::{
    Discovery, DiscoveryWarning, LauncherGame, LauncherKind, Platform as LauncherPlatform, Store,
    WarningKind,
};
use fgsa_launchers::{heroic, heroic_write, lutris, lutris_write};
use fgsa_mako::config::GameKey;
use fgsa_scaler::dlloverride;
use fgsa_scaler::foreign::{DETECTION_VERSION, ForeignInstall, detect_foreign};
use fgsa_scaler::layout::{GameLayout, LAYOUT_VERSION, Platform as LayoutPlatform, detect_layout};
use fgsa_steam::discover::{SteamGame, SteamInstallation, steam_language_keys};
use fgsa_steam::shortcuts::{Shortcut, read_shortcuts, shortcut_game_id};
use fgsa_steam::vdf::{self, Value as VdfValue};
use fgsa_updater::manifest::{CompatDb, GameCompat};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::dto::{
    CardStatus, FgSlot, FilterCounts, FolderOrigin, GameDto, GameFilter, GamePlatform,
    LauncherGroup, StatusFilter, UnavailableReason, UpscaleSlot, WarningCode, WarningDto,
};
use crate::{AppState, DirStamp, GameRecord, LayoutCacheEntry, ServiceEnv, unix_now};

// ---------------------------------------------------------------------------------------------
// Identity
// ---------------------------------------------------------------------------------------------

/// The stable identity of a game entry (see the [module documentation](self#identity)).
///
/// Any text is accepted when reading the state file (ids of newer builds survive);
/// [`GameId::parse`] accepts only the known shapes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub struct GameId(String);

impl GameId {
    /// `steam:<appid>`.
    pub fn steam(app_id: u32) -> Self {
        Self(format!("steam:{app_id}"))
    }

    /// `shortcut:<appid>` (the shortcut's unsigned 32-bit app id).
    pub fn shortcut(app_id: u32) -> Self {
        Self(format!("shortcut:{app_id}"))
    }

    /// The id of a Heroic or Lutris game ([`LauncherGame::key`]).
    pub fn launcher(game: &LauncherGame) -> Self {
        Self(game.key())
    }

    /// Parses one of the known shapes.
    pub fn parse(text: &str) -> Option<Self> {
        let id = Self(text.to_owned());
        let valid = match id.kind()? {
            SourceKind::Steam | SourceKind::Shortcut => id.app_id().is_some(),
            SourceKind::Heroic => {
                let rest = text.strip_prefix("heroic:")?;
                let rest = rest.strip_suffix("@flatpak").unwrap_or(rest);
                rest.split_once(':')
                    .is_some_and(|(store, app)| !store.is_empty() && !app.is_empty())
            }
            SourceKind::Lutris => {
                let rest = text.strip_prefix("lutris:")?;
                let rest = rest.strip_suffix("@flatpak").unwrap_or(rest);
                !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
            }
        };
        valid.then_some(id)
    }

    /// The id text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Which kind of entry the id names; `None` for an unknown prefix.
    pub fn kind(&self) -> Option<SourceKind> {
        let prefix = self.0.split(':').next()?;
        match prefix {
            "steam" => Some(SourceKind::Steam),
            "shortcut" => Some(SourceKind::Shortcut),
            "heroic" => Some(SourceKind::Heroic),
            "lutris" => Some(SourceKind::Lutris),
            _ => None,
        }
    }

    /// The app id of a `steam:` or `shortcut:` id.
    pub fn app_id(&self) -> Option<u32> {
        let rest = self
            .0
            .strip_prefix("steam:")
            .or_else(|| self.0.strip_prefix("shortcut:"))?;
        rest.parse().ok()
    }
}

impl fmt::Display for GameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for GameId {
    type Err = InvalidGameId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text).ok_or_else(|| InvalidGameId(text.to_owned()))
    }
}

/// Text that is not a [`GameId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a game id: {0}")]
pub struct InvalidGameId(pub String);

/// Which launcher an entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum SourceKind {
    /// A Steam game.
    Steam,
    /// A non-Steam shortcut in Steam.
    Shortcut,
    /// A Heroic game.
    Heroic,
    /// A Lutris game.
    Lutris,
}

/// How launch settings are written for a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../packages/ui/src/generated/")]
pub enum LaunchKind {
    /// Steam launch options (`localconfig.vdf` or the Steam client).
    SteamLaunchOptions,
    /// The shortcut's `LaunchOptions` in `shortcuts.vdf`.
    ShortcutLaunchOptions,
    /// Heroic's `GamesConfig/<app>.json` (environment and wrappers).
    HeroicConfig,
    /// Lutris' game YAML (`system.env`, `system.prefix_command`).
    LutrisConfig,
}

// ---------------------------------------------------------------------------------------------
// Shortcuts
// ---------------------------------------------------------------------------------------------

/// A store client a shortcut can start instead of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreClient {
    /// Battle.net.
    BattleNet,
    /// EA app / Origin.
    Ea,
    /// Ubisoft Connect.
    Ubisoft,
    /// Epic Games Launcher.
    Epic,
    /// GOG Galaxy.
    GogGalaxy,
    /// Amazon Games.
    Amazon,
    /// itch.
    Itch,
    /// Playnite.
    Playnite,
    /// Rockstar Games Launcher.
    Rockstar,
}

/// Lower-case executable names of store clients (from Decky MultiFrameGen's `CLIENT_EXES`).
const CLIENT_EXES: &[(&str, StoreClient)] = &[
    ("battle.net.exe", StoreClient::BattleNet),
    ("battle.net launcher.exe", StoreClient::BattleNet),
    ("eadesktop.exe", StoreClient::Ea),
    ("ealauncher.exe", StoreClient::Ea),
    ("origin.exe", StoreClient::Ea),
    ("upc.exe", StoreClient::Ubisoft),
    ("ubisoftconnect.exe", StoreClient::Ubisoft),
    ("uplay.exe", StoreClient::Ubisoft),
    ("epicgameslauncher.exe", StoreClient::Epic),
    ("galaxyclient.exe", StoreClient::GogGalaxy),
    ("amazon games.exe", StoreClient::Amazon),
    ("amazon games ui.exe", StoreClient::Amazon),
    ("itch.exe", StoreClient::Itch),
    ("playnite.desktopapp.exe", StoreClient::Playnite),
    ("playnite.fullscreenapp.exe", StoreClient::Playnite),
    ("rockstarservice.exe", StoreClient::Rockstar),
];

/// Heroic runner names and the store each one stands for.
const HEROIC_RUNNERS: &[(&str, Store)] = &[
    ("legendary", Store::Epic),
    ("gog", Store::Gog),
    ("nile", Store::Amazon),
    ("sideload", Store::Sideload),
];

/// Another launcher a shortcut can start (recognised, never merged).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OtherLauncher {
    /// The legendary command line (`legendary launch <id>`).
    Legendary,
    /// Bottles.
    Bottles,
}

/// How a shortcut asks Heroic to start a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeroicVia {
    /// A `heroic://launch...` link in the command line.
    Url,
    /// Heroic's `heroic-steam-shortcuts/<runner>-<id>.desktop` wrapper.
    DesktopWrapper,
}

/// A Heroic game a shortcut starts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HeroicLaunch {
    /// Heroic's app name.
    pub app: String,
    /// Heroic's runner (`legendary`, `gog`, `nile`, `sideload`), when given.
    pub runner: Option<String>,
    /// How the game is named.
    pub via: HeroicVia,
    /// The command goes through the Heroic Flatpak.
    pub flatpak: bool,
}

/// How a shortcut names a Lutris game.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LutrisRef {
    /// `lutris:rungameid/<id>`.
    Id(String),
    /// `lutris:rungame/<slug>`.
    Slug(String),
}

/// A Lutris game a shortcut starts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LutrisLaunch {
    /// The game.
    pub game: LutrisRef,
    /// The command goes through the Lutris Flatpak.
    pub flatpak: bool,
}

/// What a shortcut starts, judged from its executable and launch options.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ShortcutTarget {
    /// A program of its own (a game's `.exe`, a native program, anything unrecognised).
    Executable,
    /// A store client; the game folder cannot be known without the user.
    StoreClient(StoreClient),
    /// Heroic; `None` when no game id could be read.
    Heroic(Option<HeroicLaunch>),
    /// Lutris; `None` when no game id could be read.
    Lutris(Option<LutrisLaunch>),
    /// Lutris' standalone script for the game with this slug.
    LutrisScript {
        /// The game's slug.
        slug: String,
    },
    /// Another launcher.
    Other(OtherLauncher),
}

impl ShortcutTarget {
    /// True for anything that is a launcher or store client rather than a program of its own.
    pub fn is_launcher(&self) -> bool {
        !matches!(self, ShortcutTarget::Executable)
    }

    /// True when the shortcut stands for one game even without a folder: a store client (the
    /// user picks the folder) or a launcher shortcut naming a game id. A shortcut that only opens
    /// a launcher (Heroic, Lutris, Bottles itself) is not a game.
    pub fn stands_for_a_game(&self) -> bool {
        matches!(
            self,
            ShortcutTarget::StoreClient(_)
                | ShortcutTarget::Heroic(Some(_))
                | ShortcutTarget::Lutris(Some(_))
                | ShortcutTarget::LutrisScript { .. }
        )
    }
}

/// How strongly a shortcut starting the game directly is tied to the launcher game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectMatch {
    /// The shortcut's executable is the launcher game's executable.
    Executable,
    /// The shortcut's executable lies inside the game's install folder.
    ExeInFolder,
    /// The shortcut's start folder lies inside the game's install folder.
    StartDirInFolder,
}

/// Why a shortcut is merged with a launcher game (see the
/// [module documentation](self#merging-and-the-write-target)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "match")]
pub enum ShortcutLink {
    /// The shortcut starts the launcher for this game: the launcher's settings apply.
    ViaLauncher,
    /// The shortcut runs Lutris' standalone script for this game.
    LutrisScript,
    /// The shortcut starts the game's program itself.
    Direct(DirectMatch),
}

impl ShortcutLink {
    /// True when the shortcut's launch options reach the game, so the shortcut is the default
    /// write target.
    pub fn shortcut_is_default_target(self) -> bool {
        !matches!(self, ShortcutLink::ViaLauncher)
    }

    /// Lower is stronger (used to pick one shortcut per launcher game).
    fn rank(self) -> u8 {
        match self {
            ShortcutLink::ViaLauncher | ShortcutLink::LutrisScript => 0,
            ShortcutLink::Direct(DirectMatch::Executable) => 1,
            ShortcutLink::Direct(DirectMatch::ExeInFolder) => 2,
            ShortcutLink::Direct(DirectMatch::StartDirInFolder) => 3,
        }
    }
}

/// The last component of a Unix or Windows path.
fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn is_exe_name(name: &str) -> bool {
    name.to_lowercase().ends_with(".exe")
}

fn store_client(exe: &str) -> Option<StoreClient> {
    let name = base_name(exe).to_lowercase();
    CLIENT_EXES
        .iter()
        .find(|(client, _)| *client == name)
        .map(|(_, c)| *c)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The game id (and runner) of a `heroic://launch...` link in `text`.
pub fn parse_heroic_url(text: &str) -> Option<(String, Option<String>)> {
    const PREFIX: &str = "heroic://launch";
    let start = text.find(PREFIX)?;
    let rest = &text[start + PREFIX.len()..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .unwrap_or(rest.len());
    let link = &rest[..end];
    let (path, query) = link.split_once('?').unwrap_or((link, ""));
    let mut app = None;
    let mut runner = None;
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("appName", value)) if !value.is_empty() => app = Some(percent_decode(value)),
            Some(("runner", value)) if !value.is_empty() => runner = Some(percent_decode(value)),
            _ => {}
        }
    }
    if let Some(app) = app {
        return Some((app, runner));
    }
    let parts: Vec<String> = path
        .split('/')
        .filter(|p| !p.is_empty())
        .map(percent_decode)
        .collect();
    match parts.as_slice() {
        [] => None,
        [app] => Some((app.clone(), None)),
        [.., runner, app] => Some((app.clone(), Some(runner.clone()))),
    }
}

/// The Lutris game named by `lutris:rungameid/<id>` or `lutris:rungame/<slug>` in `text`.
pub fn parse_lutris_ref(text: &str) -> Option<LutrisRef> {
    if let Some(at) = text.find("lutris:rungameid/") {
        let digits: String = text[at + "lutris:rungameid/".len()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if !digits.is_empty() {
            return Some(LutrisRef::Id(digits));
        }
    }
    let at = text.find("lutris:rungame/")?;
    let slug: String = text[at + "lutris:rungame/".len()..]
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
        .collect();
    (!slug.is_empty()).then_some(LutrisRef::Slug(slug))
}

/// `(<id>, <runner>)` of Heroic's `heroic-steam-shortcuts/<runner>-<id>.desktop` wrapper.
fn heroic_desktop_wrapper(exe: &str) -> Option<(String, String)> {
    let path = Path::new(exe);
    let parent = path.parent()?.file_name()?.to_str()?;
    if parent != "heroic-steam-shortcuts" {
        return None;
    }
    let stem = path.file_name()?.to_str()?.strip_suffix(".desktop")?;
    HEROIC_RUNNERS.iter().find_map(|(runner, _)| {
        let app = stem.strip_prefix(runner)?.strip_prefix('-')?;
        (!app.is_empty()).then(|| (app.to_owned(), (*runner).to_owned()))
    })
}

/// What a shortcut starts.
///
/// Decky MultiFrameGen looks for the word `heroic` / `lutris` anywhere in the executable path;
/// here only the executable's file name and the launch options count, because Heroic installs
/// games below `~/Games/Heroic`, so a shortcut straight to such a game's `.exe` would otherwise
/// be taken for a Heroic shortcut.
pub fn classify_shortcut(shortcut: &Shortcut) -> ShortcutTarget {
    if let Some(client) = store_client(&shortcut.exe) {
        return ShortcutTarget::StoreClient(client);
    }
    let name = base_name(&shortcut.exe).to_lowercase();
    if let Some(slug) = name
        .strip_prefix("lutris-")
        .and_then(|rest| rest.strip_suffix(".sh"))
        .filter(|slug| !slug.is_empty())
    {
        return ShortcutTarget::LutrisScript {
            slug: slug.to_owned(),
        };
    }
    if let Some((app, runner)) = heroic_desktop_wrapper(&shortcut.exe) {
        return ShortcutTarget::Heroic(Some(HeroicLaunch {
            app,
            runner: Some(runner),
            via: HeroicVia::DesktopWrapper,
            flatpak: false,
        }));
    }
    let text = format!("{} {}", shortcut.exe, shortcut.launch_options);
    let options = shortcut.launch_options.to_lowercase();
    let mentions = |word: &str| name.contains(word) || options.contains(word);
    if let Some((app, runner)) = parse_heroic_url(&text) {
        return ShortcutTarget::Heroic(Some(HeroicLaunch {
            app,
            runner,
            via: HeroicVia::Url,
            flatpak: options.contains("com.heroicgameslauncher.hgl"),
        }));
    }
    if let Some(game) = parse_lutris_ref(&text) {
        return ShortcutTarget::Lutris(Some(LutrisLaunch {
            game,
            flatpak: options.contains("net.lutris.lutris"),
        }));
    }
    if mentions("heroic") {
        return ShortcutTarget::Heroic(None);
    }
    if mentions("lutris") {
        return ShortcutTarget::Lutris(None);
    }
    if options.contains("legendary launch") || name == "legendary" {
        return ShortcutTarget::Other(OtherLauncher::Legendary);
    }
    if mentions("bottles") {
        return ShortcutTarget::Other(OtherLauncher::Bottles);
    }
    ShortcutTarget::Executable
}

/// The game's top folder for a folder holding its `.exe`: `<game>` for an Unreal
/// `<game>/<project>/Binaries/Win64|WinGDK|Win32`, `Public` for Digital Extremes'
/// `.../Downloaded/Public/Tools`, else the folder itself (Decky MultiFrameGen's `game_root`).
pub fn game_root(folder: &Path) -> PathBuf {
    let parts: Vec<&std::ffi::OsStr> = folder.iter().collect();
    let lower: Vec<String> = parts
        .iter()
        .map(|p| p.to_string_lossy().to_lowercase())
        .collect();
    let n = parts.len();
    if n > 3 && lower[n - 3..] == ["downloaded", "public", "tools"] {
        return parts[..n - 1].iter().collect();
    }
    if n > 4
        && lower[n - 2] == "binaries"
        && matches!(lower[n - 1].as_str(), "win64" | "wingdk" | "win32")
    {
        return parts[..n - 3].iter().collect();
    }
    folder.to_path_buf()
}

/// The folder of a shortcut that is not merged with a launcher game, and how it was found.
fn shortcut_folder(
    shortcut: &Shortcut,
    target: &ShortcutTarget,
) -> Option<(PathBuf, FolderOrigin)> {
    if matches!(target, ShortcutTarget::StoreClient(_)) {
        return None;
    }
    let exe = Path::new(&shortcut.exe);
    if is_exe_name(&shortcut.exe)
        && exe.is_file()
        && let Some(parent) = exe.parent()
    {
        return Some((game_root(parent), FolderOrigin::ShortcutExe));
    }
    if shortcut.start_dir.is_empty() {
        return None;
    }
    let start = Path::new(&shortcut.start_dir);
    let names: Vec<String> = fs::read_dir(start)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|n| is_exe_name(n))
        .collect();
    (!names.is_empty() && names.iter().all(|n| store_client(n).is_none()))
        .then(|| (game_root(start), FolderOrigin::ShortcutStartDir))
}

/// `path` without `.` and with `..` applied, without touching the disk.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The canonical path when it exists, else the lexically cleaned one.
fn norm(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| lexical(path))
}

/// Result of looking for the launcher game a shortcut belongs to.
enum Found {
    None,
    One(usize, ShortcutLink),
    Ambiguous(Vec<usize>),
}

fn pick(mut candidates: Vec<usize>, prefer: impl Fn(usize) -> bool, link: ShortcutLink) -> Found {
    if candidates.len() > 1 {
        let preferred: Vec<usize> = candidates.iter().copied().filter(|&i| prefer(i)).collect();
        if !preferred.is_empty() {
            candidates = preferred;
        }
    }
    match candidates.as_slice() {
        [] => Found::None,
        [one] => Found::One(*one, link),
        _ => Found::Ambiguous(candidates),
    }
}

fn link_by_id(target: &ShortcutTarget, games: &[LauncherGame]) -> Found {
    match target {
        ShortcutTarget::Heroic(Some(launch)) => {
            let store = match &launch.runner {
                Some(runner) => match HEROIC_RUNNERS.iter().find(|(r, _)| r == runner) {
                    Some((_, store)) => Some(store.clone()),
                    None => return Found::None,
                },
                None => None,
            };
            let candidates = (0..games.len())
                .filter(|&i| {
                    let g = &games[i];
                    g.launcher == LauncherKind::Heroic
                        && g.id == launch.app
                        && store.as_ref().is_none_or(|s| *s == g.store)
                })
                .collect();
            pick(
                candidates,
                |i| games[i].flatpak == launch.flatpak,
                ShortcutLink::ViaLauncher,
            )
        }
        ShortcutTarget::Lutris(Some(launch)) => {
            let candidates = (0..games.len())
                .filter(|&i| {
                    let g = &games[i];
                    g.launcher == LauncherKind::Lutris
                        && match &launch.game {
                            LutrisRef::Id(id) => g.id == *id,
                            LutrisRef::Slug(slug) => g.slug.as_deref() == Some(slug.as_str()),
                        }
                })
                .collect();
            pick(
                candidates,
                |i| games[i].flatpak == launch.flatpak,
                ShortcutLink::ViaLauncher,
            )
        }
        ShortcutTarget::LutrisScript { slug } => {
            let candidates = (0..games.len())
                .filter(|&i| {
                    games[i].launcher == LauncherKind::Lutris
                        && games[i].slug.as_deref() == Some(slug.as_str())
                })
                .collect();
            pick(
                candidates,
                |i| !games[i].flatpak,
                ShortcutLink::LutrisScript,
            )
        }
        _ => Found::None,
    }
}

/// An install folder that can anchor a path match (not empty, not `/`, not the home folder).
fn anchor(dir: &Path, home: &Path) -> Option<PathBuf> {
    if dir.as_os_str().is_empty() || !dir.is_absolute() {
        return None;
    }
    let dir = norm(dir);
    (dir.parent().is_some() && dir != norm(home)).then_some(dir)
}

fn link_by_path(shortcut: &Shortcut, games: &[LauncherGame], home: &Path) -> Found {
    let exe = (!shortcut.exe.is_empty()).then(|| norm(Path::new(&shortcut.exe)));
    let start = (!shortcut.start_dir.is_empty()).then(|| norm(Path::new(&shortcut.start_dir)));
    let mut best: Option<DirectMatch> = None;
    let mut candidates: Vec<usize> = Vec::new();
    for (index, game) in games.iter().enumerate() {
        let Some(dir) = anchor(&game.install_dir, home) else {
            continue;
        };
        let own_exe = game.executable.as_deref().map(norm);
        let found = if exe.is_some() && exe == own_exe {
            Some(DirectMatch::Executable)
        } else if exe.as_ref().is_some_and(|e| e.starts_with(&dir)) {
            Some(DirectMatch::ExeInFolder)
        } else if start.as_ref().is_some_and(|s| s.starts_with(&dir)) {
            Some(DirectMatch::StartDirInFolder)
        } else {
            None
        };
        let Some(found) = found else {
            continue;
        };
        match best {
            Some(b) if found > b => {}
            Some(b) if found == b => candidates.push(index),
            _ => {
                best = Some(found);
                candidates = vec![index];
            }
        }
    }
    match best {
        None => Found::None,
        Some(m) => pick(candidates, |_| false, ShortcutLink::Direct(m)),
    }
}

/// The launcher game a shortcut belongs to, if any (see the
/// [module documentation](self#merging-and-the-write-target)). `Err` lists the candidates
/// when more than one qualifies equally.
pub fn link_shortcut(
    shortcut: &Shortcut,
    target: &ShortcutTarget,
    games: &[LauncherGame],
    home: &Path,
) -> Result<Option<(usize, ShortcutLink)>, Vec<usize>> {
    if matches!(target, ShortcutTarget::StoreClient(_)) {
        return Ok(None);
    }
    match link_by_id(target, games) {
        Found::One(index, link) => return Ok(Some((index, link))),
        Found::Ambiguous(list) => return Err(list),
        Found::None => {}
    }
    match link_by_path(shortcut, games, home) {
        Found::One(index, link) => Ok(Some((index, link))),
        Found::Ambiguous(list) => Err(list),
        Found::None => Ok(None),
    }
}

// ---------------------------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------------------------

/// What one source is, with the launcher's own data.
#[derive(Debug, Clone)]
pub enum SourceDetail {
    /// A Steam game.
    Steam {
        /// As Steam discovery found it.
        game: SteamGame,
    },
    /// A non-Steam shortcut.
    Shortcut {
        /// As `shortcuts.vdf` stores it.
        shortcut: Shortcut,
        /// The `shortcuts.vdf` holding it (where its launch options are written).
        shortcuts_vdf: PathBuf,
        /// What it starts.
        target: ShortcutTarget,
    },
    /// A Heroic or Lutris game.
    Launcher {
        /// As launcher discovery found it.
        game: LauncherGame,
    },
}

/// One entry point of a game.
#[derive(Debug, Clone)]
pub struct GameSource {
    /// This entry's own id.
    pub id: GameId,
    /// Which launcher.
    pub kind: SourceKind,
    /// The launcher's own id: app id, shortcut app id, Heroic app name or Lutris id.
    pub native_id: String,
    /// How launch settings are written for this entry.
    pub launch: LaunchKind,
    /// This entry's launch settings are the ones edited for the game.
    pub write_target: bool,
    /// Found in a Flatpak launcher.
    pub flatpak: bool,
    /// For a shortcut merged with a launcher game: how it is tied to it.
    pub link: Option<ShortcutLink>,
    /// The launcher's data.
    pub detail: SourceDetail,
}

impl GameSource {
    fn steam(game: SteamGame) -> Self {
        Self {
            id: GameId::steam(game.app_id),
            kind: SourceKind::Steam,
            native_id: game.app_id.to_string(),
            launch: LaunchKind::SteamLaunchOptions,
            write_target: false,
            flatpak: false,
            link: None,
            detail: SourceDetail::Steam { game },
        }
    }

    fn shortcut(
        shortcut: Shortcut,
        shortcuts_vdf: PathBuf,
        target: ShortcutTarget,
        link: Option<ShortcutLink>,
    ) -> Self {
        Self {
            id: GameId::shortcut(shortcut.app_id),
            kind: SourceKind::Shortcut,
            native_id: shortcut.app_id.to_string(),
            launch: LaunchKind::ShortcutLaunchOptions,
            write_target: false,
            flatpak: false,
            link,
            detail: SourceDetail::Shortcut {
                shortcut,
                shortcuts_vdf,
                target,
            },
        }
    }

    fn launcher(game: LauncherGame) -> Self {
        let (kind, launch) = match game.launcher {
            LauncherKind::Heroic => (SourceKind::Heroic, LaunchKind::HeroicConfig),
            LauncherKind::Lutris => (SourceKind::Lutris, LaunchKind::LutrisConfig),
        };
        Self {
            id: GameId::launcher(&game),
            kind,
            native_id: game.id.clone(),
            launch,
            write_target: false,
            flatpak: game.flatpak,
            link: None,
            detail: SourceDetail::Launcher { game },
        }
    }

    /// The Steam or shortcut app id.
    pub fn app_id(&self) -> Option<u32> {
        match &self.detail {
            SourceDetail::Steam { game } => Some(game.app_id),
            SourceDetail::Shortcut { shortcut, .. } => Some(shortcut.app_id),
            SourceDetail::Launcher { .. } => None,
        }
    }

    /// The Heroic or Lutris game.
    pub fn launcher_game(&self) -> Option<&LauncherGame> {
        match &self.detail {
            SourceDetail::Launcher { game } => Some(game),
            _ => None,
        }
    }

    /// The Heroic store, for badges.
    pub fn store(&self) -> Option<&Store> {
        self.launcher_game().map(|g| &g.store)
    }
}

/// Whether a game can be worked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    /// Found, with a folder.
    Available,
    /// Listed but not usable.
    Unavailable(UnavailableReason),
}

/// One game with all its entry points merged.
#[derive(Debug, Clone)]
pub struct Game {
    /// Primary id: the launcher entry's for a merged game, else the only entry's.
    pub id: GameId,
    /// Display title (Steam's `common.name`, the launcher's title, or the shortcut's name).
    pub title: String,
    /// Steam language key (`tchinese`, `japanese`, ...) to localized store name.
    pub names: BTreeMap<String, String>,
    /// Entry points, the primary first. Empty for a game that is only remembered in the state.
    pub sources: Vec<GameSource>,
    /// The source the default rule picks as write target.
    pub default_write_target: Option<GameId>,
    /// Install folder as the launcher or the shortcut tells.
    pub install_dir: Option<PathBuf>,
    /// The folder used for layout detection and installs (the user's pick wins).
    pub folder: Option<PathBuf>,
    /// Where [`Game::folder`] comes from.
    pub folder_origin: FolderOrigin,
    /// What the folder offers; `None` without a folder.
    pub layout: Option<GameLayout>,
    /// Upscaler or frame-generation installs of other tools found in the folder.
    pub foreign: Vec<ForeignInstall>,
    /// Windows, Linux or other.
    pub platform: GamePlatform,
    /// The Wine prefix (folder holding `drive_c`) of the write target, when known.
    pub wine_prefix: Option<PathBuf>,
    /// A cover image on disk.
    pub cover: Option<PathBuf>,
    /// Compatibility data (by Steam app id, then normalised title).
    pub compat: Option<GameCompat>,
    /// Launch entries for executable detection (Steam's appinfo, else the write target's
    /// executable relative to the folder).
    pub launch_entries: Vec<LaunchEntry>,
    /// Whether the game can be worked on.
    pub availability: Availability,
}

impl Game {
    /// The primary id followed by every other source id.
    pub fn ids(&self) -> impl Iterator<Item = &GameId> {
        std::iter::once(&self.id).chain(
            self.sources
                .iter()
                .map(|s| &s.id)
                .filter(move |id| *id != &self.id),
        )
    }

    /// The source whose launch settings are edited.
    pub fn write_target(&self) -> Option<&GameSource> {
        self.sources.iter().find(|s| s.write_target)
    }

    /// A source by id.
    pub fn source(&self, id: &GameId) -> Option<&GameSource> {
        self.sources.iter().find(|s| &s.id == id)
    }

    /// The app id of the Steam source.
    pub fn steam_app_id(&self) -> Option<u32> {
        self.sources
            .iter()
            .find(|s| s.kind == SourceKind::Steam)
            .and_then(GameSource::app_id)
    }

    /// The title in a UI language (`zh_TW`, `ja`, ...), else [`Game::title`].
    pub fn localized_title(&self, ui_code: Option<&str>) -> &str {
        ui_code
            .map(steam_language_keys)
            .unwrap_or_default()
            .iter()
            .find_map(|key| self.names.get(*key))
            .map_or(self.title.as_str(), String::as_str)
    }

    /// Every key a MAKO profile of this game may be recorded under, the preferred first:
    /// Steam app ids as `steam_app_id` (also a shortcut's app id, which MAKO Decky uses), and
    /// non-Steam ids as `fgsa_game_key`.
    pub fn mako_keys(&self) -> Vec<GameKey> {
        let mut keys = vec![self.mako_key()];
        for source in &self.sources {
            let candidates = match source.kind {
                SourceKind::Steam => source
                    .app_id()
                    .map(|id| GameKey::Steam(u64::from(id)))
                    .into_iter()
                    .collect(),
                SourceKind::Shortcut => {
                    let mut list = vec![GameKey::Other(source.id.to_string())];
                    list.extend(source.app_id().map(|id| GameKey::Steam(u64::from(id))));
                    list
                }
                SourceKind::Heroic | SourceKind::Lutris => {
                    vec![GameKey::Other(source.id.to_string())]
                }
            };
            for key in candidates {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        keys
    }

    /// The key a new MAKO profile of this game is recorded under: the Steam app id for a Steam
    /// game, else the primary id as `fgsa_game_key`.
    pub fn mako_key(&self) -> GameKey {
        match (self.id.kind(), self.id.app_id()) {
            (Some(SourceKind::Steam), Some(id)) => GameKey::Steam(u64::from(id)),
            _ => GameKey::Other(self.id.to_string()),
        }
    }

    /// True when the game can be worked on.
    pub fn is_available(&self) -> bool {
        self.availability == Availability::Available
    }
}

/// Which launchers were found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LauncherPresence {
    /// A Steam root exists.
    pub steam: bool,
    /// A Heroic config folder exists.
    pub heroic: bool,
    /// A Lutris database exists.
    pub lutris: bool,
}

/// How much work a scan did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanStats {
    /// Game folders scanned.
    pub layouts_scanned: usize,
    /// Game folders taken from the layout cache.
    pub layouts_cached: usize,
}

/// Result of [`scan`].
#[derive(Debug, Clone)]
pub struct ScanResult {
    /// Every game, sorted by title.
    pub games: Vec<Game>,
    /// Problems found on the way (nothing here stops the scan).
    pub warnings: Vec<WarningDto>,
    /// When the scan finished (seconds since the epoch).
    pub scanned_at: u64,
    /// Which launchers exist.
    pub launchers: LauncherPresence,
    /// Layout cache use.
    pub stats: ScanStats,
}

// ---------------------------------------------------------------------------------------------
// Scan
// ---------------------------------------------------------------------------------------------

/// A game before its folder is looked at.
struct Draft {
    id: GameId,
    title: String,
    names: BTreeMap<String, String>,
    sources: Vec<GameSource>,
    install_dir: Option<PathBuf>,
    folder: Option<(PathBuf, FolderOrigin)>,
    missing: UnavailableReason,
}

fn launcher_warning(warning: &DiscoveryWarning) -> WarningDto {
    let code = match &warning.kind {
        WarningKind::Unreadable { .. } => WarningCode::LauncherFileUnreadable,
        WarningKind::TooLarge { .. } => WarningCode::LauncherFileTooLarge,
        WarningKind::Malformed { .. } => WarningCode::LauncherFileMalformed,
        WarningKind::MissingField { .. } => WarningCode::LauncherEntryIncomplete,
        WarningKind::Database { .. } => WarningCode::LauncherDatabaseError,
    };
    let detail = match &warning.kind {
        WarningKind::Unreadable { message }
        | WarningKind::Malformed { message }
        | WarningKind::Database { message } => message.clone(),
        WarningKind::TooLarge { bytes } => bytes.to_string(),
        WarningKind::MissingField { field } => (*field).to_owned(),
    };
    let launcher = if warning.path.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .to_lowercase()
            .contains("lutris")
    }) {
        LauncherGroup::Lutris
    } else {
        LauncherGroup::Heroic
    };
    WarningDto::new(code)
        .launcher(launcher)
        .path(&warning.path)
        .detail(detail)
}

/// Every shortcut of the active Steam users (first occurrence of an app id wins), with the file
/// it came from.
fn read_all_shortcuts(
    steam: &SteamInstallation,
    warnings: &mut Vec<WarningDto>,
) -> Vec<(Shortcut, PathBuf)> {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for user in steam.active_user_dirs() {
        let path = user.join("config").join("shortcuts.vdf");
        match read_shortcuts(&path) {
            Ok(list) => {
                for shortcut in list {
                    if shortcut.app_id != 0 && seen.insert(shortcut.app_id) {
                        found.push((shortcut, path.clone()));
                    }
                }
            }
            Err(error) => warnings.push(
                WarningDto::new(WarningCode::SteamShortcutsUnreadable)
                    .launcher(LauncherGroup::Steam)
                    .path(&path)
                    .detail(error.to_string()),
            ),
        }
    }
    found
}

/// The launch options of every app in the active users' `localconfig.vdf` (the first user that
/// has options for an app wins, as [`fgsa_steam::localconfig::read_launch_options`] does), read
/// in one pass.
pub fn read_steam_launch_options(steam: &SteamInstallation) -> BTreeMap<u32, String> {
    const STORE_PATH: [&str; 5] = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"];
    let mut options = BTreeMap::new();
    for path in steam.localconfig_paths() {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(data) = vdf::parse(&String::from_utf8_lossy(&bytes)) else {
            continue;
        };
        let Some(VdfValue::Map(apps)) = STORE_PATH
            .iter()
            .try_fold(&data, |node, key| vdf::child_ci(node, key))
        else {
            continue;
        };
        for (key, value) in apps {
            let Ok(app_id) = key.parse::<u32>() else {
                continue;
            };
            if let Some(text) = vdf::get_ci(value, "LaunchOptions").and_then(VdfValue::as_str) {
                options.entry(app_id).or_insert_with(|| text.to_owned());
            }
        }
    }
    options
}

fn launcher_title(game: &LauncherGame) -> String {
    if game.title.trim().is_empty() {
        game.id.clone()
    } else {
        game.title.clone()
    }
}

fn steam_draft(game: SteamGame) -> Draft {
    Draft {
        id: GameId::steam(game.app_id),
        title: game.name.clone(),
        names: game.names.clone(),
        install_dir: Some(game.install_dir.clone()),
        folder: Some((game.install_dir.clone(), FolderOrigin::Launcher)),
        missing: UnavailableReason::FolderUnknown,
        sources: vec![GameSource::steam(game)],
    }
}

fn launcher_draft(game: LauncherGame, shortcut: Option<GameSource>) -> Draft {
    let dir = (!game.install_dir.as_os_str().is_empty()).then(|| game.install_dir.clone());
    let mut sources = vec![GameSource::launcher(game.clone())];
    sources.extend(shortcut);
    Draft {
        id: GameId::launcher(&game),
        title: launcher_title(&game),
        names: BTreeMap::new(),
        folder: dir.clone().map(|d| (d, FolderOrigin::Launcher)),
        install_dir: dir,
        missing: UnavailableReason::FolderUnknown,
        sources,
    }
}

fn shortcut_draft(shortcut: Shortcut, vdf_path: PathBuf, target: ShortcutTarget) -> Draft {
    let folder = shortcut_folder(&shortcut, &target);
    let missing = match &target {
        ShortcutTarget::Heroic(Some(_))
        | ShortcutTarget::Lutris(Some(_))
        | ShortcutTarget::LutrisScript { .. } => UnavailableReason::LauncherGameMissing,
        _ => UnavailableReason::FolderUnknown,
    };
    let title = if shortcut.name.is_empty() {
        shortcut.app_id.to_string()
    } else {
        shortcut.name.clone()
    };
    Draft {
        id: GameId::shortcut(shortcut.app_id),
        title,
        names: BTreeMap::new(),
        install_dir: folder.as_ref().map(|(dir, _)| dir.clone()),
        folder,
        missing,
        sources: vec![GameSource::shortcut(shortcut, vdf_path, target, None)],
    }
}

/// Marks the write target: the user's choice when it names a source, else the default rule.
/// Returns the default target's id.
fn choose_write_target(
    id: &GameId,
    sources: &mut [GameSource],
    record: Option<&GameRecord>,
    warnings: &mut Vec<WarningDto>,
) -> Option<GameId> {
    if sources.is_empty() {
        return None;
    }
    let default = sources
        .iter()
        .position(|s| s.link.is_some_and(ShortcutLink::shortcut_is_default_target))
        .unwrap_or(0);
    let chosen = match record.and_then(|r| r.write_target.as_ref()) {
        Some(wanted) => match sources.iter().position(|s| &s.id == wanted) {
            Some(index) => index,
            None => {
                warnings.push(
                    WarningDto::new(WarningCode::WriteTargetMissing)
                        .game(id)
                        .detail(wanted.to_string()),
                );
                default
            }
        },
        None => default,
    };
    for (index, source) in sources.iter_mut().enumerate() {
        source.write_target = index == chosen;
    }
    Some(sources[default].id.clone())
}

/// Launch entries for executable detection from a source's executable inside `folder`.
fn launch_entries_for(source: &GameSource, folder: &Path) -> Vec<LaunchEntry> {
    let exe = match &source.detail {
        SourceDetail::Steam { game } => return game.launch_entries.clone(),
        SourceDetail::Shortcut { shortcut, .. } => {
            (!shortcut.exe.is_empty()).then(|| PathBuf::from(&shortcut.exe))
        }
        SourceDetail::Launcher { game } => game.executable.clone(),
    };
    let Some(exe) = exe else {
        return Vec::new();
    };
    let Ok(relative) = norm(&exe).strip_prefix(norm(folder)).map(Path::to_path_buf) else {
        return Vec::new();
    };
    if relative.as_os_str().is_empty() {
        return Vec::new();
    }
    vec![LaunchEntry {
        executable: relative.to_string_lossy().into_owned(),
        launch_type: None,
        oslist: None,
        beta_key: None,
    }]
}

fn stamps_for(folder: &Path, layout: &GameLayout) -> Vec<DirStamp> {
    let mut dirs: Vec<PathBuf> = vec![folder.to_path_buf()];
    dirs.extend(layout.exe_dir.clone());
    dirs.extend(
        layout
            .fsr_targets
            .iter()
            .filter_map(|t| t.parent().map(Path::to_path_buf)),
    );
    let mut seen = BTreeSet::new();
    dirs.into_iter()
        .filter(|d| seen.insert(d.clone()))
        .map(|d| DirStamp::of(&d))
        .collect()
}

/// The layout and foreign installs of a folder, from the cache when it is still valid.
fn layout_of(
    id: &GameId,
    folder: &Path,
    entries: &[LaunchEntry],
    old: &BTreeMap<GameId, LayoutCacheEntry>,
    new: &mut BTreeMap<GameId, LayoutCacheEntry>,
    stats: &mut ScanStats,
) -> (GameLayout, Vec<ForeignInstall>) {
    if let Some(entry) = old.get(id)
        && entry.version == LAYOUT_VERSION
        && entry.foreign_version == DETECTION_VERSION
        && entry.folder == folder
        && entry.stamps.iter().all(DirStamp::is_current)
        && let Some(layout) = GameLayout::from_json(&entry.layout)
        && let Ok(foreign) = serde_json::from_value::<Vec<ForeignInstall>>(entry.foreign.clone())
    {
        stats.layouts_cached += 1;
        new.insert(id.clone(), entry.clone());
        return (layout, foreign);
    }
    stats.layouts_scanned += 1;
    let layout = detect_layout(folder, entries);
    let foreign = match &layout.exe_dir {
        Some(exe_dir) => detect_foreign(exe_dir, folder),
        None => Vec::new(),
    };
    new.insert(
        id.clone(),
        LayoutCacheEntry {
            version: LAYOUT_VERSION,
            folder: folder.to_path_buf(),
            stamps: stamps_for(folder, &layout),
            layout: layout.to_json(),
            foreign: serde_json::to_value(&foreign).unwrap_or_default(),
            foreign_version: DETECTION_VERSION,
        },
    );
    (layout, foreign)
}

fn image_in(dir: &Path, stems: &[String]) -> Option<PathBuf> {
    stems.iter().find_map(|stem| {
        ["png", "jpg", "jpeg", "webp"]
            .iter()
            .map(|ext| dir.join(format!("{stem}.{ext}")))
            .find(|p| p.is_file())
    })
}

fn lutris_data_dir(home: &Path, flatpak: bool) -> PathBuf {
    if flatpak {
        home.join(".var/app/net.lutris.Lutris/data/lutris")
    } else {
        home.join(".local/share/lutris")
    }
}

fn cover_of(
    source: &GameSource,
    steam: Option<&SteamInstallation>,
    home: &Path,
) -> Option<PathBuf> {
    match &source.detail {
        SourceDetail::Steam { game } => steam?.header_image(game.app_id),
        SourceDetail::Shortcut {
            shortcut,
            shortcuts_vdf,
            ..
        } => {
            let grid = shortcuts_vdf.parent()?.join("grid");
            let id = shortcut.app_id;
            image_in(
                &grid,
                &[id.to_string(), format!("{id}_hero"), format!("{id}p")],
            )
        }
        SourceDetail::Launcher { game } => {
            let slug = game.slug.as_ref()?;
            let data = lutris_data_dir(home, game.flatpak);
            image_in(&data.join("banners"), std::slice::from_ref(slug))
                .or_else(|| image_in(&data.join("coverart"), std::slice::from_ref(slug)))
        }
    }
}

pub(crate) fn prefix_of(source: &GameSource, steam: Option<&SteamInstallation>) -> Option<PathBuf> {
    let pfx = |library: &Path, app_id: u32| {
        let dir = library
            .join("steamapps/compatdata")
            .join(app_id.to_string())
            .join("pfx");
        dir.is_dir().then_some(dir)
    };
    match &source.detail {
        SourceDetail::Steam { game } => pfx(&game.library, game.app_id),
        SourceDetail::Shortcut { shortcut, .. } => pfx(steam?.root(), shortcut.app_id),
        SourceDetail::Launcher { game } => game.prefix_dir().or_else(|| game.wine_prefix.clone()),
    }
}

fn platform_of(sources: &[GameSource], layout: Option<&GameLayout>) -> GamePlatform {
    let launcher = sources
        .iter()
        .find(|s| s.write_target)
        .and_then(GameSource::launcher_game)
        .or_else(|| sources.iter().find_map(GameSource::launcher_game));
    if let Some(game) = launcher {
        return match game.platform {
            LauncherPlatform::Windows => GamePlatform::Windows,
            LauncherPlatform::Linux => GamePlatform::Linux,
            LauncherPlatform::Other => GamePlatform::Other,
        };
    }
    match layout.map(|l| l.platform) {
        Some(LayoutPlatform::NativeLinux) => GamePlatform::Linux,
        Some(LayoutPlatform::Windows) => GamePlatform::Windows,
        None => GamePlatform::Unknown,
    }
}

fn compat_of(
    compat: &CompatDb,
    draft_title: &str,
    names: &BTreeMap<String, String>,
    app_id: Option<u32>,
) -> Option<GameCompat> {
    let app = app_id.map(|id| id.to_string());
    compat
        .lookup(app.as_deref(), draft_title)
        .or_else(|| names.values().find_map(|name| compat.lookup(None, name)))
        .cloned()
}

/// Why a remembered game cannot be found: its library folder is gone (offline), or the game
/// itself is gone (uninstalled).
fn missing_reason(id: &GameId, install_dir: Option<&Path>) -> UnavailableReason {
    let Some(dir) = install_dir else {
        return UnavailableReason::NotInstalled;
    };
    let library_present = match id.kind() {
        // <library>/steamapps/common/<game>
        Some(SourceKind::Steam) => dir
            .parent()
            .and_then(Path::parent)
            .is_some_and(|steamapps| steamapps.is_dir()),
        _ => dir.parent().is_some_and(Path::is_dir),
    };
    if library_present {
        UnavailableReason::NotInstalled
    } else {
        UnavailableReason::LibraryOffline
    }
}

fn folded(text: &str) -> String {
    text.to_lowercase()
}

/// Runs every discovery (a missing launcher is not an error), merges entries, applies the
/// user's folders and write targets from `state`, scans game folders (through the layout
/// cache in `state`), looks up compatibility data and returns the games sorted by title.
///
/// `state` is updated: the layout cache (only entries of games seen in this scan are kept),
/// [`AppState::last_scan`], and the last known title and folder of games that have records with
/// managed content (so they can be listed while their library is offline).
pub fn scan(env: &ServiceEnv, state: &mut AppState, compat: &CompatDb) -> ScanResult {
    scan_with_progress(env, state, compat, &mut |_| {})
}

/// A phase of [`scan_with_progress`], reported when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanStage {
    /// Steam's libraries and shortcuts are being read.
    Steam,
    /// Heroic's games are being discovered.
    Heroic,
    /// Lutris' games are being discovered.
    Lutris,
    /// Folders are being inspected: `done` of `total` games.
    Layouts {
        /// Games inspected so far.
        done: usize,
        /// Games to inspect.
        total: usize,
    },
    /// The scan finished (reported by [`Service::scan_with_progress`], after the MAKO sync).
    Done,
}

/// [`scan`], reporting each phase to `progress` as it starts.
pub fn scan_with_progress(
    env: &ServiceEnv,
    state: &mut AppState,
    compat: &CompatDb,
    progress: &mut dyn FnMut(ScanStage),
) -> ScanResult {
    let mut warnings = Vec::new();
    progress(ScanStage::Steam);
    let steam = env.steam();
    let steam_games = steam
        .as_ref()
        .map(SteamInstallation::scan_games)
        .unwrap_or_default();
    let shortcuts = steam
        .as_ref()
        .map(|s| read_all_shortcuts(s, &mut warnings))
        .unwrap_or_default();
    progress(ScanStage::Heroic);
    let mut discovery: Discovery = heroic::discover(&env.home);
    progress(ScanStage::Lutris);
    discovery.merge(lutris::discover(&env.home));
    warnings.extend(discovery.warnings.iter().map(launcher_warning));
    let launcher_games = discovery.games;
    let launchers = LauncherPresence {
        steam: steam.is_some(),
        heroic: !heroic::config_roots(&env.home).is_empty(),
        lutris: !lutris::locations(&env.home).is_empty(),
    };

    // Link shortcuts to launcher games; each launcher game keeps its strongest shortcut.
    let mut claimed: BTreeMap<usize, (u8, u32, usize, ShortcutLink)> = BTreeMap::new();
    let mut targets = Vec::with_capacity(shortcuts.len());
    for (index, (shortcut, _)) in shortcuts.iter().enumerate() {
        let target = classify_shortcut(shortcut);
        match link_shortcut(shortcut, &target, &launcher_games, &env.home) {
            Ok(Some((game, link))) => {
                let key = (link.rank(), shortcut.app_id);
                let better = claimed
                    .get(&game)
                    .is_none_or(|(rank, app, _, _)| key < (*rank, *app));
                if better {
                    claimed.insert(game, (key.0, key.1, index, link));
                }
            }
            Ok(None) => {}
            Err(candidates) => warnings.push(
                WarningDto::new(WarningCode::AmbiguousShortcut)
                    .game(&GameId::shortcut(shortcut.app_id))
                    .detail(
                        candidates
                            .iter()
                            .map(|&i| GameId::launcher(&launcher_games[i]).to_string())
                            .collect::<Vec<_>>()
                            .join(" "),
                    ),
            ),
        }
        targets.push(target);
    }
    let merged: BTreeMap<usize, (usize, ShortcutLink)> = claimed
        .into_iter()
        .map(|(game, (_, _, shortcut, link))| (game, (shortcut, link)))
        .collect();
    let used: BTreeSet<usize> = merged.values().map(|(s, _)| *s).collect();

    let mut drafts: Vec<Draft> = steam_games.into_iter().map(steam_draft).collect();
    for (index, game) in launcher_games.into_iter().enumerate() {
        let shortcut = merged.get(&index).map(|&(s, link)| {
            let (shortcut, path) = shortcuts[s].clone();
            GameSource::shortcut(shortcut, path, targets[s].clone(), Some(link))
        });
        drafts.push(launcher_draft(game, shortcut));
    }
    for (index, ((shortcut, path), target)) in shortcuts.into_iter().zip(targets).enumerate() {
        if used.contains(&index) {
            continue;
        }
        let draft = shortcut_draft(shortcut, path, target.clone());
        let record = state.record(&draft.id);
        let remembered =
            record.is_some_and(|r| r.manual_folder.is_some() || r.has_managed_content());
        if draft.folder.is_some() || target.stands_for_a_game() || remembered {
            drafts.push(draft);
        }
    }

    let old_cache = std::mem::take(&mut state.layout_cache);
    let mut new_cache = BTreeMap::new();
    let mut stats = ScanStats::default();
    let mut games = Vec::with_capacity(drafts.len());
    let mut seen: BTreeSet<GameId> = BTreeSet::new();
    let total = drafts.len();
    for (done, mut draft) in drafts.into_iter().enumerate() {
        progress(ScanStage::Layouts { done, total });
        seen.insert(draft.id.clone());
        seen.extend(draft.sources.iter().map(|s| s.id.clone()));
        let record = draft
            .sources
            .iter()
            .map(|s| &s.id)
            .chain(std::iter::once(&draft.id))
            .find_map(|id| state.record(id))
            .cloned();
        let default_write_target = choose_write_target(
            &draft.id,
            &mut draft.sources,
            record.as_ref(),
            &mut warnings,
        );
        if let Some(manual) = record.as_ref().and_then(|r| r.manual_folder.clone()) {
            if manual.is_dir() {
                draft.folder = Some((manual, FolderOrigin::Manual));
            } else {
                warnings.push(
                    WarningDto::new(WarningCode::ManualFolderMissing)
                        .game(&draft.id)
                        .path(&manual),
                );
            }
        }
        let (folder, folder_origin) = match draft.folder {
            Some((folder, origin)) => (Some(folder), origin),
            None => (None, FolderOrigin::Unknown),
        };
        let write_source = draft
            .sources
            .iter()
            .find(|s| s.write_target)
            .or(draft.sources.first());
        let launch_entries = match (write_source, &folder) {
            (Some(source), Some(folder)) => {
                let mut entries = launch_entries_for(source, folder);
                if entries.is_empty()
                    && let Some(primary) = draft.sources.first()
                {
                    entries = launch_entries_for(primary, folder);
                }
                entries
            }
            _ => Vec::new(),
        };
        let (layout, foreign) = match &folder {
            Some(folder) => {
                let (layout, foreign) = layout_of(
                    &draft.id,
                    folder,
                    &launch_entries,
                    &old_cache,
                    &mut new_cache,
                    &mut stats,
                );
                (Some(layout), foreign)
            }
            None => (None, Vec::new()),
        };
        let platform = platform_of(&draft.sources, layout.as_ref());
        let wine_prefix = write_source
            .and_then(|s| prefix_of(s, steam.as_ref()))
            .or_else(|| {
                draft
                    .sources
                    .iter()
                    .find_map(|s| prefix_of(s, steam.as_ref()))
            });
        let cover = draft
            .sources
            .iter()
            .find_map(|s| cover_of(s, steam.as_ref(), &env.home));
        let app_id = draft
            .sources
            .iter()
            .find(|s| s.kind == SourceKind::Steam)
            .and_then(GameSource::app_id);
        let compat = compat_of(compat, &draft.title, &draft.names, app_id);
        let availability = if folder.is_some() {
            Availability::Available
        } else {
            Availability::Unavailable(draft.missing)
        };
        let game = Game {
            id: draft.id,
            title: draft.title,
            names: draft.names,
            sources: draft.sources,
            default_write_target,
            install_dir: draft.install_dir,
            folder,
            folder_origin,
            layout,
            foreign,
            platform,
            wine_prefix,
            cover,
            compat,
            launch_entries,
            availability,
        };
        if state
            .record_for(&game)
            .is_some_and(GameRecord::has_managed_content)
        {
            let record = state.record_for_mut(&game);
            record.title = Some(game.title.clone());
            if game.install_dir.is_some() {
                record.install_dir = game.install_dir.clone();
            }
        }
        games.push(game);
    }

    // Games only remembered in the state: keep them listed while something may need undoing.
    for (id, record) in &state.games {
        if seen.contains(id) || !record.has_managed_content() {
            continue;
        }
        games.push(Game {
            id: id.clone(),
            title: record.title.clone().unwrap_or_else(|| id.to_string()),
            names: BTreeMap::new(),
            sources: Vec::new(),
            default_write_target: None,
            install_dir: record.install_dir.clone(),
            folder: None,
            folder_origin: FolderOrigin::Unknown,
            layout: None,
            foreign: Vec::new(),
            platform: GamePlatform::Unknown,
            wine_prefix: None,
            cover: None,
            compat: None,
            launch_entries: Vec::new(),
            availability: Availability::Unavailable(missing_reason(
                id,
                record.install_dir.as_deref(),
            )),
        });
    }

    games.sort_by(|a, b| {
        folded(&a.title)
            .cmp(&folded(&b.title))
            .then_with(|| a.id.cmp(&b.id))
    });
    state.layout_cache = new_cache;
    let scanned_at = unix_now();
    state.last_scan = Some(scanned_at);
    ScanResult {
        games,
        warnings,
        scanned_at,
        launchers,
        stats,
    }
}

// ---------------------------------------------------------------------------------------------
// Current launch settings
// ---------------------------------------------------------------------------------------------

/// The launch settings currently in effect for one source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchSnapshot {
    /// Steam-style launch options (Steam games and shortcuts); `None` for launcher configs.
    pub options: Option<String>,
    /// The launcher's per-game environment (Heroic, Lutris).
    pub env: BTreeMap<String, String>,
    /// The MAKO wrapper (`mako-launch`) is present.
    pub mako_wrapper: bool,
}

impl LaunchSnapshot {
    /// True when `WINEDLLOVERRIDES` loads `dll_name` native-first.
    pub fn has_dll_override(&self, dll_name: &str) -> bool {
        if let Some(options) = &self.options {
            return dlloverride::has_override(options, dll_name);
        }
        self.env
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("WINEDLLOVERRIDES"))
            .is_some_and(|(_, value)| {
                dlloverride::has_override(
                    &format!("WINEDLLOVERRIDES=\"{value}\" %command%"),
                    dll_name,
                )
            })
    }
}

/// Reads the current launch settings of sources, parsing each Steam file once.
#[derive(Debug, Clone, Default)]
pub struct LaunchReader {
    steam: BTreeMap<u32, String>,
    shortcuts: BTreeMap<(PathBuf, u32), String>,
}

impl LaunchReader {
    /// Reads `localconfig.vdf` and the `shortcuts.vdf` files the games' sources come from.
    pub fn new(env: &ServiceEnv, games: &[Game]) -> Self {
        let has_steam = games
            .iter()
            .flat_map(|g| &g.sources)
            .any(|s| s.kind == SourceKind::Steam);
        let steam = if has_steam {
            env.steam()
                .map(|s| read_steam_launch_options(&s))
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        let files: BTreeSet<PathBuf> = games
            .iter()
            .flat_map(|g| &g.sources)
            .filter_map(|s| match &s.detail {
                SourceDetail::Shortcut { shortcuts_vdf, .. } => Some(shortcuts_vdf.clone()),
                _ => None,
            })
            .collect();
        let mut shortcuts = BTreeMap::new();
        for file in files {
            for shortcut in read_shortcuts(&file).unwrap_or_default() {
                shortcuts
                    .entry((file.clone(), shortcut.app_id))
                    .or_insert(shortcut.launch_options);
            }
        }
        Self { steam, shortcuts }
    }

    /// The current launch settings of a source.
    pub fn snapshot(&self, source: &GameSource) -> LaunchSnapshot {
        match &source.detail {
            SourceDetail::Steam { game } => {
                let options = self.steam.get(&game.app_id).cloned().unwrap_or_default();
                LaunchSnapshot {
                    mako_wrapper: fgsa_mako::launch::has_mako(&options),
                    options: Some(options),
                    env: BTreeMap::new(),
                }
            }
            SourceDetail::Shortcut {
                shortcut,
                shortcuts_vdf,
                ..
            } => {
                let options = self
                    .shortcuts
                    .get(&(shortcuts_vdf.clone(), shortcut.app_id))
                    .cloned()
                    .unwrap_or_else(|| shortcut.launch_options.clone());
                LaunchSnapshot {
                    mako_wrapper: fgsa_mako::launch::has_mako(&options),
                    options: Some(options),
                    env: BTreeMap::new(),
                }
            }
            SourceDetail::Launcher { game } => match game.launcher {
                LauncherKind::Heroic => {
                    let settings = heroic_write::read_settings(game);
                    LaunchSnapshot {
                        options: None,
                        mako_wrapper: settings
                            .wrappers
                            .iter()
                            .any(|w| base_name(&w.exe).eq_ignore_ascii_case(MAKO_LAUNCH_NAME)),
                        env: settings.env,
                    }
                }
                LauncherKind::Lutris => {
                    let settings = lutris_write::read_settings(game);
                    LaunchSnapshot {
                        options: None,
                        mako_wrapper: lutris_write::has_wrapper(game, MAKO_LAUNCH_NAME),
                        env: settings.env,
                    }
                }
            },
        }
    }
}

/// File name of MAKO's launch wrapper.
pub const MAKO_LAUNCH_NAME: &str = "mako-launch";

/// The 64-bit `SteamGameId` Steam exports to a running shortcut.
pub fn shortcut_steam_game_id(app_id: u32) -> String {
    shortcut_game_id(app_id).to_string()
}

// ---------------------------------------------------------------------------------------------
// Search, filter and sort (pure functions over the UI list)
// ---------------------------------------------------------------------------------------------

/// True when the game has frame generation or an upscaler set up (by this tool or another).
pub fn is_configured(game: &GameDto) -> bool {
    matches!(
        game.frame_generation,
        FgSlot::Mako { .. } | FgSlot::WrapperWithoutProfile
    ) || matches!(
        game.upscaling,
        UpscaleSlot::OptiScaler { .. } | UpscaleSlot::HelixSr { .. } | UpscaleSlot::Foreign { .. }
    )
}

/// True when the card asks for action: repair, another tool's install, or an update.
pub fn needs_attention(game: &GameDto) -> bool {
    matches!(
        game.status,
        CardStatus::NeedsRepair
            | CardStatus::ForeignInstall { .. }
            | CardStatus::UpdateAvailable { .. }
    )
}

/// True when the query (case-folded) is empty or found in any title, localized name, the id or
/// a source id (so a Steam app id, a Heroic app name or a Lutris id finds the game).
pub fn matches_query(game: &GameDto, query: &str) -> bool {
    let query = folded(query.trim());
    if query.is_empty() {
        return true;
    }
    folded(&game.title).contains(&query)
        || folded(&game.display_title).contains(&query)
        || game.names.values().any(|n| folded(n).contains(&query))
        || folded(game.id.as_str()).contains(&query)
        || game
            .badges
            .iter()
            .any(|b| folded(b.source.as_str()).contains(&query))
}

/// True when the game passes the status filter.
pub fn matches_status(game: &GameDto, filter: StatusFilter) -> bool {
    match filter {
        StatusFilter::All => true,
        StatusFilter::Configured => is_configured(game),
        StatusFilter::NotConfigured => {
            !is_configured(game) && !matches!(game.status, CardStatus::Unavailable { .. })
        }
        StatusFilter::NeedsAttention => needs_attention(game),
        StatusFilter::Running => game.running,
    }
}

/// True when one of the game's sources belongs to one of `launchers` (empty: every launcher).
/// A merged game counts under each of its launchers; shortcuts count as Steam.
pub fn matches_launchers(game: &GameDto, launchers: &[LauncherGroup]) -> bool {
    launchers.is_empty()
        || game
            .badges
            .iter()
            .any(|b| launchers.contains(&b.kind.group()))
}

/// True when the game passes every part of the filter.
pub fn matches_filter(game: &GameDto, filter: &GameFilter) -> bool {
    matches_status(game, filter.status)
        && matches_launchers(game, &filter.launchers)
        && matches_query(game, &filter.query)
}

/// Group of the default order: needs attention, running, configured, can be upscaled, the rest.
pub fn sort_group(game: &GameDto) -> u8 {
    if needs_attention(game) {
        0
    } else if game.running {
        1
    } else if is_configured(game) {
        2
    } else if game.can_upscale {
        3
    } else {
        4
    }
}

/// Sorts in the default order: [`sort_group`], then the display title compared with Unicode
/// lower-casing (locale-insensitive), then the id.
pub fn sort_default(games: &mut [GameDto]) {
    games.sort_by(|a, b| {
        sort_group(a)
            .cmp(&sort_group(b))
            .then_with(|| folded(&a.display_title).cmp(&folded(&b.display_title)))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Sorts by display title only.
pub fn sort_by_title(games: &mut [GameDto]) {
    games.sort_by(|a, b| {
        folded(&a.display_title)
            .cmp(&folded(&b.display_title))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// The games passing `filter`, in the default order.
pub fn filter_games(games: &[GameDto], filter: &GameFilter) -> Vec<GameDto> {
    let mut list: Vec<GameDto> = games
        .iter()
        .filter(|g| matches_filter(g, filter))
        .cloned()
        .collect();
    sort_default(&mut list);
    list
}

/// Counts for the filter chips (each status and launcher counted over the whole list).
pub fn filter_counts(games: &[GameDto]) -> FilterCounts {
    let count = |f: &dyn Fn(&GameDto) -> bool| {
        u32::try_from(games.iter().filter(|g| f(g)).count()).unwrap_or(u32::MAX)
    };
    FilterCounts {
        all: count(&|_| true),
        configured: count(&|g| matches_status(g, StatusFilter::Configured)),
        not_configured: count(&|g| matches_status(g, StatusFilter::NotConfigured)),
        needs_attention: count(&|g| matches_status(g, StatusFilter::NeedsAttention)),
        running: count(&|g| g.running),
        steam: count(&|g| matches_launchers(g, &[LauncherGroup::Steam])),
        heroic: count(&|g| matches_launchers(g, &[LauncherGroup::Heroic])),
        lutris: count(&|g| matches_launchers(g, &[LauncherGroup::Lutris])),
    }
}
