//! Steam launch options: add or take out one DLL in `WINEDLLOVERRIDES`, and nothing else.
//!
//! Adding only inserts text; removing restores the options exactly when they are still as
//! `add` left them, otherwise only the inserted text is taken out again.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const VAR: &str = "WINEDLLOVERRIDES";
const COMMAND: &str = "%command%";
const NO_OVERRIDE_NEEDED: [&str; 2] = ["dxgi", "d3d12"];

/// The user's `WINEDLLOVERRIDES` already sets this DLL to something other than native.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("WINEDLLOVERRIDES already sets {0} to something else")]
pub struct OverrideConflict(pub String);

/// How a change was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordKind {
    /// `;name=n,b` appended inside an existing value.
    Entry,
    /// A new `WINEDLLOVERRIDES="name=n,b"` assignment put in front.
    Assignment,
}

/// What `add` changed (same fields as the Python record).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverrideRecord {
    /// DLL base name (lower case, no `.dll`).
    pub dll: String,
    /// Kind of insertion.
    pub kind: RecordKind,
    /// The inserted text.
    pub text: String,
    /// Options before the change.
    #[serde(default)]
    pub before: String,
    /// Options right after the change.
    #[serde(default)]
    pub after: String,
}

struct Assign {
    start: usize,
    value_start: usize,
    value_end: usize,
}

fn is_quote(c: char) -> bool {
    c == '"' || c == '\''
}

/// First `WINEDLLOVERRIDES=value` at the start or after whitespace.
fn find_assign(options: &str) -> Option<Assign> {
    let needle = format!("{VAR}=");
    let mut from = 0;
    while let Some(rel) = options[from..].find(&needle) {
        let start = from + rel;
        from = start + 1;
        let ok = options[..start]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if !ok {
            continue;
        }
        let value_start = start + needle.len();
        let rest = &options[value_start..];
        let value_end = match rest.chars().next() {
            Some(q) if is_quote(q) => match rest[1..].find(q) {
                Some(close) => value_start + 1 + close + 1,
                None => value_start,
            },
            _ => {
                value_start
                    + rest
                        .find(|c: char| c.is_whitespace() || is_quote(c))
                        .unwrap_or(rest.len())
            }
        };
        return Some(Assign {
            start,
            value_start,
            value_end,
        });
    }
    None
}

fn is_quoted(value: &str) -> bool {
    value.len() >= 2
        && value.starts_with(is_quote)
        && value.chars().next() == value.chars().next_back()
}

fn unquote(value: &str) -> &str {
    if is_quoted(value) {
        &value[1..value.len() - 1]
    } else {
        value
    }
}

/// DLL base name: lower case without `.dll`.
pub fn base(dll_name: &str) -> String {
    let lower = dll_name.to_lowercase();
    lower.strip_suffix(".dll").unwrap_or(&lower).to_owned()
}

/// Whether OptiScaler under this name needs a launch option.
pub fn needs_override(dll_name: &str) -> bool {
    !dll_name.to_lowercase().ends_with(".asi")
        && !NO_OVERRIDE_NEEDED.contains(&base(dll_name).as_str())
}

fn entry(dll_name: &str) -> String {
    format!("{}=n,b", base(dll_name))
}

/// DLL base name (lower case) to mode, from the options' `WINEDLLOVERRIDES`.
pub fn current_overrides(options: &str) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    let Some(m) = find_assign(options) else {
        return result;
    };
    for part in unquote(&options[m.value_start..m.value_end]).split(';') {
        let (names, mode) = part.split_once('=').unwrap_or((part, ""));
        let mode = mode.trim().replace(' ', "");
        for name in names.split(',') {
            if !name.trim().is_empty() {
                result.insert(name.trim().to_lowercase(), mode.clone());
            }
        }
    }
    result
}

fn native_first(mode: &str) -> bool {
    mode.starts_with('n')
}

/// Whether the user's options already load this DLL native-first.
pub fn has_override(options: &str, dll_name: &str) -> bool {
    current_overrides(options)
        .get(&base(dll_name))
        .is_some_and(|m| native_first(m))
}

/// DLL names (sorted, with `.dll`) the user's `WINEDLLOVERRIDES` keeps from loading natively.
pub fn blocked_names(options: &str) -> Vec<String> {
    current_overrides(options)
        .into_iter()
        .filter(|(_, mode)| !native_first(mode))
        .map(|(name, _)| format!("{name}.dll"))
        .collect()
}

/// Adds `dll_name=n,b`; returns the new options and the record (`None` when nothing changed).
pub fn add(
    options: &str,
    dll_name: &str,
) -> Result<(String, Option<OverrideRecord>), OverrideConflict> {
    let dll = base(dll_name);
    if let Some(mode) = current_overrides(options).get(&dll) {
        return if native_first(mode) {
            Ok((options.to_owned(), None))
        } else {
            Err(OverrideConflict(dll))
        };
    }
    let token = entry(dll_name);
    if let Some(m) = find_assign(options) {
        let value = &options[m.value_start..m.value_end];
        let inner = unquote(value);
        let inserted = if !inner.is_empty() && !inner.ends_with(';') {
            format!(";{token}")
        } else {
            token
        };
        let end = m.value_end - usize::from(is_quoted(value));
        let after = format!("{}{}{}", &options[..end], inserted, &options[end..]);
        let record = OverrideRecord {
            dll,
            kind: RecordKind::Entry,
            text: inserted,
            before: options.to_owned(),
            after: after.clone(),
        };
        return Ok((after, Some(record)));
    }
    let assignment = format!("{VAR}=\"{token}\"");
    let after = if options.trim().is_empty() {
        format!("{assignment} {COMMAND}")
    } else if options.contains(COMMAND) {
        format!("{assignment} {options}")
    } else {
        // Plain arguments only reach the game through %command%.
        format!("{assignment} {COMMAND} {options}")
    };
    let record = OverrideRecord {
        dll,
        kind: RecordKind::Assignment,
        text: assignment,
        before: options.to_owned(),
        after: after.clone(),
    };
    Ok((after, Some(record)))
}

/// Takes out what `add` inserted; every other character the user has stays.
pub fn remove(options: &str, record: &OverrideRecord) -> String {
    if options == record.after {
        return record.before.clone();
    }
    if record.kind == RecordKind::Entry {
        if !record.text.is_empty() && options.contains(&record.text) {
            return options.replacen(&record.text, "", 1);
        }
        return drop_entry(options, &record.dll);
    }
    let Some(m) = find_assign(options) else {
        return options.to_owned();
    };
    if unquote(&options[m.value_start..m.value_end]) == format!("{}=n,b", record.dll) {
        // Our whole assignment, plus the space we put after it.
        let end = m.value_end + usize::from(options[m.value_end..].starts_with(' '));
        let result = format!("{}{}", &options[..m.start], &options[end..]);
        if result.trim() == COMMAND && record.before.trim().is_empty() {
            return record.before.clone();
        }
        if let Some(rest) = result.strip_prefix(&format!("{COMMAND} "))
            && rest == record.before
        {
            return record.before.clone();
        }
        return result;
    }
    drop_entry(options, &record.dll)
}

/// Removes exactly `dll=n,b` from the `WINEDLLOVERRIDES` value.
fn drop_entry(options: &str, dll: &str) -> String {
    let Some(m) = find_assign(options) else {
        return options.to_owned();
    };
    let value = &options[m.value_start..m.value_end];
    let target = format!("{dll}=n,b");
    for pattern in [format!(";{target}"), format!("{target};"), target] {
        if let Some(i) = value.find(&pattern) {
            let new_value = format!("{}{}", &value[..i], &value[i + pattern.len()..]);
            return format!(
                "{}{}{}",
                &options[..m.value_start],
                new_value,
                &options[m.value_end..]
            );
        }
    }
    options.to_owned()
}
