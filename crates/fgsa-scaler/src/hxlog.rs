//! Read HelixSR's `helixsr.log`: what HelixSR reported the last time a game ran.
//!
//! HelixSR writes `helixsr.log` next to its DLL (the game's HelixSR folder, next to the game's
//! FSR DLL, or next to the `.exe` for the DLSS way). Its README points at two things: the
//! `wave size:` line (which lane count the network kernels run with) and the reason when the
//! network is not running. Lines are matched loosely so a later HelixSR version with different
//! wording still shows up.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use regex::Regex;
use serde::{Deserialize, Serialize};

const TAIL_BYTES: u64 = 256 * 1024;
const MAX_PROBLEMS: usize = 4;

static VERSION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"HelixSR ([0-9]+\.[0-9]+\.[0-9]+)").ok());
static WAVE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)wave\s*size\s*:").ok());
static WAVE32: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)network kernels\s+wave\s*32").ok());
static WAVE64: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)network kernels\s+wave\s*64").ok());
static PROBLEM: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)\berror\b|\bfailed\b|not running|red frame|red border").ok());

/// What kind of problem a log line reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// The line says `error`.
    Error,
    /// The line says `failed`.
    Failed,
    /// The line says the network is not running.
    NotRunning,
    /// The line mentions a red frame or red border.
    RedFrame,
}

/// A log line that reports a problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogProblem {
    /// What the line reports (its first matching phrase).
    pub kind: ProblemKind,
    /// The line, trimmed.
    pub line: String,
}

/// What `helixsr.log` says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogSummary {
    /// The log file.
    pub path: PathBuf,
    /// When the log was last written.
    pub mtime: SystemTime,
    /// The first HelixSR version named in the log.
    pub version: Option<String>,
    /// The last `wave size:` line.
    pub wave_line: String,
    /// Lanes of the network kernels: 32 or 64.
    pub wave: Option<u32>,
    /// The last four distinct problem lines.
    pub problems: Vec<LogProblem>,
}

impl LogSummary {
    /// The log reports no problem.
    pub fn ok(&self) -> bool {
        self.problems.is_empty()
    }
}

fn matches(regex: &LazyLock<Option<Regex>>, line: &str) -> bool {
    regex.as_ref().is_some_and(|r| r.is_match(line))
}

/// The last 256 KiB of the file as text (empty when unreadable).
pub fn read_text(path: &Path) -> String {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = File::open(path)?;
        let size = file.seek(SeekFrom::End(0))?;
        file.seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES)))?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        Ok(data)
    };
    read()
        .map(|data| String::from_utf8_lossy(&data).into_owned())
        .unwrap_or_default()
}

fn problem_kind(line: &str) -> Option<ProblemKind> {
    let found = PROBLEM.as_ref()?.find(line)?.as_str().to_lowercase();
    Some(match found.as_str() {
        "error" => ProblemKind::Error,
        "failed" => ProblemKind::Failed,
        "not running" => ProblemKind::NotRunning,
        _ => ProblemKind::RedFrame,
    })
}

/// Summarises one log; `None` when the file cannot be inspected.
pub fn summarize(path: &Path) -> Option<LogSummary> {
    let mtime = std::fs::metadata(path).ok()?.modified().ok()?;
    let mut summary = LogSummary {
        path: path.to_path_buf(),
        mtime,
        version: None,
        wave_line: String::new(),
        wave: None,
        problems: Vec::new(),
    };
    for raw in read_text(path).split(['\n', '\r']) {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if summary.version.is_none()
            && let Some(caps) = VERSION.as_ref().and_then(|r| r.captures(line))
        {
            summary.version = Some(caps[1].to_owned());
        }
        if matches(&WAVE, line) {
            summary.wave_line = line.to_owned();
            summary.wave = if matches(&WAVE32, line) {
                Some(32)
            } else if matches(&WAVE64, line) {
                Some(64)
            } else {
                None
            };
        }
        if let Some(kind) = problem_kind(line)
            && !summary.problems.iter().any(|p| p.line == line)
        {
            summary.problems.push(LogProblem {
                kind,
                line: line.to_owned(),
            });
        }
    }
    let excess = summary.problems.len().saturating_sub(MAX_PROBLEMS);
    summary.problems.drain(..excess);
    Some(summary)
}

/// The summary of the most recently written of these logs.
pub fn newest<I, P>(paths: I) -> Option<LogSummary>
where
    I: IntoIterator<Item = P>,
    P: AsRef<Path>,
{
    let mut best: Option<LogSummary> = None;
    for path in paths {
        if let Some(summary) = summarize(path.as_ref())
            && best.as_ref().is_none_or(|b| summary.mtime > b.mtime)
        {
            best = Some(summary);
        }
    }
    best
}
