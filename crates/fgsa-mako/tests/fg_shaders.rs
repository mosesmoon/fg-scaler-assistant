#![allow(clippy::unwrap_used)]
//! Reading MAKO FG's shader preparation record from a home directory, with the real lock.
//! Ports the status cases of MAKO Decky's `test_mako_fg_shaders.py`.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

use fgsa_mako::fg_shaders::{PreparationState, PreparationStatus, read_status};
use fgsa_testkit::{TestDir, mkdir, write};
use rustix::fs::{FlockOperation, flock};

fn record(state: &str, completed: u32) -> String {
    format!(
        r#"{{"schema":1,"state":"{state}","identity":"schema=1;install=abc","completed_steps":{completed},"total_steps":2,"started_at":1794535548,"finished_at":1794535577,"seconds":28.5,"error":null}}"#
    )
}

fn cache(home: &Path) -> PathBuf {
    let cache = home.join(".cache/mako-render/mako-fg");
    mkdir(&cache);
    cache
}

#[test]
fn a_missing_cache_or_record_means_not_prepared() {
    let dir = TestDir::new();
    assert_eq!(read_status(dir.path()), PreparationStatus::not_prepared());
    cache(dir.path());
    assert_eq!(read_status(dir.path()), PreparationStatus::not_prepared());
}

#[test]
fn a_finished_record_is_read_from_the_shared_cache_under_home() {
    let dir = TestDir::new();
    write(cache(dir.path()).join("prepared.json"), record("ready", 2));
    let status = read_status(dir.path());
    assert_eq!(status.state, PreparationState::Ready);
    assert_eq!((status.completed_steps, status.total_steps), (2, 2));
    assert_eq!(status.finished_at, Some(1_794_535_577));
}

#[test]
fn a_running_preparation_reports_its_progress_while_it_holds_the_lock() {
    let dir = TestDir::new();
    let cache = cache(dir.path());
    write(cache.join("prepared.json"), record("preparing", 1));
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(cache.join("prepare.lock"))
        .unwrap();
    flock(&lock, FlockOperation::LockExclusive).unwrap();
    let status = read_status(dir.path());
    assert_eq!(
        (status.state, status.completed_steps, status.total_steps),
        (PreparationState::Preparing, 1, 2)
    );
    drop(lock);
    assert_eq!(read_status(dir.path()), PreparationStatus::not_prepared());
}

#[test]
fn an_interrupted_preparation_is_not_prepared_and_reading_never_holds_the_lock() {
    let dir = TestDir::new();
    let cache = cache(dir.path());
    write(cache.join("prepared.json"), record("preparing", 1));
    write(cache.join("prepare.lock"), "");
    assert_eq!(read_status(dir.path()), PreparationStatus::not_prepared());
    // The read left the lock free for the next preparation.
    let lock = File::open(cache.join("prepare.lock")).unwrap();
    flock(&lock, FlockOperation::NonBlockingLockExclusive).unwrap();
}
