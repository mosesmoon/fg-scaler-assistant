//! Update checks, the update flow and MAKO's initial configuration.
//!
//! The target version is always the one pinned in our manifest; GitHub is only
//! consulted to tell the user that something newer exists (renderer tags
//! `render-v*` only: the repository's "latest" release is a plugin tag).
//! Installing goes through [`crate::install::install_native`], which runs
//! MAKO's own installer, so an update leaves the previous install in place as
//! far as that installer allows.
//!
//! MAKO's standalone installer creates no `conf.toml` (document section 2.6),
//! and no profile named `mako` exists until MAKO's UI creates it. This tool
//! installs MAKO for the user, so [`ensure_initial_config`] writes the file
//! itself, in the shape MAKO Decky generates, and [`ensure_default_profile`]
//! copes with files that have no `mako` profile.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fgsa_core::fsx::{self, FsError, ValidatedWriteError};
use fgsa_core::hostenv::HostError;
use fgsa_updater::fetch::{self, FetchError, Opener};
use fgsa_updater::github::Release;
use fgsa_updater::manifest::{Asset, ComponentEntry};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value, value};

use crate::config::{CONF_FILE, DEFAULT_PROFILE_NAME, MakoConfig};
use crate::install::{
    self, CommandSpec, Detection, InstallPolicy, MakoEnv, MakoInstall, MakoInstallError, Runner,
    SYSTEM_PACKAGE,
};
use crate::settings::{self, Generation, SettingValue};
use crate::version::{MakoVersion, installed_version};

/// Directory (below the app data dir) the tarball is downloaded into.
const DOWNLOAD_DIR: &str = "mako-download";
/// Directory (below the app data dir) the tarball is extracted into.
const STAGING_DIR: &str = "mako-staging";
const VALIDATE_TIMEOUT: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

/// A system package manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageManager {
    /// Arch Linux `pacman` (the only system package MAKO publishes).
    Pacman,
}

/// Who manages an install this tool must not touch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedBy {
    /// The system package: update it through the package manager.
    SystemPackage {
        /// The package name (`mako-renderer-bin`).
        package: &'static str,
        /// The package manager that owns it.
        manager: PackageManager,
        /// The installed version, when known.
        installed: Option<MakoVersion>,
    },
    /// A Decky plugin.
    Decky {
        /// Which plugin.
        plugin: install::DeckyPlugin,
        /// The installed version, when known.
        installed: Option<MakoVersion>,
    },
}

/// How the installed Renderer compares with the manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    /// Nothing is installed.
    NotInstalled {
        /// This tool may install it (the manifest has a native asset).
        can_install: bool,
    },
    /// The installed version is the manifest's, or newer, and GitHub has
    /// nothing newer than that.
    UpToDate,
    /// The manifest pins a newer version than the one installed.
    UpdateAvailable {
        /// The installed version; `None` when it could not be determined.
        installed: Option<MakoVersion>,
        /// The manifest's pinned version.
        target: MakoVersion,
    },
    /// GitHub has a newer renderer than the manifest pins. Informational:
    /// never installed automatically.
    NewerUpstream {
        /// The newest `render-v*` release.
        latest: MakoVersion,
    },
    /// The install is managed by someone else; do not touch it.
    ManagedElsewhere {
        /// Who.
        by: ManagedBy,
    },
    /// Detection found a state in which this tool must not write.
    Blocked {
        /// The reason.
        policy: InstallPolicy,
    },
    /// The manifest's own version string is not a version (a manifest bug).
    ManifestVersionInvalid {
        /// The text found.
        version: String,
    },
}

/// The manifest's asset for a kind (`when.kind`), e.g. `native` or `flatpak`.
fn asset_of_kind<'a>(component: &'a ComponentEntry, kind: &str) -> Option<&'a Asset> {
    component.assets.iter().find(|asset| {
        asset
            .when
            .as_ref()
            .and_then(|when| when.get("kind"))
            .is_some_and(|k| k == kind)
    })
}

/// The native tarball asset (`when.kind == "native"`).
pub fn native_asset(component: &ComponentEntry) -> Option<&Asset> {
    asset_of_kind(component, "native")
}

/// The Flatpak game-runtime bundle (`when.kind == "flatpak"`) that matches
/// the installed renderer, or `None` when the installed version differs from
/// the manifest's (the bundle must be of the same release as the renderer) or
/// the manifest has none. Installing it is a later task.
pub fn flatpak_asset<'a>(
    component: &'a ComponentEntry,
    installed: &MakoVersion,
) -> Option<&'a Asset> {
    let pinned = MakoVersion::parse(&component.version)?;
    if pinned != *installed {
        return None;
    }
    asset_of_kind(component, "flatpak")
}

/// The newest published renderer release: tags `render-v*` only, drafts and
/// pre-releases dropped.
pub fn latest_render_version(releases: &[Release]) -> Option<MakoVersion> {
    releases
        .iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| MakoVersion::from_render_tag(&r.tag))
        .max()
}

fn install_version(install: &MakoInstall) -> Option<MakoVersion> {
    match install {
        MakoInstall::Native { version, .. }
        | MakoInstall::SystemPackage { version }
        | MakoInstall::DeckyManaged { version, .. } => {
            version.as_deref().and_then(MakoVersion::parse)
        }
    }
}

/// Compares the installed Renderer with the manifest and, when given, the
/// GitHub release list (`releases` is `None` when offline).
pub fn check(
    detection: &Detection,
    component: &ComponentEntry,
    releases: Option<&[Release]>,
) -> UpdateStatus {
    match install::policy(detection) {
        InstallPolicy::CanInstall => UpdateStatus::NotInstalled {
            can_install: native_asset(component).is_some(),
        },
        InstallPolicy::CanUpdate { installed } => {
            let Some(target) = MakoVersion::parse(&component.version) else {
                return UpdateStatus::ManifestVersionInvalid {
                    version: component.version.clone(),
                };
            };
            let installed = installed.as_deref().and_then(MakoVersion::parse);
            match installed {
                Some(installed) if installed >= target => {
                    let latest = releases.and_then(latest_render_version);
                    match latest {
                        Some(latest) if latest > installed => {
                            UpdateStatus::NewerUpstream { latest }
                        }
                        _ => UpdateStatus::UpToDate,
                    }
                }
                _ => UpdateStatus::UpdateAvailable { installed, target },
            }
        }
        InstallPolicy::ManagedBySystemPackage { .. } => UpdateStatus::ManagedElsewhere {
            by: ManagedBy::SystemPackage {
                package: SYSTEM_PACKAGE,
                manager: PackageManager::Pacman,
                installed: detection.system().and_then(install_version),
            },
        },
        InstallPolicy::ManagedByDecky { plugin } => UpdateStatus::ManagedElsewhere {
            by: ManagedBy::Decky {
                plugin,
                installed: detection.decky().and_then(install_version),
            },
        },
        policy @ (InstallPolicy::Conflict { .. } | InstallPolicy::UnknownOwner) => {
            UpdateStatus::Blocked { policy }
        }
    }
}

// ---------------------------------------------------------------------------
// Update
// ---------------------------------------------------------------------------

/// Errors of [`update_native`] before the install is committed.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// The manifest component has no `native` asset.
    #[error("the manifest has no native asset for the renderer")]
    NoNativeAsset,
    /// The manifest's version is not a version.
    #[error("the manifest version is invalid: {0}")]
    InvalidManifestVersion(String),
    /// Downloading or verifying the tarball failed.
    #[error("download failed: {0}")]
    Download(#[from] FetchError),
    /// A local directory could not be prepared.
    #[error("io error at {path}: {source}")]
    Io {
        /// The path involved.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// Installing failed; the previous install is as MAKO's installer left it.
    #[error(transparent)]
    Install(#[from] MakoInstallError),
}

/// What [`update_native`] reports to its caller.
#[derive(Debug)]
pub struct UpdateReport {
    /// The version before (`None` when nothing, or no version, was found).
    pub from: Option<MakoVersion>,
    /// The version now installed.
    pub to: MakoVersion,
    /// The install prefix.
    pub prefix: PathBuf,
    /// The initial configuration step. The Renderer is installed whatever
    /// this says; a failure here can be retried with [`ensure_initial_config`].
    pub config: Result<ConfigInit, ConfigInitError>,
}

/// Progress of [`update_native`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateProgress {
    /// Downloading the tarball.
    Downloading {
        /// Bytes received.
        done: u64,
        /// Bytes expected.
        total: u64,
    },
    /// Running MAKO's installer.
    Installing,
    /// Creating the initial configuration.
    Configuring,
}

/// Removes a file when dropped.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_file(&self.0)
            && err.kind() != io::ErrorKind::NotFound
        {
            log::warn!("could not remove {}: {err}", self.0.display());
        }
    }
}

/// Installs or updates the standalone Renderer to the manifest's version.
///
/// Refuses (before downloading) when the host or the detected state does not
/// allow it. Downloads the `native` asset into `<data_dir>/mako-download`
/// verifying size and SHA-256, installs it through MAKO's own installer using
/// `<data_dir>/mako-staging` as staging (a stale one is removed first), then
/// creates the initial configuration when missing. `data_dir` is the app data
/// directory.
pub fn update_native(
    env: &MakoEnv,
    component: &ComponentEntry,
    data_dir: &Path,
    opener: &dyn Opener,
    runner: &dyn Runner,
    progress: &mut dyn FnMut(UpdateProgress),
) -> Result<UpdateReport, UpdateError> {
    let asset = native_asset(component).ok_or(UpdateError::NoNativeAsset)?;
    let target = MakoVersion::parse(&component.version)
        .ok_or_else(|| UpdateError::InvalidManifestVersion(component.version.clone()))?;

    if env.host_arch != install::HostArch::X86_64 {
        return Err(MakoInstallError::UnsupportedArchitecture(env.host_arch).into());
    }
    let detection = install::detect(env, Some(runner));
    match install::policy(&detection) {
        InstallPolicy::CanInstall | InstallPolicy::CanUpdate { .. } => {}
        refused => return Err(MakoInstallError::Refused(refused).into()),
    }
    let from = installed_version(&detection);

    let download_dir = data_dir.join(DOWNLOAD_DIR);
    let tarball = fetch::download_with(
        opener,
        &asset.url,
        &download_dir,
        asset.size,
        &asset.sha256,
        &mut |done, total| progress(UpdateProgress::Downloading { done, total }),
    )?;
    let _tarball_cleanup = RemoveOnDrop(tarball.clone());

    let staging = data_dir.join(STAGING_DIR);
    match fs::remove_dir_all(&staging) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(UpdateError::Io {
                path: staging,
                source,
            });
        }
    }
    progress(UpdateProgress::Installing);
    let report = install::install_native(env, &tarball, &staging, runner)?;

    progress(UpdateProgress::Configuring);
    let config = ensure_initial_config(env, runner);
    Ok(UpdateReport {
        from,
        to: MakoVersion::parse(&report.version).unwrap_or(target),
        prefix: report.prefix,
        config,
    })
}

// ---------------------------------------------------------------------------
// Initial configuration
// ---------------------------------------------------------------------------

/// What [`ensure_initial_config`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigInit {
    /// `conf.toml` was written and MAKO accepted it.
    Created {
        /// The file.
        path: PathBuf,
    },
    /// `conf.toml` already exists; it was not read or changed.
    AlreadyExists {
        /// The file.
        path: PathBuf,
    },
}

/// Errors of [`ensure_initial_config`]. Nothing is left behind on failure.
#[derive(Debug, thiserror::Error)]
pub enum ConfigInitError {
    /// No `mako-cli` was found to validate the file with, so none was written.
    #[error("mako-cli not found; configuration not written")]
    ValidatorMissing,
    /// `mako-cli` could not be run.
    #[error("cannot run mako-cli: {0}")]
    Runner(#[source] HostError),
    /// `mako-cli validate` rejected the file.
    #[error("MAKO rejected the initial configuration: {details}")]
    Rejected {
        /// What `mako-cli` printed.
        details: String,
    },
    /// Writing the file failed.
    #[error(transparent)]
    Fs(#[from] FsError),
}

/// Profile keys of document section 6.3 in schema order (`name` first and the
/// unset `active_in`/`gpu` left out). The values come from
/// [`settings::defaults`], the engine defaults.
const PROFILE_KEYS: &[&str] = &[
    "frame_generation_provisioned",
    "frame_generation_enabled",
    "frame_generation_model",
    "mako_fg_mode",
    "multiplier",
    "adaptive",
    "adaptive_max_multiplier",
    "target_fps",
    "adaptive_target_refresh_rate",
    "adaptive_auto_base_fps_cap",
    "adaptive_fractional_real_frame_priority",
    "adaptive_stable_cadence",
    "gamescope_vrr_mode",
    "base_fps_cap",
    "frame_generation_refresh_threshold",
    "dynamic_cadence_recovery",
    "dynamic_cadence_probe_interval_seconds",
    "gpu_headroom_percent",
    "flow_scale",
    "performance_mode",
    "ultra_performance",
    "scaling_enabled",
    "scaling_method",
    "scaling_factor",
    "scaling_sharpness",
    "scaling_supersampling",
    "hdr_quality",
    "swapchain_image_count_compatibility",
    "mailbox_presentation_compatibility",
    "pacing",
];

fn toml_value(value: &SettingValue) -> Value {
    match value {
        SettingValue::Bool(b) => Value::from(*b),
        SettingValue::Int(i) => Value::from(*i),
        SettingValue::Float(f) => Value::from(*f),
        SettingValue::Str(s) => Value::from(s.as_str()),
    }
}

fn key_generation(key: &str) -> Generation {
    match key {
        // MAKO FG is the 5.0 model; older renderers only know Lossless Scaling.
        "frame_generation_model" => Generation::V5_0,
        _ => settings::field(key).map_or(Generation::V4_0, |f| f.min_generation),
    }
}

/// The text of the initial `conf.toml`: the shape MAKO Decky generates
/// (document section 2.6), with keys the given renderer generation does not
/// know left out.
///
/// `version = 2`, `current_profile = "mako"`, `[global]` with
/// `allow_fp16 = true` (and `dll` when given), and one `[[profile]]` named
/// `mako` without `active_in` holding every field of section 6.3 at the
/// engine default. Without `active_in` the profile matches no game; it is the
/// template new per-game profiles are copied from.
pub fn initial_config_text(generation: Generation, dll: Option<&Path>) -> String {
    let defaults = settings::defaults();
    let mut doc = DocumentMut::new();
    doc["version"] = value(2);
    doc["current_profile"] = value(DEFAULT_PROFILE_NAME);

    let mut global = Table::new();
    if let Some(dll) = dll {
        global["dll"] = value(dll.to_string_lossy().into_owned());
    }
    global["allow_fp16"] = value(true);
    doc["global"] = Item::Table(global);

    let mut profile = Table::new();
    profile["name"] = value(DEFAULT_PROFILE_NAME);
    for key in PROFILE_KEYS {
        if key_generation(key) > generation {
            continue;
        }
        let item = match defaults.get(*key) {
            Some(default) => toml_value(default),
            None => Value::from("none"),
        };
        profile[*key] = Item::Value(item);
    }
    let mut profiles = ArrayOfTables::new();
    profiles.push(profile);
    doc["profile"] = Item::ArrayOfTables(profiles);
    doc.to_string()
}

/// The `mako-cli` to validate with: the standalone one, then the Decky one,
/// then the system one.
fn find_cli(env: &MakoEnv) -> Option<PathBuf> {
    let prefix = env.prefix();
    [
        prefix.join("bin/mako-cli"),
        prefix.join("share/mako-render/bin/mako-cli"),
        env.root.join("usr/bin/mako-cli"),
    ]
    .into_iter()
    .find(|path| path.metadata().is_ok_and(|m| m.is_file()))
}

/// Creates MAKO's `conf.toml` when it does not exist; never touches an
/// existing one.
///
/// The file is [`initial_config_text`] for the installed generation (5.0 when
/// the version is unknown), written through `fgsa_core::fsx::write_validated`
/// with `mako-cli validate -c <conf>` run through `runner`. When validation
/// fails, or `mako-cli` cannot be run or found, no file (and no new config
/// directory) is left behind.
pub fn ensure_initial_config(
    env: &MakoEnv,
    runner: &dyn Runner,
) -> Result<ConfigInit, ConfigInitError> {
    ensure_initial_config_with_dll(env, runner, None)
}

/// [`ensure_initial_config`] with a detected `Lossless.dll` recorded in `[global]`.
pub fn ensure_initial_config_with_dll(
    env: &MakoEnv,
    runner: &dyn Runner,
    dll: Option<&Path>,
) -> Result<ConfigInit, ConfigInitError> {
    let dir = env.config_dir();
    let path = dir.join(CONF_FILE);
    if path.symlink_metadata().is_ok() {
        return Ok(ConfigInit::AlreadyExists { path });
    }
    let cli = find_cli(env).ok_or(ConfigInitError::ValidatorMissing)?;
    let generation =
        installed_version(&install::detect(env, None)).map_or(Generation::V5_0, |v| v.generation());
    let text = initial_config_text(generation, dll);

    let dir_existed = dir.is_dir();
    let result = fsx::write_validated(&path, text.as_bytes(), |written| {
        let spec = CommandSpec {
            argv: vec![
                cli.to_string_lossy().into_owned(),
                "validate".into(),
                "-c".into(),
                written.to_string_lossy().into_owned(),
            ],
            env: Vec::new(),
            timeout: VALIDATE_TIMEOUT,
        };
        let out = runner.run(&spec).map_err(ConfigInitError::Runner)?;
        if out.success() {
            return Ok(());
        }
        let details = if out.stderr.trim().is_empty() {
            out.stdout.trim()
        } else {
            out.stderr.trim()
        };
        Err(ConfigInitError::Rejected {
            details: details.to_string(),
        })
    });
    match result {
        Ok(()) => Ok(ConfigInit::Created { path }),
        Err(err) => {
            if !dir_existed {
                // Only removes the directory when it is empty.
                let _ = fs::remove_dir(&dir);
            }
            Err(match err {
                ValidatedWriteError::Fs(err) => ConfigInitError::Fs(err),
                ValidatedWriteError::Invalid(err) => err,
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Default profile
// ---------------------------------------------------------------------------

/// Which profile new per-game profiles should be copied from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefaultProfile {
    /// The profile `mako` exists; copy it (what `upsert_game` does today).
    Present,
    /// There is no `mako` profile (MAKO's own UI wrote the file): copy this
    /// one instead.
    Template(String),
    /// The configuration has no profile at all.
    NoProfiles,
}

impl DefaultProfile {
    /// The name of the profile to copy from, `None` without any profile.
    pub fn template(&self) -> Option<&str> {
        match self {
            Self::Present => Some(DEFAULT_PROFILE_NAME),
            Self::Template(name) => Some(name),
            Self::NoProfiles => None,
        }
    }
}

/// Decides the template for new game profiles: the profile `mako` when there
/// is one, otherwise the profile named by `current_profile` when it exists,
/// otherwise the first profile. Does not change the configuration.
///
/// `MakoConfig::upsert_game` currently always copies `mako` and falls back to
/// the first profile; to honour [`DefaultProfile::Template`] it needs a
/// template parameter (see the task report).
pub fn ensure_default_profile(config: &MakoConfig) -> DefaultProfile {
    let profiles = config.profiles();
    if profiles.iter().any(|p| p.name == DEFAULT_PROFILE_NAME) {
        return DefaultProfile::Present;
    }
    let current = config
        .to_toml()
        .parse::<DocumentMut>()
        .ok()
        .and_then(|doc| {
            doc.get("current_profile")
                .and_then(Item::as_str)
                .map(str::to_string)
        })
        .filter(|name| profiles.iter().any(|p| &p.name == name));
    match current.or_else(|| profiles.into_iter().next().map(|p| p.name)) {
        Some(name) => DefaultProfile::Template(name),
        None => DefaultProfile::NoProfiles,
    }
}
