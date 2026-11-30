//! Download HelixSR and build its network on this PC.
//!
//! HelixSR is closed-source freeware. Its network is NVIDIA's (made from NVIDIA's DLSS DLL),
//! so it cannot be shipped built: HelixSR's own setup has to make it on the user's computer.
//! This module does what a user would otherwise do by hand:
//!
//! 1. [`list_releases`] / [`install`]: a HelixSR release (2.0 and newer) from HelixSR's official
//!    GitHub releases, checked by the size and SHA-256 GitHub lists for it, unpacked unchanged.
//!    Nothing is mirrored or redistributed.
//! 2. [`crate::toolchain`]: the tools the setup needs (Python with numpy, Wine, Microsoft's
//!    DirectX Shader Compiler).
//! 3. [`build`]: HelixSR's own `setup/helixsr_setup.py`, run and never copied, after the caller
//!    passed the user's consent to the third-party downloads the setup makes (NVIDIA's and, from
//!    HelixSR 3.0 on, AMD's). It only builds: HelixSR's game steps are not run.
//!
//! Every program runs through the injected [`Runner`], on the host when inside Flatpak.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use fgsa_updater::extract::{ExtractError, extract};
use fgsa_updater::fetch::{FetchError, Opener, download_with, get_text};
use fgsa_updater::github::{self, GithubError};
use fgsa_updater::manifest::ArchiveKind;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::helixsr::{
    self, CUSTOM_FG_DLL, FG_SETUP, FSRFG, HelixSrFolder, MODERN_VERSION, NGX_DIR, NGX_DLL,
    PRESET_K_DIR, PRESET_K_FILES, PRESET_K_VERSION, SCALER_PKG, SETUP_RECORD, VULKAN_VERSION,
    parse_version,
};
use crate::toolchain::{RunError, RunSpec, Runner, Tools, run_quiet};

/// The GitHub repository HelixSR is released from.
pub const REPO: (&str, &str) = ("lonewolf0622", "HelixSR");
/// HelixSR's releases page.
pub const RELEASES_PAGE: &str = "https://github.com/lonewolf0622/HelixSR/releases";
/// The oldest release this module downloads and builds: HelixSR-fsrfg (2.0), or HelixSR (3.0)
/// with `setup/helixsr_setup.py`.
pub const MIN_AUTO: [u32; 3] = MODERN_VERSION;
/// Where the setup is found in a release.
pub const SETUP_SCRIPT: &str = "setup/helixsr_setup.py";
/// Releases that build Preset K (3.2.1).
pub const K_SETUP: &str = "setup/preset-k/helixsr.dll";
/// Releases that build HLX DLSS's Vulkan kernels (3.3).
pub const VK_SETUP: &str = "setup/lib/setup_vk_shaders.py";
/// Releases that build HLX FSR 4 (3.0 - 3.2; 3.3 ships it built, without its builder).
pub const HLX_SETUP: &str = "setup/hlxfsr4";
/// Exit code of the setup when the network is built but HLX FSR 4 is not.
pub const EXIT_HLX_NOT_BUILT: i32 = 4;
/// Exit code of the setup when the network is built but Preset K is not.
pub const EXIT_PRESET_K_NOT_BUILT: i32 = 5;

const RELEASES_PER_PAGE: u32 = 10;
const LISTING_LIMIT: u64 = 4 << 20;
const KEEP_LINES: usize = 40;
const ERROR_LINES: usize = 8;

/// The part of the install or build a [`Progress`] report belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Downloading the HelixSR release (bytes).
    Release,
    /// Downloading the portable Python (bytes).
    Python,
    /// Installing numpy.
    Numpy,
    /// Downloading a shader compiler (bytes).
    Dxc,
    /// HelixSR's build (percent, or a plain status line).
    Build,
    /// Finished.
    Done,
}

/// A progress report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// What is going on.
    pub stage: Stage,
    /// Bytes (downloads) or percent (build) done; `None` for a plain status line.
    pub done: Option<u64>,
    /// Bytes or 100 (percent); 0 when unknown.
    pub total: u64,
    /// HelixSR's own words for the build step (a status line, or what the progress bar is for).
    pub text: String,
}

impl Progress {
    /// A download report.
    pub fn bytes(stage: Stage, done: u64, total: u64) -> Self {
        Self {
            stage,
            done: Some(done),
            total,
            text: String::new(),
        }
    }

    /// A report without numbers.
    pub fn text(stage: Stage, text: &str) -> Self {
        Self {
            stage,
            done: None,
            total: 0,
            text: text.to_string(),
        }
    }
}

/// Errors from downloading or building HelixSR.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    /// The release list could not be fetched or read.
    #[error(transparent)]
    Github(#[from] GithubError),
    /// No release 2.0 or newer with a checksummed `HelixSR-X.Y.Z.zip`.
    #[error("no HelixSR release 2.0 or newer found")]
    NoRelease,
    /// The requested version is not among the releases.
    #[error("HelixSR {0} is not among the releases")]
    UnknownVersion(String),
    /// The download failed or does not match GitHub's size / SHA-256.
    #[error(transparent)]
    Download(#[from] FetchError),
    /// Unpacking failed, including a path that would escape the folder.
    #[error(transparent)]
    Extract(#[from] ExtractError),
    /// The download is not a HelixSR 2.0 or newer release.
    #[error("HelixSR {0}: not a HelixSR 2.0 or newer release")]
    NotARelease(String),
    /// A file system operation failed.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Something has to be built but the user's consent to the third-party downloads
    /// (NVIDIA's, and AMD's from HelixSR 3.0) was not passed.
    #[error("the user has not agreed to the NVIDIA / AMD downloads the setup makes")]
    ConsentRequired,
    /// Something has to be built but Wine and the shader compilers were not prepared.
    #[error("the build tools (Wine, DXC) are not prepared")]
    BuildToolsMissing,
    /// A program could not be run or ran too long.
    #[error(transparent)]
    Run(#[from] RunError),
    /// The setup ended without the network being built; carries the exit code and the last
    /// lines it printed.
    #[error("HelixSR's setup did not build the network (exit code {code:?})")]
    NetworkNotBuilt {
        /// Exit code of the setup.
        code: Option<i32>,
        /// The last lines of its output.
        lines: Vec<String>,
    },
}

// ---- the release --------------------------------------------------------------------------

/// A published HelixSR release (2.0 or newer) with its checksummed `HelixSR-X.Y.Z.zip`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelixRelease {
    /// `X.Y.Z`.
    pub version: String,
    /// Download URL of the zip.
    pub url: String,
    /// Lower-case hex SHA-256 GitHub lists for it.
    pub sha256: String,
    /// Size in bytes.
    pub size: u64,
    /// Newer than the version this project has verified.
    pub unverified: bool,
}

impl HelixRelease {
    /// The version as numbers.
    pub fn version_tuple(&self) -> Vec<u32> {
        parse_version(&self.version)
    }

    /// The release's setup can build Preset K (3.2.1 and newer).
    pub fn offers_preset_k(&self) -> bool {
        self.version_tuple().as_slice() >= PRESET_K_VERSION.as_slice()
    }

    /// The release's setup can build HLX DLSS's Vulkan kernels (3.3 and newer).
    pub fn offers_vulkan(&self) -> bool {
        self.version_tuple().as_slice() >= VULKAN_VERSION.as_slice()
    }
}

/// The default release-list fetcher: the real HTTP stack.
pub fn http_fetcher(url: &str) -> Result<String, FetchError> {
    get_text(url, LISTING_LIMIT)
}

fn zip_version(name: &str) -> Option<String> {
    let version = name.strip_prefix("HelixSR-")?.strip_suffix(".zip")?;
    let parts: Vec<&str> = version.split('.').collect();
    let numeric = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    (parts.len() == 3 && parts.iter().all(numeric)).then(|| version.to_string())
}

/// Every published HelixSR release (2.0 or newer; drafts and prereleases skipped; the zip must
/// carry a `sha256:` digest and a size), newest first. `recommended` is the version the project
/// has verified (manifest component `helixsr`): newer releases are flagged `unverified`, not
/// hidden.
pub fn list_releases(
    fetcher: &dyn Fn(&str) -> Result<String, FetchError>,
    recommended: Option<&str>,
) -> Result<Vec<HelixRelease>, SetupError> {
    let releases = github::list_releases(REPO.0, REPO.1, RELEASES_PER_PAGE, fetcher)?;
    let verified: Option<Vec<u32>> = recommended
        .map(parse_version)
        .filter(|version| !version.is_empty());
    let mut found: Vec<HelixRelease> = Vec::new();
    for release in releases.iter().filter(|r| !r.draft && !r.prerelease) {
        for asset in &release.assets {
            let (Some(version), Some(sha256)) = (zip_version(&asset.name), &asset.sha256) else {
                continue;
            };
            let tuple = parse_version(&version);
            if tuple.as_slice() < MIN_AUTO.as_slice()
                || asset.size == 0
                || found.iter().any(|r| r.version == version)
            {
                continue;
            }
            found.push(HelixRelease {
                unverified: verified.as_ref().is_some_and(|v| &tuple > v),
                version,
                url: asset.url.clone(),
                sha256: sha256.clone(),
                size: asset.size,
            });
        }
    }
    found.sort_by_key(|r| std::cmp::Reverse(r.version_tuple()));
    Ok(found)
}

/// The newest published release.
pub fn latest_release(
    fetcher: &dyn Fn(&str) -> Result<String, FetchError>,
    recommended: Option<&str>,
) -> Result<HelixRelease, SetupError> {
    list_releases(fetcher, recommended)?
        .into_iter()
        .next()
        .ok_or(SetupError::NoRelease)
}

/// The published release of that version.
pub fn find_release(
    fetcher: &dyn Fn(&str) -> Result<String, FetchError>,
    version: &str,
    recommended: Option<&str>,
) -> Result<HelixRelease, SetupError> {
    list_releases(fetcher, recommended)?
        .into_iter()
        .find(|r| r.version == version)
        .ok_or_else(|| SetupError::UnknownVersion(version.to_string()))
}

/// Where a version is unpacked: `<dest_root>/HelixSR-<version>`.
pub fn release_dir(dest_root: &Path, version: &str) -> PathBuf {
    dest_root.join(format!("HelixSR-{version}"))
}

/// A HelixSR 2.0 (`HelixSR-fsrfg`) or 3.0 (`HelixSR/helixsr.dll`) release folder with its setup.
pub fn is_release(root: &Path) -> bool {
    root.join(SETUP_SCRIPT).is_file()
        && (root.join(FSRFG).is_dir() || root.join(NGX_DIR).join(NGX_DLL).is_file())
}

/// The folder argument of `helixsr_setup.py`: the release itself from HelixSR 3.0 on (its setup
/// finds `HelixSR/` there), `HelixSR-fsrfg` for HelixSR 2.0.
pub fn setup_target(folder: &Path) -> PathBuf {
    if folder.join(NGX_DIR).join(NGX_DLL).is_file() {
        folder.to_path_buf()
    } else {
        folder.join(FSRFG)
    }
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Download `release` (size and SHA-256 checked), refuse unsafe zip paths, keep the scripts'
/// execute bits and unpack it unchanged into `<dest_root>/HelixSR-<version>/`, atomically
/// (a staging folder, then a rename). A release already there is kept. Returns the folder.
pub fn install(
    release: &HelixRelease,
    dest_root: &Path,
    opener: &dyn Opener,
    progress: &mut dyn FnMut(&Progress),
) -> Result<PathBuf, SetupError> {
    if zip_version(&format!("HelixSR-{}.zip", release.version)).is_none() {
        return Err(SetupError::NotARelease(release.version.clone()));
    }
    let target = release_dir(dest_root, &release.version);
    if is_release(&target) {
        return Ok(target);
    }
    fs::create_dir_all(dest_root)?;
    let staging = dest_root.join(format!(
        ".download-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&staging)?;
    let _cleanup = RemoveOnDrop(staging.clone());

    let archive = download_with(
        opener,
        &release.url,
        &staging,
        release.size,
        &release.sha256,
        &mut |done, total| progress(&Progress::bytes(Stage::Release, done, total)),
    )?;
    let unpacked = staging.join("files");
    extract(ArchiveKind::Zip, &archive, &unpacked, &[], "helixsr.zip")?;
    let mut tops = Vec::new();
    for entry in fs::read_dir(&unpacked)? {
        tops.push(entry?.path());
    }
    let root = match tops.as_slice() {
        [only] if only.is_dir() => only.clone(),
        _ => unpacked,
    };
    if !is_release(&root) {
        return Err(SetupError::NotARelease(release.version.clone()));
    }
    let _ = fs::remove_dir_all(&target);
    fs::rename(&root, &target)?;
    Ok(target)
}

/// Remove the older versions this module downloaded (`HelixSR-X.Y.Z` folders in `dest_root`)
/// except `keep`; returns what was removed. Call it after a successful [`build`] on a folder in
/// the managed `dest_root` only, never on a folder the user chose.
pub fn prune_older(dest_root: &Path, keep: &Path) -> Vec<PathBuf> {
    let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let keep = canonical(keep);
    let Ok(entries) = fs::read_dir(dest_root) else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_version = name
            .strip_prefix("HelixSR-")
            .is_some_and(|v| zip_version(&format!("HelixSR-{v}.zip")).is_some());
        if is_version
            && path.is_dir()
            && canonical(&path) != keep
            && fs::remove_dir_all(&path).is_ok()
        {
            removed.push(path);
        }
    }
    removed.sort();
    removed
}

/// A folder inside `dest_root` (the managed downloads folder).
pub fn is_managed(folder: &Path, dest_root: &Path) -> bool {
    match (folder.canonicalize(), dest_root.canonicalize()) {
        (Ok(folder), Ok(root)) => folder.ancestors().skip(1).any(|a| a == root),
        _ => false,
    }
}

// ---- what a release can build -------------------------------------------------------------

/// The release builds HelixSR's frame generation (HelixSR 2.0; 3.0 has none).
pub fn has_fg(folder: &Path) -> bool {
    folder.join(FG_SETUP).is_file()
}

/// The release's HelixSR Scaler package carries HelixSR 3.4's own frame generation
/// (`OptiScaler/custom/HelixSR-FG`): there is nothing to build or download for it, and the
/// setup's `--status` says `fg=0` for such a release whatever happens.
pub fn has_custom_fg(folder: &Path) -> bool {
    folder.join(SCALER_PKG).join(CUSTOM_FG_DLL).is_file()
}

/// The third-party downloads a build of this release makes, for the consent the caller asks
/// the user for before [`build`] (what [`BuildOptions::consent_third_party_downloads`] covers).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Downloads {
    /// NVIDIA's DLSS 310.7.0 DLL (the network; every release 2.0 and newer).
    pub nvidia_dlss: bool,
    /// NVIDIA's DLSS Frame Generation DLL and NGX core (HelixSR 2.0's frame generation build).
    pub nvidia_frame_generation: bool,
    /// Microsoft's DirectX Shader Compiler 1.9.2607 (Windows build, run through Wine).
    pub dxc_2607: bool,
    /// Microsoft's DXC 1.9.2609 (Windows build) for HLX FSR 4's shaders (3.0 - 3.2).
    pub dxc_2609: bool,
    /// AMD's FSR 4 driver package (3.0 - 3.2; later releases ship HLX FSR 4 built).
    pub amd_driver: bool,
    /// The native Linux DXC 1.9.2609 for `--vulkan` (optional, 3.3 and newer).
    pub dxc_2609_linux_vulkan: bool,
}

/// What a build of `folder` with `options` downloads. For HelixSR 3.4 only NVIDIA's DLSS DLL
/// and DXC 1.9.2607 (and the Linux DXC with `--vulkan`): it has no frame generation setup and
/// no HLX FSR 4 builder, so no frame generation, AMD or DXC 1.9.2609 download.
pub fn downloads(folder: &Path, options: &BuildOptions) -> Downloads {
    Downloads {
        nvidia_dlss: true,
        nvidia_frame_generation: has_fg(folder),
        dxc_2607: true,
        dxc_2609: has_hlx(folder),
        amd_driver: has_hlx(folder),
        dxc_2609_linux_vulkan: vulkan_wanted(folder, options),
    }
}

/// The release builds HLX FSR 4 (HelixSR 3.0 - 3.2). HelixSR 3.3 ships it built without its
/// builder: then neither DXC 1.9.2609 nor the compiler options for it are needed.
pub fn has_hlx(folder: &Path) -> bool {
    folder.join(HLX_SETUP).is_dir()
}

/// The release can build Preset K (HelixSR 3.2.1, `--preset-k`).
pub fn has_preset_k(folder: &Path) -> bool {
    folder.join(K_SETUP).is_file()
}

/// Preset K is built in the release (`HelixSR/k`).
pub fn preset_k_built(folder: &Path) -> bool {
    PRESET_K_FILES
        .iter()
        .all(|name| folder.join(PRESET_K_DIR).join(name).is_file())
}

/// The release can build HLX DLSS's Vulkan kernels (HelixSR 3.3, `--vulkan`).
pub fn has_vulkan(folder: &Path) -> bool {
    folder.join(VK_SETUP).is_file()
}

/// The network in the release was built with `--vulkan` (the setup records it in
/// `helixsr_setup.json`).
pub fn vulkan_built(folder: &Path) -> bool {
    fs::read(folder.join(SETUP_RECORD))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|record| record.get("vulkan") == Some(&serde_json::Value::Bool(true)))
}

// ---- status and build ---------------------------------------------------------------------

/// What HelixSR's setup reports with `--status`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The network is built.
    pub network: bool,
    /// HelixSR's frame generation is built.
    pub fg: bool,
    /// HLX FSR 4 is built; `None` for releases that cannot build it (before 3.0, and 3.3).
    pub hlx: Option<bool>,
}

fn parse_status(folder: &Path, text: &str) -> Option<Status> {
    let (mut network, mut fg, mut hlx) = (None, None, None);
    for token in text.split_whitespace() {
        let flag = |value: &str| match value {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        };
        if let Some(value) = token.strip_prefix("network=") {
            network = flag(value);
        } else if let Some(value) = token.strip_prefix("fg=") {
            fg = flag(value);
        } else if let Some(value) = token.strip_prefix("hlx=") {
            hlx = flag(value);
        }
    }
    Some(Status {
        network: network?,
        fg: fg?,
        hlx: hlx.filter(|_| has_hlx(folder)),
    })
}

/// The program that runs HelixSR's setup without the host's Python / library variables.
fn env_prefix() -> Vec<String> {
    let mut argv: Vec<String> = vec!["env".into()];
    for name in ["PYTHONHOME", "PYTHONPATH", "LD_LIBRARY_PATH", "LD_PRELOAD"] {
        argv.push("-u".into());
        argv.push(name.into());
    }
    argv.push("PYTHONDONTWRITEBYTECODE=1".into());
    argv
}

fn setup_argv(tools: &Tools, folder: &Path, tmp: Option<&Path>) -> Vec<String> {
    let mut argv = env_prefix();
    if let Some(tmp) = tmp {
        argv.push(format!("TMPDIR={}", tmp.display()));
    }
    argv.push(tools.python.clone());
    argv.push(folder.join(SETUP_SCRIPT).to_string_lossy().into_owned());
    argv.push(setup_target(folder).to_string_lossy().into_owned());
    argv
}

/// HelixSR's own report (`helixsr_setup.py --status`). Unreadable output (or a failed run) is
/// reported as nothing built, as the setup itself would on a fresh release.
pub fn status(folder: &Path, tools: &Tools, runner: &dyn Runner) -> Status {
    let mut argv = setup_argv(tools, folder, None);
    argv.push("--status".into());
    let spec = RunSpec::new(argv, tools.timeouts.status).in_dir(folder);
    run_quiet(runner, &spec)
        .ok()
        .and_then(|out| parse_status(folder, &out.stdout))
        .unwrap_or_default()
}

/// What the user asked to be built besides the network.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildOptions {
    /// Also build Preset K (3.2.1 and newer; optional, takes long).
    pub preset_k: bool,
    /// Also build HLX DLSS's Vulkan kernels (3.3 and newer; part of the network's build, about
    /// as long again).
    pub vulkan: bool,
    /// The user agreed to the downloads HelixSR's setup makes (NVIDIA's and, from 3.0, AMD's).
    /// Without it nothing is built.
    pub consent_third_party_downloads: bool,
}

/// What a build run has to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildPlan {
    /// Only the parts after the network (`--fg-only`).
    pub fg_only: bool,
    /// Also the Vulkan kernels (`--vulkan`).
    pub vulkan: bool,
    /// Also Preset K (`--preset-k`).
    pub preset_k: bool,
    /// The release builds HLX FSR 4: the compilers are passed.
    pub hlx_compilers: bool,
}

fn vulkan_wanted(folder: &Path, options: &BuildOptions) -> bool {
    options.vulkan && has_vulkan(folder)
}

fn preset_k_wanted(folder: &Path, options: &BuildOptions) -> bool {
    options.preset_k && has_preset_k(folder)
}

/// The Python's rebuild conditions: a build is due when the network, frame generation (where
/// the release has it), HLX FSR 4 (where the release builds it) or a requested option the
/// release supports is missing. A network built without the Vulkan kernels is built again with
/// them (they are part of it); otherwise only the parts after the network are (`--fg-only`).
/// Options the release cannot build are ignored.
pub fn plan_build(folder: &Path, options: &BuildOptions, status: &Status) -> Option<BuildPlan> {
    let vk_wanted = vulkan_wanted(folder, options);
    let k_wanted = preset_k_wanted(folder, options);
    let vk_missing = vk_wanted && !vulkan_built(folder);
    let k_missing = k_wanted && !preset_k_built(folder);
    let due = !status.network
        || vk_missing
        || k_missing
        || (has_fg(folder) && !status.fg)
        || status.hlx == Some(false);
    due.then(|| {
        let fg_only = status.network && !vk_missing;
        BuildPlan {
            fg_only,
            vulkan: vk_wanted && !fg_only,
            preset_k: k_missing,
            hlx_compilers: has_hlx(folder),
        }
    })
}

/// How a build run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildOutcome {
    /// Everything asked for was already built; the setup was not run.
    UpToDate,
    /// The setup exited with 0.
    Built,
    /// Exit code 4: the network is built, HLX FSR 4 is not.
    HlxNotBuilt,
    /// Exit code 5: the network is built, Preset K is not.
    PresetKNotBuilt,
    /// Another failing exit code (frame generation, the Vulkan step, ...) with the network
    /// built; see [`BuildReport`] for what is built.
    Incomplete(Option<i32>),
}

/// The state after [`build`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildReport {
    /// How the run ended.
    pub outcome: BuildOutcome,
    /// What HelixSR's setup reports now.
    pub status: Status,
    /// The release has HelixSR frame generation (3.0 has none).
    pub fg_offered: bool,
    /// The release's HelixSR Scaler package ships HelixSR 3.4's frame generation (nothing to
    /// build; `status.fg` stays false).
    pub fg_custom: bool,
    /// HLX DLSS's Vulkan kernels are built (`None`: not asked for, or the release cannot).
    pub vulkan: Option<bool>,
    /// Preset K is built (`None`: not asked for, or the release cannot).
    pub preset_k: Option<bool>,
    /// The last lines the setup printed.
    pub lines: Vec<String>,
    /// The folder as found on disk now.
    pub folder: Option<HelixSrFolder>,
}

static PROGRESS_LINE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\]\s+(\d+)%\s+\S+\s+(.*)$").ok());

fn progress_of(line: &str) -> Progress {
    let caps = PROGRESS_LINE.as_ref().and_then(|re| re.captures(line));
    if let Some(caps) = caps
        && let Ok(percent) = caps[1].parse::<u64>()
    {
        return Progress {
            stage: Stage::Build,
            done: Some(percent),
            total: 100,
            text: caps[2].trim().to_string(),
        };
    }
    Progress {
        stage: Stage::Build,
        done: None,
        total: 100,
        text: line
            .strip_prefix("[helixsr-setup]")
            .unwrap_or(line)
            .trim()
            .to_string(),
    }
}

fn report_of(
    folder: &Path,
    options: &BuildOptions,
    outcome: BuildOutcome,
    status: Status,
    lines: Vec<String>,
) -> BuildReport {
    BuildReport {
        outcome,
        status,
        fg_offered: has_fg(folder),
        fg_custom: has_custom_fg(folder),
        vulkan: vulkan_wanted(folder, options).then(|| vulkan_built(folder)),
        preset_k: preset_k_wanted(folder, options).then(|| preset_k_built(folder)),
        lines,
        folder: helixsr::inspect(folder),
    }
}

/// Run HelixSR's build for `folder` where the rebuild conditions ask for it ([`plan_build`] on
/// its own `--status`): `setup/helixsr_setup.py <target> --dxc <wrapper> --yes [--fg-only]
/// [--vulkan] [--preset-k]` plus, for releases that build HLX FSR 4, `--dxc-dir --dxc2609-dir
/// --wine --wineprefix`. Its progress lines go to `progress`; exit codes 4 and 5 become typed
/// outcomes; the network not being built afterwards is an error.
///
/// Refuses (before anything runs) without `options.consent_third_party_downloads`, and without
/// `tools.build` (Wine, DXC) when a build is due. Nothing is built when nothing is due.
pub fn build(
    folder: &Path,
    options: &BuildOptions,
    tools: &Tools,
    runner: &dyn Runner,
    progress: &mut dyn FnMut(&Progress),
) -> Result<BuildReport, SetupError> {
    let before = status(folder, tools, runner);
    let Some(plan) = plan_build(folder, options, &before) else {
        progress(&Progress::text(Stage::Done, ""));
        return Ok(report_of(
            folder,
            options,
            BuildOutcome::UpToDate,
            before,
            Vec::new(),
        ));
    };
    if !options.consent_third_party_downloads {
        return Err(SetupError::ConsentRequired);
    }
    let build_tools = tools.build.as_ref().ok_or(SetupError::BuildToolsMissing)?;
    let compilers = if plan.hlx_compilers {
        Some(
            build_tools
                .dxc2609_dir
                .as_ref()
                .ok_or(SetupError::BuildToolsMissing)?,
        )
    } else {
        None
    };

    // in the home folder: the host and Flatpak's sandbox share it
    let tmp = tools.dirs.tmp();
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp)?;
    let mut argv = setup_argv(tools, folder, Some(&tmp));
    argv.extend([
        "--dxc".into(),
        build_tools.dxc.to_string_lossy().into_owned(),
        "--yes".into(),
    ]);
    if plan.fg_only {
        argv.push("--fg-only".into());
    }
    if plan.vulkan {
        argv.push("--vulkan".into());
    }
    if plan.preset_k {
        argv.push("--preset-k".into());
    }
    if let Some(dxc2609) = compilers {
        argv.extend([
            "--dxc-dir".into(),
            build_tools.dxc_dir.to_string_lossy().into_owned(),
            "--dxc2609-dir".into(),
            dxc2609.to_string_lossy().into_owned(),
            "--wine".into(),
            build_tools.wine.clone(),
            "--wineprefix".into(),
            tools.dirs.wineprefix().to_string_lossy().into_owned(),
        ]);
    }

    let mut lines: Vec<String> = Vec::new();
    let spec = RunSpec::new(argv, tools.timeouts.build).in_dir(folder);
    let ran = runner.run(&spec, &mut |line| {
        lines.push(line.to_string());
        if lines.len() > KEEP_LINES {
            lines.remove(0);
        }
        progress(&progress_of(line));
    });
    let _ = fs::remove_dir_all(tools.dirs.wineprefix());
    let _ = fs::remove_dir_all(&tmp);
    let code = ran?.code;

    let after = status(folder, tools, runner);
    if !after.network {
        let start = lines.len().saturating_sub(ERROR_LINES);
        return Err(SetupError::NetworkNotBuilt {
            code,
            lines: lines[start..].to_vec(),
        });
    }
    let outcome = match code {
        Some(0) => BuildOutcome::Built,
        Some(EXIT_HLX_NOT_BUILT) => BuildOutcome::HlxNotBuilt,
        Some(EXIT_PRESET_K_NOT_BUILT) => BuildOutcome::PresetKNotBuilt,
        other => BuildOutcome::Incomplete(other),
    };
    progress(&Progress::text(Stage::Done, ""));
    Ok(report_of(folder, options, outcome, after, lines))
}
