//! Line-preserving editing of `OptiScaler.ini` text.

use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use thiserror::Error;

/// Errors from editing an ini text.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum IniError {
    /// The key appears more than once in the section.
    #[error("key {0} appears more than once in its section")]
    DuplicateKey(String),
    /// A pattern could not be built (never happens for the fixed patterns used).
    #[error("internal pattern error")]
    Pattern,
}

/// Which upscaler `configure` sets up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upscaler {
    /// FSR 4 (FSR 3.1 DLL path with FSR 4 update).
    Fsr4,
    /// FSR 3.1.
    Fsr3,
}

/// FFX DLL paths written into `[Libraries]`; `None` leaves the key alone.
#[derive(Debug, Clone, Default)]
pub struct FfxPaths {
    /// `FfxDx12Path` (loader).
    pub loader: Option<PathBuf>,
    /// `FfxDx12SRPath` (upscaler).
    pub upscaler: Option<PathBuf>,
    /// `FfxDx12FGPath` (frame generation).
    pub framegeneration: Option<PathBuf>,
    /// `FfxVkPath` (Vulkan).
    pub vulkan: Option<PathBuf>,
}

static HEADER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^\s*\[([^\]]*)\]\s*$").ok());

/// Splits keeping line endings (`\n`, `\r\n` and lone `\r` end a line).
fn split_lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                lines.push(&text[start..=i]);
                start = i + 1;
            }
            b'\r' => {
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                lines.push(&text[start..=i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn ending_of(line: &str) -> &str {
    &line[line.trim_end_matches(['\r', '\n']).len()..]
}

fn section_bounds(lines: &[&str], section: &str) -> Option<(usize, usize)> {
    let header = HEADER.as_ref()?;
    let mut start = None;
    for (i, line) in lines.iter().enumerate() {
        let Some(caps) = header.captures(line.trim_end_matches(['\r', '\n'])) else {
            continue;
        };
        if let Some(s) = start {
            return Some((s, i));
        }
        if caps[1].trim().to_lowercase() == section.to_lowercase() {
            start = Some(i);
        }
    }
    start.map(|s| (s, lines.len()))
}

fn key_line(key: &str) -> Result<Regex, IniError> {
    Regex::new(&format!(r"^\s*{}\s*=", regex::escape(key))).map_err(|_| IniError::Pattern)
}

/// Sets `key=value` in the first `[section]`, keeping every other line as it is.
pub fn set_value(text: &str, section: &str, key: &str, value: &str) -> Result<String, IniError> {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = split_lines(text).into_iter().map(str::to_owned).collect();
    let bounds = {
        let borrowed: Vec<&str> = lines.iter().map(String::as_str).collect();
        section_bounds(&borrowed, section)
    };
    let Some((start, end)) = bounds else {
        if let Some(last) = lines.last_mut()
            && !last.ends_with(['\n', '\r'])
        {
            last.push_str(newline);
        }
        lines.push(format!("[{section}]{newline}{key}={value}{newline}"));
        return Ok(lines.concat());
    };
    let pattern = key_line(key)?;
    let hits: Vec<usize> = (start + 1..end)
        .filter(|&i| pattern.is_match(&lines[i]))
        .collect();
    if hits.len() > 1 {
        return Err(IniError::DuplicateKey(key.to_owned()));
    }
    if let Some(&hit) = hits.first() {
        let ending = match ending_of(&lines[hit]) {
            "" => newline.to_owned(),
            e => e.to_owned(),
        };
        lines[hit] = format!("{key}={value}{ending}");
        return Ok(lines.concat());
    }
    let last = (start + 1..end)
        .rfind(|&i| !lines[i].trim().is_empty())
        .unwrap_or(start);
    if !lines[last].ends_with(['\n', '\r']) {
        lines[last].push_str(newline);
    }
    lines.insert(last + 1, format!("{key}={value}{newline}"));
    Ok(lines.concat())
}

/// The lines of the first `[section]` (empty when there is none).
pub fn section_text(text: &str, section: &str) -> String {
    let lines = split_lines(text);
    match section_bounds(&lines, section) {
        Some((s, e)) => lines[s..e].concat(),
        None => String::new(),
    }
}

/// The value of the first `key=` line anywhere in the text (inline `;` comment cut off).
pub fn get_value(text: &str, key: &str) -> Option<String> {
    let re = Regex::new(&format!(
        r"(?m)^\s*{}\s*=\s*([^\r\n;]*)",
        regex::escape(key)
    ))
    .ok()?;
    re.captures(text).map(|c| c[1].trim().to_owned())
}

/// The comment lines right above `key=` (where OptiScaler lists the allowed values).
fn options_above(text: &str, key: &str) -> String {
    let Ok(pattern) = key_line(key) else {
        return String::new();
    };
    let lines: Vec<&str> = split_lines(text)
        .into_iter()
        .map(|l| l.trim_end_matches(['\r', '\n']))
        .collect();
    let Some(i) = lines.iter().position(|l| pattern.is_match(l)) else {
        return String::new();
    };
    let mut comments = Vec::new();
    let mut j = i;
    while j > 0 && lines[j - 1].trim_start().starts_with(';') {
        comments.push(lines[j - 1]);
        j -= 1;
    }
    comments.reverse();
    comments.join(" ")
}

/// The first of `wanted` that this OptiScaler version lists for `key`.
fn pick(text: &str, key: &str, wanted: [&'static str; 2]) -> &'static str {
    let above = options_above(text, key).to_lowercase();
    let listed: Vec<&str> = above
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    wanted
        .into_iter()
        .find(|w| listed.contains(w))
        .unwrap_or(wanted[0])
}

/// How this OptiScaler version spells FSR 3.1 for `Dx12Upscaler` (`fsr31`, or `ffx` where the
/// comment above the key lists it under that name; `fsr31` when it lists neither).
pub fn dx12_upscaler_spelling(text: &str) -> &'static str {
    pick(text, "Dx12Upscaler", ["fsr31", "ffx"])
}

/// A path as OptiScaler (running under Proton) reads it: the Linux root is `Z:`.
///
/// The path is normalised lexically (`.`/`..` resolved, no symlink lookup).
pub fn win_path(path: &Path) -> String {
    let mut out = PathBuf::from("/");
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(p) => out.push(p),
            _ => {}
        }
    }
    format!("Z:{}", out.to_string_lossy().replace('/', "\\"))
}

/// OptiScaler.ini values for FSR 4 or FSR 3 with the given FFX DLLs.
///
/// All three APIs are set. FSR 4 in DX11 and Vulkan games runs through OptiScaler's
/// DX12 path; FSR 3 there uses OptiScaler's native DX11 / Vulkan FSR 3.1.
pub fn configure(
    text: &str,
    upscaler: Upscaler,
    force_int8: bool,
    paths: &FfxPaths,
) -> Result<String, IniError> {
    let fsr4 = upscaler == Upscaler::Fsr4;
    let dx12 = pick(text, "Dx12Upscaler", ["fsr31", "ffx"]);
    let wanted = if fsr4 {
        ["fsr31_12", "ffx_12"]
    } else {
        ["fsr31", "ffx"]
    };
    let dx11 = pick(text, "Dx11Upscaler", wanted);
    let vulkan = pick(text, "VulkanUpscaler", wanted);
    let mut t = set_value(text, "Upscalers", "Dx12Upscaler", dx12)?;
    t = set_value(&t, "Upscalers", "Dx11Upscaler", dx11)?;
    t = set_value(&t, "Upscalers", "VulkanUpscaler", vulkan)?;
    t = set_value(&t, "FSR", "UpscalerIndex", if fsr4 { "0" } else { "1" })?;
    t = set_value(&t, "FSR", "Fsr4Update", if fsr4 { "true" } else { "false" })?;
    let int8 = if fsr4 && force_int8 { "true" } else { "auto" };
    t = set_value(&t, "FSR", "Fsr4ForceEnableInt8", int8)?;
    let libs = [
        ("FfxDx12Path", &paths.loader),
        ("FfxDx12SRPath", &paths.upscaler),
        ("FfxDx12FGPath", &paths.framegeneration),
        ("FfxVkPath", &paths.vulkan),
    ];
    for (key, path) in libs {
        if let Some(p) = path {
            t = set_value(&t, "Libraries", key, &win_path(p))?;
        }
    }
    Ok(t)
}
