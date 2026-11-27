//! Steam process control and the live/file decision for launch options.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fgsa_core::hostenv::{HostEnv, HostError};
use fgsa_core::procscan;
use thiserror::Error;

/// How launch options get persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    /// Through the running client's CEF debugger.
    Live,
    /// By editing `localconfig.vdf` while Steam is closed.
    File,
}

/// Errors of Steam process control.
#[derive(Debug, Error)]
pub enum ClientError {
    /// Steam runs without a CEF debugger: it has to be closed first.
    #[error("Steam must be closed")]
    SteamMustClose,
    /// A host command failed to start.
    #[error(transparent)]
    Host(#[from] HostError),
}

/// Decide how to apply launch options.
pub fn decide_apply_mode(
    steam_running: bool,
    cef_available: bool,
) -> Result<ApplyMode, ClientError> {
    match (steam_running, cef_available) {
        (false, _) => Ok(ApplyMode::File),
        (true, true) => Ok(ApplyMode::Live),
        (true, false) => Err(ClientError::SteamMustClose),
    }
}

/// Poll `is_running` every `poll` until it is false; false if `timeout` passes first.
pub fn wait_until_closed(is_running: &dyn Fn() -> bool, timeout: Duration, poll: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !is_running() {
            return true;
        }
        std::thread::sleep(poll);
    }
    !is_running()
}

type RunningCheck = Box<dyn Fn() -> bool + Send + Sync>;

/// Starts, stops and queries the Steam client (via the Flatpak host bridge).
pub struct SteamControl {
    env: HostEnv,
    fallback_bin: Option<PathBuf>,
    is_running: RunningCheck,
    poll: Duration,
}

impl SteamControl {
    /// Default: the running check scans `/proc` (host processes inside Flatpak).
    /// `fallback_bin` (usually `<steam root>/steam.sh`) is used when `steam` is not on PATH.
    pub fn new(env: HostEnv, fallback_bin: Option<PathBuf>) -> Self {
        let probe_env = env.clone();
        Self::with_running_check(
            env,
            fallback_bin,
            Box::new(move || procscan::steam_running(&probe_env, Path::new("/proc"))),
        )
    }

    /// Like `new` with an injected "is Steam running" check.
    pub fn with_running_check(
        env: HostEnv,
        fallback_bin: Option<PathBuf>,
        is_running: RunningCheck,
    ) -> Self {
        Self {
            env,
            fallback_bin,
            is_running,
            poll: Duration::from_millis(500),
        }
    }

    /// Change the shutdown poll interval (tests).
    pub fn with_poll_interval(mut self, poll: Duration) -> Self {
        self.poll = poll;
        self
    }

    /// Whether the Steam client is running.
    pub fn running(&self) -> bool {
        (self.is_running)()
    }

    fn steam_bin(&self) -> String {
        self.env
            .which("steam")
            .or_else(|| self.fallback_bin.clone())
            .map_or_else(|| "steam".to_string(), |p| p.to_string_lossy().into_owned())
    }

    /// Run `steam -shutdown` and wait up to `timeout` for the client to exit.
    pub fn shutdown_steam_within(&self, timeout: Duration) -> Result<bool, ClientError> {
        let bin = self.steam_bin();
        self.env.spawn(&[bin.as_str(), "-shutdown"])?;
        Ok(wait_until_closed(&*self.is_running, timeout, self.poll))
    }

    /// `shutdown_steam_within` with the standard 90 s limit.
    pub fn shutdown_steam(&self) -> Result<bool, ClientError> {
        self.shutdown_steam_within(Duration::from_secs(90))
    }

    /// Start the Steam client in the background.
    pub fn start_steam(&self) -> Result<(), ClientError> {
        let bin = self.steam_bin();
        Ok(self.env.spawn(&[bin.as_str()])?)
    }

    /// Ask Steam to start a game (`steam steam://rungameid/<id>`, else `xdg-open`).
    pub fn launch_game(&self, game_id: u64) -> Result<(), ClientError> {
        let url = format!("steam://rungameid/{game_id}");
        match self.env.which("steam") {
            Some(bin) => Ok(self
                .env
                .spawn(&[bin.to_string_lossy().as_ref(), url.as_str()])?),
            None => Ok(self.env.spawn(&["xdg-open", url.as_str()])?),
        }
    }
}
