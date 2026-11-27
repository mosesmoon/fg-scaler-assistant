//! MAKO diagnostics: running the shipped `mako-diagnostics` helper and a
//! minimal report this tool can build without it (`docs/upstream/mako.md`
//! section 9.3).
//!
//! `mako-diagnostics` is a bash script that filters MAKO's existing logs
//! (the Renderer's `present-diagnostics.log`, else Steam's console log) into a
//! shareable trace. It prints the trace on stdout and names its source log on
//! stderr (`MAKO Renderer diagnostics source: <path>`); it exits 1 when no log
//! exists and 2 on option errors. It collects no hardware information.
//!
//! # What a report contains
//!
//! * [`run`] writes the helper's own output (filtered log lines, which can
//!   contain file paths and process names: the user should read it before
//!   sharing it) to a file below `out_dir` and returns typed findings about
//!   it: the source log, the line count, or that no log exists.
//! * [`collect_basic`] reports only: the host architecture, the MAKO installs
//!   found (kind, version, completeness), MAKO's own Vulkan layer manifests
//!   (name, scope, owner, whether the library exists), whether `conf.toml`
//!   passes `mako-cli validate`, the GPUs from sysfs (vendor, device id,
//!   driver product name), whether the Vulkan loader library is present and
//!   whether the helper is installed.
//!
//! Neither collects environment variables, the game list, Steam files or
//! anything else outside MAKO's own files, and the findings are typed data,
//! not prose.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fgsa_core::fsx::{self, FsError};
use fgsa_core::gpu::{self, Vendor};
use fgsa_core::hostenv::HostError;

use crate::config::CONF_FILE;
use crate::install::{self, CommandSpec, DeckyPlugin, HostArch, MakoEnv, MakoInstall, Runner};
use crate::launch::find_mako_cli;
use crate::layers::{LayerOwner, LayerScope};

/// File name of the helper.
pub const HELPER_NAME: &str = "mako-diagnostics";
/// Name of the report file [`run`] writes.
pub const REPORT_FILE: &str = "mako-diagnostics.txt";
/// How long the helper may run.
pub const HELPER_TIMEOUT: Duration = Duration::from_secs(120);
/// How long `mako-cli validate` may run.
pub const VALIDATE_TIMEOUT: Duration = Duration::from_secs(30);
/// Line `mako-diagnostics` prints on stderr to name its source log.
pub const SOURCE_LINE_PREFIX: &str = "MAKO Renderer diagnostics source: ";

const MAX_OUTPUT_CHARS: usize = 1024;
const LOADER_LIBRARY: &str = "libvulkan.so.1";
const LOADER_DIRS: &[&str] = &[
    "usr/lib",
    "usr/lib64",
    "usr/lib/x86_64-linux-gnu",
    "lib",
    "lib64",
    "lib/x86_64-linux-gnu",
];

/// A filter preset of `mako-diagnostics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// HDR/scRGB selection and transport.
    Hdr,
    /// Configuration reloads and runtime transitions.
    Config,
    /// Spatial scaling.
    Scaling,
    /// Adaptive policy.
    Adaptive,
    /// Fallback and recovery.
    Recovery,
    /// Telemetry and slow operations.
    Performance,
    /// Swapchain lifecycle.
    Lifecycle,
    /// Layer discovery and context creation.
    Startup,
    /// Vulkan loader, WSI and MAKO layer discovery.
    Layers,
    /// Failures and fallbacks.
    Errors,
    /// Everything relevant (the default).
    All,
}

impl Preset {
    /// The command-line spelling.
    pub fn as_arg(self) -> &'static str {
        match self {
            Self::Hdr => "hdr",
            Self::Config => "config",
            Self::Scaling => "scaling",
            Self::Adaptive => "adaptive",
            Self::Recovery => "recovery",
            Self::Performance => "performance",
            Self::Lifecycle => "lifecycle",
            Self::Startup => "startup",
            Self::Layers => "layers",
            Self::Errors => "errors",
            Self::All => "all",
        }
    }
}

/// Which retained session the helper reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    /// The newest run.
    Latest,
    /// The run before it.
    Previous,
    /// The oldest retained run.
    Oldest,
    /// The last two runs.
    PreviousTwo,
    /// Every retained run.
    All,
}

impl Session {
    /// The command-line spelling.
    pub fn as_arg(self) -> &'static str {
        match self {
            Self::Latest => "latest",
            Self::Previous => "previous",
            Self::Oldest => "oldest",
            Self::PreviousTwo => "previous-two",
            Self::All => "all",
        }
    }
}

/// Arguments of one helper run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticsOptions {
    /// Presets to combine; empty means the helper's default (`all`).
    pub presets: Vec<Preset>,
    /// Which session to read.
    pub session: Session,
    /// Trailing matching lines per session.
    pub lines: NonZeroU32,
    /// Read this log instead of the helper's own choice.
    pub log: Option<PathBuf>,
}

impl Default for DiagnosticsOptions {
    /// `--session latest --lines 5000 all`, the usage the document recommends.
    fn default() -> Self {
        Self {
            presets: vec![Preset::All],
            session: Session::Latest,
            lines: NonZeroU32::MIN.saturating_add(4999),
            log: None,
        }
    }
}

impl DiagnosticsOptions {
    /// The argument vector for `helper`.
    pub fn argv(&self, helper: &Path) -> Vec<String> {
        let mut argv = vec![helper.to_string_lossy().into_owned()];
        if let Some(log) = &self.log {
            argv.push("--log".to_string());
            argv.push(log.to_string_lossy().into_owned());
        }
        argv.extend([
            "--session".to_string(),
            self.session.as_arg().to_string(),
            "--lines".to_string(),
            self.lines.to_string(),
        ]);
        argv.extend(self.presets.iter().map(|p| p.as_arg().to_string()));
        argv
    }
}

/// Result of `mako-cli validate` on `conf.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigCheck {
    /// `conf.toml` does not exist.
    Missing,
    /// MAKO accepts the file.
    Valid,
    /// MAKO rejects the file; `output` is what `mako-cli` printed (truncated).
    Rejected {
        /// Output of the CLI.
        output: String,
    },
    /// `mako-cli` is not installed, so the file was not checked.
    ValidatorUnavailable,
    /// `mako-cli` could not be run or timed out.
    ValidatorFailed,
}

/// One typed observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    /// The helper read this log.
    LogSource {
        /// The log's path.
        path: PathBuf,
    },
    /// The helper found no log (diagnostics were never enabled for a launch).
    NoLogFound,
    /// Number of non-empty lines in the helper's trace.
    ReportLines {
        /// The count.
        count: usize,
    },
    /// Host architecture.
    Architecture {
        /// The architecture.
        arch: HostArch,
    },
    /// No MAKO install was found.
    NotInstalled,
    /// The standalone install.
    NativeInstall {
        /// Version, when known.
        version: Option<String>,
        /// Every required file exists.
        complete: bool,
        /// MAKO's installer manages it (a ledger exists).
        managed: bool,
    },
    /// The system package.
    SystemInstall {
        /// Version, when known.
        version: Option<String>,
    },
    /// A Decky-managed install.
    DeckyInstall {
        /// The plugin.
        plugin: DeckyPlugin,
        /// Version, when known.
        version: Option<String>,
        /// The payload files exist.
        payload_present: bool,
    },
    /// Owner of the active frame-generation layer manifest.
    ActiveLayerOwner {
        /// `None` when no MAKO layer manifest is registered.
        owner: Option<LayerOwner>,
    },
    /// One MAKO Vulkan layer manifest.
    LayerManifest {
        /// Layer name.
        name: String,
        /// Per-user or system.
        scope: LayerScope,
        /// In one of MAKO's private directories.
        private: bool,
        /// Who owns the library it selects.
        owner: LayerOwner,
        /// The library file exists.
        library_exists: bool,
    },
    /// Result of validating `conf.toml`.
    Config {
        /// The result.
        check: ConfigCheck,
    },
    /// A GPU.
    Gpu {
        /// Vendor.
        vendor: Vendor,
        /// PCI device id.
        device_id: u32,
        /// Product name reported by the driver (may be empty).
        name: String,
        /// Built into the processor.
        apu: bool,
    },
    /// No GPU was found.
    NoGpu,
    /// Whether the Vulkan loader library is installed.
    VulkanLoader {
        /// A `libvulkan.so.1` exists in a standard library directory.
        found: bool,
    },
    /// Whether the `mako-diagnostics` helper is installed.
    DiagnosticsHelper {
        /// It is installed and executable.
        installed: bool,
    },
}

/// Output of [`run`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticsReport {
    /// The file the helper's output was written to.
    pub archive_or_file: PathBuf,
    /// What the output says.
    pub summary: Vec<Finding>,
}

/// Output of [`collect_basic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasicReport {
    /// The observations, in a fixed order.
    pub findings: Vec<Finding>,
}

/// Errors of [`run`].
#[derive(Debug, thiserror::Error)]
pub enum DiagnosticsError {
    /// The helper is not installed; use [`collect_basic`].
    #[error("mako-diagnostics is not installed")]
    HelperMissing,
    /// The helper ran longer than [`HELPER_TIMEOUT`].
    #[error("mako-diagnostics timed out")]
    TimedOut,
    /// The helper could not be started.
    #[error(transparent)]
    Runner(#[from] HostError),
    /// The helper rejected its arguments or failed (`code` is `None` when it
    /// was killed by a signal).
    #[error("mako-diagnostics failed with exit code {code:?}")]
    HelperFailed {
        /// Exit code.
        code: Option<i32>,
        /// Start of its stderr output.
        stderr: String,
    },
    /// Writing the report failed.
    #[error(transparent)]
    Fs(#[from] FsError),
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Finds the installed helper: `<prefix>/bin/mako-diagnostics` (the inventory
/// entry, `~/.local/bin` for a standalone install), then `/usr/bin`.
pub fn locate(env: &MakoEnv) -> Option<PathBuf> {
    let native = env.prefix().join("bin").join(HELPER_NAME);
    let system = env.root.join("usr/bin").join(HELPER_NAME);
    [native, system].into_iter().find(|p| is_executable_file(p))
}

fn truncated(text: &str) -> String {
    text.trim().chars().take(MAX_OUTPUT_CHARS).collect()
}

/// Runs the helper with the default options and writes its output to
/// `<out_dir>/mako-diagnostics.txt`.
pub fn run(
    env: &MakoEnv,
    runner: &dyn Runner,
    out_dir: &Path,
) -> Result<DiagnosticsReport, DiagnosticsError> {
    run_with(env, runner, out_dir, &DiagnosticsOptions::default())
}

/// Like [`run`] with explicit options.
///
/// Exit 0 writes stdout (then stderr, like `> report.txt 2>&1`) to the report
/// file. Exit 1 (no log) also writes the file, holding the helper's message,
/// and reports [`Finding::NoLogFound`]. Any other exit is an error; a previous
/// report file is kept as `.fgsa.bak`.
pub fn run_with(
    env: &MakoEnv,
    runner: &dyn Runner,
    out_dir: &Path,
    options: &DiagnosticsOptions,
) -> Result<DiagnosticsReport, DiagnosticsError> {
    let helper = locate(env).ok_or(DiagnosticsError::HelperMissing)?;
    let spec = CommandSpec {
        argv: options.argv(&helper),
        env: Vec::new(),
        timeout: HELPER_TIMEOUT,
    };
    let output = runner.run(&spec).map_err(|e| match e {
        HostError::Timeout => DiagnosticsError::TimedOut,
        other => DiagnosticsError::Runner(other),
    })?;
    let no_log = match output.code {
        Some(0) => false,
        Some(1) => true,
        code => {
            return Err(DiagnosticsError::HelperFailed {
                code,
                stderr: truncated(&output.stderr),
            });
        }
    };
    let mut text = output.stdout.clone();
    if !output.stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&output.stderr);
    }
    let file = out_dir.join(REPORT_FILE);
    fsx::write_with_backup(&file, text.as_bytes())?;
    let mut summary = Vec::new();
    if no_log {
        summary.push(Finding::NoLogFound);
    } else {
        if let Some(path) = output
            .stderr
            .lines()
            .find_map(|l| l.strip_prefix(SOURCE_LINE_PREFIX))
        {
            summary.push(Finding::LogSource {
                path: PathBuf::from(path.trim()),
            });
        }
        summary.push(Finding::ReportLines {
            count: output
                .stdout
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count(),
        });
    }
    Ok(DiagnosticsReport {
        archive_or_file: file,
        summary,
    })
}

fn check_config(env: &MakoEnv, runner: &dyn Runner) -> ConfigCheck {
    let conf = env.config_dir().join(CONF_FILE);
    if !conf.is_file() {
        return ConfigCheck::Missing;
    }
    let system_cli = env.root.join("usr/bin/mako-cli");
    let Some(cli) = find_mako_cli(&env.home, &[])
        .or_else(|| is_executable_file(&system_cli).then_some(system_cli))
    else {
        return ConfigCheck::ValidatorUnavailable;
    };
    let spec = CommandSpec {
        argv: vec![
            cli.to_string_lossy().into_owned(),
            "validate".to_string(),
            "-c".to_string(),
            conf.to_string_lossy().into_owned(),
        ],
        env: Vec::new(),
        timeout: VALIDATE_TIMEOUT,
    };
    match runner.run(&spec) {
        Ok(out) if out.success() => ConfigCheck::Valid,
        Ok(out) => {
            // `mako-cli` writes its message to stderr.
            let message = if out.stderr.trim().is_empty() {
                &out.stdout
            } else {
                &out.stderr
            };
            ConfigCheck::Rejected {
                output: truncated(message),
            }
        }
        Err(_) => ConfigCheck::ValidatorFailed,
    }
}

fn install_findings(detection: &install::Detection) -> Vec<Finding> {
    if detection.is_empty() {
        return vec![Finding::NotInstalled];
    }
    detection
        .installs
        .iter()
        .map(|install| match install {
            MakoInstall::Native {
                version,
                complete,
                managed,
                ..
            } => Finding::NativeInstall {
                version: version.clone(),
                complete: *complete,
                managed: *managed,
            },
            MakoInstall::SystemPackage { version } => Finding::SystemInstall {
                version: version.clone(),
            },
            MakoInstall::DeckyManaged {
                plugin,
                version,
                payload_present,
            } => Finding::DeckyInstall {
                plugin: *plugin,
                version: version.clone(),
                payload_present: *payload_present,
            },
        })
        .collect()
}

fn vulkan_loader_present(root: &Path) -> bool {
    LOADER_DIRS
        .iter()
        .any(|dir| fs::metadata(root.join(dir).join(LOADER_LIBRARY)).is_ok_and(|m| m.is_file()))
}

/// A minimal report built from data this project already detects: the
/// install detection, MAKO's layer manifests, `mako-cli validate` on
/// `conf.toml`, the GPU list from sysfs, the Vulkan loader and the helper's
/// presence. Always succeeds; each part that cannot be read is reported as
/// such. The only program run is `mako-cli validate` (plus the `pacman -Q`
/// query of install detection), through `runner`.
pub fn collect_basic(env: &MakoEnv, runner: &dyn Runner) -> BasicReport {
    let mut findings = vec![Finding::Architecture {
        arch: env.host_arch,
    }];
    let detection = install::detect(env, Some(runner));
    findings.extend(install_findings(&detection));
    findings.push(Finding::ActiveLayerOwner {
        owner: detection.ownership,
    });
    findings.extend(detection.layers.iter().map(|layer| Finding::LayerManifest {
        name: layer.name.clone(),
        scope: layer.scope,
        private: layer.private,
        owner: layer.owner,
        library_exists: layer.library.is_file(),
    }));
    findings.push(Finding::Config {
        check: check_config(env, runner),
    });
    let gpus = gpu::detect(&env.root.join("sys"));
    if gpus.is_empty() {
        findings.push(Finding::NoGpu);
    }
    findings.extend(gpus.into_iter().map(|g| Finding::Gpu {
        vendor: g.vendor,
        device_id: g.device_id,
        name: g.name,
        apu: g.apu,
    }));
    findings.push(Finding::VulkanLoader {
        found: vulkan_loader_present(&env.root),
    });
    findings.push(Finding::DiagnosticsHelper {
        installed: locate(env).is_some(),
    });
    BasicReport { findings }
}
