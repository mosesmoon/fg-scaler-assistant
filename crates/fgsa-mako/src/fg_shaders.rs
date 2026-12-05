//! MAKO FG shader preparation (MAKO Renderer 5.5 and later).
//!
//! `mako-cli prepare-mako-fg` compiles MAKO FG's GPU shaders into the cache every
//! `mako-fg-host` shares and records its progress in `prepared.json` next to a
//! `prepare.lock` it holds while it runs. This module reads that record for the status and
//! builds the command line that starts the preparation unattended. It never runs MAKO FG and
//! never reads the cache itself.
//!
//! Port of MAKO Decky's `mako_fg_shaders.py` (`get_status`, `start_preparation`): a missing,
//! unreadable, damaged, foreign (other `schema`) or interrupted record (`preparing` while no
//! preparation holds the lock) all mean "not prepared": the shaders compile at the next game
//! launch.

use std::fs::File;
use std::path::{Path, PathBuf};

use rustix::fs::{FlockOperation, flock};
use rustix::io::Errno;
use serde_json::Value;

use crate::settings::Generation;

/// The shared cache folder below the user's home. MAKO resolves it under `HOME` for the games
/// Steam starts, which have no `XDG_CACHE_HOME`.
pub const CACHE_DIR: &str = ".cache/mako-render/mako-fg";
/// The record file in the cache folder.
pub const RECORD_FILE: &str = "prepared.json";
/// The lock a running preparation holds exclusively.
pub const LOCK_FILE: &str = "prepare.lock";
/// The only record format this module understands.
pub const RECORD_SCHEMA: u64 = 1;
/// The `mako-cli` command that prepares the shaders.
pub const PREPARE_COMMAND: &str = "prepare-mako-fg";
/// Its arguments: idle CPU and I/O priority.
pub const PREPARE_ARGUMENTS: [&str; 1] = ["--background"];
/// The `PATH` the command runs with (with `HOME`, all of its environment).
pub const PREPARE_PATH: &str = "/usr/bin:/bin";
/// The first Renderer generation that has `prepare-mako-fg`.
pub const MIN_GENERATION: Generation = Generation::V5_5;

/// Where a preparation stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreparationState {
    /// No usable record: the shaders compile at the next launch.
    NotPrepared,
    /// A preparation is running.
    Preparing,
    /// The shaders are prepared.
    Ready,
    /// The last preparation failed.
    Failed,
    /// This Renderer build has no MAKO FG support.
    Unavailable,
}

/// What `prepared.json` says, after the checks of [`read_status`].
#[derive(Debug, Clone, PartialEq)]
pub struct PreparationStatus {
    /// Where the preparation stands.
    pub state: PreparationState,
    /// Steps done.
    pub completed_steps: u32,
    /// Steps in all.
    pub total_steps: u32,
    /// How long the last finished preparation took.
    pub seconds: Option<f64>,
    /// When it finished (Unix seconds).
    pub finished_at: Option<u64>,
    /// What failed (the Renderer's own text), for `Failed` and `Unavailable`.
    pub error: Option<String>,
}

impl PreparationStatus {
    /// The status when nothing usable was saved.
    pub fn not_prepared() -> Self {
        Self {
            state: PreparationState::NotPrepared,
            completed_steps: 0,
            total_steps: 0,
            seconds: None,
            finished_at: None,
            error: None,
        }
    }
}

/// The shared cache folder of the user with this home.
pub fn cache_dir(home: &Path) -> PathBuf {
    home.join(CACHE_DIR)
}

/// Whether a Renderer of `generation` can prepare MAKO FG shaders.
pub fn supported(generation: Generation) -> bool {
    generation >= MIN_GENERATION
}

/// Whether a preparation holds the cache lock.
///
/// A shared lock taken and released at once cannot be mistaken for a running preparation,
/// which retries its exclusive lock briefly, and never blocks one.
fn preparation_running(cache: &Path) -> bool {
    let Ok(lock) = File::open(cache.join(LOCK_FILE)) else {
        return false;
    };
    // Closing the file (when `lock` drops) releases the lock.
    matches!(
        flock(&lock, FlockOperation::NonBlockingLockShared),
        Err(Errno::WOULDBLOCK)
    )
}

/// A whole, non-negative number (a boolean or a fraction is not one).
fn count(value: Option<&Value>) -> Option<u32> {
    u32::try_from(value?.as_u64()?).ok()
}

/// The saved preparation of the user with this home.
pub fn read_status(home: &Path) -> PreparationStatus {
    let cache = cache_dir(home);
    let Ok(text) = std::fs::read_to_string(cache.join(RECORD_FILE)) else {
        return PreparationStatus::not_prepared();
    };
    status_of(&text, || preparation_running(&cache))
}

/// [`read_status`] on the text of the record; `running` tells whether a preparation holds the
/// lock and is asked only for a `preparing` record.
fn status_of(text: &str, running: impl FnOnce() -> bool) -> PreparationStatus {
    let Ok(Value::Object(record)) = serde_json::from_str::<Value>(text) else {
        return PreparationStatus::not_prepared();
    };
    if record.get("schema").and_then(Value::as_u64) != Some(RECORD_SCHEMA) {
        return PreparationStatus::not_prepared();
    }
    let (Some(completed_steps), Some(total_steps)) = (
        count(record.get("completed_steps")),
        count(record.get("total_steps")),
    ) else {
        return PreparationStatus::not_prepared();
    };
    if completed_steps > total_steps {
        return PreparationStatus::not_prepared();
    }
    let state = match record.get("state").and_then(Value::as_str) {
        Some("preparing") if running() => PreparationState::Preparing,
        Some("ready") => PreparationState::Ready,
        Some("failed") => PreparationState::Failed,
        Some("unavailable") => PreparationState::Unavailable,
        _ => return PreparationStatus::not_prepared(),
    };
    PreparationStatus {
        state,
        completed_steps,
        total_steps,
        seconds: record.get("seconds").and_then(Value::as_f64),
        finished_at: record.get("finished_at").and_then(Value::as_u64),
        error: record
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

/// The command line that prepares the shaders with the Renderer's `cli`, unattended.
///
/// It runs in a new session with only `PATH` and `HOME` in its environment, as a game Steam
/// starts has, so the preparation and the games resolve the same cache folder. `env -i` clears
/// the environment and `setsid` leaves the session (it forks first when it is its own process
/// group's leader, as a program started detached is). The caller starts it in the background
/// with no input and no output and does not wait for it.
pub fn prepare_argv(cli: &Path, home: &Path) -> Vec<String> {
    let mut argv: Vec<String> = [
        "env".to_owned(),
        "-i".to_owned(),
        format!("PATH={PREPARE_PATH}"),
        format!("HOME={}", home.to_string_lossy()),
        "setsid".to_owned(),
        cli.to_string_lossy().into_owned(),
        PREPARE_COMMAND.to_owned(),
    ]
    .to_vec();
    argv.extend(
        PREPARE_ARGUMENTS
            .iter()
            .map(|argument| (*argument).to_owned()),
    );
    argv
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(fields: &str) -> String {
        format!(
            r#"{{"schema":1,"state":"ready","identity":"schema=1;install=abc","completed_steps":2,"total_steps":2,"started_at":1794535548,"finished_at":1794535577,"seconds":28.5,"error":null{fields}}}"#
        )
    }

    fn replace(base: &str, from: &str, to: &str) -> String {
        assert!(base.contains(from), "{from} not in {base}");
        base.replace(from, to)
    }

    #[test]
    fn the_known_paths_and_names() {
        assert_eq!(
            cache_dir(Path::new("/home/u")),
            Path::new("/home/u/.cache/mako-render/mako-fg")
        );
        assert!(supported(Generation::V5_5));
        assert!(!supported(Generation::V5_0));
        assert!(!supported(Generation::V4_0));
    }

    #[test]
    fn a_finished_preparation_reports_its_result() {
        // Only a preparing record asks about the lock.
        let asked = std::cell::Cell::new(false);
        let never = || {
            asked.set(true);
            true
        };
        assert_eq!(
            status_of(&record(""), never),
            PreparationStatus {
                state: PreparationState::Ready,
                completed_steps: 2,
                total_steps: 2,
                seconds: Some(28.5),
                finished_at: Some(1_794_535_577),
                error: None,
            }
        );
        let failed = replace(&record(""), r#""state":"ready""#, r#""state":"failed""#);
        let failed = replace(
            &failed,
            r#""error":null"#,
            r#""error":"AMD GPU (FP16): device lost""#,
        );
        let status = status_of(&failed, never);
        assert_eq!(status.state, PreparationState::Failed);
        assert_eq!(status.error.as_deref(), Some("AMD GPU (FP16): device lost"));
        let unavailable = replace(
            &record(""),
            r#""state":"ready""#,
            r#""state":"unavailable""#,
        );
        assert_eq!(
            status_of(&unavailable, never).state,
            PreparationState::Unavailable
        );
        assert!(!asked.get());
    }

    #[test]
    fn a_preparing_record_counts_only_while_the_lock_is_held() {
        let preparing = replace(&record(""), r#""state":"ready""#, r#""state":"preparing""#);
        let preparing = replace(
            &preparing,
            r#""completed_steps":2"#,
            r#""completed_steps":1"#,
        );
        let live = status_of(&preparing, || true);
        assert_eq!(
            (live.state, live.completed_steps, live.total_steps),
            (PreparationState::Preparing, 1, 2)
        );
        assert_eq!(
            status_of(&preparing, || false),
            PreparationStatus::not_prepared()
        );
    }

    #[test]
    fn damaged_and_foreign_records_mean_not_prepared() {
        let base = record("");
        let cases = [
            "{".to_owned(),
            String::new(),
            "[]".to_owned(),
            "null".to_owned(),
            replace(&base, r#""schema":1"#, r#""schema":2"#),
            replace(&base, r#""schema":1"#, r#""schema":"1""#),
            replace(&base, r#""state":"ready""#, r#""state":"compiling""#),
            replace(&base, r#""state":"ready""#, r#""state":7"#),
            replace(&base, r#""completed_steps":2"#, r#""completed_steps":3"#),
            replace(&base, r#""total_steps":2"#, r#""total_steps":true"#),
            replace(&base, r#""completed_steps":2"#, r#""completed_steps":-1"#),
            replace(&base, r#""completed_steps":2"#, r#""completed_steps":1.0"#),
            replace(&base, r#""total_steps":2"#, r#""total_steps":null"#),
        ];
        for case in cases {
            assert_eq!(
                status_of(&case, || true),
                PreparationStatus::not_prepared(),
                "{case}"
            );
        }
    }

    #[test]
    fn unexpected_optional_values_are_dropped() {
        let text = replace(&record(""), r#""seconds":28.5"#, r#""seconds":"fast""#);
        let text = replace(&text, r#""finished_at":1794535577"#, r#""finished_at":1.5"#);
        let text = replace(&text, r#""error":null"#, r#""error":7"#);
        let status = status_of(&text, || false);
        assert_eq!(
            (
                status.state,
                status.seconds,
                status.finished_at,
                status.error
            ),
            (PreparationState::Ready, None, None, None)
        );
        // A whole number of seconds is a number too.
        let whole = replace(&record(""), r#""seconds":28.5"#, r#""seconds":3"#);
        assert_eq!(status_of(&whole, || false).seconds, Some(3.0));
    }

    #[test]
    fn the_command_runs_the_given_cli_in_a_clean_session() {
        assert_eq!(
            prepare_argv(
                Path::new("/home/u/.local/bin/mako-cli"),
                Path::new("/home/u")
            ),
            [
                "env",
                "-i",
                "PATH=/usr/bin:/bin",
                "HOME=/home/u",
                "setsid",
                "/home/u/.local/bin/mako-cli",
                "prepare-mako-fg",
                "--background",
            ]
        );
    }
}
