//! Process scanner: one snapshot API over a proc root or the Flatpak host report.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::hostenv::{HostEnv, PROCESS_ENV_KEYS, PROCESS_SCRIPT, STEAM_SCRIPT};

/// Environment keys that tie a process to a Steam app, in priority order.
pub const APP_ID_ENV_KEYS: [&str; 3] = ["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"];

/// What is known about one process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessInfo {
    /// Process id.
    pub pid: u32,
    /// Command name (`comm`).
    pub comm: String,
    /// Resolved executable, when readable.
    pub exe: Option<PathBuf>,
    /// Command line arguments.
    pub cmdline: Vec<String>,
    /// Selected environment variables (`PROCESS_ENV_KEYS`).
    pub env: HashMap<String, String>,
    /// Full paths of the mapped files, without duplicates. Filled for Steam
    /// itself, processes with a Steam app id and processes matched by a
    /// caller-supplied directory; empty for the rest. (Reports from older host
    /// scripts may carry bare library names.)
    pub libraries: Vec<String>,
    /// Start time in clock ticks since boot (0 when unknown).
    pub start_ticks: u64,
}

/// Field 22 (`starttime`) of a `/proc/<pid>/stat` line; robust to `)` and
/// spaces in the command name.
pub fn start_ticks_from_stat(stat: &str) -> Option<u64> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// The command name (field 2) of a stat line.
fn comm_from_stat(stat: &str) -> Option<&str> {
    let start = stat.find('(')? + 1;
    let end = stat.rfind(')')?;
    (end >= start).then(|| &stat[start..end])
}

/// Uid of the current user, from the owner of `/proc/self`.
pub fn current_uid() -> Option<u32> {
    fs::metadata("/proc/self").ok().map(|m| m.uid())
}

/// Snapshot of this user's processes. Inside Flatpak the host report is used
/// (falling back to `proc_root` when the host is unreachable), otherwise
/// `proc_root` is read directly.
pub fn scan(env: &HostEnv, proc_root: &Path) -> Vec<ProcessInfo> {
    scan_with(env, proc_root, &[])
}

/// Like [`scan`], but also reports (with `exe`, `cmdline` and mapped files)
/// the processes whose executable, command line or mapped files lie under any
/// of `extra_dirs` (install dirs and Wine prefixes of non-Steam games).
pub fn scan_with(env: &HostEnv, proc_root: &Path, extra_dirs: &[PathBuf]) -> Vec<ProcessInfo> {
    if env.in_flatpak
        && let Some(found) = host_processes(env, extra_dirs)
    {
        return found;
    }
    match current_uid() {
        Some(uid) => scan_proc_with(proc_root, uid, extra_dirs),
        None => Vec::new(),
    }
}

/// Read the processes owned by `uid` under `proc_root`, sorted by pid.
pub fn scan_proc(proc_root: &Path, uid: u32) -> Vec<ProcessInfo> {
    scan_proc_with(proc_root, uid, &[])
}

/// Normalise a path for comparison: Windows separators become `/`, a leading
/// drive letter (`Z:`) is dropped, case is folded and a trailing `/` removed.
/// Wine shows the same file as `Z:\home\u\Game` or `/home/u/game`.
pub fn normalize_path(text: &str) -> String {
    let flat = text.replace('\\', "/").to_lowercase();
    let bytes = flat.as_bytes();
    let rest = if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &flat[1..3] == ":/" {
        &flat[2..]
    } else {
        flat.as_str()
    };
    let trimmed = rest.trim_end_matches('/');
    if trimmed.is_empty() && rest.starts_with('/') {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Whether the normalised `path` is `dir` or inside it (`dir` normalised too).
pub fn is_under(dir: &str, path: &str) -> bool {
    dir == "/"
        || path == dir
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether the process runs from, or maps a file in, any of the normalised `dirs`.
fn in_dirs(process: &ProcessInfo, dirs: &[String]) -> bool {
    let exe = process
        .exe
        .as_deref()
        .map(|e| normalize_path(&e.to_string_lossy()));
    let args = process.cmdline.iter().map(|a| normalize_path(a));
    let mut texts = exe.into_iter().chain(args);
    texts.any(|t| dirs.iter().any(|d| is_under(d, &t)))
        || process
            .libraries
            .iter()
            .any(|l| dirs.iter().any(|d| is_under(d, &normalize_path(l))))
}

/// [`scan_proc`] that also reads the mapped files of processes found under
/// `extra_dirs` (by executable, command line or a mapped file).
pub fn scan_proc_with(proc_root: &Path, uid: u32, extra_dirs: &[PathBuf]) -> Vec<ProcessInfo> {
    let dirs: Vec<String> = extra_dirs
        .iter()
        .map(|d| normalize_path(&d.to_string_lossy()))
        .collect();
    let Ok(entries) = fs::read_dir(proc_root) else {
        return Vec::new();
    };
    let mut found: Vec<ProcessInfo> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let dir = entry.path();
            if fs::metadata(&dir).ok()?.uid() != uid {
                return None;
            }
            Some(read_process(&dir, pid, &dirs))
        })
        .collect();
    found.sort_by_key(|p| p.pid);
    found
}

fn read_process(dir: &Path, pid: u32, dirs: &[String]) -> ProcessInfo {
    let text = |name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();
    let stat = text("stat");
    let mut comm = text("comm").trim().to_string();
    if comm.is_empty() {
        comm = comm_from_stat(&stat).unwrap_or_default().to_string();
    }
    let cmdline = fs::read(dir.join("cmdline"))
        .map(|raw| {
            let mut args: Vec<String> = raw
                .split(|b| *b == 0)
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect();
            if args.last().is_some_and(String::is_empty) {
                args.pop();
            }
            args
        })
        .unwrap_or_default();
    let env = fs::read(dir.join("environ"))
        .map(|raw| parse_environ(&raw))
        .unwrap_or_default();
    let mut info = ProcessInfo {
        pid,
        comm,
        exe: fs::read_link(dir.join("exe")).ok(),
        cmdline,
        env,
        libraries: Vec::new(),
        start_ticks: start_ticks_from_stat(&stat).unwrap_or(0),
    };
    let steam = steam_app_id(&info).is_some() || is_steam_process(&info);
    if steam {
        info.libraries = read_maps(&dir.join("maps"));
    } else if !dirs.is_empty() {
        // Wine games often run from `wine64-preloader`: the files they map
        // are the only link to the game directory.
        info.libraries = read_maps(&dir.join("maps"));
        if !in_dirs(&info, dirs) {
            info.libraries.clear();
        }
    }
    info
}

fn parse_environ(raw: &[u8]) -> HashMap<String, String> {
    raw.split(|b| *b == 0)
        .filter_map(|item| {
            let text = String::from_utf8_lossy(item);
            let (key, value) = text.split_once('=')?;
            PROCESS_ENV_KEYS
                .contains(&key)
                .then(|| (key.to_string(), value.to_string()))
        })
        .collect()
}

/// Mapped file paths of a `maps` file, without duplicates, in first-seen order.
fn read_maps(path: &Path) -> Vec<String> {
    let Ok(raw) = fs::read(path) else {
        return Vec::new();
    };
    let mut libs: Vec<String> = Vec::new();
    for line in String::from_utf8_lossy(&raw).lines() {
        // address perms offset dev inode [path, which may contain spaces]
        let mut rest = line;
        for _ in 0..5 {
            rest = rest.trim_start();
            rest = rest.split_once(char::is_whitespace).map_or("", |(_, r)| r);
        }
        let path = rest.trim();
        if path.starts_with('/') && !libs.iter().any(|l| l == path) {
            libs.push(path.to_string());
        }
    }
    libs
}

/// Parse the host shell-script report: `@pid` starts a process; then
/// `KEY=val` (environment), `>exe`, `:arg` (one command-line argument per
/// line), `+path` (a mapped file) and `=<stat line>`. Other lines are ignored,
/// as are lines before the first valid `@pid` and after a malformed one.
pub fn parse_process_report(text: &str) -> Vec<ProcessInfo> {
    let mut processes: Vec<ProcessInfo> = Vec::new();
    let mut active = false;
    for line in text.lines() {
        if let Some(pid) = line.strip_prefix('@') {
            match pid.trim().parse() {
                Ok(pid) => {
                    processes.push(ProcessInfo {
                        pid,
                        ..ProcessInfo::default()
                    });
                    active = true;
                }
                Err(_) => active = false,
            }
            continue;
        }
        let (true, Some(current)) = (active, processes.last_mut()) else {
            continue;
        };
        if let Some(exe) = line.strip_prefix('>') {
            current.exe = (!exe.is_empty()).then(|| PathBuf::from(exe));
        } else if let Some(arg) = line.strip_prefix(':') {
            current.cmdline.push(arg.to_string());
        } else if let Some(lib) = line.strip_prefix('+') {
            if !current.libraries.iter().any(|l| l == lib) {
                current.libraries.push(lib.to_string());
            }
        } else if let Some(stat) = line.strip_prefix('=') {
            current.start_ticks = start_ticks_from_stat(stat).unwrap_or(0);
            if let Some(comm) = comm_from_stat(stat) {
                current.comm = comm.to_string();
            }
        } else if let Some((key, value)) = line.split_once('=')
            && PROCESS_ENV_KEYS.contains(&key)
        {
            current.env.insert(key.to_string(), value.to_string());
        }
    }
    processes
}

/// Steam processes, plus processes under `extra_dirs`, on the host (Flatpak
/// only); `None` when the host is unreachable. The directories are passed to
/// the script as positional arguments, so no quoting is involved.
pub fn host_processes(env: &HostEnv, extra_dirs: &[PathBuf]) -> Option<Vec<ProcessInfo>> {
    let mut argv: Vec<String> = ["sh", "-c", PROCESS_SCRIPT, "sh"].map(String::from).into();
    argv.extend(extra_dirs.iter().map(|d| d.to_string_lossy().into_owned()));
    let out = env.run(&argv, Duration::from_secs(10)).ok()?;
    out.success().then(|| parse_process_report(&out.stdout))
}

/// Executables of the host's processes named `steam` (Flatpak only).
pub fn host_steam_executables(env: &HostEnv) -> Option<Vec<PathBuf>> {
    let out = env
        .run(&["sh", "-c", STEAM_SCRIPT], Duration::from_secs(10))
        .ok()?;
    out.success().then(|| {
        out.stdout
            .lines()
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .collect()
    })
}

/// The Steam app id of a process: first of `SteamAppId`, `SteamGameId`,
/// `STEAM_COMPAT_APP_ID` that is a non-zero number.
pub fn steam_app_id(process: &ProcessInfo) -> Option<u32> {
    APP_ID_ENV_KEYS.iter().find_map(|key| {
        let value = process.env.get(*key)?.trim();
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        value.parse::<u32>().ok().filter(|id| *id != 0)
    })
}

/// Steam app id mapped to the pids of its processes.
pub fn running_app_ids(processes: &[ProcessInfo]) -> BTreeMap<u32, Vec<u32>> {
    let mut found: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for process in processes {
        if let Some(id) = steam_app_id(process) {
            found.entry(id).or_default().push(process.pid);
        }
    }
    found
}

/// Processes whose executable or any command-line argument lies under `dir`.
pub fn processes_under<'a>(processes: &'a [ProcessInfo], dir: &Path) -> Vec<&'a ProcessInfo> {
    processes
        .iter()
        .filter(|p| {
            p.exe.as_deref().is_some_and(|e| e.starts_with(dir))
                || p.cmdline.iter().any(|a| Path::new(a).starts_with(dir))
        })
        .collect()
}

fn is_steam_exe(exe: &Path) -> bool {
    let text = exe.to_string_lossy();
    text.ends_with("/steam") && text.contains("ubuntu12_32")
}

/// True for the Steam client: comm `steam` with an executable ending in
/// `/steam` under `ubuntu12_32`.
pub fn is_steam_process(process: &ProcessInfo) -> bool {
    process.comm == "steam" && process.exe.as_deref().is_some_and(is_steam_exe)
}

/// Whether the Steam client is running (on the host inside Flatpak).
pub fn steam_running(env: &HostEnv, proc_root: &Path) -> bool {
    if env.in_flatpak
        && let Some(exes) = host_steam_executables(env)
    {
        return exes.iter().any(|e| is_steam_exe(e));
    }
    match current_uid() {
        Some(uid) => scan_proc(proc_root, uid).iter().any(is_steam_process),
        None => false,
    }
}
