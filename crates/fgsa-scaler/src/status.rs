//! What a game card says about the upscaler, as typed data (the UI turns it into words).
//!
//! [`describe`] combines the install state, its issues, the live status of a running game
//! ([`RunningGame`]), `helixsr.log` and the GPU into a [`CardStatus`]: a headline, a tone, line
//! items and notes. "Launch option missing" is added by the caller, which reads the launch
//! options.

use fgsa_core::gpu::Gpu;
use serde::Serialize;

use crate::hxlog::{LogProblem, LogSummary};
use crate::issues::{HelixSrKind, InstallState, Issue};
use crate::records::ScalerChoice;
use crate::runtime::{DllRole, RunningGame};

/// How serious the status is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// Working as intended.
    Good,
    /// Informational.
    Info,
    /// Needs the user to do something.
    Warning,
    /// Something is wrong.
    Error,
}

/// The upscaler a headline is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpscalerLabel {
    /// FSR 4 / FSR 3.1 through OptiScaler.
    Fsr {
        /// The installed choice.
        choice: ScalerChoice,
    },
    /// HelixSR.
    HelixSr {
        /// Which way HelixSR is installed.
        way: HelixSrKind,
        /// The version named in `helixsr.log`, when known.
        version: Option<String>,
    },
}

/// The upscaler option to pick in the game's graphics settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InGameOption {
    /// DLSS, FSR or XeSS (OptiScaler takes over whichever is picked).
    DlssFsrOrXess,
    /// DLSS.
    Dlss,
    /// AMD FSR.
    AmdFsr,
}

/// The first thing the card says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Headline {
    /// No upscaler installed.
    NotInstalled,
    /// Installed, the game is not running.
    Installed {
        /// What is installed.
        upscaler: UpscalerLabel,
    },
    /// The game runs without an upscaler from this tool.
    RunningWithout,
    /// The game has loaded the upscaler.
    Loaded {
        /// What is loaded.
        upscaler: UpscalerLabel,
    },
    /// The upscaler is installed but not loaded: pick `select` in the game.
    NotLoadedYet {
        /// What is installed.
        upscaler: UpscalerLabel,
        /// The in-game option that makes the game load it.
        select: InGameOption,
    },
}

/// A line under the headline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LineKind {
    /// OptiScaler's DLL; its menu opens with Insert.
    OptiScaler {
        /// OptiScaler's file name, when known.
        name: Option<String>,
    },
    /// HelixSR Scaler's DLL; its menu opens with Insert.
    HelixSrScaler {
        /// The file name, when known.
        name: Option<String>,
    },
    /// HelixSR's DLSS loader.
    DlssLoader,
    /// The network kernels' lane count, from `helixsr.log`.
    WaveSize {
        /// 32 or 64.
        lanes: u32,
    },
}

/// A line item and whether the live game shows it active.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatusLine {
    /// What the line is about.
    pub kind: LineKind,
    /// The DLL is loaded (or the value was read from the log).
    pub active: bool,
}

/// A note under the lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Note {
    /// A problem with the install.
    Issue {
        /// The problem.
        issue: Issue,
    },
    /// A problem line from `helixsr.log`.
    LogProblem {
        /// The line and what it reports.
        problem: LogProblem,
    },
    /// wave32 on an RDNA 3 or newer GPU: offer `WaveSize = 64`.
    Wave32 {
        /// The setting value to offer.
        suggest_wave_size: u32,
    },
}

/// The status of one game card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CardStatus {
    /// The first line.
    pub headline: Headline,
    /// Its tone.
    pub tone: Tone,
    /// Line items.
    pub lines: Vec<StatusLine>,
    /// Notes.
    pub notes: Vec<Note>,
    /// The game's process ids (empty when it is not running).
    pub pids: Vec<u32>,
}

/// The wave size to set when the network runs with wave32.
const WAVE64: u32 = 64;

/// HelixSR the OptiScaler way on an RDNA 3 or newer GPU, running its network with wave32
/// (the log of a run that started after the game did): offer `WaveSize = 64`.
pub fn wave32_problem(
    install: &InstallState,
    running: Option<&RunningGame>,
    log: Option<&LogSummary>,
    gpu: Option<&Gpu>,
) -> bool {
    matches!(
        install,
        InstallState::HelixSrPresent {
            kind: HelixSrKind::OptiScaler
        }
    ) && running.is_some()
        && gpu.is_some_and(Gpu::rdna3_or_newer)
        && log.is_some_and(|l| l.wave == Some(32))
}

fn loaded(game: &RunningGame, roles: &[DllRole]) -> bool {
    roles.iter().any(|r| game.has_loaded(*r))
}

fn select_option(kind: HelixSrKind) -> InGameOption {
    match kind {
        HelixSrKind::Direct => InGameOption::AmdFsr,
        HelixSrKind::OptiScaler => InGameOption::DlssFsrOrXess,
        HelixSrKind::Scaler | HelixSrKind::Dlss => InGameOption::Dlss,
    }
}

/// Describe a game card. `running` is `None` while the game is not running; `log_summary` is
/// the game's `helixsr.log`, only meant for a log that is fresh for the running game.
pub fn describe(
    install: &InstallState,
    issues: &[Issue],
    running: Option<&RunningGame>,
    log_summary: Option<&LogSummary>,
    gpu: Option<&Gpu>,
) -> CardStatus {
    let mut lines = Vec::new();
    let mut notes: Vec<Note> = issues.iter().map(|&issue| Note::Issue { issue }).collect();
    let pids = running.map(|g| g.pids.clone()).unwrap_or_default();
    let log = log_summary.filter(|_| running.is_some());

    let (upscaler, upscaler_roles, helper_name, way) = match install {
        InstallState::NotInstalled => {
            let (headline, tone) = match running {
                Some(_) => (Headline::RunningWithout, Tone::Info),
                None => (Headline::NotInstalled, Tone::Info),
            };
            return CardStatus {
                headline,
                tone,
                lines,
                notes,
                pids,
            };
        }
        InstallState::Scaler {
            optiscaler_name, ..
        } => {
            let choice = install.choice().unwrap_or(ScalerChoice::Fsr3);
            (
                UpscalerLabel::Fsr { choice },
                [DllRole::FsrUpscaler].as_slice(),
                Some(optiscaler_name.clone()),
                None,
            )
        }
        InstallState::HelixSrPresent { kind } => (
            UpscalerLabel::HelixSr {
                way: *kind,
                version: log.and_then(|l| l.version.clone()),
            },
            [DllRole::HelixSr, DllRole::FsrUpscaler].as_slice(),
            None,
            Some(*kind),
        ),
    };

    let Some(game) = running else {
        // Not running: nothing live to say; the issues are the notes.
        let tone = if issues.is_empty() {
            Tone::Info
        } else {
            Tone::Warning
        };
        return CardStatus {
            headline: Headline::Installed { upscaler },
            tone,
            lines,
            notes,
            pids,
        };
    };

    let upscaler_loaded = loaded(game, upscaler_roles);
    let helper_loaded = loaded(game, &[DllRole::OptiScaler, DllRole::DlssLoader]);
    let (select, helper) = match (install, way) {
        (InstallState::Scaler { .. }, _) => (
            InGameOption::DlssFsrOrXess,
            Some(LineKind::OptiScaler { name: helper_name }),
        ),
        (_, Some(kind)) => (
            select_option(kind),
            match kind {
                HelixSrKind::OptiScaler => Some(LineKind::OptiScaler { name: None }),
                HelixSrKind::Scaler => Some(LineKind::HelixSrScaler { name: None }),
                HelixSrKind::Dlss => Some(LineKind::DlssLoader),
                HelixSrKind::Direct => None,
            },
        ),
        _ => (InGameOption::DlssFsrOrXess, None),
    };
    let (headline, mut tone) = if upscaler_loaded {
        (Headline::Loaded { upscaler }, Tone::Good)
    } else {
        (Headline::NotLoadedYet { upscaler, select }, Tone::Warning)
    };
    if let Some(kind) = helper {
        lines.push(StatusLine {
            kind,
            active: helper_loaded,
        });
    }

    if matches!(install, InstallState::HelixSrPresent { .. })
        && let Some(log) = log
    {
        if let Some(lanes) = log.wave {
            lines.push(StatusLine {
                kind: LineKind::WaveSize { lanes },
                active: true,
            });
        }
        for problem in &log.problems {
            notes.push(Note::LogProblem {
                problem: problem.clone(),
            });
        }
        if !log.problems.is_empty() && upscaler_loaded {
            tone = Tone::Error;
        }
    }
    if wave32_problem(install, running, log, gpu) {
        notes.push(Note::Wave32 {
            suggest_wave_size: WAVE64,
        });
    }
    if tone == Tone::Good && !issues.is_empty() {
        tone = Tone::Warning;
    }
    CardStatus {
        headline,
        tone,
        lines,
        notes,
        pids,
    }
}
