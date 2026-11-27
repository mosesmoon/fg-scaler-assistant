//! Work out which executables actually render an installed game.
//!
//! Sources, in order of trust:
//! 1. The launch entries in Steam's appinfo (what Steam actually starts).
//! 2. Unreal Engine `*-Shipping.exe` binaries, which the launch stub spawns.
//! 3. When the launch entry is only a launcher, the largest real executables in
//!    the install directory (e.g. Witcher 3: redprelauncher.exe -> witcher3.exe).

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

/// Shared processes such as Wine services, Steam itself or our own launcher are never the game.
const HELPER_NAMES: &[&str] = &[
    "bash",
    "bwrap",
    "conhost.exe",
    "explorer.exe",
    "flatpak",
    "gameoverlayui",
    "gamescope",
    "mako-run",
    "ntoskrnl.exe",
    "plugplay.exe",
    "pressure-vessel-wrap",
    "proton",
    "pv-adverb",
    "pv-bwrap",
    "reaper",
    "rpcss.exe",
    "services.exe",
    "sh",
    "srt-bwrap",
    "steam",
    "steam.exe",
    "steam-runtime-launch-client",
    "steamwebhelper",
    "svchost.exe",
    "tabtip.exe",
    "winedevice.exe",
    "wine",
    "wine64",
    "wineboot.exe",
    "winemenubuilder.exe",
    "wine-preloader",
    "wine64-preloader",
    "wineserver",
    "xalia.exe",
];
const NON_GAME_LAUNCH_TYPES: &[&str] = &["config", "editor", "server", "manual", "othervr", "vr"];
const SCRIPT_SUFFIXES: &[&str] = &[
    ".sh", ".bat", ".cmd", ".py", ".url", ".lnk", ".txt", ".html",
];
const MIN_GAME_EXE_BYTES: u64 = 8 * 1024 * 1024;
const SCAN_MAX_DEPTH: usize = 5;
const SCAN_MAX_FILES: usize = 20_000;
const MAX_BINARIES: usize = 4;

static LAUNCHER_HINT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)launch|prelaunch|bootstrap|starter|start_protected").ok());
static JUNK_EXE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)unins|setup|install|redist|vcredist|vc_redist|dxsetup|directx|dotnet|",
        r"crash|report|uploader|helper|update|patch|config|settings|benchmark|",
        r"easyanticheat|eac_|battleye|be_service|launcher|cefprocess|webhelper|",
        r"unitycrashhandler|ue4prereq|prereq|touchup|cleanup|quicksfv|dump",
    ))
    .ok()
});
static SHIPPING_EXE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)-Win(64|GDK)-Shipping\.exe$").ok());
static PYTHON_NAME: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^python(\d+(\.\d+)*)?$").ok());
static SKIP_DIRS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(_commonredist|redist|redistributables?|directx|vcredist|",
        r"support|installers?|easyanticheat|battleye|__installer)$",
    ))
    .ok()
});

fn matches(re: &LazyLock<Option<Regex>>, text: &str) -> bool {
    re.as_ref().is_some_and(|r| r.is_match(text))
}

/// One `config.launch.*` entry of a Steam app's appinfo.
///
/// The caller passes the entries ordered by their launch key (as strings), as the
/// order decides which executable comes first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchEntry {
    /// Windows- or Unix-style path of the executable, relative to the install directory.
    pub executable: String,
    /// The entry's `type`; `None` means `default`.
    pub launch_type: Option<String>,
    /// The entry's `config.oslist`, if any (carried along; not used for filtering).
    pub oslist: Option<String>,
    /// The entry's `config.betakey`; entries tied to a beta branch are skipped.
    pub beta_key: Option<String>,
}

impl LaunchEntry {
    fn is_game_launch(&self) -> bool {
        let kind = self
            .launch_type
            .as_deref()
            .unwrap_or("default")
            .to_lowercase();
        !NON_GAME_LAUNCH_TYPES.contains(&kind.as_str())
            && !self.executable.starts_with("steam://")
            && self.beta_key.as_deref().is_none_or(str::is_empty)
    }
}

/// True for names that look like installers, crash reporters, launchers, anti-cheat and the like.
pub fn is_junk_exe(name: &str) -> bool {
    matches(&JUNK_EXE, name)
}

/// False for shared helper processes, libraries and scripts: names that cannot be the game.
pub fn is_matchable(name: &str) -> bool {
    let lowered = name.to_lowercase();
    if name.is_empty() || HELPER_NAMES.contains(&lowered.as_str()) || name.starts_with('.') {
        return false;
    }
    if lowered.starts_with("pressure-vessel") || lowered.starts_with("steam-runtime-") {
        return false;
    }
    if matches(&PYTHON_NAME, &lowered) {
        return false;
    }
    !(lowered.ends_with(".so")
        || lowered.ends_with(".dll")
        || SCRIPT_SUFFIXES.iter().any(|s| lowered.ends_with(s)))
}

/// Resolve a Windows-style relative path on a case-sensitive filesystem.
fn resolve_case_insensitive(root: &Path, relative: &str) -> Option<PathBuf> {
    let mut current = root.to_path_buf();
    for part in relative.trim().split(['\\', '/']) {
        if part.is_empty() || part == "." {
            continue;
        }
        let candidate = current.join(part);
        if candidate.exists() {
            current = candidate;
            continue;
        }
        let wanted = part.to_lowercase();
        let found = fs::read_dir(&current)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().to_lowercase() == wanted)
            })?;
        current = found;
    }
    current.is_file().then_some(current)
}

/// Files under `root` (depth <= 5, at most 20,000 files seen, skipped folders pruned) whose
/// name satisfies `keep`. Like `os.walk`: a folder's files first, then its sub-folders.
fn walk_files(root: &Path, keep: &dyn Fn(&str) -> bool) -> Vec<PathBuf> {
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Kind {
        File,
        Dir,
        LinkedDir,
    }
    fn visit(
        dir: &Path,
        depth: usize,
        seen: &mut usize,
        keep: &dyn Fn(&str) -> bool,
        out: &mut Vec<PathBuf>,
    ) -> bool {
        let Ok(read) = fs::read_dir(dir) else {
            return true;
        };
        let mut entries: Vec<(String, PathBuf, Kind)> = read
            .filter_map(Result::ok)
            .map(|e| {
                let path = e.path();
                let is_dir = fs::metadata(&path).is_ok_and(|m| m.is_dir());
                let linked = e.file_type().is_ok_and(|t| t.is_symlink());
                let kind = match (is_dir, linked) {
                    (false, _) => Kind::File,
                    (true, false) => Kind::Dir,
                    (true, true) => Kind::LinkedDir,
                };
                (e.file_name().to_string_lossy().into_owned(), path, kind)
            })
            .collect();
        entries.sort();
        for (name, path, _) in entries.iter().filter(|(_, _, k)| *k == Kind::File) {
            *seen += 1;
            if *seen > SCAN_MAX_FILES {
                return false;
            }
            if keep(name) {
                out.push(path.clone());
            }
        }
        if depth < SCAN_MAX_DEPTH {
            for (name, path, kind) in &entries {
                if *kind == Kind::Dir
                    && !matches(&SKIP_DIRS, name)
                    && !visit(path, depth + 1, seen, keep, out)
                {
                    return false;
                }
            }
        }
        true
    }
    let mut out = Vec::new();
    let mut seen = 0;
    visit(root, 0, &mut seen, keep, &mut out);
    out
}

fn is_elf(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && magic == *b"\x7fELF"
}

fn largest_game_binaries(install_dir: &Path, windows: bool) -> Vec<PathBuf> {
    let found: Vec<PathBuf> = if windows {
        walk_files(install_dir, &|name| name.to_lowercase().ends_with(".exe"))
    } else {
        walk_files(install_dir, &|name| !name.contains('.'))
            .into_iter()
            .filter(|p| {
                fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0) && is_elf(p)
            })
            .collect()
    };
    let mut candidates: Vec<(u64, PathBuf)> = found
        .into_iter()
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| is_junk_exe(&n.to_string_lossy()))
        })
        .filter_map(|p| {
            let size = fs::metadata(&p).ok()?.len();
            (size >= MIN_GAME_EXE_BYTES).then_some((size, p))
        })
        .collect();
    candidates.sort_by(|a, b| b.cmp(a));
    let Some(&(top, _)) = candidates.first() else {
        return Vec::new();
    };
    // Keep near-equal siblings (e.g. witcher3.exe in x64 and x64_dx12).
    candidates
        .into_iter()
        .filter(|(size, _)| (*size as f64) >= top as f64 * 0.6)
        .map(|(_, p)| p)
        .take(MAX_BINARIES)
        .collect()
}

fn has_exe(install_dir: &Path) -> bool {
    walkdir::WalkDir::new(install_dir)
        .into_iter()
        .filter_map(Result::ok)
        .any(|e| e.file_type().is_file() && e.file_name().to_string_lossy().ends_with(".exe"))
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Absolute paths of the binaries that render the game.
pub fn detect_executables(install_dir: &Path, launch: &[LaunchEntry]) -> Vec<PathBuf> {
    if !install_dir.is_dir() {
        return Vec::new();
    }
    let mut launch_paths: Vec<PathBuf> = Vec::new();
    for entry in launch.iter().filter(|e| e.is_game_launch()) {
        if let Some(path) = resolve_case_insensitive(install_dir, &entry.executable)
            && !launch_paths.contains(&path)
        {
            launch_paths.push(path);
        }
    }
    let windows = (launch_paths.is_empty() && has_exe(install_dir))
        || launch_paths
            .iter()
            .any(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")));

    let shipping = walk_files(install_dir, &|name| matches(&SHIPPING_EXE, name));
    let mut result: Vec<PathBuf> = launch_paths
        .iter()
        .filter(|p| {
            is_matchable(&name_of(p))
                && !p
                    .file_stem()
                    .is_some_and(|s| matches(&LAUNCHER_HINT, &s.to_string_lossy()))
        })
        .cloned()
        .collect();
    for path in shipping {
        if !result.contains(&path) {
            result.push(path);
        }
    }
    if result.is_empty() {
        result = largest_game_binaries(install_dir, windows);
        if result.is_empty() {
            result = launch_paths
                .into_iter()
                .filter(|p| is_matchable(&name_of(p)))
                .collect();
        }
    }
    result
}

/// Process names to match for these executables (matchable ones, case-insensitive dedupe).
pub fn process_names(paths: &[PathBuf]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for path in paths {
        let name = name_of(path);
        if is_matchable(&name) && seen.insert(name.to_lowercase()) {
            names.push(name);
        }
    }
    names
}
