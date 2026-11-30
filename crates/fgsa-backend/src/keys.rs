//! The text keys of `progress` and `log` events: one scheme, one list.
//!
//! The backend never sends prose. A `progress` event carries a `text_key` and a `log` event a
//! `key`; the UI looks the key up in its dictionary. This module is the only place that names
//! them, and [`render`] writes the complete list to
//! `packages/ui/src/api/message-keys.generated.ts` (`PROGRESS_KEYS`, `LOG_KEYS`) so the UI can
//! prove it has a text for each.
//!
//! # Scheme
//!
//! Progress keys (`text_key`), all of the form `progress.<scope>[.<stage>]`:
//!
//! * `progress.<method>.start`: the first event of every long-running method (`<method>` is the
//!   method name as it is in the table, `area.verb`), stage `start`.
//! * `progress.<method>.<stage>`: a stage that belongs to one method and is named after it,
//!   e.g. `progress.games.scan.steam` (see [`SCAN_STAGES`]). The event's `stage` is `<stage>`.
//! * `progress.<method>.start` for a few `write` methods too ([`WRITE_STEPS`]): a single write has
//!   no task, so the backend sends no event for it. The key names what the UI shows on the
//!   card while the call runs; the UI starts that text itself, when it makes the call.
//! * `progress.download`: a download of any method; `item` is the component key
//!   (see [`DOWNLOAD`]).
//! * `progress.<activity>.<stage>` for a few activities that several methods or a method of
//!   another name share, kept from the first UI release: `progress.mako.*` (the Renderer's
//!   install), `progress.flatpak.*`, `progress.helixsr.*` (HelixSR's build; `item` is
//!   HelixSR's own status line).
//!
//! Log keys (`key` of a `log` event): `log.<method>.ok` and `log.<method>.failed` for every
//! method that changes something (`write` and `long` kinds). The event's `params` carry
//! `game` (when the method has a game) and, for `failed`, `code` (the error code).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;

use crate::methods::table;

/// Path of the generated file, from the repository root.
pub const OUTPUT: &str = "packages/ui/src/api/message-keys.generated.ts";

/// The generated file, as an absolute path.
pub fn output_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(OUTPUT)
}

/// The `stage` of the first event of every task.
pub const START_STAGE: &str = "start";

/// A download of a component (`item` is the component key).
pub const DOWNLOAD: &str = "progress.download";

/// The stages of `games.scan`: `stage` and the `text_key` that goes with it.
pub const SCAN_STAGES: [(&str, &str); 5] = [
    ("steam", "progress.games.scan.steam"),
    ("heroic", "progress.games.scan.heroic"),
    ("lutris", "progress.games.scan.lutris"),
    ("layouts", "progress.games.scan.layouts"),
    ("done", "progress.games.scan.done"),
];

/// The stages of the MAKO Renderer's install (`mako.install`): `stage` and `text_key`.
pub const MAKO_STAGES: [(&str, &str); 3] = [
    ("download", "progress.mako.download"),
    ("install", "progress.mako.install"),
    ("configure", "progress.mako.configure"),
];

/// The stages of `flatpak.setup`: `stage` and `text_key`.
pub const FLATPAK_STAGES: [(&str, &str); 3] = [
    ("download", "progress.flatpak.download"),
    ("install_extension", "progress.flatpak.extension"),
    ("apply_overrides", "progress.flatpak.overrides"),
];

/// The stages of HelixSR's build (`helixsr.build`): `stage`; the key is `progress.helixsr.<stage>`.
pub const HELIXSR_STAGES: [&str; 6] = ["release", "python", "numpy", "dxc", "build", "done"];

/// `write` methods that take a while and show their own text on the game's card while they run
/// (a take-over, enabling MAKO for a game, taking over a game's MAKO setup). They run without a
/// task, so no event carries the key: the UI shows [`start_key`] of the method when it calls it.
pub const WRITE_STEPS: [&str; 3] = ["tools.takeover", "mako.enable", "mako.import"];

/// The `text_key` of the first event of a method.
pub fn start_key(method: &str) -> String {
    format!("progress.{method}.start")
}

/// The `text_key` of a HelixSR build stage.
pub fn helixsr_key(stage: &str) -> String {
    format!("progress.helixsr.{stage}")
}

/// The `key` of the log entry of a method that succeeded.
pub fn log_ok_key(method: &str) -> String {
    format!("log.{method}.ok")
}

/// The `key` of the log entry of a method that failed.
pub fn log_failed_key(method: &str) -> String {
    format!("log.{method}.failed")
}

/// Every `text_key` a `progress` event can carry, sorted.
pub fn progress_keys() -> Vec<String> {
    let mut keys = BTreeSet::new();
    for spec in table() {
        if spec.long_running {
            keys.insert(start_key(spec.name));
        }
    }
    for method in WRITE_STEPS {
        keys.insert(start_key(method));
    }
    keys.insert(DOWNLOAD.to_owned());
    for (_, key) in SCAN_STAGES
        .iter()
        .chain(MAKO_STAGES.iter())
        .chain(FLATPAK_STAGES.iter())
    {
        keys.insert((*key).to_owned());
    }
    for stage in HELIXSR_STAGES {
        keys.insert(helixsr_key(stage));
    }
    keys.into_iter().collect()
}

/// Every `key` a `log` event can carry, sorted.
pub fn log_keys() -> Vec<String> {
    let mut keys = BTreeSet::new();
    for spec in table() {
        if spec.mutates {
            keys.insert(log_ok_key(spec.name));
            keys.insert(log_failed_key(spec.name));
        }
    }
    keys.into_iter().collect()
}

fn array(out: &mut String, name: &str, doc: &str, keys: &[String]) {
    let _ = writeln!(out, "/** {doc} */");
    let _ = writeln!(out, "export const {name} = [");
    for key in keys {
        let _ = writeln!(out, "  \"{key}\",");
    }
    let _ = writeln!(out, "] as const;\n");
}

/// The text of the generated file.
pub fn render() -> String {
    let mut out = String::new();
    out.push_str(
        "// Generated by `cargo test -p fgsa-backend` from crates/fgsa-backend/src/keys.rs and the\n\
         // method table. Do not edit; rewrite it with\n\
         // `FGSA_BLESS=1 cargo test -p fgsa-backend --test generated`.\n\n",
    );
    array(
        &mut out,
        "PROGRESS_KEYS",
        "Every `text_key` a `progress` event can carry (scheme: see keys.rs).",
        &progress_keys(),
    );
    out.push_str("export type ProgressKey = (typeof PROGRESS_KEYS)[number];\n\n");
    array(
        &mut out,
        "LOG_KEYS",
        "Every `key` a `log` event can carry.",
        &log_keys(),
    );
    out.push_str("export type LogKey = (typeof LOG_KEYS)[number];\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::methods::lookup;

    #[test]
    fn write_steps_are_plain_writes_with_a_key() {
        let keys = progress_keys();
        for method in WRITE_STEPS {
            let spec = lookup(method).expect("a method of the table");
            assert!(
                spec.mutates && !spec.long_running,
                "{method} is a plain write"
            );
            assert!(keys.contains(&start_key(method)));
        }
    }
}
