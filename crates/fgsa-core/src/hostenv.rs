//! Reach the host system when running inside a Flatpak sandbox.
//!
//! Outside Flatpak everything here is a thin pass-through. Inside Flatpak the
//! host's processes are invisible, host programs must be started through
//! `flatpak-spawn --host`, and `XDG_*_HOME` points into `~/.var/app/<id>`, so
//! the host's own directories come from `HOST_XDG_*_HOME`.

use std::collections::HashMap;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use thiserror::Error;

/// Default location of the Flatpak marker file.
pub const FLATPAK_INFO: &str = "/.flatpak-info";

/// Environment keys read from game processes.
pub const PROCESS_ENV_KEYS: [&str; 5] = [
    "SteamAppId",
    "SteamGameId",
    "STEAM_COMPAT_APP_ID",
    "MESA_LOADER_DRIVER_OVERRIDE",
    "SDL_AUDIODRIVER",
];

/// Host script: reports the user's Steam processes (Steam itself and those with a
/// Steam app id) and the processes that run from, or map a file in, any directory
/// given as a positional argument (non-Steam games). Per process it prints `@pid`,
/// the selected environment (`KEY=val`), `>exe`, `:arg` per command-line argument,
/// `+path` per mapped file (deduplicated) and `=<stat line>`; see
/// `procscan::parse_process_report`. `FGSA_PROC_ROOT` overrides `/proc` (tests).
pub const PROCESS_SCRIPT: &str = r#"
P=${FGSA_PROC_ROOT:-/proc}
{
    grep -l -a -E 'SteamAppId=|SteamGameId=|STEAM_COMPAT_APP_ID=' "$P"/[0-9]*/environ 2>/dev/null
    grep -l -x -F steam "$P"/[0-9]*/comm 2>/dev/null
    for dir in "$@"; do
        dir=${dir%/}
        [ -n "$dir" ] || continue
        grep -l -a -F -e "$dir/" "$P"/[0-9]*/maps "$P"/[0-9]*/cmdline 2>/dev/null
        for f in "$P"/[0-9]*/exe; do
            case $(readlink "$f" 2>/dev/null) in "$dir"/*) echo "$f";; esac
        done
    done
} | sed -n "s#^$P/\([0-9][0-9]*\)/.*#\1#p" | sort -un | while read -r pid; do
    d=$P/$pid
    [ -O "$d" ] || continue
    printf '@%s\n' "$pid"
    tr '\0' '\n' < "$d/environ" 2>/dev/null | grep -E '^(SteamAppId|SteamGameId|STEAM_COMPAT_APP_ID|MESA_LOADER_DRIVER_OVERRIDE|SDL_AUDIODRIVER)='
    printf '>%s\n' "$(readlink "$d/exe" 2>/dev/null)"
    tr '\n' ' ' < "$d/cmdline" 2>/dev/null | tr '\0' '\n' | sed 's/^/:/'
    sed -n 's/^[^ ]* *[^ ]* *[^ ]* *[^ ]* *[^ ]* *\(\/.*\)$/+\1/p' "$d/maps" 2>/dev/null | sort -u
    s=$(cat "$d/stat" 2>/dev/null) && printf '=%s\n' "$s"
done
exit 0
"#;

/// Host script: prints the executable of every host process named `steam`.
pub const STEAM_SCRIPT: &str = r#"
for f in $(grep -l -x -F steam /proc/[0-9]*/comm 2>/dev/null); do
    d=${f%/comm}
    [ -O "$d" ] || continue
    readlink "$d/exe" 2>/dev/null
done
exit 0
"#;

/// Errors from running host commands.
#[derive(Debug, Error)]
pub enum HostError {
    /// The command line was empty.
    #[error("empty command line")]
    EmptyCommand,
    /// Starting or waiting for the process failed.
    #[error("host command io error: {0}")]
    Io(#[from] std::io::Error),
    /// The command ran longer than its timeout and was killed.
    #[error("host command timed out")]
    Timeout,
}

/// Captured result of a finished host command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Exit code, `None` when killed by a signal.
    pub code: Option<i32>,
    /// Captured standard output (lossy UTF-8).
    pub stdout: String,
    /// Captured standard error (lossy UTF-8).
    pub stderr: String,
}

impl CommandOutput {
    /// True when the command exited with code 0.
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// Environment and filesystem inputs of the host bridge.
#[derive(Debug, Clone, Default)]
pub struct HostEnv {
    /// Whether the process runs inside a Flatpak sandbox.
    pub in_flatpak: bool,
    /// Environment variables.
    pub vars: HashMap<String, String>,
}

impl HostEnv {
    /// Read the real environment, checking `/.flatpak-info`.
    pub fn detect() -> Self {
        Self::detect_with(Path::new(FLATPAK_INFO), std::env::vars().collect())
    }

    /// Build from an explicit marker path and variables (tests).
    pub fn detect_with(flatpak_info: &Path, vars: HashMap<String, String>) -> Self {
        Self {
            in_flatpak: flatpak_info.exists(),
            vars,
        }
    }

    fn var(&self, key: &str) -> Option<&str> {
        self.vars
            .get(key)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }

    /// The command line that runs `cmd` on the host.
    pub fn host_argv<S: AsRef<str>>(&self, cmd: &[S]) -> Vec<String> {
        let mut argv = Vec::with_capacity(cmd.len() + 2);
        if self.in_flatpak {
            argv.push("flatpak-spawn".to_string());
            argv.push("--host".to_string());
        }
        argv.extend(cmd.iter().map(|s| s.as_ref().to_string()));
        argv
    }

    fn command<S: AsRef<str>>(&self, cmd: &[S]) -> Result<Command, HostError> {
        if cmd.is_empty() {
            return Err(HostError::EmptyCommand);
        }
        let argv = self.host_argv(cmd);
        let (program, args) = argv.split_first().ok_or(HostError::EmptyCommand)?;
        let mut command = Command::new(program);
        command.args(args).stdin(Stdio::null());
        Ok(command)
    }

    /// Run a host program and capture its output, killing it after `timeout`.
    pub fn run<S: AsRef<str>>(
        &self,
        cmd: &[S],
        timeout: Duration,
    ) -> Result<CommandOutput, HostError> {
        let mut child = self
            .command(cmd)?
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let out = child.stdout.take().map(drain);
        let err = child.stderr.take().map(drain);
        let deadline = Instant::now() + timeout;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(HostError::Timeout);
            }
            thread::sleep(Duration::from_millis(5));
        };
        let join = |h: Option<thread::JoinHandle<Vec<u8>>>| {
            h.and_then(|h| h.join().ok()).unwrap_or_default()
        };
        Ok(CommandOutput {
            code: status.code(),
            stdout: String::from_utf8_lossy(&join(out)).into_owned(),
            stderr: String::from_utf8_lossy(&join(err)).into_owned(),
        })
    }

    /// Start a host program in the background, detached from this process.
    pub fn spawn<S: AsRef<str>>(&self, cmd: &[S]) -> Result<(), HostError> {
        let mut child = self
            .command(cmd)?
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        // Reaped by a helper thread so the child never lingers as a zombie.
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    /// Like `which`, but looks at the host's PATH inside Flatpak.
    pub fn which(&self, name: &str) -> Option<PathBuf> {
        if !self.in_flatpak {
            return which_in(name, self.var("PATH")?);
        }
        let out = self
            .run(
                &["sh", "-c", "command -v \"$1\"", "sh", name],
                Duration::from_secs(10),
            )
            .ok()?;
        let first = out.stdout.lines().next()?.trim();
        (out.success() && first.starts_with('/')).then(|| PathBuf::from(first))
    }

    /// The user's real config directory (the host's, also inside Flatpak).
    pub fn xdg_config_home(&self) -> Option<PathBuf> {
        self.xdg_dir("XDG_CONFIG_HOME", "HOST_XDG_CONFIG_HOME", ".config")
    }

    /// The user's real data directory (the host's, also inside Flatpak).
    pub fn xdg_data_home(&self) -> Option<PathBuf> {
        self.xdg_dir("XDG_DATA_HOME", "HOST_XDG_DATA_HOME", ".local/share")
    }

    fn xdg_dir(&self, key: &str, host_key: &str, fallback: &str) -> Option<PathBuf> {
        let key = if self.in_flatpak { host_key } else { key };
        match self.var(key) {
            Some(dir) => Some(PathBuf::from(dir)),
            None => self.var("HOME").map(|home| Path::new(home).join(fallback)),
        }
    }
}

fn drain<R: Read + Send + 'static>(mut reader: R) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = reader.read_to_end(&mut buf);
        buf
    })
}

fn which_in(name: &str, path: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    if name.contains('/') {
        let p = PathBuf::from(name);
        return p.is_file().then_some(p);
    }
    path.split(':')
        .filter(|d| !d.is_empty())
        .map(|d| Path::new(d).join(name))
        .find(|c| {
            c.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}
