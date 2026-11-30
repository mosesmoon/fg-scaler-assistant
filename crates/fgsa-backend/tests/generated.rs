#![allow(clippy::unwrap_used)]
//! The generated TypeScript client file is in step with the method table, and the table itself is
//! well formed.

use std::collections::BTreeSet;
use std::fs;

use fgsa_backend::errors::ErrorCode;
use fgsa_backend::methods::table;
use fgsa_backend::{keys, tsgen};

#[test]
fn methods_generated_ts_is_current() {
    let path = tsgen::output_path();
    let expected = tsgen::render();
    if std::env::var_os("FGSA_BLESS").is_some() || !path.exists() {
        fs::write(&path, &expected).unwrap();
    }
    let actual = fs::read_to_string(&path).unwrap();
    assert!(
        actual == expected,
        "{} is stale; run `FGSA_BLESS=1 cargo test -p fgsa-backend --test generated` and commit it",
        tsgen::OUTPUT
    );
}

#[test]
fn method_names_follow_area_dot_verb_and_are_unique() {
    let mut seen = BTreeSet::new();
    for spec in table() {
        let (area, verb) = spec.name.split_once('.').unwrap();
        assert!(
            !area.is_empty()
                && !verb.is_empty()
                && spec
                    .name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '.' || c == '_'),
            "{}",
            spec.name
        );
        assert!(seen.insert(spec.name), "duplicate method {}", spec.name);
        assert!(!spec.doc.is_empty(), "{} has no documentation", spec.name);
    }
}

#[test]
fn long_running_methods_mutate_and_poll_methods_do_not() {
    for spec in table() {
        if spec.long_running {
            assert!(spec.mutates, "{} is a task but does not mutate", spec.name);
        }
        if spec.stale_ok {
            assert!(!spec.mutates && !spec.long_running, "{}", spec.name);
        }
    }
}

#[test]
fn error_codes_are_unique_snake_case() {
    let mut seen = BTreeSet::new();
    for code in ErrorCode::ALL {
        let text = code.as_str();
        assert!(text.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        assert!(seen.insert(text), "duplicate code {text}");
        assert!(!code.params_ts().is_empty());
    }
    for required in [
        "steam_must_close",
        "launcher_must_close",
        "needs_confirmation",
        "game_running",
        "not_found",
        "invalid_params",
        "internal",
        "busy",
    ] {
        assert!(seen.contains(required), "{required} is missing");
    }
}

#[test]
fn the_generated_file_mentions_every_method() {
    let text = tsgen::render();
    for spec in table() {
        assert!(
            text.contains(&format!("\"{}\": {{ params: ", spec.name)),
            "{}",
            spec.name
        );
    }
}

#[test]
fn message_keys_generated_ts_is_current() {
    let path = keys::output_path();
    let expected = keys::render();
    if std::env::var_os("FGSA_BLESS").is_some() || !path.exists() {
        fs::write(&path, &expected).unwrap();
    }
    let actual = fs::read_to_string(&path).unwrap();
    assert!(
        actual == expected,
        "{} is stale; run `FGSA_BLESS=1 cargo test -p fgsa-backend --test generated` and commit it",
        keys::OUTPUT
    );
}

#[test]
fn message_keys_follow_the_scheme() {
    let progress = keys::progress_keys();
    let logs = keys::log_keys();
    let unique: BTreeSet<_> = progress.iter().collect();
    assert_eq!(unique.len(), progress.len());
    for key in &progress {
        assert!(key.starts_with("progress."), "{key}");
        assert!(
            key.chars()
                .all(|c| c.is_ascii_lowercase() || c == '.' || c == '_'),
            "{key}"
        );
    }
    for spec in table() {
        let ok = format!("log.{}.ok", spec.name);
        let failed = format!("log.{}.failed", spec.name);
        assert_eq!(logs.contains(&ok), spec.mutates, "{}", spec.name);
        assert_eq!(logs.contains(&failed), spec.mutates, "{}", spec.name);
        assert_eq!(
            progress.contains(&format!("progress.{}.start", spec.name)),
            spec.long_running || keys::WRITE_STEPS.contains(&spec.name),
            "{}",
            spec.name
        );
    }
    for key in &logs {
        assert!(key.starts_with("log.") && (key.ends_with(".ok") || key.ends_with(".failed")));
    }
    // Stage names that the handlers use are all listed.
    for stage in ["release", "python", "numpy", "dxc", "build", "done"] {
        assert!(keys::HELIXSR_STAGES.contains(&stage), "{stage}");
        assert!(progress.contains(&keys::helixsr_key(stage)));
    }
    for (_, key) in keys::SCAN_STAGES {
        assert!(progress.contains(&key.to_owned()));
    }
}
