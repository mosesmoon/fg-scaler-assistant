//! The tools HelixSR's own setup needs, prepared on the user's machine.
//!
//! * a Python 3 with numpy that can also unpack NVIDIA's zstd package (`compression.zstd` or a
//!   `zstd` binary): the portable one set up here, HelixSR's own, or the system's; failing
//!   those, the portable CPython from the manifest component `python-portable` plus
//!   `pip install numpy`;
//! * Wine: Proton's `files/bin/wine`, else the host's `wine` / `wine64`;
//! * Microsoft's DirectX Shader Compiler (manifest components `dxc` and `dxc-2609`, Windows
//!   builds) with a wrapper script that runs it through Wine with `Z:\` paths.
//!
//! Everything that runs a program goes through a [`Runner`] (the default one uses
//! [`HostEnv`], so it works from inside Flatpak). Nothing here touches HelixSR itself.

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use fgsa_core::fsx;
use fgsa_core::hostenv::HostEnv;
use fgsa_updater::extract::{ExtractError, extract};
use fgsa_updater::fetch::{FetchError, Opener, download_with};
use fgsa_updater::manifest::Asset;
use walkdir::WalkDir;

use crate::hxsetup::{Progress, Stage};

/// File name of the DXC wrapper script inside the tools folder.
pub const WRAPPER: &str = "dxc-wine.sh";
/// Marker file inside a DXC folder: the SHA-256 of the archive it was unpacked from.
pub const ASSET_MARK: &str = ".fgsa-asset-sha256";

/// What a probe `-c` snippet checks: numpy imports, Python is 3.8 or newer, and (frame
/// generation) NVIDIA's zstd package can be unpacked.
const PROBE_BASE: &str = "import sys, numpy\nok = sys.version_info >= (3, 8)\n";
const PROBE_ZSTD: &str = "try:\n    import compression.zstd\nexcept ImportError:\n    import shutil\n    ok = ok and shutil.which('zstd') is not None\n";
const PROBE_END: &str = "sys.exit(0 if ok else 1)\n";

/// Errors from running programs.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// An empty command line.
    #[error("empty command line")]
    Empty,
    /// The program could not be started or read.
    #[error("cannot run the program: {0}")]
    Io(#[from] io::Error),
    /// The program ran longer than its timeout and was killed.
    #[error("the program timed out")]
    Timeout,
}

/// What to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSpec {
    /// Program and arguments.
    pub argv: Vec<String>,
    /// Working directory.
    pub cwd: Option<PathBuf>,
    /// The program is killed after this long.
    pub timeout: Duration,
}

impl RunSpec {
    /// A command with a timeout and no working directory.
    pub fn new(argv: Vec<String>, timeout: Duration) -> Self {
        Self {
            argv,
            cwd: None,
            timeout,
        }
    }

    /// The same command in a working directory.
    pub fn in_dir(mut self, cwd: &Path) -> Self {
        self.cwd = Some(cwd.to_path_buf());
        self
    }
}

/// What a finished program printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    /// Exit code, `None` when killed by a signal.
    pub code: Option<i32>,
    /// Standard output (lossy UTF-8; only the last part of very long output is kept).
    pub stdout: String,
    /// Standard error (same).
    pub stderr: String,
}

impl RunOutput {
    /// Exit code 0.
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    /// The tail of stderr, else of stdout, trimmed (for error details).
    pub fn tail(&self, chars: usize) -> String {
        let text = if self.stderr.trim().is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let text = text.trim();
        let skip = text.chars().count().saturating_sub(chars);
        text.chars().skip(skip).collect()
    }
}

/// Runs programs on the host. Tests inject a fake.
pub trait Runner {
    /// Run `spec`, calling `on_line` with every non-empty output line (stdout and stderr, `\r`
    /// and `\n` both end a line, surrounding blanks trimmed) as it arrives.
    fn run(&self, spec: &RunSpec, on_line: &mut dyn FnMut(&str)) -> Result<RunOutput, RunError>;
}

/// Run `spec` without caring about the lines.
pub fn run_quiet(runner: &dyn Runner, spec: &RunSpec) -> Result<RunOutput, RunError> {
    runner.run(spec, &mut |_| {})
}

/// The default [`Runner`]: starts programs on the host (through `flatpak-spawn --host` inside
/// Flatpak, where the working directory goes with it).
#[derive(Debug, Clone, Default)]
pub struct HostRunner {
    host: HostEnv,
}

impl HostRunner {
    /// A runner for the given host environment.
    pub fn new(host: HostEnv) -> Self {
        Self { host }
    }

    /// A runner for the real environment.
    pub fn detect() -> Self {
        Self::new(HostEnv::detect())
    }
}

/// Keeps at most this much of a program's output.
const KEEP_BYTES: usize = 1 << 20;

fn keep_tail(buffer: &mut Vec<u8>, chunk: &[u8]) {
    buffer.extend_from_slice(chunk);
    if buffer.len() > KEEP_BYTES {
        buffer.drain(..buffer.len() - KEEP_BYTES);
    }
}

#[derive(Default)]
struct LineSplitter {
    pending: Vec<u8>,
}

impl LineSplitter {
    fn push(&mut self, chunk: &[u8], on_line: &mut dyn FnMut(&str)) {
        for &byte in chunk {
            if byte == b'\n' || byte == b'\r' {
                self.flush(on_line);
            } else {
                self.pending.push(byte);
            }
        }
    }

    fn flush(&mut self, on_line: &mut dyn FnMut(&str)) {
        if !self.pending.is_empty() {
            let line = String::from_utf8_lossy(&self.pending).into_owned();
            let line = line.trim();
            if !line.is_empty() {
                on_line(line);
            }
            self.pending.clear();
        }
    }
}

fn pump<R: Read + Send + 'static>(
    mut reader: R,
    is_err: bool,
    tx: mpsc::Sender<(bool, Vec<u8>)>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || tx.send((is_err, buf[..n].to_vec())).is_err() {
                break;
            }
        }
    })
}

impl Runner for HostRunner {
    fn run(&self, spec: &RunSpec, on_line: &mut dyn FnMut(&str)) -> Result<RunOutput, RunError> {
        if spec.argv.is_empty() {
            return Err(RunError::Empty);
        }
        let mut argv = self.host.host_argv(&spec.argv);
        if self.host.in_flatpak
            && let Some(dir) = &spec.cwd
        {
            argv.insert(2, format!("--directory={}", dir.display()));
        }
        let (program, args) = argv.split_first().ok_or(RunError::Empty)?;
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if !self.host.in_flatpak
            && let Some(dir) = &spec.cwd
        {
            command.current_dir(dir);
        }
        let mut child = command.spawn()?;
        let (tx, rx) = mpsc::channel();
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            readers.push(pump(out, false, tx.clone()));
        }
        if let Some(err) = child.stderr.take() {
            readers.push(pump(err, true, tx.clone()));
        }
        drop(tx);

        let deadline = Instant::now() + spec.timeout;
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let (mut out_lines, mut err_lines) = (LineSplitter::default(), LineSplitter::default());
        let timed_out = |child: &mut std::process::Child| {
            let _ = child.kill();
            let _ = child.wait();
            RunError::Timeout
        };
        loop {
            if Instant::now() >= deadline {
                return Err(timed_out(&mut child));
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok((true, chunk)) => {
                    keep_tail(&mut stderr, &chunk);
                    err_lines.push(&chunk, on_line);
                }
                Ok((false, chunk)) => {
                    keep_tail(&mut stdout, &chunk);
                    out_lines.push(&chunk, on_line);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        out_lines.flush(on_line);
        err_lines.flush(on_line);
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                return Err(timed_out(&mut child));
            }
            thread::sleep(Duration::from_millis(5));
        };
        for reader in readers {
            let _ = reader.join();
        }
        Ok(RunOutput {
            code: status.code(),
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        })
    }
}

/// How long each kind of program may run before it is killed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// A probe snippet (`python -c`).
    pub probe: Duration,
    /// HelixSR's `--status`.
    pub status: Duration,
    /// `pip install numpy`.
    pub pip: Duration,
    /// HelixSR's build (it takes a long time, most of an hour on a slow PC).
    pub build: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            probe: Duration::from_secs(60),
            status: Duration::from_secs(300),
            pip: Duration::from_secs(900),
            build: Duration::from_secs(6 * 3600),
        }
    }
}

/// Errors from preparing the build tools.
#[derive(Debug, thiserror::Error)]
pub enum ToolchainError {
    /// A download failed or did not match its size / SHA-256.
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// Unpacking failed (including unsafe paths).
    #[error(transparent)]
    Extract(#[from] ExtractError),
    /// A file system operation failed.
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    /// A file could not be written.
    #[error(transparent)]
    Write(#[from] fsx::FsError),
    /// A program could not be run.
    #[error(transparent)]
    Run(#[from] RunError),
    /// The portable Python archive has no `python/` folder.
    #[error("the portable Python download has no python folder")]
    NoPythonFolder,
    /// `pip install numpy` failed, or the Python is still unusable afterwards.
    #[error("numpy could not be installed: {0}")]
    Numpy(String),
    /// The shader compiler archive has no `bin/x64`.
    #[error("the shader compiler download has no bin/x64")]
    NoCompilerFiles,
}

/// Where the tools live: `<root>/{python,dxc-win,dxc-win-2609,wineprefix,tmp}` and the DXC
/// wrapper. The root must be in the home folder (host and Flatpak sandbox share it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDirs {
    root: PathBuf,
}

impl ToolDirs {
    /// Tool locations below `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The tools folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The portable Python's folder.
    pub fn python_dir(&self) -> PathBuf {
        self.root.join("python")
    }

    /// The portable Python's executable.
    pub fn python_bin(&self) -> PathBuf {
        self.root.join("python/bin/python3")
    }

    /// DXC 1.9.2607's folder.
    pub fn dxc_dir(&self) -> PathBuf {
        self.root.join("dxc-win")
    }

    /// DXC 1.9.2607's `bin/x64` (where `dxc.exe` is).
    pub fn dxc_bin(&self) -> PathBuf {
        self.root.join("dxc-win/bin/x64")
    }

    /// DXC 1.9.2609's folder.
    pub fn dxc2609_dir(&self) -> PathBuf {
        self.root.join("dxc-win-2609")
    }

    /// DXC 1.9.2609's `bin/x64`.
    pub fn dxc2609_bin(&self) -> PathBuf {
        self.root.join("dxc-win-2609/bin/x64")
    }

    /// The Wine prefix HelixSR's setup uses (removed after every build).
    pub fn wineprefix(&self) -> PathBuf {
        self.root.join("wineprefix")
    }

    /// The build's temporary folder (removed after every build).
    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// The DXC wrapper script.
    pub fn wrapper(&self) -> PathBuf {
        self.root.join(WRAPPER)
    }
}

/// What the build itself needs beyond Python: Wine and the shader compilers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildTools {
    /// Wine's executable (Proton's or the host's).
    pub wine: String,
    /// The DXC wrapper script (`--dxc`).
    pub dxc: PathBuf,
    /// DXC 1.9.2607's `bin/x64` (`--dxc-dir`, HelixSR 3.0 - 3.2).
    pub dxc_dir: PathBuf,
    /// DXC 1.9.2609's `bin/x64` (`--dxc2609-dir`, HelixSR 3.0 - 3.2).
    pub dxc2609_dir: Option<PathBuf>,
}

/// Everything the build and status runs need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    /// Where the tools live.
    pub dirs: ToolDirs,
    /// The Python to run HelixSR's setup with.
    pub python: String,
    /// Wine and the compilers; needed only when something is built.
    pub build: Option<BuildTools>,
    /// Program timeouts.
    pub timeouts: Timeouts,
}

impl Tools {
    /// Tools with a Python only (enough for `status`).
    pub fn new(dirs: ToolDirs, python: impl Into<String>) -> Self {
        Self {
            dirs,
            python: python.into(),
            build: None,
            timeouts: Timeouts::default(),
        }
    }

    /// The same with Wine and the compilers.
    pub fn with_build(mut self, build: BuildTools) -> Self {
        self.build = Some(build);
        self
    }

    /// The same with other timeouts.
    pub fn with_timeouts(mut self, timeouts: Timeouts) -> Self {
        self.timeouts = timeouts;
        self
    }
}

// ---- Python -------------------------------------------------------------------------------

/// True when `python` runs, has numpy, is 3.8 or newer and (when `need_zstd`) can unpack NVIDIA's
/// zstd package: `compression.zstd`, or a `zstd` program on its PATH.
pub fn python_ok(runner: &dyn Runner, python: &str, need_zstd: bool, timeouts: &Timeouts) -> bool {
    let mut check = String::from(PROBE_BASE);
    if need_zstd {
        check.push_str(PROBE_ZSTD);
    }
    check.push_str(PROBE_END);
    let spec = RunSpec::new(
        vec![python.to_string(), "-c".to_string(), check],
        timeouts.probe,
    );
    run_quiet(runner, &spec).is_ok_and(|out| out.success())
}

/// A Python with numpy that can also unpack NVIDIA's zstd package, in the Python's order: the
/// portable one in the tools folder, HelixSR's own (`<data_home>/HelixSR/python`), the system's
/// `python3`.
pub fn find_python(
    dirs: &ToolDirs,
    data_home: &Path,
    runner: &dyn Runner,
    timeouts: &Timeouts,
) -> Option<String> {
    let candidates = [
        Some(dirs.python_bin()),
        Some(data_home.join("HelixSR/python/bin/python3")),
        None,
    ];
    for candidate in candidates {
        let python = match candidate {
            Some(path) if path.is_file() => path.to_string_lossy().into_owned(),
            Some(_) => continue,
            None => "python3".to_string(),
        };
        if python_ok(runner, &python, true, timeouts) {
            return Some(python);
        }
    }
    None
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Staging(PathBuf);

impl Staging {
    fn new(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let path = root.join(format!(
            ".download-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn download(
    opener: &dyn Opener,
    asset: &Asset,
    staging: &Path,
    stage: Stage,
    progress: &mut dyn FnMut(&Progress),
) -> Result<PathBuf, FetchError> {
    download_with(
        opener,
        &asset.url,
        staging,
        asset.size,
        &asset.sha256,
        &mut |done, total| progress(&Progress::bytes(stage, done, total)),
    )
}

/// A usable Python: an existing one (see [`find_python`]) or the portable CPython from
/// `asset` (manifest component `python-portable`, unpacked into `<tools>/python`) with numpy
/// installed by pip.
pub fn ensure_python(
    dirs: &ToolDirs,
    data_home: &Path,
    asset: &Asset,
    runner: &dyn Runner,
    opener: &dyn Opener,
    timeouts: &Timeouts,
    progress: &mut dyn FnMut(&Progress),
) -> Result<String, ToolchainError> {
    if let Some(found) = find_python(dirs, data_home, runner, timeouts) {
        return Ok(found);
    }
    let python = dirs.python_bin();
    if !python.is_file() {
        let staging = Staging::new(dirs.root())?;
        let archive = download(opener, asset, &staging.0, Stage::Python, progress)?;
        let unpacked = staging.0.join("unpacked");
        extract(
            asset.archive,
            &archive,
            &unpacked,
            &asset.members,
            &asset.name,
        )?;
        let source = unpacked.join("python");
        if !source.is_dir() {
            return Err(ToolchainError::NoPythonFolder);
        }
        let _ = fs::remove_dir_all(dirs.python_dir());
        fs::rename(source, dirs.python_dir())?;
    }
    progress(&Progress::text(Stage::Numpy, ""));
    let python = python.to_string_lossy().into_owned();
    let pip = RunSpec::new(
        [
            python.as_str(),
            "-m",
            "pip",
            "install",
            "--quiet",
            "--disable-pip-version-check",
            "numpy",
        ]
        .map(String::from)
        .to_vec(),
        timeouts.pip,
    );
    let done = run_quiet(runner, &pip)?;
    if !done.success() || !python_ok(runner, &python, true, timeouts) {
        return Err(ToolchainError::Numpy(done.tail(300)));
    }
    Ok(python)
}

// ---- Wine ---------------------------------------------------------------------------------

/// The Steam library `steamapps/common` folders and `compatibilitytools.d` folders the Python
/// looked in under `home`.
pub fn default_proton_dirs(home: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    (
        vec![
            home.join(".local/share/Steam/steamapps/common"),
            home.join(".steam/steam/steamapps/common"),
        ],
        vec![
            home.join(".local/share/Steam/compatibilitytools.d"),
            home.join(".steam/root/compatibilitytools.d"),
        ],
    )
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Digit runs of a folder name as a version tuple (`GE-Proton10-12` gives `[10, 12]`).
fn version_numbers(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().unwrap_or(u64::MAX))
        .collect()
}

/// Newest first: names without a number come before numbered ones (reverse name order among
/// themselves, as before), numbered ones by descending version tuple, ties by reverse name.
fn proton_order(a: &str, b: &str) -> std::cmp::Ordering {
    let (va, vb) = (version_numbers(a), version_numbers(b));
    match (va.is_empty(), vb.is_empty()) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => vb.cmp(&va).then_with(|| b.cmp(a)),
    }
}

/// Wine from Steam's Proton first (`steam_common`: library `steamapps/common` folders, only
/// `Proton*` entries; then `compat_tools`: `compatibilitytools.d` folders, every entry), each
/// folder's entries newest first (by the version numbers in the name, unnumbered names
/// before numbered ones); else the host's `wine` or `wine64`.
pub fn find_wine(
    steam_common: &[PathBuf],
    compat_tools: &[PathBuf],
    host: &HostEnv,
) -> Option<String> {
    let groups = [(steam_common, true), (compat_tools, false)];
    for (dirs, only_proton) in groups {
        for base in dirs {
            let Ok(entries) = fs::read_dir(base) else {
                continue;
            };
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort_by(|a, b| proton_order(a, b));
            for name in names {
                if only_proton && !name.starts_with("Proton") {
                    continue;
                }
                let wine = base.join(&name).join("files/bin/wine");
                if is_executable(&wine) {
                    return Some(wine.to_string_lossy().into_owned());
                }
            }
        }
    }
    ["wine", "wine64"]
        .into_iter()
        .find_map(|name| host.which(name))
        .map(|p| p.to_string_lossy().into_owned())
}

// ---- DXC ----------------------------------------------------------------------------------

fn dxc_ready(folder: &Path, asset: &Asset) -> bool {
    folder.join("bin/x64/dxc.exe").is_file()
        && fs::read_to_string(folder.join(ASSET_MARK))
            .is_ok_and(|mark| mark.trim().eq_ignore_ascii_case(&asset.sha256))
}

/// Microsoft's DXC (Windows build) from `asset` unpacked into `folder`, keeping `bin/x64`
/// (archive names may use Windows separators); returns `<folder>/bin/x64`. A folder unpacked
/// from another download is replaced.
fn ensure_dxc_folder(
    tools_root: &Path,
    folder: &Path,
    asset: &Asset,
    opener: &dyn Opener,
    progress: &mut dyn FnMut(&Progress),
) -> Result<PathBuf, ToolchainError> {
    let bin = folder.join("bin/x64");
    if dxc_ready(folder, asset) {
        return Ok(bin);
    }
    let staging = Staging::new(tools_root)?;
    let archive = download(opener, asset, &staging.0, Stage::Dxc, progress)?;
    let raw = staging.0.join("raw");
    extract(asset.archive, &archive, &raw, &[], &asset.name)?;
    let out = staging.0.join("out");
    let mut count = 0;
    for entry in WalkDir::new(&raw).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(&raw) else {
            continue;
        };
        let name = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
            .replace('\\', "/");
        if !name.starts_with("bin/x64/") || name.split('/').any(|part| part == "..") {
            continue;
        }
        let target = out.join(&name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(entry.path(), &target)?;
        count += 1;
    }
    if count == 0 {
        return Err(ToolchainError::NoCompilerFiles);
    }
    fs::write(
        out.join(ASSET_MARK),
        format!("{}\n", asset.sha256.to_lowercase()),
    )?;
    let _ = fs::remove_dir_all(folder);
    fs::rename(&out, folder)?;
    Ok(bin)
}

/// DXC 1.9.2609's `bin/x64` (HLX FSR 4, HelixSR 3.0 - 3.2), from manifest component `dxc-2609`.
pub fn ensure_dxc2609(
    dirs: &ToolDirs,
    asset: &Asset,
    opener: &dyn Opener,
    progress: &mut dyn FnMut(&Progress),
) -> Result<PathBuf, ToolchainError> {
    ensure_dxc_folder(dirs.root(), &dirs.dxc2609_dir(), asset, opener, progress)
}

fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The wrapper's text: absolute Linux paths become `Z:\` paths, then DXC runs through `wine`.
pub fn wrapper_script(wine: &str, wineprefix: &Path, dxc_exe: &Path) -> String {
    format!(
        "#!/bin/sh\n\
         # Microsoft's DXC through Proton / Wine: absolute Linux paths become Z:\\ paths\n\
         first=1\n\
         for a in \"$@\"; do\n\
         \x20 [ $first = 1 ] && {{ set --; first=0; }}\n\
         \x20 case \"$a\" in /*) a=\"Z:$(printf '%s' \"$a\" | tr / '\\\\')\" ;; esac\n\
         \x20 set -- \"$@\" \"$a\"\n\
         done\n\
         WINEPREFIX={} WINEDEBUG=-all exec {} {} \"$@\"\n",
        sh_quote(&wineprefix.to_string_lossy()),
        sh_quote(wine),
        sh_quote(&dxc_exe.to_string_lossy()),
    )
}

/// Microsoft's DXC 1.9.2607 (manifest component `dxc`) and the wrapper that runs it through
/// `wine` with `Z:\` paths (mode 0755); returns the wrapper's path.
pub fn ensure_dxc(
    dirs: &ToolDirs,
    asset: &Asset,
    wine: &str,
    opener: &dyn Opener,
    progress: &mut dyn FnMut(&Progress),
) -> Result<PathBuf, ToolchainError> {
    let bin = ensure_dxc_folder(dirs.root(), &dirs.dxc_dir(), asset, opener, progress)?;
    let wrapper = dirs.wrapper();
    let text = wrapper_script(wine, &dirs.wineprefix(), &bin.join("dxc.exe"));
    fsx::atomic_write(&wrapper, text.as_bytes())?;
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))?;
    Ok(wrapper)
}

/// Wine, the DXC wrapper and (`dxc2609`: for releases that build HLX FSR 4, HelixSR 3.0 - 3.2)
/// DXC 1.9.2609, ready for [`crate::hxsetup::build`].
pub fn ensure_build_tools(
    dirs: &ToolDirs,
    wine: &str,
    dxc: &Asset,
    dxc2609: Option<&Asset>,
    opener: &dyn Opener,
    progress: &mut dyn FnMut(&Progress),
) -> Result<BuildTools, ToolchainError> {
    let wrapper = ensure_dxc(dirs, dxc, wine, opener, progress)?;
    let dxc2609_dir = match dxc2609 {
        Some(asset) => Some(ensure_dxc2609(dirs, asset, opener, progress)?),
        None => None,
    };
    Ok(BuildTools {
        wine: wine.to_string(),
        dxc: wrapper,
        dxc_dir: dirs.dxc_bin(),
        dxc2609_dir,
    })
}
