//! Detection, installation and removal of the MAKO Renderer.
//!
//! This module does not re-implement MAKO's install logic. The release tarball
//! ships its own installer with a per-file SHA-256 manifest, a non-interactive
//! mode and `--uninstall` (`docs/upstream/mako.md` sections 0.1 and 2.2). We
//! extract the tarball into a staging directory, check the manifest against
//! the extracted files, run that installer through an injected [`Runner`] and
//! verify the result by [`crate::inventory`].
//!
//! Detection (section 4) finds the standalone (`~/.local`) install, the system
//! package, and the Decky-managed layout, and [`policy`] decides whether this
//! tool may install over what is there. It never touches a system package, a
//! Decky-managed payload or a copy of unknown origin.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use fgsa_core::fsx::{self, FsError};
use fgsa_core::hostenv::{CommandOutput, HostEnv, HostError};
use fgsa_updater::extract::{self, ExtractError};
use fgsa_updater::manifest::ArchiveKind;

use crate::config::{CONF_FILE, DEFAULT_PROFILE_NAME, default_config_dir};
use crate::inventory::{
    self, InstalledFiles, StateOwner, read_active_renderer, read_installed_engine_version,
};
use crate::layers::{self, LayerOwner, MakoLayer};

/// Name of the installer at the root of the release tarball.
pub const INSTALLER_NAME: &str = "Install MAKO Renderer";
/// Per-file SHA-256 manifest at the root of the release tarball.
pub const PAYLOAD_MANIFEST: &str = "MAKO-Renderer-install-manifest.txt";
/// Version file at the root of the release tarball.
pub const VERSION_FILE: &str = "MAKO-Renderer-version.txt";
/// The string the renderer layer library embeds, followed by its version.
pub const BUILD_MARKER: &[u8] =
    b"MAKO Renderer: render layer active; identity=VK_LAYER_MAKO_render; build=";
/// Name of the Arch package that carries the system install.
pub const SYSTEM_PACKAGE: &str = "mako-renderer-bin";
/// Where the Lossless Scaling DLL lives below a Steam library root.
pub const LOSSLESS_DLL: &str = "steamapps/common/Lossless Scaling/Lossless.dll";

const SYSTEM_VERSION_FILE: &str = "usr/share/doc/mako-renderer-bin/MAKO-Renderer-version.txt";
const ASSUME_YES: &str = "MAKO_INSTALLER_ASSUME_YES";
const NO_LAUNCH: &str = "MAKO_INSTALLER_NO_LAUNCH";
const X86_64_MACHINE: u16 = 62;
const AARCH64_MACHINE: u16 = 183;

// ---------------------------------------------------------------------------
// Runner
// ---------------------------------------------------------------------------

/// A program to run: argument vector, extra environment and a timeout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// Program and arguments.
    pub argv: Vec<String>,
    /// Environment variables to set for the program.
    pub env: Vec<(String, String)>,
    /// Kill the program after this long.
    pub timeout: Duration,
}

/// Runs programs; injected so tests never execute a real installer.
pub trait Runner {
    /// Runs `spec` to completion and returns its captured output.
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HostError>;
}

impl<F> Runner for F
where
    F: Fn(&CommandSpec) -> Result<CommandOutput, HostError>,
{
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HostError> {
        self(spec)
    }
}

/// Runs programs through the host bridge (Flatpak-aware). Environment
/// variables are passed with `env`, so they also reach the host.
pub struct HostCommandRunner {
    /// The host environment.
    pub host: HostEnv,
}

impl Runner for HostCommandRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HostError> {
        if spec.env.is_empty() {
            return self.host.run(&spec.argv, spec.timeout);
        }
        let mut argv = vec!["env".to_string()];
        argv.extend(spec.env.iter().map(|(k, v)| format!("{k}={v}")));
        argv.extend(spec.argv.iter().cloned());
        self.host.run(&argv, spec.timeout)
    }
}

// ---------------------------------------------------------------------------
// Environment
// ---------------------------------------------------------------------------

/// CPU architecture of the host, as far as MAKO cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostArch {
    /// x86-64, the only architecture the Renderer supports.
    X86_64,
    /// 64-bit ARM (including Armada devices running x86 programs emulated).
    Aarch64,
    /// Anything else.
    Other,
}

impl HostArch {
    /// Reads the ELF machine of `proc_exe` (`/proc/1/exe` in production) and
    /// the Armada marker; falls back to the architecture this binary was built
    /// for when the ELF cannot be read.
    pub fn detect(proc_exe: &Path, armada_marker: &Path) -> Self {
        if armada_marker.exists() {
            return Self::Aarch64;
        }
        match elf_machine(proc_exe) {
            Some(X86_64_MACHINE) => Self::X86_64,
            Some(AARCH64_MACHINE) => Self::Aarch64,
            Some(_) => Self::Other,
            None => match std::env::consts::ARCH {
                "x86_64" => Self::X86_64,
                "aarch64" => Self::Aarch64,
                _ => Self::Other,
            },
        }
    }

    /// [`HostArch::detect`] with the real `/proc/1/exe` and Armada marker.
    pub fn detect_real() -> Self {
        Self::detect(
            Path::new("/proc/1/exe"),
            Path::new("/usr/libexec/armada/device-env"),
        )
    }
}

fn elf_machine(path: &Path) -> Option<u16> {
    use std::io::Read;
    let mut header = [0u8; 20];
    fs::File::open(path).ok()?.read_exact(&mut header).ok()?;
    if &header[..4] != b"\x7fELF" {
        return None;
    }
    let raw = [header[18], header[19]];
    match header[5] {
        1 => Some(u16::from_le_bytes(raw)),
        2 => Some(u16::from_be_bytes(raw)),
        _ => None,
    }
}

/// Everything the install code reads from the machine, injectable for tests.
#[derive(Debug, Clone)]
pub struct MakoEnv {
    /// The user's home directory.
    pub home: PathBuf,
    /// The user's XDG config home (`~/.config` by default).
    pub config_home: PathBuf,
    /// Root of the system tree (`/`); `usr/...` and `etc/...` resolve below it.
    pub root: PathBuf,
    /// Host architecture.
    pub host_arch: HostArch,
    /// How long the installer or uninstaller may run.
    pub installer_timeout: Duration,
}

impl MakoEnv {
    /// An environment for `home` on the real system root and architecture.
    pub fn new(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        Self {
            config_home: home.join(".config"),
            home,
            root: PathBuf::from("/"),
            host_arch: HostArch::detect_real(),
            installer_timeout: Duration::from_secs(15 * 60),
        }
    }

    /// The environment of the real user as seen through the host bridge.
    pub fn from_host(host: &HostEnv) -> Option<Self> {
        let home = host.vars.get("HOME").filter(|h| !h.is_empty())?;
        let mut env = Self::new(home);
        if let Some(config_home) = host.xdg_config_home() {
            env.config_home = config_home;
        }
        Some(env)
    }

    /// The install prefix of a standalone install (`~/.local`).
    pub fn prefix(&self) -> PathBuf {
        normalized(&self.home).join(".local")
    }

    /// MAKO's configuration directory (`<config_home>/mako-render`).
    pub fn config_dir(&self) -> PathBuf {
        default_config_dir(&self.config_home)
    }
}

fn normalized(path: &Path) -> PathBuf {
    path.components().collect()
}

// ---------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------

/// Which Decky plugin manages a Decky-style install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckyPlugin {
    /// MAKO Decky (`~/homebrew/plugins/Mako`).
    MakoDecky,
    /// Decky MultiFrameGen (`~/homebrew/plugins/Decky MultiFrameGen`).
    DeckyMultiFrameGen,
    /// Decky payload files without a plugin folder (the plugin was removed;
    /// removing a plugin leaves the Renderer in place).
    Unknown,
}

/// One MAKO Renderer install found on the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MakoInstall {
    /// The standalone install in `~/.local`.
    Native {
        /// The install prefix.
        prefix: PathBuf,
        /// Version, from the state files or the layer library.
        version: Option<String>,
        /// Every required file of the inventory exists.
        complete: bool,
        /// A valid ownership ledger exists, so MAKO's installer manages it.
        /// Without one (a manual `tar -x`), ownership is unknown.
        managed: bool,
    },
    /// Files under `/usr` (the Arch package `mako-renderer-bin`).
    SystemPackage {
        /// Package version, when known.
        version: Option<String>,
    },
    /// The Decky-managed layout (section 2.3).
    DeckyManaged {
        /// Which plugin owns it.
        plugin: DeckyPlugin,
        /// Payload version, when known.
        version: Option<String>,
        /// The Decky payload files exist (not just the plugin folder).
        payload_present: bool,
    },
}

/// Everything detection found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Detection {
    /// Every install present; empty when MAKO is not installed.
    pub installs: Vec<MakoInstall>,
    /// Owner of the active frame-generation layer manifest, `None` when no
    /// MAKO layer manifest is registered.
    pub ownership: Option<LayerOwner>,
    /// Every MAKO layer found in the manifest directories.
    pub layers: Vec<MakoLayer>,
}

impl Detection {
    /// The standalone install, when present.
    pub fn native(&self) -> Option<&MakoInstall> {
        self.installs
            .iter()
            .find(|i| matches!(i, MakoInstall::Native { .. }))
    }

    /// The system package, when present.
    pub fn system(&self) -> Option<&MakoInstall> {
        self.installs
            .iter()
            .find(|i| matches!(i, MakoInstall::SystemPackage { .. }))
    }

    /// The Decky-managed install, when present.
    pub fn decky(&self) -> Option<&MakoInstall> {
        self.installs
            .iter()
            .find(|i| matches!(i, MakoInstall::DeckyManaged { .. }))
    }

    /// True when no install was found.
    pub fn is_empty(&self) -> bool {
        self.installs.is_empty()
    }

    /// True when a Renderer is actually installed: a standalone install, the
    /// system package, or a Decky plugin's own payload. A Decky plugin folder
    /// without a payload is listed in [`Detection::installs`] but is no
    /// Renderer.
    pub fn has_renderer(&self) -> bool {
        self.installs.iter().any(|install| {
            !matches!(
                install,
                MakoInstall::DeckyManaged {
                    payload_present: false,
                    ..
                }
            )
        })
    }
}

fn is_version_token(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
}

fn read_version_file(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let version = text.trim();
    is_version_token(version).then(|| version.to_string())
}

/// Extracts `build=<version>` from the bytes of a renderer layer library.
pub fn version_from_library_bytes(bytes: &[u8]) -> Option<String> {
    let first = *BUILD_MARKER.first()?;
    let mut from = 0;
    while let Some(offset) = bytes[from..].iter().position(|&b| b == first) {
        let start = from + offset;
        let rest = &bytes[start..];
        if rest.starts_with(BUILD_MARKER) {
            let token: String = rest[BUILD_MARKER.len()..]
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || b"._+-".contains(b))
                .map(|&b| char::from(b))
                .collect();
            if is_version_token(&token) {
                return Some(token);
            }
        }
        from = start + 1;
    }
    None
}

/// Reads the version from the `build=` string inside a layer library.
pub fn version_from_library(path: &Path) -> Option<String> {
    version_from_library_bytes(&fs::read(path).ok()?)
}

fn exists(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file())
}

fn detect_native(env: &MakoEnv) -> Option<MakoInstall> {
    let prefix = env.prefix();
    let ledger = prefix.join(inventory::LEDGER);
    let library = prefix.join(inventory::LIBRARY);
    if !(exists(&ledger) || exists(&library) || exists(&prefix.join(inventory::LAUNCHER))) {
        return None;
    }
    let managed = fs::read_to_string(&ledger)
        .ok()
        .is_some_and(|text| parse_manifest(&text).is_ok());
    let version = read_active_renderer(&prefix)
        .filter(|r| r.owner == StateOwner::Standalone)
        .map(|r| r.version)
        .or_else(|| version_from_library(&library))
        .or_else(|| read_version_file(&prefix.join(VERSION_FILE)));
    Some(MakoInstall::Native {
        complete: inventory::scan(&prefix).is_complete(),
        prefix,
        version,
        managed,
    })
}

fn detect_decky(env: &MakoEnv) -> Option<MakoInstall> {
    let prefix = env.prefix();
    let decky_library = prefix.join("share/mako-render").join(inventory::LIBRARY);
    let payload_present = exists(&prefix.join(inventory::INSTALLED_ENGINE))
        || exists(&decky_library)
        || exists(&prefix.join("bin/mako-run"));
    let plugins = env.home.join("homebrew/plugins");
    let mako_decky = exists(&plugins.join("Mako/plugin.json"));
    let multi_fg = plugins.join("Decky MultiFrameGen").is_dir();
    let plugin = match (mako_decky, multi_fg) {
        (true, _) => DeckyPlugin::MakoDecky,
        (false, true) => DeckyPlugin::DeckyMultiFrameGen,
        (false, false) => DeckyPlugin::Unknown,
    };
    if !payload_present && plugin == DeckyPlugin::Unknown {
        return None;
    }
    let version = read_installed_engine_version(&prefix)
        .or_else(|| {
            read_active_renderer(&prefix)
                .filter(|r| r.owner == StateOwner::Decky)
                .map(|r| r.version)
        })
        .or_else(|| version_from_library(&decky_library));
    Some(MakoInstall::DeckyManaged {
        plugin,
        version,
        payload_present,
    })
}

/// Version from `pacman -Q` output (`mako-renderer-bin 5.0.0-1`): the epoch and
/// the package release are dropped.
fn parse_pacman_version(stdout: &str) -> Option<String> {
    let full = stdout.split_whitespace().nth(1)?;
    let full = full.split_once(':').map_or(full, |(_, rest)| rest);
    let version = match full.rsplit_once('-') {
        Some((version, release)) if release.bytes().all(|b| b.is_ascii_digit()) => version,
        _ => full,
    };
    is_version_token(version).then(|| version.to_string())
}

fn detect_system(env: &MakoEnv, runner: Option<&dyn Runner>) -> Option<MakoInstall> {
    let root = &env.root;
    let library = root.join("usr/lib/libmako-render.so");
    let files = exists(&root.join("usr/bin/mako-launch"))
        || exists(&library)
        || exists(&root.join("usr/share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json"))
        || exists(&root.join(SYSTEM_VERSION_FILE));
    let pacman = runner.and_then(|runner| {
        let spec = CommandSpec {
            argv: vec!["pacman".into(), "-Q".into(), SYSTEM_PACKAGE.into()],
            env: Vec::new(),
            timeout: Duration::from_secs(10),
        };
        let out = runner.run(&spec).ok()?;
        out.success().then_some(out.stdout)
    });
    if !files && pacman.is_none() {
        return None;
    }
    let version = pacman
        .as_deref()
        .and_then(parse_pacman_version)
        .or_else(|| read_version_file(&root.join(SYSTEM_VERSION_FILE)))
        .or_else(|| version_from_library(&library));
    Some(MakoInstall::SystemPackage { version })
}

/// Finds every MAKO Renderer install and the owner of the active layer
/// manifest. `runner` is only used for `pacman -Q mako-renderer-bin`.
pub fn detect(env: &MakoEnv, runner: Option<&dyn Runner>) -> Detection {
    let installs: Vec<MakoInstall> = [
        detect_native(env),
        detect_system(env, runner),
        detect_decky(env),
    ]
    .into_iter()
    .flatten()
    .collect();
    let found = layers::scan_mako_layers(&env.home, &env.root);
    let ownership = layers::active_owner(&found, &env.home);
    Detection {
        installs,
        ownership,
        layers: found,
    }
}

// ---------------------------------------------------------------------------
// Policy
// ---------------------------------------------------------------------------

/// What this tool may do about the Renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallPolicy {
    /// Nothing is installed: MAKO's installer may be run.
    CanInstall,
    /// A standalone install managed by MAKO's installer exists: it may be
    /// updated (or repaired) by running the new installer.
    CanUpdate {
        /// The installed version, when known.
        installed: Option<String>,
    },
    /// The system package owns the Renderer. Never touch it; tell the user to
    /// update through the package manager.
    ManagedBySystemPackage {
        /// The installed version, when known.
        version: Option<String>,
    },
    /// A Decky plugin installed its own Renderer. Do not install a second copy
    /// and warn about two managers. (A plugin folder without a Renderer does
    /// not count: see [`idle_decky_plugin`].)
    ManagedByDecky {
        /// Which plugin.
        plugin: DeckyPlugin,
    },
    /// A standalone and a Decky-managed install both exist. They share the
    /// layer manifests and the last writer wins.
    Conflict {
        /// Which plugin.
        plugin: DeckyPlugin,
        /// Who currently owns the active layer manifest.
        layer_owner: Option<LayerOwner>,
    },
    /// Files exist but nothing establishes that MAKO's installer owns them
    /// (no ledger, or the layer manifest selects a library of unknown origin).
    /// Do not write.
    UnknownOwner,
}

/// Decides whether this tool may install or update, from what was detected.
pub fn policy(detection: &Detection) -> InstallPolicy {
    let native = detection.native();
    let decky = detection.decky();
    if let Some(MakoInstall::SystemPackage { version }) = detection.system() {
        return InstallPolicy::ManagedBySystemPackage {
            version: version.clone(),
        };
    }
    // A plugin folder alone manages nothing: only a plugin that installed its
    // own Renderer (its payload exists, or it owns the active layer manifest)
    // is a second manager. Without one this tool may install and update.
    let decky_owns_layer = detection.ownership == Some(LayerOwner::Decky);
    let plugin = match decky {
        Some(MakoInstall::DeckyManaged {
            plugin,
            payload_present,
            ..
        }) if *payload_present || decky_owns_layer => Some(*plugin),
        _ => None,
    };
    if native.is_some() && (plugin.is_some() || decky_owns_layer) {
        return InstallPolicy::Conflict {
            plugin: plugin.unwrap_or(DeckyPlugin::Unknown),
            layer_owner: detection.ownership,
        };
    }
    if let Some(plugin) = plugin {
        return InstallPolicy::ManagedByDecky { plugin };
    }
    match native {
        Some(MakoInstall::Native {
            managed, version, ..
        }) => {
            if *managed && detection.ownership != Some(LayerOwner::Unknown) {
                InstallPolicy::CanUpdate {
                    installed: version.clone(),
                }
            } else {
                InstallPolicy::UnknownOwner
            }
        }
        _ if detection.ownership == Some(LayerOwner::Unknown) => InstallPolicy::UnknownOwner,
        _ => InstallPolicy::CanInstall,
    }
}

/// The Decky plugin that is installed without a Renderer of its own, when
/// there is one. It does not stop this tool from installing or updating, but
/// its own "Install MAKO Renderer" button would later replace the files this
/// tool installed, so the UI warns about it.
pub fn idle_decky_plugin(detection: &Detection) -> Option<DeckyPlugin> {
    match detection.decky() {
        Some(MakoInstall::DeckyManaged {
            plugin,
            payload_present: false,
            ..
        }) if detection.ownership != Some(LayerOwner::Decky) => Some(*plugin),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// State of MAKO's `conf.toml` after an install.
///
/// MAKO's standalone installer writes no configuration; the file is created
/// on first use by MAKO UI or by the renderer layer inside a game, with a
/// sample that has no profile named `mako` (document section 2.6). Nothing
/// creates it non-interactively, so this tool only reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigStatus {
    /// `conf.toml` does not exist: MAKO UI must be started once.
    NeedsFirstRunOfMakoUi,
    /// `conf.toml` exists and has a profile named `mako`.
    DefaultProfilePresent,
    /// `conf.toml` exists but has no profile named `mako`.
    DefaultProfileAbsent,
    /// `conf.toml` exists but could not be read or parsed.
    Unreadable,
}

/// Reports whether `conf.toml` exists and has the default profile `mako`.
/// Never creates or changes the file: the document knows no non-interactive
/// way to create it, and a hand-written file is not wanted.
pub fn ensure_default_config(env: &MakoEnv) -> ConfigStatus {
    let path = env.config_dir().join(CONF_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return ConfigStatus::NeedsFirstRunOfMakoUi;
        }
        Err(_) => return ConfigStatus::Unreadable,
    };
    let Ok(document) = text.parse::<toml_edit::DocumentMut>() else {
        return ConfigStatus::Unreadable;
    };
    let has_default = document
        .get("profile")
        .and_then(|p| p.as_array_of_tables())
        .is_some_and(|profiles| {
            profiles
                .iter()
                .any(|p| p.get("name").and_then(|n| n.as_str()) == Some(DEFAULT_PROFILE_NAME))
        });
    if has_default {
        ConfigStatus::DefaultProfilePresent
    } else {
        ConfigStatus::DefaultProfileAbsent
    }
}

// ---------------------------------------------------------------------------
// Install and uninstall
// ---------------------------------------------------------------------------

/// Errors of installing or removing the Renderer.
#[derive(Debug, thiserror::Error)]
pub enum MakoInstallError {
    /// The detected state does not allow installing.
    #[error("install refused by policy: {0:?}")]
    Refused(InstallPolicy),
    /// The host is not x86-64.
    #[error("unsupported host architecture: {0:?}")]
    UnsupportedArchitecture(HostArch),
    /// The staging directory exists and is not empty; it is left alone.
    #[error("staging directory is not empty: {0}")]
    StagingNotEmpty(PathBuf),
    /// Unpacking the tarball failed.
    #[error("extracting the tarball failed: {0}")]
    Extract(#[from] ExtractError),
    /// Local I/O failure.
    #[error("io error at {path}: {source}")]
    Io {
        /// The path involved.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// Hashing a file failed.
    #[error("hashing failed: {0}")]
    Hash(#[from] FsError),
    /// A file the tarball must contain is absent.
    #[error("tarball is missing {0}")]
    MissingFile(String),
    /// The payload manifest has a malformed line (1-based).
    #[error("payload manifest is invalid at line {line}")]
    InvalidManifest {
        /// The offending line number.
        line: usize,
    },
    /// The version file is not a valid version token.
    #[error("version file is invalid")]
    InvalidVersion,
    /// A manifest entry names a file that was not extracted.
    #[error("payload file is missing: {0}")]
    MissingPayloadFile(String),
    /// An extracted file does not match its manifest hash.
    #[error("payload file does not match the manifest: {0}")]
    PayloadMismatch(String),
    /// The installer script differs from `bin/mako-installer` in the manifest.
    #[error("the installer does not match the manifest entry bin/mako-installer")]
    InstallerMismatch,
    /// Running a program failed.
    #[error("running the installer failed: {0}")]
    Runner(#[from] HostError),
    /// The installer or uninstaller exited unsuccessfully.
    #[error("installer exited with {code:?}: {stderr}")]
    InstallerFailed {
        /// Exit code, `None` when killed by a signal.
        code: Option<i32>,
        /// The end of its standard error.
        stderr: String,
    },
    /// The install finished but required files are missing.
    #[error("install is incomplete, missing: {missing:?}")]
    Incomplete {
        /// Inventory paths (relative to the prefix) that are missing.
        missing: Vec<String>,
    },
    /// Nothing to uninstall.
    #[error("no standalone MAKO Renderer install was found")]
    NotInstalled,
    /// Files exist but MAKO's installer has no ledger for them.
    #[error("the install is not managed by MAKO's installer")]
    NotManaged,
    /// A Decky-managed payload exists; MAKO's uninstaller would also delete
    /// Decky's files when it does not select them, so it is not run.
    #[error("a Decky-managed Renderer is present; refusing to uninstall")]
    DeckyPresent,
    /// The installed uninstaller (`bin/mako-installer`) is missing.
    #[error("the installed uninstaller is missing")]
    UninstallerMissing,
    /// The uninstaller finished but inventory files remain.
    #[error("files remain after uninstall: {remaining:?}")]
    UninstallIncomplete {
        /// Inventory paths (relative to the prefix) that still exist.
        remaining: Vec<String>,
    },
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> MakoInstallError + '_ {
    move |source| MakoInstallError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Result of a successful [`install_native`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    /// The version from the tarball's version file.
    pub version: String,
    /// The install prefix.
    pub prefix: PathBuf,
    /// Inventory scan after the install (nothing required is missing).
    pub files: InstalledFiles,
    /// State of `conf.toml`.
    pub config: ConfigStatus,
}

/// Result of a successful [`uninstall_native`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallReport {
    /// MAKO's configuration directory still exists (profiles were kept).
    pub configuration_kept: bool,
}

/// One line of a payload manifest or ownership ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ManifestEntry {
    sha256: String,
    path: PathBuf,
}

/// Parses `sha256sum` lines like MAKO's installer: 64 hex characters, two
/// spaces, a relative path without `..`; an empty manifest is an error.
/// Returns the 1-based number of the first bad line on failure.
fn parse_manifest(text: &str) -> Result<Vec<ManifestEntry>, usize> {
    let mut entries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let bad = index + 1;
        let (hash, path) = line.split_once("  ").ok_or(bad)?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad);
        }
        let path = Path::new(path);
        let safe = !path.as_os_str().is_empty()
            && path
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
            && path.components().any(|c| matches!(c, Component::Normal(_)));
        if !safe {
            return Err(bad);
        }
        entries.push(ManifestEntry {
            sha256: hash.to_ascii_lowercase(),
            path: path.components().collect(),
        });
    }
    if entries.is_empty() {
        return Err(1);
    }
    Ok(entries)
}

/// Removes the staging directory when dropped, whatever happened.
struct StagingGuard<'a>(&'a Path);

impl Drop for StagingGuard<'_> {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(self.0)
            && err.kind() != io::ErrorKind::NotFound
        {
            log::warn!("could not remove staging {}: {err}", self.0.display());
        }
    }
}

fn staging_is_usable(staging: &Path) -> Result<(), MakoInstallError> {
    match fs::read_dir(staging) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                Err(MakoInstallError::StagingNotEmpty(staging.to_path_buf()))
            } else {
                Ok(())
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(MakoInstallError::StagingNotEmpty(staging.to_path_buf())),
    }
}

/// Checks an extracted tarball before anything is run: required root files,
/// every manifest entry against its extracted file, and that the installer
/// script is the manifest's `bin/mako-installer`. Returns the version.
fn verify_payload(staging: &Path) -> Result<String, MakoInstallError> {
    for name in [INSTALLER_NAME, PAYLOAD_MANIFEST, VERSION_FILE] {
        if !exists(&staging.join(name)) {
            return Err(MakoInstallError::MissingFile(name.to_string()));
        }
    }
    let version_path = staging.join(VERSION_FILE);
    let version = fs::read_to_string(&version_path).map_err(io_err(&version_path))?;
    let version = version.trim().to_string();
    if !is_version_token(&version) {
        return Err(MakoInstallError::InvalidVersion);
    }
    let manifest_path = staging.join(PAYLOAD_MANIFEST);
    let text = fs::read_to_string(&manifest_path).map_err(io_err(&manifest_path))?;
    let entries =
        parse_manifest(&text).map_err(|line| MakoInstallError::InvalidManifest { line })?;
    for entry in &entries {
        let file = staging.join(&entry.path);
        let shown = entry.path.display().to_string();
        let is_plain = file.symlink_metadata().is_ok_and(|m| m.is_file());
        if !is_plain {
            return Err(MakoInstallError::MissingPayloadFile(shown));
        }
        if fsx::sha256_file(&file)? != entry.sha256 {
            return Err(MakoInstallError::PayloadMismatch(shown));
        }
    }
    let installer_entry = entries
        .iter()
        .find(|e| e.path == Path::new(inventory::INSTALLER))
        .ok_or_else(|| MakoInstallError::MissingPayloadFile(inventory::INSTALLER.to_string()))?;
    if fsx::sha256_file(&staging.join(INSTALLER_NAME))? != installer_entry.sha256 {
        return Err(MakoInstallError::InstallerMismatch);
    }
    Ok(version)
}

fn installer_spec(env: &MakoEnv, argv: Vec<String>) -> CommandSpec {
    let var = |k: &str, v: String| (k.to_string(), v);
    CommandSpec {
        argv,
        env: vec![
            var("HOME", normalized(&env.home).display().to_string()),
            var("XDG_CONFIG_HOME", env.config_home.display().to_string()),
            var("MAKO_INSTALL_PREFIX", env.prefix().display().to_string()),
            var(ASSUME_YES, "1".into()),
            var(NO_LAUNCH, "1".into()),
        ],
        timeout: env.installer_timeout,
    }
}

fn tail(text: &str, max: usize) -> String {
    let text = text.trim();
    let skip = text.chars().count().saturating_sub(max);
    text.chars().skip(skip).collect()
}

fn run_installer(runner: &dyn Runner, spec: &CommandSpec) -> Result<(), MakoInstallError> {
    let out = runner.run(spec)?;
    if out.success() {
        Ok(())
    } else {
        Err(MakoInstallError::InstallerFailed {
            code: out.code,
            stderr: tail(&out.stderr, 400),
        })
    }
}

fn relative_paths(entries: &[inventory::InventoryEntry]) -> Vec<String> {
    entries.iter().map(|e| e.path.to_string()).collect()
}

/// Installs the Renderer from a release tarball by running MAKO's own installer.
///
/// `tarball_path` must already be downloaded and verified (through
/// `fgsa_updater`). `staging_dir` must not exist or be empty; it is removed
/// afterwards, also on failure. Steps: refuse on a non-x86-64 host or when
/// [`policy`] is not `CanInstall`/`CanUpdate`; extract the tar.xz; check the
/// tarball's own SHA-256 manifest against the extracted files; run the
/// installer non-interactively (`MAKO_INSTALLER_ASSUME_YES=1`,
/// `MAKO_INSTALLER_NO_LAUNCH=1`) with a timeout; verify by inventory.
pub fn install_native(
    env: &MakoEnv,
    tarball_path: &Path,
    staging_dir: &Path,
    runner: &dyn Runner,
) -> Result<InstallReport, MakoInstallError> {
    if env.host_arch != HostArch::X86_64 {
        return Err(MakoInstallError::UnsupportedArchitecture(env.host_arch));
    }
    let detection = detect(env, Some(runner));
    match policy(&detection) {
        InstallPolicy::CanInstall | InstallPolicy::CanUpdate { .. } => {}
        refused => return Err(MakoInstallError::Refused(refused)),
    }
    staging_is_usable(staging_dir)?;

    let _cleanup = StagingGuard(staging_dir);
    extract::extract(ArchiveKind::TarXz, tarball_path, staging_dir, &[], "")?;
    let version = verify_payload(staging_dir)?;

    let installer = staging_dir.join(INSTALLER_NAME);
    set_executable(&installer)?;
    let spec = installer_spec(env, vec![installer.display().to_string()]);
    run_installer(runner, &spec)?;

    let prefix = env.prefix();
    let files = inventory::scan(&prefix);
    if !files.is_complete() {
        return Err(MakoInstallError::Incomplete {
            missing: relative_paths(&files.missing),
        });
    }
    Ok(InstallReport {
        version,
        prefix,
        files,
        config: ensure_default_config(env),
    })
}

fn set_executable(path: &Path) -> Result<(), MakoInstallError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(io_err(path))
}

/// Removes the standalone install by running its own uninstaller
/// (`bin/mako-installer --uninstall`), then verifies by inventory.
///
/// Profiles and `~/.config/mako-render` are kept unless `purge_configuration`
/// is set (the document says never to purge silently). Refuses when no
/// installer-managed standalone install exists or when a Decky-managed
/// Renderer is present, because MAKO's uninstaller also deletes Decky's files
/// when the layer manifest does not select them.
pub fn uninstall_native(
    env: &MakoEnv,
    runner: &dyn Runner,
    purge_configuration: bool,
) -> Result<UninstallReport, MakoInstallError> {
    let detection = detect(env, Some(runner));
    let managed = match detection.native() {
        Some(MakoInstall::Native { managed, .. }) => *managed,
        _ => return Err(MakoInstallError::NotInstalled),
    };
    if !managed {
        return Err(MakoInstallError::NotManaged);
    }
    let decky_payload = matches!(
        detection.decky(),
        Some(MakoInstall::DeckyManaged {
            payload_present: true,
            ..
        })
    );
    if decky_payload || detection.ownership == Some(LayerOwner::Decky) {
        return Err(MakoInstallError::DeckyPresent);
    }
    let prefix = env.prefix();
    let uninstaller = prefix.join(inventory::INSTALLER);
    if !exists(&uninstaller) {
        return Err(MakoInstallError::UninstallerMissing);
    }
    let mut argv = vec![uninstaller.display().to_string(), "--uninstall".into()];
    if purge_configuration {
        argv.push("--purge-configuration".into());
    }
    run_installer(runner, &installer_spec(env, argv))?;

    let remaining = inventory::scan(&prefix).present;
    if !remaining.is_empty() {
        return Err(MakoInstallError::UninstallIncomplete {
            remaining: relative_paths(&remaining),
        });
    }
    Ok(UninstallReport {
        configuration_kept: env.config_dir().exists(),
    })
}

// ---------------------------------------------------------------------------
// Lossless Scaling
// ---------------------------------------------------------------------------

/// Finds `Lossless Scaling/Lossless.dll` in the given Steam library roots
/// (each a directory containing `steamapps`). Detection only; the DLL is
/// needed just for the LSFG models and LS1 scaling (document section 11).
pub fn find_lossless_scaling(steam_library_dirs: &[impl AsRef<Path>]) -> Option<PathBuf> {
    steam_library_dirs
        .iter()
        .map(|dir| dir.as_ref().join(LOSSLESS_DLL))
        .find(|dll| exists(dll))
}
