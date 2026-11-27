//! Live status: has a running game actually loaded the upscaler DLLs?
//!
//! Proton (Wine) maps Windows DLLs from their files, so a DLL that the game loaded shows its
//! path in `/proc/<pid>/maps`. A DLL is only loaded once the game uses the upscaler, so
//! "installed but not loaded" usually means the game has not been switched to it in its
//! graphics settings yet. Games from any launcher are found by their Steam app id (Steam
//! games) or by their install directory (processes that run from, or map a file in, it).
//!
//! Mapped paths are compared case-insensitively by their tail relative to the install
//! directory, because the game may see its library under another prefix (a symlinked
//! library, Steam's runtime container, a Wine `Z:` path).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use fgsa_core::procscan::{ProcessInfo, is_under, normalize_path, steam_app_id};
use serde::Serialize;

/// Clock ticks per second behind `starttime` in `/proc/<pid>/stat` (Linux fixes it at 100).
const CLOCK_TICKS: u64 = 100;
/// A log written this long before the game started still counts as fresh.
const LOG_SLACK: Duration = Duration::from_secs(2);

/// What a watched DLL is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DllRole {
    /// OptiScaler's proxy DLL.
    OptiScaler,
    /// An FSR upscaler DLL (FSR 4 or FSR 3.1), including HelixSR's drop-in at its path.
    FsrUpscaler,
    /// HelixSR's own DLL.
    HelixSr,
    /// HelixSR's DLSS loader.
    DlssLoader,
    /// The ANR frame generation DLL.
    AnrFg,
}

/// One DLL a game is expected to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedDll {
    /// What the DLL is for.
    pub role: DllRole,
    /// Where it is installed.
    pub path: PathBuf,
}

/// One game to look for among the processes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watch {
    /// The caller's key for the game (the result is keyed by it).
    pub game_key: String,
    /// Steam app id; games without one are found by `install_dir`.
    pub app_id: Option<u32>,
    /// The game's install directory.
    pub install_dir: PathBuf,
    /// The directory of the game's `.exe`, when known.
    pub exe_dir: Option<PathBuf>,
    /// The DLLs to look for.
    pub expected: Vec<ExpectedDll>,
    /// `helixsr.log` (or the log to check for freshness).
    pub log: Option<PathBuf>,
}

/// What is known about one running game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunningGame {
    /// The game's process ids, ascending.
    pub pids: Vec<u32>,
    /// Roles with at least one expected DLL mapped.
    pub loaded: Vec<DllRole>,
    /// Roles with expected DLLs, none of them mapped.
    pub not_loaded: Vec<DllRole>,
    /// The log exists and was written since the game started (2 seconds of slack).
    pub log_fresh: bool,
}

impl RunningGame {
    /// The role has a DLL mapped.
    pub fn has_loaded(&self, role: DllRole) -> bool {
        self.loaded.contains(&role)
    }
}

/// A process with its paths normalised once.
struct Prepared<'a> {
    process: &'a ProcessInfo,
    /// Normalised executable and command-line arguments.
    runs: Vec<String>,
    /// Normalised mapped files.
    maps: Vec<String>,
}

fn prepare(processes: &[ProcessInfo]) -> Vec<Prepared<'_>> {
    processes
        .iter()
        .map(|process| Prepared {
            process,
            runs: process
                .exe
                .iter()
                .map(|e| normalize_path(&e.to_string_lossy()))
                .chain(process.cmdline.iter().map(|a| normalize_path(a)))
                .collect(),
            maps: process
                .libraries
                .iter()
                .map(|l| normalize_path(l))
                .collect(),
        })
        .collect()
}

/// A watched DLL as something a mapped path can be compared with.
struct Needle {
    role: DllRole,
    /// `/<install dir name>/<tail>`: any mapped path ending so matches.
    suffix: String,
    /// Full normalised paths that match (the DLL's own and its resolved form).
    exact: Vec<String>,
}

fn norm(path: &Path) -> String {
    normalize_path(&path.to_string_lossy())
}

/// The install dir as written and with symlinks resolved, normalised, without repeats.
fn roots(dir: &Path) -> Vec<String> {
    let mut roots = vec![norm(dir)];
    if let Ok(real) = fs::canonicalize(dir) {
        let real = norm(&real);
        if !roots.contains(&real) {
            roots.push(real);
        }
    }
    roots
}

fn needles(watch: &Watch, roots: &[String]) -> Vec<Needle> {
    let name = watch
        .install_dir
        .file_name()
        .map(|n| normalize_path(&n.to_string_lossy()))
        .unwrap_or_default();
    watch
        .expected
        .iter()
        .map(|dll| {
            let full = norm(&dll.path);
            let mut exact = vec![full.clone()];
            if let Ok(real) = fs::canonicalize(&dll.path) {
                exact.push(norm(&real));
            }
            let tail = roots
                .iter()
                .find_map(|root| full.strip_prefix(root.as_str())?.strip_prefix('/'));
            let suffix = match tail {
                Some(tail) if !name.is_empty() => format!("/{name}/{tail}"),
                _ => full.clone(),
            };
            if let Some(tail) = tail {
                // Reached through another spelling of the install dir (symlink, `Z:`).
                exact.extend(roots.iter().map(|r| format!("{r}/{tail}")));
            }
            Needle {
                role: dll.role,
                suffix,
                exact,
            }
        })
        .collect()
}

fn mapped(needle: &Needle, maps: &[String]) -> bool {
    maps.iter()
        .any(|m| m.ends_with(&needle.suffix) || needle.exact.iter().any(|e| e == m))
}

/// Seconds since boot to wall-clock time of a process start.
fn started(process: &ProcessInfo, boot: Option<SystemTime>) -> Option<SystemTime> {
    if process.start_ticks == 0 {
        return None;
    }
    Some(boot? + Duration::from_millis(process.start_ticks * 1000 / CLOCK_TICKS))
}

/// The time the system booted, from `btime` in `<proc_root>/stat`.
pub fn boot_time(proc_root: &Path) -> Option<SystemTime> {
    let text = fs::read_to_string(proc_root.join("stat")).ok()?;
    let secs: u64 = text
        .lines()
        .find_map(|l| l.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
}

fn log_fresh(log: Option<&Path>, pids: &[&ProcessInfo], boot: Option<SystemTime>) -> bool {
    let Some(mtime) = log
        .and_then(|p| fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
    else {
        return false;
    };
    match pids.iter().filter_map(|p| started(p, boot)).min() {
        Some(start) => mtime + LOG_SLACK >= start,
        None => true,
    }
}

/// Which watched games are running, keyed by `Watch::game_key`. Reads the boot time from the
/// real `/proc/stat` to judge log freshness; see [`detect_running_at`].
pub fn detect_running(
    watches: &[Watch],
    processes: &[ProcessInfo],
) -> BTreeMap<String, RunningGame> {
    detect_running_at(watches, processes, boot_time(Path::new("/proc")))
}

/// [`detect_running`] with the boot time given (`None`: process start times are unknown, so
/// an existing log counts as fresh).
///
/// A game is running when a process has its Steam app id, or, for a game without one, when a
/// process runs from or maps a file under its install directory.
pub fn detect_running_at(
    watches: &[Watch],
    processes: &[ProcessInfo],
    boot: Option<SystemTime>,
) -> BTreeMap<String, RunningGame> {
    let prepared = prepare(processes);
    let mut found = BTreeMap::new();
    for watch in watches {
        let roots = roots(&watch.install_dir);
        let members: Vec<&Prepared> = prepared
            .iter()
            .filter(|p| match watch.app_id {
                Some(id) => steam_app_id(p.process) == Some(id),
                None => p
                    .runs
                    .iter()
                    .chain(&p.maps)
                    .any(|t| roots.iter().any(|r| is_under(r, t))),
            })
            .collect();
        if members.is_empty() {
            continue;
        }
        let mut pids: Vec<u32> = members.iter().map(|p| p.process.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        let mut roles: BTreeMap<DllRole, bool> = BTreeMap::new();
        for needle in needles(watch, &roots) {
            let hit = members.iter().any(|p| mapped(&needle, &p.maps));
            *roles.entry(needle.role).or_insert(false) |= hit;
        }
        let with = |want: bool| -> Vec<DllRole> {
            roles
                .iter()
                .filter(|(_, hit)| **hit == want)
                .map(|(role, _)| *role)
                .collect()
        };
        let (loaded, not_loaded) = (with(true), with(false));
        let procs: Vec<&ProcessInfo> = members.iter().map(|p| p.process).collect();
        found.insert(
            watch.game_key.clone(),
            RunningGame {
                pids,
                loaded,
                not_loaded,
                log_fresh: log_fresh(watch.log.as_deref(), &procs, boot),
            },
        );
    }
    found
}
