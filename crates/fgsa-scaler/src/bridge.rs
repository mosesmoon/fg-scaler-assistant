//! HelixSR 2.0 and newer install into games through the release's own installer.
//!
//! Every such release carries `setup/helixsr_bridge.py`, the program HelixSR's own desktop app
//! runs: one command per call, one JSON object as the answer. It is run as a separate program
//! from the user's HelixSR folder (HelixSR's setup scripts may be run, never copied), so
//! HelixSR's own app and this tool install the same files and can update or remove what the
//! others installed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use fgsa_core::hostenv::{HostEnv, HostError};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::helixsr::{FrameGenKind, HelixSrFolder};

/// Longest a bridge call may run (an install copies a few hundred MB; a full game scan is
/// part of each call).
pub const TIMEOUT: Duration = Duration::from_secs(900);

/// The interpreter used when none is given.
pub const DEFAULT_PYTHON: &str = "python3";

/// Runs the installer as `python -I script ...` would, except that a file or folder the user
/// may not read counts as not there (as `os.path.exists` does). HelixSR's scan looks into
/// every game's folders, and one folder elsewhere without read permission (a mod's, a
/// root-owned one) would otherwise stop it with `PermissionError` before it reaches the game
/// being installed.
pub const RUNNER: &str = r#"
import pathlib, runpy, sys
def _tolerant(name):
    original = getattr(pathlib.Path, name)
    def method(self, *args, **kwargs):
        try:
            return original(self, *args, **kwargs)
        except PermissionError:
            return False
    method.__name__ = name
    setattr(pathlib.Path, name, method)
for _name in ("exists", "is_file", "is_dir", "is_symlink"):
    _tolerant(_name)
del _tolerant, _name
script = sys.argv[1]
sys.argv = sys.argv[1:]
runpy.run_path(script, run_name="__main__")
"#;

/// Shell wrapper: enter the release folder and drop `PYTHONHOME` / `PYTHONPATH` before running.
const WRAPPER: &str = "cd \"$1\" || exit 126; shift; unset PYTHONHOME PYTHONPATH; exec \"$@\"";

/// Why a bridge call failed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BridgeError {
    /// The installer or the interpreter could not be started.
    #[error("the HelixSR installer cannot run: {0}")]
    NotRunnable(String),
    /// The call ran longer than its timeout and was stopped.
    #[error("the HelixSR installer timed out")]
    Timeout,
    /// The installer ended without a JSON answer; the text is the end of its output.
    #[error("the HelixSR installer gave no answer: {0}")]
    BadOutput(String),
    /// The installer answered `ok: false`; HelixSR's own message and its progress lines.
    #[error("the HelixSR installer failed: {error}")]
    Failed {
        /// HelixSR's error message.
        error: String,
        /// The messages it printed before failing.
        messages: Vec<String>,
    },
}

/// How HelixSR is installed into a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallWay {
    /// HelixSR Scaler (HelixSR's OptiScaler build).
    Scaler,
    /// The FSR drop-in.
    Fsr,
}

impl InstallWay {
    fn arg(self) -> &'static str {
        match self {
            Self::Scaler => "scaler",
            Self::Fsr => "fsr",
        }
    }
}

/// Parameters of the `install` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRequest {
    /// The game's folder.
    pub game: PathBuf,
    /// The way to install.
    pub way: InstallWay,
    /// File name for HelixSR Scaler's DLL in the game (default `dxgi.dll`).
    pub scaler_name: Option<String>,
    /// HelixSR Scaler's version, recorded by the installer.
    pub scaler_version: Option<String>,
    /// The user accepted the anti-cheat risk (HelixSR Scaler).
    pub anticheat_ok: bool,
    /// HelixSR's frame generation on or off (HelixSR Scaler); `None`: an update keeps it as
    /// it was, a new install is off. Only sent to releases whose installer switches it
    /// ([`FrameGenKind::Dlssg`] and the 3.0 - 3.3 releases); HelixSR 3.4's installer ignores
    /// `--fg` and its frame generation is switched in `OptiScaler.ini`
    /// ([`crate::hxscaler::set_fg`]), so it is left out for [`FrameGenKind::Custom`].
    pub fg: Option<bool>,
}

/// One bridge command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Install into a game (also switches, updates and repairs).
    Install(InstallRequest),
    /// Remove HelixSR from a game.
    Remove {
        /// The game's folder.
        game: PathBuf,
    },
    /// Switch HelixSR's frame generation on or off in a game with HelixSR Scaler (HelixSR 2.0
    /// only: HelixSR 3.4's installer cannot switch its frame generation, see
    /// `docs/upstream/helixsr-3.4.md`).
    ScalerFg {
        /// The game's folder.
        game: PathBuf,
        /// On or off.
        on: bool,
    },
}

impl Command {
    /// The command word the installer takes.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Install(_) => "install",
            Self::Remove { .. } => "remove",
            Self::ScalerFg { .. } => "scaler-fg",
        }
    }

    /// The command's arguments for this release.
    pub fn args(&self, folder: &HelixSrFolder) -> Vec<String> {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        match self {
            Self::Install(request) => {
                let mut args = vec!["--game".to_owned(), text(&request.game)];
                args.extend(["--way".to_owned(), request.way.arg().to_owned()]);
                if request.way == InstallWay::Scaler {
                    args.extend(["--scaler".to_owned(), text(&folder.scaler_pkg)]);
                    if let Some(version) =
                        request.scaler_version.as_deref().filter(|v| !v.is_empty())
                    {
                        args.extend(["--scaler-version".to_owned(), version.to_owned()]);
                    }
                    if let Some(name) = request.scaler_name.as_deref().filter(|n| !n.is_empty()) {
                        args.extend(["--scaler-name".to_owned(), name.to_owned()]);
                    }
                    if request.anticheat_ok {
                        args.extend(["--anticheat-ok".to_owned(), "yes".to_owned()]);
                    }
                    if let Some(fg) = request
                        .fg
                        .filter(|_| folder.frame_gen_kind() != FrameGenKind::Custom)
                    {
                        args.extend(["--fg".to_owned(), if fg { "on" } else { "off" }.to_owned()]);
                    }
                }
                args
            }
            Self::Remove { game } => vec!["--game".to_owned(), text(game)],
            Self::ScalerFg { game, on } => vec![
                "--game".to_owned(),
                text(game),
                "--on".to_owned(),
                on.to_string(),
            ],
        }
    }
}

/// A successful bridge answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// HelixSR's progress and result lines.
    pub messages: Vec<String>,
    /// The whole JSON object (`ok`, `messages` and whatever else the installer adds).
    pub data: Map<String, Value>,
}

/// Runs HelixSR's installer.
#[derive(Debug, Clone)]
pub struct Bridge<'a> {
    host: &'a HostEnv,
    python: String,
    timeout: Duration,
}

impl<'a> Bridge<'a> {
    /// A bridge using `python3` from the host's `PATH` and the 900 s timeout.
    pub fn new(host: &'a HostEnv) -> Self {
        Self {
            host,
            python: DEFAULT_PYTHON.to_owned(),
            timeout: TIMEOUT,
        }
    }

    /// Use this interpreter (a name looked up on the host, or a path).
    pub fn with_python(mut self, python: impl Into<String>) -> Self {
        self.python = python.into();
        self
    }

    /// Stop a call after this long.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn interpreter(&self) -> Result<String, BridgeError> {
        if self.python.contains('/') {
            return Ok(self.python.clone());
        }
        self.host
            .which(&self.python)
            .map(|p| p.to_string_lossy().into_owned())
            .ok_or_else(|| BridgeError::NotRunnable(format!("{} was not found", self.python)))
    }

    /// Runs a typed command.
    pub fn run(&self, folder: &HelixSrFolder, command: &Command) -> Result<Answer, BridgeError> {
        self.run_raw(folder, command.name(), &command.args(folder))
    }

    /// Runs one command by name with its arguments; its JSON answer, or the error with
    /// HelixSR's own message.
    pub fn run_raw(
        &self,
        folder: &HelixSrFolder,
        command: &str,
        args: &[String],
    ) -> Result<Answer, BridgeError> {
        let script = &folder.bridge;
        if !script.is_file() {
            return Err(BridgeError::NotRunnable(format!(
                "{} is missing",
                script.display()
            )));
        }
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut argv = vec![
            "sh".to_owned(),
            "-c".to_owned(),
            WRAPPER.to_owned(),
            "sh".to_owned(),
            text(&folder.path),
            self.interpreter()?,
            "-I".to_owned(),
            "-c".to_owned(),
            RUNNER.to_owned(),
            text(script),
            text(&folder.path),
            command.to_owned(),
        ];
        argv.extend(args.iter().cloned());
        let done = self.host.run(&argv, self.timeout).map_err(|e| match e {
            HostError::Timeout => BridgeError::Timeout,
            other => BridgeError::NotRunnable(other.to_string()),
        })?;
        let Some(answer) = last_json_object(&done.stdout) else {
            let output = if done.stderr.trim().is_empty() {
                &done.stdout
            } else {
                &done.stderr
            };
            let lines: Vec<&str> = output.trim().lines().collect();
            let tail = lines[lines.len().saturating_sub(3)..].join(" ");
            let text = if tail.is_empty() {
                match done.code {
                    Some(code) => format!("exit code {code}"),
                    None => "terminated by a signal".to_owned(),
                }
            } else {
                tail
            };
            // The shell wrapper's own failures: the folder or the interpreter cannot be used.
            return Err(if matches!(done.code, Some(126 | 127)) {
                BridgeError::NotRunnable(text)
            } else {
                BridgeError::BadOutput(text)
            });
        };
        let messages: Vec<String> = match answer.get("messages") {
            Some(Value::Array(items)) => items.iter().map(plain).collect(),
            _ => Vec::new(),
        };
        if !truthy(answer.get("ok")) {
            let error = answer
                .get("error")
                .filter(|v| truthy(Some(v)))
                .map(plain)
                .unwrap_or_else(|| "failed".to_owned());
            return Err(BridgeError::Failed { error, messages });
        }
        let mut data = answer;
        data.insert(
            "messages".to_owned(),
            Value::Array(messages.iter().cloned().map(Value::String).collect()),
        );
        Ok(Answer { messages, data })
    }
}

/// The last stdout line that starts with `{` and is a JSON object.
fn last_json_object(stdout: &str) -> Option<Map<String, Value>> {
    stdout.lines().rev().find_map(|line| {
        let line = line.trim();
        if !line.starts_with('{') {
            return None;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(map)) => Some(map),
            _ => None,
        }
    })
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}
