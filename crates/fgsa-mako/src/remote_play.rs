//! MAKO's native Steam Remote Play override and the frame-recording toggle
//! (`docs/upstream/mako.md` sections 9.1 and 9.2).
//!
//! # Remote Play override
//!
//! MAKO replaces Steam's native `streaming_client` with a generated Python
//! wrapper that starts the original client through `mako-launch`. MAKO ships
//! the wrapper source in the Renderer payload
//! (`share/mako-render/mako_remote_play/remote_play_launch.py`) and its own
//! `mako-remote-play` CLI performs the installation. This module does exactly
//! what that CLI does, with the same files and the same hashes, so MAKO's CLI
//! (`status`, `remove`, `restore-before-uninstall`) keeps working on what this
//! module wrote, and the other way round. The difference is that every write
//! goes through [`fgsa_core::fsx`] and is listed in the [`RemotePlayRecord`],
//! so [`disable`] undoes only what [`enable`] did.
//!
//! [`enable`] performs, in this order (nothing is written before the checks
//! pass; a failure rolls back what was written):
//!
//! 1. the checks: x86-64 host, a native (not Flatpak) Steam client, the
//!    Renderer installed natively and not managed by a Decky plugin, the
//!    launcher, the SDR helper library and the wrapper template of the
//!    install, a usable `conf.toml`, no stream running, no leftover override
//!    files, a working system `python3` (run through the injected [`Runner`]);
//! 2. the lock `~/.config/mako-render/native-remote-play.lock`;
//! 3. a verified copy of the client as `streaming_client.mako-original` and
//!    its SHA-256 in `streaming_client.mako-original.sha256`;
//! 4. the selected profile's vkBasalt configuration as
//!    `<config dir>/vkbasalt/current-profile.conf`;
//! 5. the state file `~/.config/mako-render/native-remote-play.json`;
//! 6. the wrapper itself, written over `streaming_client` with
//!    [`fgsa_core::fsx::atomic_write`] (the backup of that file is the
//!    `.mako-original` copy of step 3; the other files that already exist keep
//!    the usual `.fgsa.bak` copy and are listed in
//!    [`RemotePlayRecord::replaced_files`]).
//!
//! The wrapper is the installed template with its four path placeholders
//! filled in. It is not compiled here (MAKO's CLI does that with the system
//! interpreter); the interpreter check only runs the import probe MAKO uses.
//!
//! # Frame recording
//!
//! Recording is opt-in per launch: `MAKO_RECORD_FRAMES=1` (burst) or `=ring`
//! in a game's launch options, in front of the `mako-launch` wrapper
//! ([`recording_mode`], [`set_recording`], pure functions over the launch
//! option string). A game started that way is "armed" and a recording is
//! requested by creating `captures/request` ([`request_recording`]).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fgsa_core::fsx::{self, FsError};
use fgsa_core::hostenv::HostError;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use toml_edit::{DocumentMut, Item, Table, TableLike};

use crate::config::{CONF_FILE, DEFAULT_PROFILE_NAME};
use crate::install::{self, CommandSpec, DeckyPlugin, HostArch, MakoEnv, MakoInstall, Runner};

/// Marker the wrapper carries within its first 256 bytes.
pub const MARKER: &[u8] = b"# MAKO_NATIVE_REMOTE_PLAY_OVERRIDE_V3";
/// The SDR helper library, relative to the install prefix.
pub const SDR_HELPER_RELATIVE_PATH: &str =
    "share/mako-render/mako_remote_play/libmako-remote-play-sdr.so";
/// The wrapper template shipped in the payload, relative to the install prefix.
pub const TEMPLATE_RELATIVE_PATH: &str = "share/mako-render/mako_remote_play/remote_play_launch.py";
/// Launch option that arms frame recording in burst mode.
pub const RECORD_LAUNCH_OPTION: &str = "MAKO_RECORD_FRAMES=1";

const SDR_HELPER_MARKER: &[u8] = b"MAKO_REMOTE_PLAY_SDR_HELPER_V1";
const MAX_SDR_HELPER_BYTES: u64 = 1024 * 1024;
const MAX_RECORD_BYTES: usize = 4096;
const STATE_VERSION: i64 = 3;
const PYTHON: &str = "/usr/bin/python3";
const PYTHON_PROBE: &str = "import fcntl, hashlib, tomllib; assert hasattr(hashlib, 'file_digest')";
const PYTHON_TIMEOUT: Duration = Duration::from_secs(5);
const FLATPAK_STEAM_DATA: &str = ".var/app/com.valvesoftware.Steam";
const EXPERIMENT_MANIFEST: &str =
    ".local/share/vulkan/implicit_layer.d/VkLayer_MAKO_native_remote_play.json";
const NO_EFFECTS: &str = "effects = none\n";

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// Why Remote Play setup cannot work on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnsupportedReason {
    /// The host is not x86-64 (including Armada devices); upstream passes
    /// commands through untouched there.
    HostArchitecture,
    /// Only Flatpak Steam is present; MAKO supports the native client only.
    FlatpakSteam,
    /// The Renderer comes from the system package, which this tool does not
    /// manage and whose helper layout was not verified.
    SystemPackage,
    /// `/usr/bin/python3` (3.11 or newer with `tomllib`) is missing; the
    /// wrapper and MAKO's tooling need it.
    PythonUnavailable,
}

/// What is wrong with `conf.toml` (it must name a profile to stream with).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConfigProblem {
    /// The file does not exist or is not a regular file.
    Missing,
    /// The file could not be read as UTF-8 text.
    Unreadable,
    /// The file is not valid TOML.
    NotToml,
    /// `version` is not the integer 2.
    UnsupportedVersion,
    /// There is no profile, or a profile has no name.
    NoProfile,
    /// A layer-discovery setting is not a boolean, or a power table is not a table.
    InvalidSetting,
    /// `profile-wrapper-settings.json` or `profile-metadata.json` is invalid.
    InvalidSidecar,
    /// The selected profile's vkBasalt file is not a regular UTF-8 file.
    UnreadableShaderConfig,
}

/// Errors of [`enable`] and [`disable`].
#[derive(Debug, thiserror::Error)]
pub enum RemotePlayError {
    /// No native MAKO Renderer install was found.
    #[error("MAKO Renderer is not installed")]
    NotInstalled,
    /// A Decky plugin manages the Renderer and therefore Remote Play.
    #[error("MAKO is managed by a Decky plugin: {plugin:?}")]
    ManagedByDecky {
        /// The plugin that owns Remote Play setup.
        plugin: DeckyPlugin,
    },
    /// Not possible on this system.
    #[error("Remote Play setup is unsupported here: {reason:?}")]
    Unsupported {
        /// Why.
        reason: UnsupportedReason,
    },
    /// `mako-launch` is missing or not executable.
    #[error("mako-launch unavailable: {0}")]
    LauncherUnavailable(PathBuf),
    /// The SDR helper library is missing, stale or of the wrong architecture.
    #[error("Remote Play SDR helper invalid: {0}")]
    SdrHelperInvalid(PathBuf),
    /// The wrapper template of the install is missing or has no placeholders.
    #[error("Remote Play wrapper template unusable: {0}")]
    TemplateUnavailable(PathBuf),
    /// `conf.toml` cannot be used.
    #[error("configuration unusable: {0:?}")]
    Configuration(ConfigProblem),
    /// The override is already installed; nothing was changed.
    #[error("Remote Play override is already installed")]
    AlreadyEnabled,
    /// Override files from an earlier install exist.
    #[error("existing Remote Play override files: {0:?}")]
    ExistingFiles(Vec<PathBuf>),
    /// MAKO's experimental Remote Play Vulkan manifest exists.
    #[error("experimental Remote Play manifest exists: {0}")]
    ExperimentalManifest(PathBuf),
    /// A stream is running.
    #[error("native Remote Play is running (pids {pids:?})")]
    StreamRunning {
        /// Process ids of the running client.
        pids: Vec<u32>,
    },
    /// Another launch or override change holds the lock.
    #[error("another Remote Play launch or change is in progress")]
    Busy,
    /// The lock file is not a private regular file.
    #[error("Remote Play lock file is not a regular file: {0}")]
    LockInvalid(PathBuf),
    /// Steam's client is not a native x86-64 executable.
    #[error("native x86-64 streaming client unavailable: {0}")]
    ClientUnavailable(PathBuf),
    /// The client is owned by someone else or is setuid/setgid.
    #[error("streaming client has unexpected ownership or privileges: {0}")]
    ClientOwnership(PathBuf),
    /// The client changed while this module worked (Steam updated, or the
    /// wrapper was replaced).
    #[error("streaming client changed: {0}")]
    ClientChanged(PathBuf),
    /// The backup of the original client is missing, altered or unverifiable.
    #[error("original client backup invalid: {0}")]
    BackupInvalid(PathBuf),
    /// The record names a path this module never writes.
    #[error("record names an unexpected path: {0}")]
    RecordInvalid(PathBuf),
    /// A file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// An I/O operation failed.
    #[error("i/o error on {path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// The error.
        source: io::Error,
    },
    /// The interpreter probe could not be run.
    #[error(transparent)]
    Runner(#[from] HostError),
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> RemotePlayError + '_ {
    move |source| RemotePlayError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// What the override looks like on disk, as the reference determines it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RemotePlayStatus {
    /// `streaming_client` is MAKO's wrapper (the marker is in its first 256 bytes).
    pub installed: bool,
    /// The wrapper is installed or the state file exists.
    pub managed: bool,
    /// The wrapper is installed or the client is a native x86-64 executable.
    pub available: bool,
    /// Processes running the client or its backup (only looked for when managed).
    pub running: Vec<u32>,
    /// The profile streams use: the saved selection, or the profile a running
    /// stream was launched with.
    pub profile_name: Option<String>,
    /// The wrapper is gone but a backup or checksum file remains (Steam
    /// replaced the client, or an earlier override left files behind).
    pub conflict: bool,
    /// Launcher recorded in the state file.
    pub launcher: Option<PathBuf>,
    /// Configuration recorded in the state file.
    pub configuration: Option<PathBuf>,
    /// Set when the override cannot work on this machine.
    pub unsupported: Option<UnsupportedReason>,
}

impl RemotePlayStatus {
    /// True when the override is installed and a stream it started reports
    /// active frame generation (`active_pids` come from the runtime state).
    pub fn frame_generation_active(&self, active_pids: &[u32]) -> bool {
        self.installed && self.running.iter().any(|pid| active_pids.contains(pid))
    }
}

/// A pre-existing file `enable` overwrote, with the `fsx` backup it kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplacedFile {
    /// The file.
    pub path: PathBuf,
    /// Its `.fgsa.bak` copy.
    pub backup: PathBuf,
    /// SHA-256 of the content before the change.
    pub sha256_before: String,
}

/// Everything [`enable`] changed, so that [`disable`] reverses only that.
/// Serialisable: callers store it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePlayRecord {
    /// Steam's `streaming_client`.
    pub client: PathBuf,
    /// SHA-256 of the original client.
    pub original_sha256: String,
    /// SHA-256 of the wrapper written over it.
    pub wrapper_sha256: String,
    /// The `mako-launch` the wrapper starts.
    pub launcher: PathBuf,
    /// The `conf.toml` the wrapper reads.
    pub configuration: PathBuf,
    /// Files that did not exist before (original backup, checksum, state,
    /// profile cache, lock).
    pub created_files: Vec<PathBuf>,
    /// Directories that did not exist before, outermost first.
    pub created_dirs: Vec<PathBuf>,
    /// Existing files that were overwritten (apart from the client, which the
    /// original backup restores).
    pub replaced_files: Vec<ReplacedFile>,
}

/// What [`disable`] found and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisableOutcome {
    /// The original client was put back.
    Restored,
    /// Steam had already replaced the wrapper with a new client; the stale
    /// backup was removed and the new client left alone.
    SteamReplacedClient,
    /// Nothing of the override was left.
    NothingToRemove,
}

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

struct Paths {
    client: PathBuf,
    backup: PathBuf,
    checksum: PathBuf,
    state: PathBuf,
    lock: PathBuf,
    conf: PathBuf,
    profile_cache: PathBuf,
    launcher: PathBuf,
    sdr_helper: PathBuf,
    template: PathBuf,
    experiment: PathBuf,
    flatpak_data: PathBuf,
    proc_root: PathBuf,
}

impl Paths {
    fn new(env: &MakoEnv) -> Self {
        let prefix = env.prefix();
        let client = env
            .home
            .join(".local/share/Steam/ubuntu12_64/streaming_client");
        // MAKO's CLI keeps its state below `~/.config`, whatever XDG says.
        let state_dir = env.home.join(".config/mako-render");
        let conf = env.config_dir().join(CONF_FILE);
        let conf_dir = conf.parent().map(Path::to_path_buf).unwrap_or_default();
        Self {
            backup: sibling(&client, ".mako-original"),
            checksum: sibling(&client, ".mako-original.sha256"),
            state: state_dir.join("native-remote-play.json"),
            lock: state_dir.join("native-remote-play.lock"),
            profile_cache: conf_dir.join("vkbasalt/current-profile.conf"),
            launcher: prefix.join(crate::inventory::LAUNCHER),
            sdr_helper: prefix.join(SDR_HELPER_RELATIVE_PATH),
            template: prefix.join(TEMPLATE_RELATIVE_PATH),
            experiment: env.home.join(EXPERIMENT_MANIFEST),
            flatpak_data: env.home.join(FLATPAK_STEAM_DATA),
            proc_root: env.root.join("proc"),
            client,
            conf,
        }
    }
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

// ---------------------------------------------------------------------------
// File inspection helpers
// ---------------------------------------------------------------------------

fn is_regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

fn is_executable_regular(path: &Path) -> bool {
    is_regular(path) && fs::metadata(path).is_ok_and(|m| m.mode() & 0o111 != 0)
}

fn read_prefix(path: &Path, count: usize) -> Option<Vec<u8>> {
    if !is_regular(path) {
        return None;
    }
    let mut buf = Vec::new();
    File::open(path)
        .ok()?
        .take(count as u64)
        .read_to_end(&mut buf)
        .ok()?;
    Some(buf)
}

/// Native x86-64 ELF executable, not a symlink.
fn is_native_client(path: &Path) -> bool {
    if !is_executable_regular(path) {
        return false;
    }
    read_prefix(path, 20)
        .is_some_and(|h| h.len() >= 20 && h[..6] == *b"\x7fELF\x02\x01" && h[18..20] == *b"\x3e\0")
}

fn has_marker(path: &Path) -> bool {
    read_prefix(path, 256).is_some_and(|head| contains(&head, MARKER))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn is_hex64(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn read_record_text(path: &Path) -> Option<String> {
    if !is_regular(path) {
        return None;
    }
    let mut buf = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_RECORD_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > MAX_RECORD_BYTES {
        return None;
    }
    String::from_utf8(buf).ok()
}

/// Rejects a missing, redirected, stale or wrong-architecture SDR helper.
fn check_sdr_helper(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if !path.is_absolute() || text.chars().any(|c| c.is_whitespace() || c == ':') {
        return false;
    }
    if !is_regular(path) || fs::metadata(path).is_ok_and(|m| m.len() > MAX_SDR_HELPER_BYTES) {
        return false;
    }
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    bytes.len() >= 20
        && bytes[..6] == *b"\x7fELF\x02\x01"
        && bytes[16..20] == *b"\x03\0\x3e\0"
        && contains(&bytes, SDR_HELPER_MARKER)
}

/// Absolute, symlink-free spelling of `path` even when it does not exist yet.
fn resolve(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => parent
            .canonicalize()
            .map(|p| p.join(name))
            .unwrap_or_else(|_| path.to_path_buf()),
        _ => path.to_path_buf(),
    }
}

// ---------------------------------------------------------------------------
// conf.toml: selected profile and process-start settings
// ---------------------------------------------------------------------------

struct SelectedProfile {
    name: String,
    table: Table,
}

fn read_text_file(path: &Path) -> Result<String, ConfigProblem> {
    if !is_regular(path) {
        return Err(ConfigProblem::Missing);
    }
    let bytes = fs::read(path).map_err(|_| ConfigProblem::Unreadable)?;
    String::from_utf8(bytes).map_err(|_| ConfigProblem::Unreadable)
}

/// The profile MAKO's editor selected: `current_profile`, else a legacy
/// `# decky-current-profile = "name"` comment, else `mako`, else the first.
fn selected_profile(conf: &Path) -> Result<SelectedProfile, ConfigProblem> {
    let content = read_text_file(conf)?;
    let doc: DocumentMut = content.parse().map_err(|_| ConfigProblem::NotToml)?;
    if doc.get("version").and_then(Item::as_integer) != Some(2) {
        return Err(ConfigProblem::UnsupportedVersion);
    }
    let profiles: Vec<&Table> = match doc.get("profile") {
        None => Vec::new(),
        Some(item) => item
            .as_array_of_tables()
            .ok_or(ConfigProblem::NoProfile)?
            .iter()
            .collect(),
    };
    let names: Vec<&str> = profiles
        .iter()
        .filter_map(|t| {
            t.get("name")
                .and_then(Item::as_str)
                .filter(|n| !n.is_empty())
        })
        .collect();
    if profiles.is_empty() || names.len() != profiles.len() {
        return Err(ConfigProblem::NoProfile);
    }
    let known = |name: &str| names.contains(&name);
    let mut wanted = doc
        .get("current_profile")
        .and_then(Item::as_str)
        .filter(|n| known(n))
        .map(str::to_string);
    if wanted.is_none() {
        let legacy = Regex::new(r#"^\s*#\s*decky-current-profile\s*=\s*"([^"]+)"\s*$"#)
            .map_err(|_| ConfigProblem::Unreadable)?;
        wanted = content
            .lines()
            .filter_map(|line| legacy.captures(line).map(|c| c[1].to_string()))
            .find(|n| known(n));
    }
    let name = wanted
        .or_else(|| known(DEFAULT_PROFILE_NAME).then(|| DEFAULT_PROFILE_NAME.to_string()))
        .unwrap_or_else(|| names[0].to_string());
    let table = profiles
        .iter()
        .zip(&names)
        .find(|(_, n)| **n == name)
        .map(|(t, _)| (*t).clone())
        .ok_or(ConfigProblem::NoProfile)?;
    Ok(SelectedProfile { name, table })
}

/// The name of the profile Remote Play streams use, from `conf.toml`.
pub fn selected_profile_name(conf: &Path) -> Result<String, ConfigProblem> {
    selected_profile(conf).map(|p| p.name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExternalLayer {
    None,
    VkBasalt,
    MangoHud,
}

/// The process-start inputs the wrapper hands to the launcher.
struct LaunchSettings {
    vkbasalt_config: Option<PathBuf>,
}

fn read_json_object(path: &Path) -> Result<Option<serde_json::Map<String, Value>>, ConfigProblem> {
    if fs::symlink_metadata(path).is_err() {
        return Ok(None);
    }
    if !is_regular(path) {
        return Err(ConfigProblem::InvalidSidecar);
    }
    let bytes = fs::read(path).map_err(|_| ConfigProblem::InvalidSidecar)?;
    match serde_json::from_slice(&bytes) {
        Ok(Value::Object(map)) if map.get("version").and_then(Value::as_i64) == Some(1) => {
            match map.get("profiles") {
                Some(Value::Object(_)) => Ok(Some(map)),
                _ => Err(ConfigProblem::InvalidSidecar),
            }
        }
        _ => Err(ConfigProblem::InvalidSidecar),
    }
}

/// Validates the layer-discovery settings and finds the vkBasalt file, like
/// the reference's `launch_settings` (the booleans only need to be valid).
fn launch_settings(
    profile: &SelectedProfile,
    conf_dir: &Path,
    default_shader: &Path,
) -> Result<LaunchSettings, ConfigProblem> {
    let mut modes: Vec<&dyn TableLike> = vec![&profile.table];
    for mode in ["handheld", "docked"] {
        if let Some(item) = profile.table.get(mode) {
            modes.push(item.as_table_like().ok_or(ConfigProblem::InvalidSetting)?);
        }
    }
    for field in ["frame_generation_provisioned", "scaling_enabled"] {
        for mode in &modes {
            let item = mode.get(field).or_else(|| profile.table.get(field));
            if item.is_some_and(|i| i.as_bool().is_none()) {
                return Err(ConfigProblem::InvalidSetting);
            }
        }
    }
    let wrapper = read_json_object(&conf_dir.join("profile-wrapper-settings.json"))?;
    let entry = wrapper
        .as_ref()
        .and_then(|m| m.get("profiles"))
        .and_then(|p| p.get(&profile.name));
    let settings = match entry {
        None => None,
        Some(Value::Object(map)) => Some(map),
        Some(_) => return Err(ConfigProblem::InvalidSidecar),
    };
    let external = match settings.and_then(|m| m.get("external_vulkan_layer")) {
        None => ExternalLayer::None,
        Some(Value::String(s)) if s.is_empty() => ExternalLayer::None,
        Some(Value::String(s)) if s == "vkbasalt" => ExternalLayer::VkBasalt,
        Some(Value::String(s)) if s == "mangohud" => ExternalLayer::MangoHud,
        Some(_) => return Err(ConfigProblem::InvalidSidecar),
    };
    if settings
        .and_then(|m| m.get("gamescope_wsi_compatibility"))
        .is_some_and(|v| !v.is_boolean())
    {
        return Err(ConfigProblem::InvalidSidecar);
    }
    let mut shader_name = format!(
        "profile-{}.conf",
        &sha256_hex(profile.name.as_bytes())[..12]
    );
    if let Some(metadata) = read_json_object(&conf_dir.join("profile-metadata.json"))? {
        match metadata.get("profiles").and_then(|p| p.get(&profile.name)) {
            None => {}
            Some(Value::Object(entry)) => {
                if let Some(Value::String(id)) = entry.get("steam_app_id")
                    && !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_digit())
                {
                    shader_name = format!("steam-{id}.conf");
                }
            }
            Some(_) => return Err(ConfigProblem::InvalidSidecar),
        }
    }
    let shader = if profile.name == DEFAULT_PROFILE_NAME {
        default_shader.to_path_buf()
    } else {
        conf_dir.join("vkbasalt").join(shader_name)
    };
    Ok(LaunchSettings {
        vkbasalt_config: (external == ExternalLayer::VkBasalt).then_some(shader),
    })
}

/// Content of `current-profile.conf`: the profile's vkBasalt file, or
/// `effects = none`.
fn profile_cache_content(settings: &LaunchSettings) -> Result<String, ConfigProblem> {
    let Some(source) = &settings.vkbasalt_config else {
        return Ok(NO_EFFECTS.to_string());
    };
    if fs::symlink_metadata(source).is_err() {
        return Ok(NO_EFFECTS.to_string());
    }
    if !is_regular(source) {
        return Err(ConfigProblem::UnreadableShaderConfig);
    }
    let bytes = fs::read(source).map_err(|_| ConfigProblem::UnreadableShaderConfig)?;
    String::from_utf8(bytes).map_err(|_| ConfigProblem::UnreadableShaderConfig)
}

// ---------------------------------------------------------------------------
// State file
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct StateOut<'a> {
    version: i64,
    enabled: bool,
    wrapper_sha256: &'a str,
    launcher_path: &'a str,
    configuration_path: &'a str,
}

struct OverrideState {
    launcher: PathBuf,
    configuration: PathBuf,
}

/// Reads and validates `native-remote-play.json` (version 3, enabled, a
/// 64-hex wrapper hash, absolute launcher and configuration paths).
fn read_state(path: &Path) -> Option<OverrideState> {
    let Value::Object(map) = serde_json::from_str(&read_record_text(path)?).ok()? else {
        return None;
    };
    if map.get("version")?.as_i64()? != STATE_VERSION || !map.get("enabled")?.as_bool()? {
        return None;
    }
    if !is_hex64(map.get("wrapper_sha256")?.as_str()?) {
        return None;
    }
    let launcher = PathBuf::from(map.get("launcher_path")?.as_str()?);
    let name = launcher.file_name()?.to_str()?;
    if !launcher.is_absolute() || !matches!(name, "mako-run" | "mako-launch") {
        return None;
    }
    let configuration = PathBuf::from(map.get("configuration_path")?.as_str()?);
    configuration.is_absolute().then_some(OverrideState {
        launcher,
        configuration,
    })
}

// ---------------------------------------------------------------------------
// Running streams
// ---------------------------------------------------------------------------

fn running_pids(proc_root: &Path, client: &Path, backup: &Path) -> Vec<u32> {
    let wanted = [resolve(client), resolve(backup)];
    let Ok(entries) = fs::read_dir(proc_root) else {
        return Vec::new();
    };
    let mut pids = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let dir = entry.path();
        let Ok(exe) = fs::read_link(dir.join("exe")) else {
            continue;
        };
        let exe_text = exe.to_string_lossy();
        let exe = PathBuf::from(exe_text.strip_suffix(" (deleted)").unwrap_or(&exe_text));
        let is_python = exe
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("python"));
        let script = if is_python {
            fs::read(dir.join("cmdline")).ok().and_then(|raw| {
                let argument = raw.split(|b| *b == 0).nth(1)?.to_vec();
                if argument.is_empty() || argument.starts_with(b"-") {
                    return None;
                }
                let script = PathBuf::from(String::from_utf8_lossy(&argument).into_owned());
                if script.is_absolute() {
                    Some(script)
                } else {
                    Some(fs::read_link(dir.join("cwd")).ok()?.join(script))
                }
            })
        } else {
            None
        };
        if wanted.contains(&exe) || script.is_some_and(|s| wanted.contains(&resolve(&s))) {
            pids.push(pid);
        }
    }
    pids.sort_unstable();
    pids
}

/// `MAKO_PROFILE` of a running stream and whether it follows the editor's selection.
fn launched_profile(proc_root: &Path, pid: u32, backup: &Path) -> Option<(String, bool)> {
    let dir = proc_root.join(pid.to_string());
    let exe = fs::read_link(dir.join("exe")).ok()?;
    let exe_text = exe.to_string_lossy();
    let exe = PathBuf::from(exe_text.strip_suffix(" (deleted)").unwrap_or(&exe_text));
    if exe != resolve(backup) {
        return None;
    }
    let environ = fs::read(dir.join("environ")).ok()?;
    let mut launched = String::new();
    let mut follows = false;
    for entry in environ.split(|b| *b == 0) {
        if let Some(value) = entry.strip_prefix(b"MAKO_PROFILE=") {
            if launched.is_empty() {
                launched = String::from_utf8(value.to_vec()).ok()?;
            }
        } else if entry == b"MAKO_FOLLOW_CURRENT_PROFILE=1" {
            follows = true;
        }
    }
    Some((launched, follows))
}

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

/// Reads the override's state from disk without changing anything.
pub fn status(env: &MakoEnv) -> RemotePlayStatus {
    let paths = Paths::new(env);
    let installed = has_marker(&paths.client);
    let state = read_state(&paths.state);
    let managed = installed || paths.state.exists();
    let running = if managed {
        running_pids(&paths.proc_root, &paths.client, &paths.backup)
    } else {
        Vec::new()
    };
    let mut profile_name = None;
    if installed {
        if let Some(state) = &state {
            profile_name = selected_profile_name(&state.configuration).ok();
        }
        for pid in &running {
            let Some((launched, follows)) = launched_profile(&paths.proc_root, *pid, &paths.backup)
            else {
                continue;
            };
            if !launched.is_empty() && !(follows && profile_name.is_some()) {
                profile_name = Some(launched);
                break;
            }
        }
    }
    let native = is_native_client(&paths.client);
    let unsupported = if env.host_arch != HostArch::X86_64 {
        Some(UnsupportedReason::HostArchitecture)
    } else if !installed && !native && paths.flatpak_data.is_dir() {
        Some(UnsupportedReason::FlatpakSteam)
    } else {
        None
    };
    RemotePlayStatus {
        installed,
        managed,
        available: installed || native,
        running,
        profile_name,
        conflict: !installed && (paths.backup.exists() || paths.checksum.exists()),
        launcher: state.as_ref().map(|s| s.launcher.clone()),
        configuration: state.map(|s| s.configuration),
        unsupported,
    }
}

// ---------------------------------------------------------------------------
// Wrapper payload
// ---------------------------------------------------------------------------

/// Python's `repr()` of a string, as the reference uses to embed paths.
fn python_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Fills the template's four path placeholders (`_payload` of the reference).
/// `None` when a placeholder is missing or the marker is not in the first
/// 256 bytes.
fn render_payload(
    template: &str,
    home: &Path,
    launcher: &Path,
    config: &Path,
    sdr_helper: &Path,
) -> Option<String> {
    let path_text = |p: &Path| python_repr(&p.to_string_lossy());
    let replacements = [
        (
            "home = Path('__MAKO_USER_HOME__')",
            format!("home = Path({})", path_text(home)),
        ),
        (
            "runner=Path('__MAKO_RUNNER_PATH__')",
            format!("runner=Path({})", path_text(launcher)),
        ),
        (
            "config=Path('__MAKO_CONFIG_PATH__')",
            format!("config=Path({})", path_text(config)),
        ),
        (
            "sdr_helper=Path('__MAKO_SDR_HELPER_PATH__')",
            format!("sdr_helper=Path({})", path_text(sdr_helper)),
        ),
    ];
    let mut payload = template.to_string();
    for (placeholder, value) in &replacements {
        if !payload.contains(placeholder) {
            return None;
        }
        payload = payload.replace(placeholder, value);
    }
    let head = &payload.as_bytes()[..payload.len().min(256)];
    contains(head, MARKER).then_some(payload)
}

// ---------------------------------------------------------------------------
// Lock
// ---------------------------------------------------------------------------

struct LockGuard {
    _file: File,
}

fn acquire_lock(path: &Path, created: &mut Vec<PathBuf>) -> Result<LockGuard, RemotePlayError> {
    let existed = fs::symlink_metadata(path).is_ok();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_err(parent))?;
    }
    if existed && !is_regular(path) {
        return Err(RemotePlayError::LockInvalid(path.to_path_buf()));
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map_err(io_err(path))?;
    if !existed {
        created.push(path.to_path_buf());
    }
    let meta = file.metadata().map_err(io_err(path))?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(RemotePlayError::LockInvalid(path.to_path_buf()));
    }
    match file.try_lock() {
        Ok(()) => Ok(LockGuard { _file: file }),
        Err(fs::TryLockError::WouldBlock) => Err(RemotePlayError::Busy),
        Err(fs::TryLockError::Error(source)) => Err(io_err(path)(source)),
    }
}

// ---------------------------------------------------------------------------
// Enable
// ---------------------------------------------------------------------------

/// Directories above `path` that do not exist yet, outermost first.
fn missing_dirs(path: &Path) -> Vec<PathBuf> {
    let mut missing: Vec<PathBuf> = path
        .ancestors()
        .skip(1)
        .take_while(|dir| !dir.as_os_str().is_empty() && !dir.exists())
        .map(Path::to_path_buf)
        .collect();
    missing.reverse();
    missing
}

/// Pending record while `enable` works; rolled back on failure.
struct Journal {
    created_files: Vec<PathBuf>,
    created_dirs: Vec<PathBuf>,
    replaced: Vec<ReplacedFile>,
}

impl Journal {
    fn note_dirs(&mut self, path: &Path) {
        for dir in missing_dirs(path) {
            if !self.created_dirs.contains(&dir) {
                self.created_dirs.push(dir);
            }
        }
    }

    /// Writes a file through `fsx`, keeping a backup of what it replaces.
    fn write(&mut self, path: &Path, bytes: &[u8], private: bool) -> Result<(), RemotePlayError> {
        if is_regular(path) {
            let before = fsx::sha256_file(path)?;
            fsx::write_with_backup(path, bytes)?;
            self.replaced.push(ReplacedFile {
                path: path.to_path_buf(),
                backup: fsx::backup_path(path),
                sha256_before: before,
            });
        } else {
            self.note_dirs(path);
            fsx::atomic_write(path, bytes)?;
            self.created_files.push(path.to_path_buf());
        }
        if private {
            set_mode(path, 0o600)?;
        }
        Ok(())
    }

    fn undo(self) {
        remove_owned(&self.created_files, &self.created_dirs, &self.replaced);
    }
}

fn set_mode(path: &Path, mode: u32) -> Result<(), RemotePlayError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(io_err(path))
}

/// Restores overwritten files, deletes created files and created empty
/// directories (deepest first). Best effort; used by rollback and `disable`.
fn remove_owned(created_files: &[PathBuf], created_dirs: &[PathBuf], replaced: &[ReplacedFile]) {
    for file in replaced {
        if matches!(fsx::restore_backup(&file.path), Ok(true))
            && fsx::sha256_file(&file.path).is_ok_and(|h| h == file.sha256_before)
        {
            let _ = fs::remove_file(&file.backup);
        }
    }
    for file in created_files {
        let _ = fs::remove_file(file);
    }
    for dir in created_dirs.iter().rev() {
        let _ = fs::remove_dir(dir);
    }
}

fn preflight_install(env: &MakoEnv, paths: &Paths) -> Result<(), RemotePlayError> {
    if env.host_arch != HostArch::X86_64 {
        return Err(RemotePlayError::Unsupported {
            reason: UnsupportedReason::HostArchitecture,
        });
    }
    let detection = install::detect(env, None);
    if let Some(MakoInstall::DeckyManaged { plugin, .. }) = detection.decky() {
        return Err(RemotePlayError::ManagedByDecky { plugin: *plugin });
    }
    if detection.native().is_none() {
        return Err(if detection.system().is_some() {
            RemotePlayError::Unsupported {
                reason: UnsupportedReason::SystemPackage,
            }
        } else {
            RemotePlayError::NotInstalled
        });
    }
    if !is_executable_regular(&paths.launcher) {
        return Err(RemotePlayError::LauncherUnavailable(paths.launcher.clone()));
    }
    if !check_sdr_helper(&paths.sdr_helper) {
        return Err(RemotePlayError::SdrHelperInvalid(paths.sdr_helper.clone()));
    }
    Ok(())
}

fn check_interpreter(runner: &dyn Runner) -> Result<(), RemotePlayError> {
    let spec = CommandSpec {
        argv: [PYTHON, "-I", "-c", PYTHON_PROBE]
            .map(str::to_string)
            .to_vec(),
        env: Vec::new(),
        timeout: PYTHON_TIMEOUT,
    };
    match runner.run(&spec) {
        Ok(out) if out.success() => Ok(()),
        Ok(_) | Err(HostError::Io(_) | HostError::Timeout) => Err(RemotePlayError::Unsupported {
            reason: UnsupportedReason::PythonUnavailable,
        }),
        Err(other) => Err(other.into()),
    }
}

/// Sets up MAKO's Remote Play override and returns what was changed.
///
/// Refuses with [`RemotePlayError::NotInstalled`] when there is no native
/// Renderer, with [`RemotePlayError::ManagedByDecky`] when a Decky plugin
/// manages it, and with [`RemotePlayError::Unsupported`] on other hosts, for
/// Flatpak Steam or without a system Python. Nothing is written before every
/// check passed, and a failure part-way rolls back.
pub fn enable(env: &MakoEnv, runner: &dyn Runner) -> Result<RemotePlayRecord, RemotePlayError> {
    let paths = Paths::new(env);
    preflight_install(env, &paths)?;
    if has_marker(&paths.client) {
        return Err(RemotePlayError::AlreadyEnabled);
    }
    if !is_native_client(&paths.client) {
        return Err(
            if fs::symlink_metadata(&paths.client).is_err() && paths.flatpak_data.is_dir() {
                RemotePlayError::Unsupported {
                    reason: UnsupportedReason::FlatpakSteam,
                }
            } else {
                RemotePlayError::ClientUnavailable(paths.client.clone())
            },
        );
    }
    let existing: Vec<PathBuf> = [&paths.backup, &paths.checksum, &paths.state]
        .into_iter()
        .filter(|p| fs::symlink_metadata(p).is_ok())
        .cloned()
        .collect();
    if !existing.is_empty() {
        return Err(RemotePlayError::ExistingFiles(existing));
    }
    if fs::symlink_metadata(&paths.experiment).is_ok() {
        return Err(RemotePlayError::ExperimentalManifest(paths.experiment));
    }
    let original = fs::metadata(&paths.client).map_err(io_err(&paths.client))?;
    let home_uid = fs::metadata(&env.home).map_err(io_err(&env.home))?.uid();
    if original.uid() != home_uid || original.mode() & 0o6000 != 0 {
        return Err(RemotePlayError::ClientOwnership(paths.client));
    }
    let conf_dir = paths
        .conf
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let profile = selected_profile(&paths.conf).map_err(RemotePlayError::Configuration)?;
    let default_shader = env.config_home.join("vkBasalt/vkBasalt.conf");
    let settings = launch_settings(&profile, &conf_dir, &default_shader)
        .map_err(RemotePlayError::Configuration)?;
    let cache = profile_cache_content(&settings).map_err(RemotePlayError::Configuration)?;
    let template = fs::read_to_string(&paths.template)
        .ok()
        .filter(|_| is_regular(&paths.template))
        .ok_or_else(|| RemotePlayError::TemplateUnavailable(paths.template.clone()))?;
    let payload = render_payload(
        &template,
        &env.home,
        &paths.launcher,
        &paths.conf,
        &paths.sdr_helper,
    )
    .ok_or_else(|| RemotePlayError::TemplateUnavailable(paths.template.clone()))?;
    check_interpreter(runner)?;
    let pids = running_pids(&paths.proc_root, &paths.client, &paths.backup);
    if !pids.is_empty() {
        return Err(RemotePlayError::StreamRunning { pids });
    }
    let original_sha256 = fsx::sha256_file(&paths.client)?;
    let wrapper_sha256 = sha256_hex(payload.as_bytes());

    let mut journal = Journal {
        created_files: Vec::new(),
        created_dirs: Vec::new(),
        replaced: Vec::new(),
    };
    let result = (|| {
        let _lock = acquire_lock(&paths.lock, &mut journal.created_files)?;
        let pids = running_pids(&paths.proc_root, &paths.client, &paths.backup);
        if !pids.is_empty() {
            return Err(RemotePlayError::StreamRunning { pids });
        }
        fsx::copy_verified(&paths.client, &paths.backup)?;
        journal.created_files.push(paths.backup.clone());
        if fsx::sha256_file(&paths.backup)? != original_sha256
            || fsx::sha256_file(&paths.client)? != original_sha256
        {
            return Err(RemotePlayError::ClientChanged(paths.client.clone()));
        }
        journal.write(
            &paths.checksum,
            format!("{original_sha256}\n").as_bytes(),
            true,
        )?;
        journal.write(&paths.profile_cache, cache.as_bytes(), false)?;
        let launcher_text = paths.launcher.to_string_lossy();
        let conf_text = paths.conf.to_string_lossy();
        let state = StateOut {
            version: STATE_VERSION,
            enabled: true,
            wrapper_sha256: &wrapper_sha256,
            launcher_path: &launcher_text,
            configuration_path: &conf_text,
        };
        let mut state_text = serde_json::to_string(&state).map_err(|e| RemotePlayError::Io {
            path: paths.state.clone(),
            source: io::Error::other(e),
        })?;
        state_text.push('\n');
        journal.write(&paths.state, state_text.as_bytes(), true)?;
        // Last: the moment Steam sees the wrapper everything it needs exists.
        let pids = running_pids(&paths.proc_root, &paths.client, &paths.backup);
        if !pids.is_empty() {
            return Err(RemotePlayError::StreamRunning { pids });
        }
        if fsx::sha256_file(&paths.client)? != original_sha256 {
            return Err(RemotePlayError::ClientChanged(paths.client.clone()));
        }
        fsx::atomic_write(&paths.client, payload.as_bytes())?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(RemotePlayRecord {
            client: paths.client,
            original_sha256,
            wrapper_sha256,
            launcher: paths.launcher,
            configuration: paths.conf,
            created_files: journal.created_files,
            created_dirs: journal.created_dirs,
            replaced_files: journal.replaced,
        }),
        Err(error) => {
            journal.undo();
            Err(error)
        }
    }
}

// ---------------------------------------------------------------------------
// Disable
// ---------------------------------------------------------------------------

fn is_clean_path(path: &Path) -> bool {
    path.is_absolute() && !path.components().any(|c| c == Component::ParentDir)
}

/// Removes only what `record` says [`enable`] created; restores the original
/// client from `streaming_client.mako-original` after verifying its hash.
///
/// Steam having replaced the wrapper with a new client is not an error: the
/// stale backup is removed and the new client left alone. A client that is
/// neither the recorded wrapper nor a native client is never touched
/// ([`RemotePlayError::ClientChanged`]). `runner` is unused: removal needs no
/// external program.
pub fn disable(
    env: &MakoEnv,
    _runner: &dyn Runner,
    record: &RemotePlayRecord,
) -> Result<DisableOutcome, RemotePlayError> {
    let paths = Paths::new(env);
    // The record is data from disk: it may only name files this module writes.
    let backup = sibling(&record.client, ".mako-original");
    let checksum = sibling(&record.client, ".mako-original.sha256");
    let roots: Vec<&Path> = [
        record.client.parent(),
        record.configuration.parent(),
        paths.state.parent(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let owned = |p: &Path| is_clean_path(p) && roots.iter().any(|r| p.starts_with(r));
    if record.client != paths.client
        || !is_hex64(&record.original_sha256)
        || !is_hex64(&record.wrapper_sha256)
        || !record.created_files.iter().all(|p| owned(p))
        || !record.created_dirs.iter().all(|p| owned(p))
        || !record.replaced_files.iter().all(|r| {
            owned(&r.path) && r.backup == fsx::backup_path(&r.path) && is_hex64(&r.sha256_before)
        })
    {
        return Err(RemotePlayError::RecordInvalid(record.client.clone()));
    }
    let pids = running_pids(&paths.proc_root, &record.client, &backup);
    if !pids.is_empty() {
        return Err(RemotePlayError::StreamRunning { pids });
    }
    let mut ignored = Vec::new();
    let _lock = if paths.lock.exists() || record.created_files.contains(&paths.lock) {
        Some(acquire_lock(&paths.lock, &mut ignored)?)
    } else {
        None
    };

    let outcome = if !is_regular(&backup) {
        // Restoration already happened, or Steam replaced the entry point.
        if has_marker(&record.client) {
            return Err(RemotePlayError::BackupInvalid(backup));
        }
        if is_native_client(&record.client) || fs::symlink_metadata(&record.client).is_err() {
            DisableOutcome::NothingToRemove
        } else {
            return Err(RemotePlayError::ClientChanged(record.client.clone()));
        }
    } else {
        let backup_ok = is_native_client(&backup)
            && fsx::sha256_file(&backup)? == record.original_sha256
            && read_record_text(&checksum).is_some_and(|t| t.trim() == record.original_sha256);
        if !backup_ok {
            return Err(RemotePlayError::BackupInvalid(backup));
        }
        let wrapper_in_place = has_marker(&record.client)
            && fsx::sha256_file(&record.client)? == record.wrapper_sha256;
        if wrapper_in_place {
            fsx::copy_verified(&backup, &record.client)?;
            if fsx::sha256_file(&record.client)? != record.original_sha256 {
                return Err(RemotePlayError::ClientChanged(record.client.clone()));
            }
            fs::remove_file(&backup).map_err(io_err(&backup))?;
            DisableOutcome::Restored
        } else if is_native_client(&record.client) {
            fs::remove_file(&backup).map_err(io_err(&backup))?;
            DisableOutcome::SteamReplacedClient
        } else {
            return Err(RemotePlayError::ClientChanged(record.client.clone()));
        }
    };
    // The original is back (or was never displaced): drop the rest.
    let mut files = vec![checksum, paths.state.clone()];
    files.extend(record.created_files.iter().cloned());
    let lock_last: Vec<PathBuf> = files
        .iter()
        .filter(|p| **p != paths.lock)
        .cloned()
        .chain(files.iter().filter(|p| **p == paths.lock).cloned())
        .collect();
    remove_owned(&lock_last, &record.created_dirs, &record.replaced_files);
    Ok(outcome)
}

// ---------------------------------------------------------------------------
// Stream environment (what the wrapper hands to MAKO's launcher)
// ---------------------------------------------------------------------------

/// Variables the wrapper removes: native streaming uses Vulkan and must not
/// inherit a launcher's OpenGL/Zink override or another launch's MAKO state.
pub const REMOVED_ENVIRONMENT: &[&str] = &[
    "GALLIUM_DRIVER",
    "MESA_LOADER_DRIVER_OVERRIDE",
    "__GLX_VENDOR_LIBRARY_NAME",
    "ENABLE_MAKO",
    "MAKO_PROFILE",
    "MAKO_PROFILE_FALLBACK",
    "MAKO_CONFIG",
    "MAKO_FOLLOW_CURRENT_PROFILE",
    "MAKO_ENV",
    "ENABLE_VKBASALT",
    "VKBASALT_CONFIG_FILE",
    "MAKO_PRESENT_DIAGNOSTICS",
    "ENABLE_MAKO_SPATIAL_SCALING",
    "DISABLE_MAKO_SPATIAL_SCALING",
    "ENABLE_GAMESCOPE_WSI",
    "MAKO_SPLIT_LAYER_CHAIN",
    "MANGOHUD",
    "VKBASALT_CONFIG_RELOAD",
    "MAKO_EXTERNAL_VULKAN_LAYER",
    "MAKO_REMOTE_PLAY_SDR",
];

const MANAGED_LAYERS: &[&str] = &[
    "VK_LAYER_MAKO_render",
    "VK_LAYER_MAKO_spatial_scaling",
    "VK_LAYER_FROG_gamescope_wsi_x86_64",
    "VK_LAYER_VKBASALT_post_processing",
    "VK_LAYER_MANGOHUD_overlay_x86_64",
    "VK_LAYER_MANGOHUD_overlay_x86",
];

const PASSTHROUGH_DISABLE: &[&str] = &[
    "DISABLE_MAKO",
    "DISABLE_MAKO_SPATIAL_SCALING",
    "DISABLE_GAMESCOPE_WSI",
    "DISABLE_VKBASALT",
    "DISABLE_MANGOHUD",
];

const LAUNCH_SETTING_KEYS: &[&str] = &[
    "MAKO_LAUNCH_RENDERER_REQUIRED",
    "MAKO_LAUNCH_SPATIAL_REQUIRED",
    "MAKO_LAUNCH_WSI_REQUIRED",
    "MAKO_LAUNCH_EXTERNAL_LAYER",
    "MAKO_LAUNCH_VKBASALT_CONFIG",
];

/// Removes MAKO's SDR helper from a `LD_PRELOAD` value, keeping every other
/// entry (the result is space-separated).
pub fn without_sdr_preload(value: &str) -> String {
    let helper = Path::new(SDR_HELPER_RELATIVE_PATH)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    value
        .split(|c: char| c.is_whitespace() || c == ':')
        .filter(|entry| {
            !entry.is_empty()
                && Path::new(entry)
                    .file_name()
                    .is_none_or(|n| n.to_string_lossy() != helper)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The environment the wrapper passes to the original client when MAKO is
/// bypassed (and the base of the one it passes to the launcher): launcher
/// state removed, the SDR helper dropped from `LD_PRELOAD`, MAKO-managed
/// layers dropped from `VK_INSTANCE_LAYERS`, every `DISABLE_*` passthrough
/// switch set to `1`.
pub fn passthrough_environment(env: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut clean = env.clone();
    for key in REMOVED_ENVIRONMENT.iter().chain(LAUNCH_SETTING_KEYS) {
        clean.remove(*key);
    }
    if let Some(preload) = clean.get("LD_PRELOAD").map(|v| without_sdr_preload(v)) {
        if preload.is_empty() {
            clean.remove("LD_PRELOAD");
        } else {
            clean.insert("LD_PRELOAD".to_string(), preload);
        }
    }
    for key in PASSTHROUGH_DISABLE {
        clean.insert((*key).to_string(), "1".to_string());
    }
    if let Some(layers) = clean.get("VK_INSTANCE_LAYERS").cloned() {
        let kept: Vec<&str> = layers
            .split(':')
            .filter(|layer| !MANAGED_LAYERS.contains(layer))
            .collect();
        clean.insert("VK_INSTANCE_LAYERS".to_string(), kept.join(":"));
    }
    clean
}

// ---------------------------------------------------------------------------
// Frame recording: launch-option fragment
// ---------------------------------------------------------------------------

const RECORD_VAR: &str = "MAKO_RECORD_FRAMES";
const COMMAND: &str = "%command%";

/// How a game records frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordMode {
    /// `MAKO_RECORD_FRAMES=1`: pause frame generation and record a few seconds.
    Burst,
    /// `MAKO_RECORD_FRAMES=ring`: keep the last seconds in memory, save on request.
    Ring,
}

impl RecordMode {
    /// The launch-option assignment for this mode.
    pub fn fragment(self) -> &'static str {
        match self {
            Self::Burst => RECORD_LAUNCH_OPTION,
            Self::Ring => "MAKO_RECORD_FRAMES=ring",
        }
    }
}

/// Byte range of one shell-ish word; quotes group whitespace when closed.
type Word = (usize, usize);

fn words(text: &str) -> Vec<Word> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end_of = |idx: usize| chars.get(idx).map_or(text.len(), |(b, _)| *b);
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1.is_whitespace() {
            i += 1;
            continue;
        }
        let start = chars[i].0;
        while i < chars.len() && !chars[i].1.is_whitespace() {
            let c = chars[i].1;
            if c == '"' || c == '\'' {
                let mut j = i + 1;
                let mut closed = None;
                while j < chars.len() {
                    if c == '"' && chars[j].1 == '\\' {
                        j += 2;
                        continue;
                    }
                    if chars[j].1 == c {
                        closed = Some(j);
                        break;
                    }
                    j += 1;
                }
                i = closed.map_or(i + 1, |j| j + 1);
            } else {
                i += 1;
            }
        }
        out.push((start, end_of(i)));
    }
    out
}

fn unquote(word: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = word
            .strip_prefix(quote)
            .and_then(|w| w.strip_suffix(quote))
            .filter(|_| word.len() >= 2)
        {
            return inner;
        }
    }
    word
}

fn is_wrapper(word: &str) -> bool {
    let inner = unquote(word);
    ["mako-launch", "mako-run"]
        .iter()
        .any(|name| inner == *name || inner.ends_with(&format!("/{name}")))
}

/// The value of a `MAKO_RECORD_FRAMES=<value>` word (the value may be quoted).
fn record_value(word: &str) -> Option<&str> {
    word.strip_prefix(RECORD_VAR)
        .and_then(|rest| rest.strip_prefix('='))
        .map(unquote)
}

/// Number of leading words that may hold environment assignments: those
/// before the first `%command%`, else those before the first wrapper (the
/// direct-command form), else none.
fn launcher_part(options: &str, ws: &[Word]) -> usize {
    ws.iter()
        .position(|&(s, e)| options[s..e].starts_with(COMMAND))
        .or_else(|| ws.iter().position(|&(s, e)| is_wrapper(&options[s..e])))
        .unwrap_or(0)
}

/// The recording mode armed by the launch options, if any.
pub fn recording_mode(options: &str) -> Option<RecordMode> {
    let ws = words(options);
    let head = launcher_part(options, &ws);
    ws[..head]
        .iter()
        .filter_map(|&(s, e)| record_value(&options[s..e]))
        .find_map(|value| match value {
            "1" => Some(RecordMode::Burst),
            "ring" => Some(RecordMode::Ring),
            _ => None,
        })
}

/// True when the launch options arm frame recording.
pub fn recording_enabled(options: &str) -> bool {
    recording_mode(options).is_some()
}

/// Removes one word and the whitespace after it (before it for the last word).
fn remove_word(text: &str, ws: &[Word], index: usize) -> String {
    let (start, end) = ws[index];
    let (from, to) = match ws.get(index + 1) {
        Some(&(next, _)) => (start, next),
        None if index > 0 => (ws[index - 1].1, end),
        None => (start, end),
    };
    format!("{}{}", &text[..from], &text[to..])
}

/// Arms (`Some`) or disarms (`None`) frame recording in a launch option string.
///
/// The assignment sits directly in front of the `mako-launch` wrapper (else in
/// front of `%command%`; options without `%command%` become
/// `MAKO_RECORD_FRAMES=1 %command% <options>`), after any assignments already
/// there. Everything else, a `WINEDLLOVERRIDES=...` prefix and the wrapper
/// included, stays byte for byte, so this commutes with adding or removing
/// those: `launch::add_mako` and this function give the same string in either
/// order, and so do the `WINEDLLOVERRIDES` editors. An existing assignment is
/// replaced in place. Disarming a string that only held `%command%` and the
/// assignment gives an empty string, like `launch::remove_mako`.
pub fn set_recording(options: &str, mode: Option<RecordMode>) -> String {
    let mut text = options.trim().to_string();
    // Drop every existing assignment but remember where the first one was.
    let mut first_at = None;
    loop {
        let ws = words(&text);
        let head = launcher_part(&text, &ws);
        let Some(index) = ws[..head]
            .iter()
            .position(|&(s, e)| record_value(&text[s..e]).is_some())
        else {
            break;
        };
        if first_at.is_none() {
            first_at = Some(index);
        }
        text = remove_word(&text, &ws, index);
    }
    let Some(mode) = mode else {
        return if text == COMMAND { String::new() } else { text };
    };
    let fragment = mode.fragment();
    let ws = words(&text);
    let command = ws
        .iter()
        .position(|&(s, e)| text[s..e].starts_with(COMMAND));
    let limit = command.unwrap_or(ws.len());
    let wrapper = ws[..limit]
        .iter()
        .position(|&(s, e)| is_wrapper(&text[s..e]));
    let anchor = match (first_at, wrapper, command) {
        // Keep the position of the assignment that was replaced.
        (Some(at), _, _) if at < ws.len() => Some(ws[at].0),
        (_, Some(w), _) => Some(ws[w].0),
        (_, None, Some(c)) => Some(ws[c].0),
        _ => None,
    };
    match anchor {
        Some(at) => format!("{}{fragment} {}", &text[..at], &text[at..]),
        None if text.is_empty() => format!("{fragment} {COMMAND}"),
        None => format!("{fragment} {COMMAND} {text}"),
    }
}

// ---------------------------------------------------------------------------
// Frame recording: armed games and the request file
// ---------------------------------------------------------------------------

/// A running game that was launched with `MAKO_RECORD_FRAMES`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArmedGame {
    /// Process id from the marker's file name, when numeric.
    pub pid: Option<u32>,
    /// Process name the renderer wrote.
    pub process: String,
    /// Burst or ring.
    pub mode: RecordMode,
    /// Seconds to record (default 3).
    pub seconds: f64,
    /// Delay before recording (default 5).
    pub delay: f64,
}

/// The renderer refreshes its marker every 2 s; older than this is not live.
const MARKER_LIVE_SECONDS: f64 = 5.0;

/// Directory where armed markers, requests and recordings live.
pub fn captures_dir(env: &MakoEnv) -> PathBuf {
    env.prefix().join("share/mako-render/captures")
}

fn unix_seconds(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// The seconds since the Unix epoch now (the `now` argument of the functions below).
pub fn now_unix() -> f64 {
    unix_seconds(SystemTime::now())
}

/// Games with a live `armed.<pid>` marker in `captures` (mtime within 5 s of
/// `now`, Unix seconds). Stale markers are ignored, not deleted.
pub fn armed_games(captures: &Path, now: f64) -> Vec<ArmedGame> {
    let Ok(entries) = fs::read_dir(captures) else {
        return Vec::new();
    };
    let mut names: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| Some((e.file_name().to_str()?.to_string(), e.path())))
        .filter(|(name, _)| name.starts_with("armed."))
        .collect();
    names.sort();
    let mut games = Vec::new();
    for (name, path) in names {
        let Some(modified) = fs::metadata(&path).ok().and_then(|m| m.modified().ok()) else {
            continue;
        };
        if now - unix_seconds(modified) > MARKER_LIVE_SECONDS {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let fields: BTreeMap<&str, &str> = text.lines().filter_map(|l| l.split_once('=')).collect();
        let number = |key: &str, default: f64| {
            fields
                .get(key)
                .and_then(|v| v.trim().parse::<f64>().ok())
                .unwrap_or(default)
        };
        games.push(ArmedGame {
            pid: name["armed.".len()..].parse().ok(),
            process: fields.get("process").unwrap_or(&"").to_string(),
            mode: if fields.get("mode").is_some_and(|m| m.trim() == "ring") {
                RecordMode::Ring
            } else {
                RecordMode::Burst
            },
            seconds: number("seconds", 3.0),
            delay: number("delay", 5.0),
        });
    }
    games
}

/// Errors of [`request_recording`].
#[derive(Debug, thiserror::Error)]
pub enum RecordingError {
    /// No running game is armed: its launch options lack `MAKO_RECORD_FRAMES`.
    #[error("recording is not armed")]
    NotArmed,
    /// Creating the request failed.
    #[error(transparent)]
    Fs(#[from] FsError),
}

/// Asks the armed game(s) for one recording by atomically creating
/// `captures/request` with `requested=<now>`; returns its path.
pub fn request_recording(env: &MakoEnv, now: f64) -> Result<PathBuf, RecordingError> {
    let captures = captures_dir(env);
    if armed_games(&captures, now).is_empty() {
        return Err(RecordingError::NotArmed);
    }
    let request = captures.join("request");
    fsx::atomic_write(&request, format!("requested={now:.3}\n").as_bytes())?;
    Ok(request)
}
