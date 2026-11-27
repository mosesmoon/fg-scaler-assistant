//! Pure string transforms for Steam launch options, and launcher lookup.
//!
//! The MAKO wrapper must sit directly in front of `%command%` so that any
//! environment assignments the user already has (`FOO=1 %command%`, or the
//! `WINEDLLOVERRIDES=...` fragment this tool manages for upscalers) are still
//! exported to the game through `mako-launch`. Because the wrapper is always
//! inserted right before `%command%` and removed token-wise, adding and
//! removing it commutes with adding and removing a leading environment
//! assignment.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Where MAKO's own installer puts the launcher (the spelling MAKO UI uses).
pub const MAKO_LAUNCH: &str = "~/.local/bin/mako-launch";

const COMMAND: &str = "%command%";
const LAUNCHER_NAME: &str = "mako-launch";
const CLI_NAME: &str = "mako-cli";

/// Byte range of one shell-ish word (quotes may contain whitespace).
type Word = (usize, usize);

fn words(text: &str) -> Vec<Word> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end_of = |idx: usize| chars.get(idx).map_or(text.len(), |(b, _)| *b);
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1.is_whitespace() {
            i += 1;
            continue;
        }
        let start = chars[i].0;
        while i < chars.len() && !chars[i].1.is_whitespace() {
            let c = chars[i].1;
            if c == '"' || c == '\'' {
                // A quote only groups when it is closed; otherwise it is literal.
                let mut j = i + 1;
                let mut closed = None;
                while j < chars.len() {
                    if c == '"' && chars[j].1 == '\\' {
                        j += 2;
                        continue;
                    }
                    if chars[j].1 == c {
                        closed = Some(j);
                        break;
                    }
                    j += 1;
                }
                i = closed.map_or(i + 1, |j| j + 1);
            } else {
                i += 1;
            }
        }
        out.push((start, end_of(i)));
    }
    out
}

fn is_wrapper_word(word: &str) -> bool {
    let inner = ['"', '\'']
        .iter()
        .find_map(|q| {
            word.strip_prefix(*q)
                .and_then(|w| w.strip_suffix(*q))
                .filter(|_| word.len() >= 2)
        })
        .unwrap_or(word);
    inner == LAUNCHER_NAME || inner.ends_with(&format!("/{LAUNCHER_NAME}"))
}

/// True when `options` already contains a `mako-launch` wrapper (any path spelling).
pub fn has_mako(options: &str) -> bool {
    words(options)
        .iter()
        .any(|&(s, e)| is_wrapper_word(&options[s..e]))
}

/// Double-quotes `launcher` when it contains whitespace and is not quoted yet.
fn quote_launcher(launcher: &str) -> String {
    let quoted = launcher.len() >= 2
        && ((launcher.starts_with('"') && launcher.ends_with('"'))
            || (launcher.starts_with('\'') && launcher.ends_with('\'')));
    if quoted || !launcher.chars().any(char::is_whitespace) {
        return launcher.to_string();
    }
    let mut out = String::from("\"");
    for c in launcher.chars() {
        if matches!(c, '"' | '\\' | '$' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// How a launcher path is written into launch options: the `~/.local/bin`
/// spelling MAKO UI uses when it is the installer's location, otherwise the
/// full path (quoted when it contains spaces).
pub fn launch_option_wrapper(launcher: &Path, home: &Path) -> String {
    if launcher == home.join(".local/bin").join(LAUNCHER_NAME) {
        return MAKO_LAUNCH.to_string();
    }
    quote_launcher(&launcher.to_string_lossy())
}

/// Puts `launcher` in front of `%command%`, keeping everything else.
///
/// With no `%command%` the result is `<launcher> %command% <options>`, because
/// Steam appends bare arguments to the game. Already wrapped options are
/// returned unchanged (trimmed).
pub fn add_mako(options: &str, launcher: &str) -> String {
    let command = format!("{} {COMMAND}", quote_launcher(launcher));
    let options = options.trim();
    if has_mako(options) {
        return options.to_string();
    }
    if options.is_empty() {
        return command;
    }
    match options.find(COMMAND) {
        Some(pos) => format!(
            "{}{command}{}",
            &options[..pos],
            &options[pos + COMMAND.len()..]
        ),
        None => format!("{command} {options}"),
    }
}

/// Removes ranges (sorted, non-overlapping) from `text`.
fn cut(text: &str, ranges: &[Word]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for &(s, e) in ranges {
        out.push_str(&text[at..s]);
        at = e;
    }
    out.push_str(&text[at..]);
    out
}

/// Collapses runs of two or more whitespace characters between words into one
/// space and trims; whitespace inside quotes is kept.
fn tidy(text: &str) -> String {
    let ws = words(text);
    let mut out = String::new();
    let mut prev_end = None;
    for &(s, e) in &ws {
        if let Some(p) = prev_end {
            let gap = &text[p..s];
            out.push_str(if gap.chars().count() >= 2 { " " } else { gap });
        }
        out.push_str(&text[s..e]);
        prev_end = Some(e);
    }
    out
}

/// Removes the MAKO wrapper (any path spelling, optional `--`), leaving the
/// rest of the options exactly as they were. `%command%` alone becomes empty.
pub fn remove_mako(options: &str) -> String {
    let options = options.trim();
    // Pass 1: the wrapper directly in front of %command% (with optional "--").
    let ws = words(options);
    let word = |i: usize| &options[ws[i].0..ws[i].1];
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < ws.len() {
        if is_wrapper_word(word(i)) {
            if i + 2 < ws.len() && word(i + 1) == "--" && word(i + 2).starts_with(COMMAND) {
                ranges.push((ws[i].0, ws[i + 2].0));
                i += 3;
                continue;
            }
            if i + 1 < ws.len() && word(i + 1).starts_with(COMMAND) {
                ranges.push((ws[i].0, ws[i + 1].0));
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    let stripped = cut(options, &ranges);
    // Pass 2: a wrapper that is not directly in front of %command% (hand-edited).
    let ws = words(&stripped);
    let ranges: Vec<Word> = ws
        .iter()
        .copied()
        .filter(|&(s, e)| is_wrapper_word(&stripped[s..e]))
        .collect();
    let stripped = tidy(&cut(&stripped, &ranges));
    if stripped == COMMAND {
        String::new()
    } else {
        stripped
    }
}

fn is_executable_file(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn find_in(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|p| is_executable_file(p))
}

/// The usual `mako-launch` location (`~/.local/bin/mako-launch`), whether or not it exists.
pub fn default_mako_launch(home: &Path) -> PathBuf {
    home.join(".local/bin").join(LAUNCHER_NAME)
}

/// Finds `mako-launch`: MAKO's installer location first, then `path_dirs`.
pub fn find_mako_launch(home: &Path, path_dirs: &[PathBuf]) -> Option<PathBuf> {
    find_in(
        std::iter::once(default_mako_launch(home))
            .chain(path_dirs.iter().map(|d| d.join(LAUNCHER_NAME))),
    )
}

/// Finds `mako-cli`: `~/.local/bin`, `~/.local/share/mako-render/bin`, then `path_dirs`.
pub fn find_mako_cli(home: &Path, path_dirs: &[PathBuf]) -> Option<PathBuf> {
    find_in(
        [
            home.join(".local/bin").join(CLI_NAME),
            home.join(".local/share/mako-render/bin").join(CLI_NAME),
        ]
        .into_iter()
        .chain(path_dirs.iter().map(|d| d.join(CLI_NAME))),
    )
}
