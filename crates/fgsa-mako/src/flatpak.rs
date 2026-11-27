//! MAKO support for games and launchers that run as Flatpak apps.
//!
//! Two things make a Flatpak app MAKO-aware (`docs/upstream/mako.md`
//! section 8): MAKO's Vulkan-layer runtime extension must be installed for the
//! Freedesktop branch the app's runtime builds on (8.1), and the app needs a
//! set of per-app `flatpak override --user` entries (8.2) that expose MAKO's
//! files and environment to the sandbox. Removing the support undoes only the
//! entries this tool added (8.3); `flatpak override --reset` is never used.
//!
//! Every `flatpak` call goes through an injected [`Runner`]. The default
//! [`crate::install::HostCommandRunner`] routes it to the host when this
//! program is itself a Flatpak, so nothing here spawns a process directly.
//! Bundle files and the staging directory must be paths the host can see.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fgsa_core::hostenv::{CommandOutput, HostError};
use fgsa_updater::extract::{self, ExtractError};
use fgsa_updater::manifest::ArchiveKind;
use serde::{Deserialize, Serialize};

use crate::install::{CommandSpec, MakoEnv, Runner};

/// Id of MAKO's Vulkan-layer runtime extension.
pub const EXTENSION_ID: &str = "org.freedesktop.Platform.VulkanLayer.makorender";
/// Architecture of the extension bundles (the only one MAKO ships).
pub const EXTENSION_ARCH: &str = "x86_64";
/// Freedesktop runtime branches MAKO ships an extension bundle for.
pub const SUPPORTED_BRANCHES: [&str; 4] = ["23.08", "24.08", "25.08", "26.08"];
/// Where the extension is mounted inside the sandbox.
pub const EXTENSION_PREFIX: &str = "/usr/lib/extensions/vulkan/makorender";
/// Implicit-layer manifest directory of the extension inside the sandbox.
pub const IMPLICIT_LAYER_DIR: &str =
    "/usr/lib/extensions/vulkan/makorender/share/vulkan/implicit_layer.d";
/// App ids of launchers whose games start in a child environment; MAKO is
/// activated per game there, so only the launcher's own environment is cleared.
pub const PER_GAME_WRAPPER_APPS: [&str; 2] = ["com.heroicgameslauncher.hgl", "net.lutris.Lutris"];
/// App ids of the game launchers and runners MAKO supports: the per-game
/// launchers above, Steam and Bottles, and the Vulkan emulators the upstream
/// guide names for direct Flatpak use.
pub const RELEVANT_APPS: [&str; 8] = [
    "com.valvesoftware.Steam",
    "com.heroicgameslauncher.hgl",
    "net.lutris.Lutris",
    "com.usebottles.bottles",
    "org.DolphinEmu.dolphin-emu",
    "net.pcsx2.PCSX2",
    "net.rpcs3.RPCS3",
    "org.libretro.RetroArch",
];

/// The 13 variables MAKO's layer setup owns, in the order upstream clears them.
pub const LAYER_ENV_VARS: [&str; 13] = [
    "MAKO_CONFIG",
    "ENABLE_MAKO",
    "DISABLE_LSFG",
    "DISABLE_LSFGVK",
    "DISABLE_GAMESCOPE_WSI",
    "ENABLE_GAMESCOPE_WSI",
    "MAKO_DISABLE_HDR_EXPOSURE",
    "DXVK_HDR",
    "VK_IMPLICIT_LAYER_PATH",
    "VK_ADD_IMPLICIT_LAYER_PATH",
    "VKBASALT_CONFIG_FILE",
    "ENABLE_VKBASALT",
    "DISABLE_VKBASALT",
];

const QUERY_TIMEOUT: Duration = Duration::from_secs(60);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const RUNTIME_PREFIX: &str = "org.freedesktop.Platform/";
const VULKAN_LAYER_SECTION: &str = "[Extension org.freedesktop.Platform.VulkanLayer]";

// ---------------------------------------------------------------------------
// Errors and plain types
// ---------------------------------------------------------------------------

/// Errors from Flatpak operations.
#[derive(Debug, thiserror::Error)]
pub enum FlatpakError {
    /// The `flatpak` program is not available.
    #[error("flatpak is not available")]
    FlatpakMissing,
    /// Running a command failed before it produced an exit status.
    #[error("host command failed: {0}")]
    Host(HostError),
    /// A `flatpak` command exited unsuccessfully.
    #[error("flatpak command failed with {code:?}: {stderr}")]
    CommandFailed {
        /// The full command line.
        argv: Vec<String>,
        /// Exit code, `None` when killed by a signal.
        code: Option<i32>,
        /// Captured standard error.
        stderr: String,
    },
    /// The app's runtime does not map to a Freedesktop branch MAKO supports.
    #[error("unsupported runtime {runtime:?} for {app_id}")]
    UnsupportedRuntime {
        /// The app.
        app_id: String,
        /// Its runtime reference as `flatpak info --show-runtime` printed it.
        runtime: String,
    },
    /// A branch that MAKO has no extension for.
    #[error("unsupported runtime branch {0:?}")]
    UnsupportedBranch(String),
    /// The bundle file for a branch is not in the bundle directory.
    #[error("bundle file not found: {0}")]
    BundleMissing(PathBuf),
    /// The staging directory exists and is not empty.
    #[error("staging directory is not empty: {0}")]
    StagingNotEmpty(PathBuf),
    /// The recorded overrides belong to another app.
    #[error("recorded overrides are for {recorded}, not {requested}")]
    AppMismatch {
        /// The app the record was made for.
        recorded: String,
        /// The app the caller asked to undo.
        requested: String,
    },
    /// Extracting the Flatpak asset failed.
    #[error("extraction failed: {0}")]
    Extract(#[from] ExtractError),
    /// A local file operation failed.
    #[error("io error at {path}: {source}")]
    Io {
        /// The path involved.
        path: PathBuf,
        /// The error.
        source: io::Error,
    },
}

/// Which Flatpak installation an app lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Installation {
    /// The per-user installation.
    User,
    /// The system installation (any named installation other than `user`).
    System,
}

/// One installed Flatpak app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlatpakApp {
    /// Application id, e.g. `com.valvesoftware.Steam`.
    pub app_id: String,
    /// Display name.
    pub name: String,
    /// The app's branch.
    pub branch: String,
    /// The app's architecture.
    pub arch: String,
    /// The runtime reference the app uses, e.g. `org.freedesktop.Platform/x86_64/24.08`.
    pub runtime: String,
    /// Where it is installed.
    pub installation: Installation,
}

/// State of MAKO's runtime extension for the branch an app needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtensionStatus {
    /// No MAKO extension is installed.
    NotInstalled,
    /// The extension for the app's branch is installed.
    Installed {
        /// The installed branch (the same as the one the app needs).
        version: String,
    },
    /// Extensions are installed, but none for the branch the app needs.
    Mismatch {
        /// The branches that are installed, in ascending order.
        installed: Vec<String>,
        /// The branch the app needs.
        needed: String,
    },
}

/// One extension installed by [`install_extensions`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledExtension {
    /// The branch.
    pub branch: String,
    /// True when an existing installation was reinstalled in place.
    pub reinstalled: bool,
}

// ---------------------------------------------------------------------------
// Running flatpak
// ---------------------------------------------------------------------------

fn run(
    runner: &dyn Runner,
    args: &[&str],
    timeout: Duration,
) -> Result<(Vec<String>, CommandOutput), FlatpakError> {
    let mut argv = vec!["flatpak".to_string()];
    argv.extend(args.iter().map(|a| a.to_string()));
    let spec = CommandSpec {
        argv: argv.clone(),
        env: Vec::new(),
        timeout,
    };
    match runner.run(&spec) {
        Err(HostError::Io(err)) if err.kind() == io::ErrorKind::NotFound => {
            Err(FlatpakError::FlatpakMissing)
        }
        Err(err) => Err(FlatpakError::Host(err)),
        // The shell and `flatpak-spawn --host` report a missing program as 127.
        Ok(out) if out.code == Some(127) => Err(FlatpakError::FlatpakMissing),
        Ok(out) => Ok((argv, out)),
    }
}

fn run_ok(
    runner: &dyn Runner,
    args: &[&str],
    timeout: Duration,
) -> Result<CommandOutput, FlatpakError> {
    let (argv, out) = run(runner, args, timeout)?;
    if out.success() {
        Ok(out)
    } else {
        Err(FlatpakError::CommandFailed {
            argv,
            code: out.code,
            stderr: out.stderr,
        })
    }
}

/// True when `flatpak --version` runs successfully.
pub fn flatpak_available(runner: &dyn Runner) -> bool {
    matches!(run(runner, &["--version"], QUERY_TIMEOUT), Ok((_, out)) if out.success())
}

// ---------------------------------------------------------------------------
// App list
// ---------------------------------------------------------------------------

/// Lists installed apps (`flatpak list --app`), user and system installations.
pub fn list_apps(runner: &dyn Runner) -> Result<Vec<FlatpakApp>, FlatpakError> {
    let out = run_ok(
        runner,
        &[
            "list",
            "--app",
            "--columns=name,application,branch,arch,runtime,installation",
        ],
        QUERY_TIMEOUT,
    )?;
    Ok(parse_app_list(&out.stdout))
}

/// Parses the tab-separated `flatpak list --app` output of [`list_apps`].
/// Lines that do not carry an application id (empty lines, a header) are
/// skipped; a missing trailing column becomes empty.
pub fn parse_app_list(stdout: &str) -> Vec<FlatpakApp> {
    stdout
        .lines()
        .filter_map(|line| {
            let cols: Vec<&str> = line.split('\t').map(str::trim).collect();
            let app_id = *cols.get(1)?;
            if app_id.is_empty() || app_id.contains(char::is_whitespace) {
                return None;
            }
            let col = |i: usize| cols.get(i).copied().unwrap_or("").to_string();
            Some(FlatpakApp {
                app_id: app_id.to_string(),
                name: col(0),
                branch: col(2),
                arch: col(3),
                runtime: col(4),
                installation: if col(5) == "user" {
                    Installation::User
                } else {
                    Installation::System
                },
            })
        })
        .collect()
}

/// The apps among `apps` that are game launchers or runners MAKO supports
/// ([`RELEVANT_APPS`]), in their original order.
pub fn relevant_apps(apps: &[FlatpakApp]) -> Vec<&FlatpakApp> {
    apps.iter()
        .filter(|a| RELEVANT_APPS.contains(&a.app_id.as_str()))
        .collect()
}

/// True for launchers that activate MAKO per game (Heroic, Lutris).
pub fn is_per_game_wrapper(app_id: &str) -> bool {
    PER_GAME_WRAPPER_APPS.contains(&app_id)
}

// ---------------------------------------------------------------------------
// Runtime extension
// ---------------------------------------------------------------------------

fn extension_ref(branch: &str) -> String {
    format!("{EXTENSION_ID}/{EXTENSION_ARCH}/{branch}")
}

fn bundle_file_name(branch: &str) -> String {
    format!("{EXTENSION_ID}-{branch}.flatpak")
}

fn check_branch(branch: &str) -> Result<(), FlatpakError> {
    if SUPPORTED_BRANCHES.contains(&branch) {
        Ok(())
    } else {
        Err(FlatpakError::UnsupportedBranch(branch.to_string()))
    }
}

/// The Freedesktop branch whose MAKO extension `app_id` needs.
///
/// A runtime of `org.freedesktop.Platform/<arch>/<branch>` with a supported
/// branch decides it. Otherwise (KDE, GNOME and other derived runtimes) the
/// runtime's metadata names the inherited `VulkanLayer` extension branch.
pub fn needed_branch(runner: &dyn Runner, app_id: &str) -> Result<String, FlatpakError> {
    let out = run_ok(runner, &["info", "--show-runtime", app_id], QUERY_TIMEOUT)?;
    let runtime = out.stdout.trim().to_string();
    if let Some(rest) = runtime.strip_prefix(RUNTIME_PREFIX)
        && let Some(branch) = rest.rsplit('/').next()
        && SUPPORTED_BRANCHES.contains(&branch)
    {
        return Ok(branch.to_string());
    }
    let meta = run_ok(
        runner,
        &["info", "--show-metadata", &runtime],
        QUERY_TIMEOUT,
    )?;
    inherited_vulkan_layer_branch(&meta.stdout).ok_or(FlatpakError::UnsupportedRuntime {
        app_id: app_id.to_string(),
        runtime,
    })
}

/// Reads the supported branch from the `[Extension
/// org.freedesktop.Platform.VulkanLayer]` section of runtime metadata
/// (`version=` first, then each of the `;`-separated `versions=`).
pub fn inherited_vulkan_layer_branch(metadata: &str) -> Option<String> {
    let mut in_section = false;
    let mut values: BTreeMap<&str, &str> = BTreeMap::new();
    for line in metadata.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = line == VULKAN_LAYER_SECTION;
        } else if in_section && let Some((key, value)) = line.split_once('=') {
            values.insert(key.trim(), value.trim());
        }
    }
    let mut candidates: Vec<&str> = Vec::new();
    if let Some(v) = values.get("version") {
        candidates.push(v);
    }
    if let Some(vs) = values.get("versions") {
        candidates.extend(vs.split(';').map(str::trim));
    }
    candidates
        .into_iter()
        .find(|v| SUPPORTED_BRANCHES.contains(v))
        .map(str::to_string)
}

fn extension_installed(runner: &dyn Runner, branch: &str) -> Result<bool, FlatpakError> {
    let (_, out) = run(
        runner,
        &["info", "--user", &extension_ref(branch)],
        QUERY_TIMEOUT,
    )?;
    Ok(out.success())
}

/// Whether MAKO's extension for the branch `app_id` needs is installed
/// (`flatpak info --user <extension ref>`). When it is not, other installed
/// branches are reported as [`ExtensionStatus::Mismatch`].
pub fn extension_status(
    runner: &dyn Runner,
    app_id: &str,
) -> Result<ExtensionStatus, FlatpakError> {
    let needed = needed_branch(runner, app_id)?;
    if extension_installed(runner, &needed)? {
        return Ok(ExtensionStatus::Installed { version: needed });
    }
    let mut installed = Vec::new();
    for branch in SUPPORTED_BRANCHES {
        if branch != needed && extension_installed(runner, branch)? {
            installed.push(branch.to_string());
        }
    }
    Ok(if installed.is_empty() {
        ExtensionStatus::NotInstalled
    } else {
        ExtensionStatus::Mismatch { installed, needed }
    })
}

/// Installs (or reinstalls in place) the extension bundles for `needed`
/// branches from `bundle_dir`, an extracted MAKO Flatpak asset:
/// `flatpak install --user --noninteractive [--reinstall] <bundle>`.
/// All bundles are checked before the first install runs.
pub fn install_extensions(
    bundle_dir: &Path,
    needed: &[String],
    runner: &dyn Runner,
) -> Result<Vec<InstalledExtension>, FlatpakError> {
    let mut bundles = Vec::new();
    for branch in needed {
        check_branch(branch)?;
        let path = bundle_dir.join(bundle_file_name(branch));
        if !path.is_file() {
            return Err(FlatpakError::BundleMissing(path));
        }
        bundles.push((branch, path));
    }
    let mut done = Vec::new();
    for (branch, path) in bundles {
        let reinstalled = extension_installed(runner, branch)?;
        let path_text = path.display().to_string();
        let mut args = vec!["install", "--user", "--noninteractive"];
        if reinstalled {
            args.push("--reinstall");
        }
        args.push(&path_text);
        run_ok(runner, &args, INSTALL_TIMEOUT)?;
        done.push(InstalledExtension {
            branch: branch.clone(),
            reinstalled,
        });
    }
    Ok(done)
}

/// Extracts the MAKO Flatpak asset (a tar.xz holding the `.flatpak` bundles)
/// into `staging_dir`, installs the `needed` branches and removes the staging
/// directory again, also on failure. `staging_dir` must not exist or be empty.
pub fn install_extensions_from_archive(
    archive: &Path,
    staging_dir: &Path,
    needed: &[String],
    runner: &dyn Runner,
) -> Result<Vec<InstalledExtension>, FlatpakError> {
    match fs::read_dir(staging_dir) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(FlatpakError::StagingNotEmpty(staging_dir.to_path_buf()));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(FlatpakError::StagingNotEmpty(staging_dir.to_path_buf())),
    }
    let _cleanup = StagingGuard(staging_dir);
    extract::extract(ArchiveKind::TarXz, archive, staging_dir, &[], "")?;
    let dir = find_bundle_dir(staging_dir).unwrap_or_else(|| staging_dir.to_path_buf());
    install_extensions(&dir, needed, runner)
}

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

/// The directory below `root` (at most three levels deep) that holds the
/// bundle files; the asset may keep them at its root or in one folder.
fn find_bundle_dir(root: &Path) -> Option<PathBuf> {
    fn is_bundle(name: &str) -> bool {
        name.starts_with(EXTENSION_ID) && name.ends_with(".flatpak")
    }
    fn walk(dir: &Path, depth: u32) -> Option<PathBuf> {
        let mut subdirs = Vec::new();
        for entry in fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                subdirs.push(path);
            } else if is_bundle(&entry.file_name().to_string_lossy()) {
                return Some(dir.to_path_buf());
            }
        }
        if depth == 0 {
            return None;
        }
        subdirs.sort();
        subdirs.iter().find_map(|d| walk(d, depth - 1))
    }
    walk(root, 3)
}

/// Uninstalls MAKO's extension for `branch`:
/// `flatpak uninstall --user --noninteractive <extension ref>`.
pub fn uninstall_extension(runner: &dyn Runner, branch: &str) -> Result<(), FlatpakError> {
    check_branch(branch)?;
    run_ok(
        runner,
        &[
            "uninstall",
            "--user",
            "--noninteractive",
            &extension_ref(branch),
        ],
        INSTALL_TIMEOUT,
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-app overrides
// ---------------------------------------------------------------------------

/// Access mode of a `--filesystem` entry. Ordered by what it grants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FsMode {
    /// `:ro`
    ReadOnly,
    /// `:rw` (the default when no mode is written)
    ReadWrite,
    /// `:create`
    Create,
}

impl FsMode {
    fn suffix(self) -> &'static str {
        match self {
            Self::ReadOnly => "ro",
            Self::ReadWrite => "rw",
            Self::Create => "create",
        }
    }
}

/// What an environment override says about a variable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnvValue {
    /// `--env=NAME=<value>`
    Set(String),
    /// `--unset-env=NAME`
    Unset,
}

/// One override entry MAKO needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverrideEntry {
    /// A filesystem permission.
    Filesystem {
        /// Absolute host path.
        path: String,
        /// Required access.
        mode: FsMode,
    },
    /// An environment variable.
    Env {
        /// Variable name.
        name: String,
        /// Required state.
        value: EnvValue,
    },
}

/// The host paths MAKO's overrides expose to a Flatpak app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverridePaths {
    /// The user's home directory (to read `~/` spellings back).
    pub home: PathBuf,
    /// The XDG config home (to read `xdg-config/` spellings back).
    pub config_home: PathBuf,
    /// MAKO's config directory, granted read-write; `conf.toml` lives in it.
    pub config_dir: PathBuf,
    /// Directory holding `Lossless.dll`, granted read-only.
    pub dll_dir: PathBuf,
    /// The launcher script the sandbox must be able to run, granted read-only.
    pub wrapper: PathBuf,
    /// MAKO's Gamescope WSI compatibility manifest directory, read-only.
    pub gamescope_wsi_dir: PathBuf,
    /// vkBasalt's config directory, read-write.
    pub vkbasalt_dir: PathBuf,
}

impl OverridePaths {
    /// The standard paths for `env`. `dll_dir` is the parent directory of the
    /// configured Lossless Scaling DLL; it defaults to Steam's
    /// `~/.local/share/Steam/steamapps/common`. The wrapper is
    /// `~/.local/bin/mako-launch`, the launcher this tool uses.
    pub fn from_env(env: &MakoEnv, dll_dir: Option<PathBuf>) -> Self {
        Self {
            home: env.home.clone(),
            config_home: env.config_home.clone(),
            config_dir: env.config_dir(),
            dll_dir: dll_dir
                .unwrap_or_else(|| env.home.join(".local/share/Steam/steamapps/common")),
            wrapper: env.home.join(".local/bin/mako-launch"),
            gamescope_wsi_dir: env
                .home
                .join(".local/share/mako-render/vulkan/gamescope_wsi_compatibility.d"),
            vkbasalt_dir: env.config_home.join("vkBasalt"),
        }
    }

    fn data_home(&self) -> PathBuf {
        self.home.join(".local/share")
    }

    /// Brings a path as `flatpak override --show` spells it (`~/…`,
    /// `xdg-config/…`, `xdg-data/…`, absolute) to a comparable absolute form.
    fn normalize(&self, spelled: &str) -> String {
        let expanded = if let Some(rest) = spelled.strip_prefix("~/") {
            self.home.join(rest)
        } else if spelled == "~" {
            self.home.clone()
        } else if let Some(rest) = spelled.strip_prefix("xdg-config/") {
            self.config_home.join(rest)
        } else if let Some(rest) = spelled.strip_prefix("xdg-data/") {
            self.data_home().join(rest)
        } else {
            PathBuf::from(spelled)
        };
        let text = expanded.display().to_string();
        match text.trim_end_matches('/') {
            "" => "/".to_string(),
            trimmed => trimmed.to_string(),
        }
    }
}

/// The override entries MAKO needs for `app_id`, in the order they are applied:
/// five filesystem entries, then the environment. Heroic and Lutris only get
/// the 13 layer variables cleared; every other app gets MAKO activated
/// (section 8.2).
pub fn required_entries(app_id: &str, paths: &OverridePaths) -> Vec<OverrideEntry> {
    let display = |p: &Path| p.display().to_string();
    let fs_entry = |path: &Path, mode| OverrideEntry::Filesystem {
        path: display(path),
        mode,
    };
    let mut entries = vec![
        fs_entry(&paths.config_dir, FsMode::ReadWrite),
        fs_entry(&paths.dll_dir, FsMode::ReadOnly),
        fs_entry(&paths.wrapper, FsMode::ReadOnly),
        fs_entry(&paths.gamescope_wsi_dir, FsMode::ReadOnly),
        fs_entry(&paths.vkbasalt_dir, FsMode::ReadWrite),
    ];
    let set = |name: &str, value: &str| OverrideEntry::Env {
        name: name.to_string(),
        value: EnvValue::Set(value.to_string()),
    };
    let unset = |name: &str| OverrideEntry::Env {
        name: name.to_string(),
        value: EnvValue::Unset,
    };
    if is_per_game_wrapper(app_id) {
        entries.extend(LAYER_ENV_VARS.iter().map(|name| unset(name)));
    } else {
        entries.extend([
            set(
                "MAKO_CONFIG",
                &display(&paths.config_dir.join(crate::config::CONF_FILE)),
            ),
            set("ENABLE_MAKO", "1"),
            set("DISABLE_LSFG", "1"),
            set("DISABLE_LSFGVK", "1"),
            set("DISABLE_GAMESCOPE_WSI", "1"),
            unset("ENABLE_GAMESCOPE_WSI"),
            set("MAKO_DISABLE_HDR_EXPOSURE", "1"),
            unset("DXVK_HDR"),
            unset("VKBASALT_CONFIG_FILE"),
            unset("ENABLE_VKBASALT"),
            set("DISABLE_VKBASALT", "1"),
            set("VK_IMPLICIT_LAYER_PATH", IMPLICIT_LAYER_DIR),
            unset("VK_ADD_IMPLICIT_LAYER_PATH"),
        ]);
    }
    entries
}

/// Which of MAKO's required entries an app's user overrides already have.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OverrideStatus {
    /// Required entries that are in place.
    pub present: Vec<OverrideEntry>,
    /// Required entries that are absent (or denied / weaker than required).
    pub missing: Vec<OverrideEntry>,
}

impl OverrideStatus {
    /// True when every required entry is in place.
    pub fn is_complete(&self) -> bool {
        self.missing.is_empty()
    }

    /// True when at least one required entry is in place.
    pub fn is_partial(&self) -> bool {
        !self.present.is_empty() && !self.missing.is_empty()
    }
}

/// A parsed `flatpak override --user --show <app>`.
#[derive(Debug, Default)]
struct Overrides {
    /// Filesystem entries: normalized path -> mode, `None` when denied.
    filesystems: BTreeMap<String, Option<FsMode>>,
    env: BTreeMap<String, String>,
    unset: BTreeSet<String>,
}

impl Overrides {
    fn parse(text: &str, paths: &OverridePaths) -> Self {
        let mut parsed = Self::default();
        let mut section = "";
        let mut raw_env: Vec<(&str, &str)> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                section = line;
            } else if section == "[Context]" {
                if let Some(list) = line.strip_prefix("filesystems=") {
                    for entry in list.split(';').map(str::trim).filter(|e| !e.is_empty()) {
                        let (denied, entry) = match entry.strip_prefix('!') {
                            Some(rest) => (true, rest),
                            None => (false, entry),
                        };
                        let (path, mode) = split_mode(entry);
                        let mode = if denied { None } else { Some(mode) };
                        parsed.filesystems.insert(paths.normalize(path), mode);
                    }
                } else if let Some(list) = line.strip_prefix("unset-environment=") {
                    parsed.unset.extend(
                        list.split(';')
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_string),
                    );
                }
            } else if section == "[Environment]"
                && let Some((key, value)) = line.split_once('=')
            {
                raw_env.push((key, value));
            }
        }
        // Flatpak writes `--unset-env` both as an empty [Environment] entry and
        // as [Context] unset-environment; the latter wins.
        for (key, value) in raw_env {
            if !parsed.unset.contains(key) {
                parsed.env.insert(key.to_string(), value.to_string());
            }
        }
        parsed
    }

    fn env_state(&self, name: &str) -> Option<EnvValue> {
        if self.unset.contains(name) {
            Some(EnvValue::Unset)
        } else {
            self.env.get(name).map(|v| EnvValue::Set(v.clone()))
        }
    }

    /// What exists for a required entry: `Ok(())` when it is satisfied,
    /// otherwise the previous user state to remember (`None` for nothing).
    fn check(&self, entry: &OverrideEntry, paths: &OverridePaths) -> Result<(), Previous> {
        match entry {
            OverrideEntry::Filesystem { path, mode } => {
                match self.filesystems.get(&paths.normalize(path)) {
                    Some(Some(have)) if have >= mode => Ok(()),
                    Some(Some(have)) => Err(Previous::Fs(Some(*have))),
                    Some(None) | None => Err(Previous::Fs(None)),
                }
            }
            OverrideEntry::Env { name, value } => match self.env_state(name) {
                Some(have) if &have == value => Ok(()),
                other => Err(Previous::Env(other)),
            },
        }
    }
}

enum Previous {
    Fs(Option<FsMode>),
    Env(Option<EnvValue>),
}

fn split_mode(entry: &str) -> (&str, FsMode) {
    for (suffix, mode) in [
        (":ro", FsMode::ReadOnly),
        (":rw", FsMode::ReadWrite),
        (":create", FsMode::Create),
    ] {
        if let Some(path) = entry.strip_suffix(suffix) {
            return (path, mode);
        }
    }
    (entry, FsMode::ReadWrite)
}

fn read_overrides(
    runner: &dyn Runner,
    app_id: &str,
    paths: &OverridePaths,
) -> Result<Overrides, FlatpakError> {
    let out = run_ok(
        runner,
        &["override", "--user", "--show", app_id],
        QUERY_TIMEOUT,
    )?;
    Ok(Overrides::parse(&out.stdout, paths))
}

/// Reads `flatpak override --user --show <app>` and reports which of MAKO's
/// required entries are present. `~/…` and absolute spellings of a path are
/// equal; a `!`-denied path does not count.
pub fn override_status(
    runner: &dyn Runner,
    app_id: &str,
    paths: &OverridePaths,
) -> Result<OverrideStatus, FlatpakError> {
    let current = read_overrides(runner, app_id, paths)?;
    let mut status = OverrideStatus::default();
    for entry in required_entries(app_id, paths) {
        match current.check(&entry, paths) {
            Ok(()) => status.present.push(entry),
            Err(_) => status.missing.push(entry),
        }
    }
    Ok(status)
}

/// A filesystem entry this tool added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedFilesystem {
    /// Host path as passed to `--filesystem`.
    pub path: String,
    /// The mode that was applied.
    pub mode: FsMode,
    /// A weaker mode the user already had for the path; undo restores it.
    pub previous_mode: Option<FsMode>,
}

/// An environment entry this tool added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedEnv {
    /// Variable name.
    pub name: String,
    /// The state that was applied.
    pub value: EnvValue,
    /// A different state the user already had; undo restores it.
    pub previous: Option<EnvValue>,
}

/// Record of the override entries [`apply_overrides`] added, kept so that
/// [`remove_overrides`] can undo exactly those and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AppliedOverrides {
    /// The app the entries belong to.
    pub app_id: String,
    /// Filesystem entries added.
    pub filesystem: Vec<AppliedFilesystem>,
    /// Environment entries added.
    pub environment: Vec<AppliedEnv>,
}

impl AppliedOverrides {
    /// True when nothing was added (everything was already there).
    pub fn is_empty(&self) -> bool {
        self.filesystem.is_empty() && self.environment.is_empty()
    }
}

fn override_arg(runner: &dyn Runner, app_id: &str, arg: &str) -> Result<(), FlatpakError> {
    run_ok(runner, &["override", "--user", arg, app_id], QUERY_TIMEOUT).map(|_| ())
}

fn fs_arg(path: &str, mode: FsMode) -> String {
    format!("--filesystem={path}:{}", mode.suffix())
}

fn env_arg(name: &str, value: &EnvValue) -> String {
    match value {
        EnvValue::Set(v) => format!("--env={name}={v}"),
        EnvValue::Unset => format!("--unset-env={name}"),
    }
}

/// Adds the entries of [`required_entries`] that the app's user overrides do
/// not already have, with `flatpak override --user <arg> <app>`, and records
/// the ones it added. Entries the user already had are neither re-applied nor
/// recorded. When a command fails, the entries added so far are undone (best
/// effort) and the error is returned.
pub fn apply_overrides(
    runner: &dyn Runner,
    app_id: &str,
    paths: &OverridePaths,
) -> Result<AppliedOverrides, FlatpakError> {
    let current = read_overrides(runner, app_id, paths)?;
    let mut applied = AppliedOverrides {
        app_id: app_id.to_string(),
        ..AppliedOverrides::default()
    };
    for entry in required_entries(app_id, paths) {
        let Err(previous) = current.check(&entry, paths) else {
            continue;
        };
        let result = match (&entry, previous) {
            (OverrideEntry::Filesystem { path, mode }, Previous::Fs(previous_mode)) => {
                let result = override_arg(runner, app_id, &fs_arg(path, *mode));
                if result.is_ok() {
                    applied.filesystem.push(AppliedFilesystem {
                        path: path.clone(),
                        mode: *mode,
                        previous_mode,
                    });
                }
                result
            }
            (OverrideEntry::Env { name, value }, Previous::Env(previous)) => {
                let result = override_arg(runner, app_id, &env_arg(name, value));
                if result.is_ok() {
                    applied.environment.push(AppliedEnv {
                        name: name.clone(),
                        value: value.clone(),
                        previous,
                    });
                }
                result
            }
            _ => Ok(()),
        };
        if let Err(err) = result {
            if let Err(undo_err) = remove_overrides(runner, app_id, &applied) {
                log::warn!("could not roll back overrides for {app_id}: {undo_err}");
            }
            return Err(err);
        }
    }
    Ok(applied)
}

/// Undoes the recorded entries, and only those (never `flatpak override
/// --reset`): `--nofilesystem=<path>` per filesystem entry, then
/// `--unset-env=<name>` per environment entry. Where the user had a different
/// value before, that value is put back instead. All entries are attempted;
/// the first failure is returned afterwards.
pub fn remove_overrides(
    runner: &dyn Runner,
    app_id: &str,
    applied: &AppliedOverrides,
) -> Result<(), FlatpakError> {
    if applied.app_id != app_id {
        return Err(FlatpakError::AppMismatch {
            recorded: applied.app_id.clone(),
            requested: app_id.to_string(),
        });
    }
    let mut first_error = None;
    let mut attempt = |arg: String| {
        if let Err(err) = override_arg(runner, app_id, &arg)
            && first_error.is_none()
        {
            first_error = Some(err);
        }
    };
    for entry in &applied.filesystem {
        attempt(match entry.previous_mode {
            Some(mode) => fs_arg(&entry.path, mode),
            None => format!("--nofilesystem={}", entry.path),
        });
    }
    for entry in &applied.environment {
        attempt(match &entry.previous {
            Some(previous) => env_arg(&entry.name, previous),
            None => format!("--unset-env={}", entry.name),
        });
    }
    first_error.map_or(Ok(()), Err)
}
