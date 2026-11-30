//! When the runtime poll runs.
//!
//! `runtime.poll` reads `/proc` twice per call, so an idle app must not do it. The decision is a
//! pure function of the window's state ([`PollGate::decide`]) and a small supervisor thread
//! applies it to the backend's poller once a second:
//!
//! * the main window is visible, not minimised, and focused or was focused less than
//!   [`RECENT_USE`] ago: poll every [`UI_INTERVAL`] (3 s, what the game cards show);
//! * otherwise nothing, with one exception: while the game-start overlay setting is on the app
//!   keeps a slower [`WATCH_INTERVAL`] poll, because the overlay is meant to appear while the
//!   user is in the game and this window is behind it or minimised, and without a poll nothing
//!   could notice that a game has started. [`BACKGROUND_WATCH`] switches this off.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use fgsa_backend::{Backend, RuntimePoller};

/// Poll period while the window is in use.
pub const UI_INTERVAL: Duration = Duration::from_secs(3);
/// Poll period of the background watch for the overlay.
pub const WATCH_INTERVAL: Duration = Duration::from_secs(5);
/// How long a window that lost focus still counts as in use.
pub const RECENT_USE: Duration = Duration::from_secs(60);
/// Consecutive seconds without a window after which the supervisor gives up.
const MISSING_LIMIT: u32 = 10;
/// Keep a slow poll for the overlay while the window is not in use (see the module docs).
pub const BACKGROUND_WATCH: bool = true;

/// What the main window is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSnapshot {
    /// The window is shown (not hidden).
    pub visible: bool,
    /// The window is minimised.
    pub minimized: bool,
    /// The window has the input focus.
    pub focused: bool,
}

/// How often the runtime is polled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollMode {
    /// Not at all.
    Off,
    /// For the visible window: every [`UI_INTERVAL`].
    Ui,
    /// For the overlay only: every [`WATCH_INTERVAL`].
    Watch,
}

impl PollMode {
    /// The poll period, `None` for [`PollMode::Off`].
    pub fn interval(self) -> Option<Duration> {
        match self {
            Self::Off => None,
            Self::Ui => Some(UI_INTERVAL),
            Self::Watch => Some(WATCH_INTERVAL),
        }
    }
}

/// Remembers when the window was last in use.
#[derive(Debug, Clone, Copy)]
pub struct PollGate {
    last_in_use: Instant,
}

impl PollGate {
    /// A gate that counts the window as in use at `now` (the app has just started).
    pub fn new(now: Instant) -> Self {
        Self { last_in_use: now }
    }

    /// The mode for the window's state at `now`. `overlay_watch` is "the overlay setting is on".
    pub fn decide(
        &mut self,
        now: Instant,
        window: WindowSnapshot,
        overlay_watch: bool,
    ) -> PollMode {
        let shown = window.visible && !window.minimized;
        if shown && window.focused {
            self.last_in_use = now;
        }
        let in_use = shown && now.saturating_duration_since(self.last_in_use) <= RECENT_USE;
        if in_use {
            PollMode::Ui
        } else if overlay_watch && BACKGROUND_WATCH {
            PollMode::Watch
        } else {
            PollMode::Off
        }
    }
}

/// The supervisor thread: asks `snapshot` for the window's state every second and starts,
/// restarts or stops the backend's poller accordingly. Stops when it is dropped or `snapshot`
/// has returned `None` for ten seconds in a row (the window is gone).
pub struct PollSupervisor {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl PollSupervisor {
    /// Starts the supervisor.
    pub fn spawn(
        backend: Arc<Backend>,
        overlay_enabled: Arc<AtomicBool>,
        snapshot: impl Fn() -> Option<WindowSnapshot> + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = std::thread::spawn(move || {
            let mut gate = PollGate::new(Instant::now());
            let mut mode = PollMode::Off;
            let mut poller: Option<RuntimePoller> = None;
            let mut missing = 0_u32;
            while !flag.load(Ordering::Relaxed) {
                let Some(window) = snapshot() else {
                    // The window may not exist yet at start-up; it is gone for good after a while.
                    missing += 1;
                    if missing >= MISSING_LIMIT {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                };
                missing = 0;
                let next = gate.decide(
                    Instant::now(),
                    window,
                    overlay_enabled.load(Ordering::Relaxed),
                );
                if next != mode {
                    // Dropping the old poller stops its thread before the new one starts.
                    poller = None;
                    if let Some(every) = next.interval() {
                        if next == PollMode::Ui {
                            // A window that comes back shows fresh data at once, not 3 s later.
                            backend.emit_runtime();
                        }
                        poller = Some(backend.spawn_runtime_poller(every));
                    }
                    log::debug!("runtime poll: {mode:?} -> {next:?}");
                    mode = next;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            drop(poller);
        });
        Self {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for PollSupervisor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOCUSED: WindowSnapshot = WindowSnapshot {
        visible: true,
        minimized: false,
        focused: true,
    };

    fn later(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn a_focused_window_polls_every_three_seconds() {
        let t0 = Instant::now();
        let mut gate = PollGate::new(t0);
        let mode = gate.decide(t0, FOCUSED, false);
        assert_eq!(mode, PollMode::Ui);
        assert_eq!(mode.interval(), Some(Duration::from_secs(3)));
    }

    #[test]
    fn an_unfocused_window_keeps_polling_for_a_minute_then_pauses() {
        let t0 = Instant::now();
        let mut gate = PollGate::new(t0);
        gate.decide(t0, FOCUSED, false);
        let blurred = WindowSnapshot {
            focused: false,
            ..FOCUSED
        };
        assert_eq!(gate.decide(later(t0, 30), blurred, false), PollMode::Ui);
        assert_eq!(gate.decide(later(t0, 60), blurred, false), PollMode::Ui);
        assert_eq!(gate.decide(later(t0, 61), blurred, false), PollMode::Off);
        // focus comes back: resumes at once
        assert_eq!(gate.decide(later(t0, 90), FOCUSED, false), PollMode::Ui);
    }

    #[test]
    fn minimised_and_hidden_windows_pause_at_once() {
        let t0 = Instant::now();
        let mut gate = PollGate::new(t0);
        gate.decide(t0, FOCUSED, false);
        let minimized = WindowSnapshot {
            minimized: true,
            ..FOCUSED
        };
        assert_eq!(gate.decide(later(t0, 1), minimized, false), PollMode::Off);
        let hidden = WindowSnapshot {
            visible: false,
            ..FOCUSED
        };
        assert_eq!(gate.decide(later(t0, 2), hidden, false), PollMode::Off);
        // shown again
        assert_eq!(gate.decide(later(t0, 3), FOCUSED, false), PollMode::Ui);
    }

    #[test]
    fn the_overlay_setting_keeps_a_slow_watch_while_the_window_is_not_in_use() {
        let t0 = Instant::now();
        let mut gate = PollGate::new(t0);
        let minimized = WindowSnapshot {
            minimized: true,
            ..FOCUSED
        };
        let mode = gate.decide(t0, minimized, true);
        assert_eq!(mode, PollMode::Watch);
        assert_eq!(mode.interval(), Some(Duration::from_secs(5)));
        // the UI poll wins while the window is in use
        assert_eq!(gate.decide(later(t0, 1), FOCUSED, true), PollMode::Ui);
    }

    #[test]
    fn a_new_gate_counts_an_unfocused_window_as_just_used() {
        let t0 = Instant::now();
        let mut gate = PollGate::new(t0);
        let blurred = WindowSnapshot {
            focused: false,
            ..FOCUSED
        };
        assert_eq!(gate.decide(t0, blurred, false), PollMode::Ui);
    }
}
