//! vkBasalt shader parameters: the exposed parameter set of every bundled
//! shader, and reading / writing them in a vkBasalt `.conf` file.
//!
//! The exposed set is taken from the `uniform` annotations of the bundled
//! sources (the reference discovers the same set by running vkBasalt's
//! `mako-shader-tool`). A parameter is stored under the key
//! `makoShader_<hex(effect alias)>_<hex(parameter name)>_<component>`; vector
//! uniforms (`float3`, ...) expose one parameter per component.
//!
//! The `.conf` format is plain `key = value` lines. Comments, unknown keys,
//! blank lines and line endings survive every edit.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use fgsa_core::fsx::{self, FsError};
use sha2::{Digest, Sha256};

use crate::config::{DEFAULT_PROFILE_NAME, MakoConfig};
use crate::shaders::{self, Shader};

/// Largest number of parameters one update may touch.
pub const MAX_CHANGES: usize = 1024;

/// Directory (below the MAKO config directory) holding per-profile vkBasalt configs.
pub const VKBASALT_DIR: &str = "vkbasalt";

/// Value type and allowed range of a parameter.
#[derive(Debug, Clone, PartialEq)]
pub enum ParamKind {
    /// A real number within `min..=max`; `step` is the UI increment.
    Float {
        /// Lowest allowed value.
        min: f64,
        /// Highest allowed value.
        max: f64,
        /// UI step.
        step: f64,
    },
    /// A whole number within `min..=max`.
    Int {
        /// Lowest allowed value.
        min: i64,
        /// Highest allowed value.
        max: i64,
    },
    /// 0 or 1.
    Bool,
    /// An index into the given item names.
    Choice(Vec<String>),
}

/// One exposed parameter (one component for vector uniforms).
#[derive(Debug, Clone, PartialEq)]
pub struct ParamSpec {
    /// Uniform name in the shader source.
    pub name: String,
    /// Component of a vector uniform; 0 for scalars.
    pub component: u8,
    /// Number of components of the uniform (1 for scalars).
    pub components: u8,
    /// Type and range.
    pub kind: ParamKind,
    /// Default value (choice index, 0/1 for bool).
    pub default: f64,
    /// Translation key of the label: `shader.<id>.param.<name>.label`.
    pub label_key: String,
}

/// Errors from validating or writing parameters.
#[derive(Debug, thiserror::Error)]
pub enum ParamError {
    /// More than [`MAX_CHANGES`] changes in one update.
    #[error("too many parameter changes ({0})")]
    TooManyChanges(usize),
    /// The key is not a parameter of any bundled shader.
    #[error("unknown shader parameter {0}")]
    UnknownKey(String),
    /// The value is NaN or infinite, or does not fit the type.
    #[error("{key}: value is not a finite number in range")]
    NotFinite {
        /// Parameter key.
        key: String,
    },
    /// A whole number is required.
    #[error("{key}: a whole number is required")]
    NotWhole {
        /// Parameter key.
        key: String,
    },
    /// A bool must be 0 or 1.
    #[error("{key}: a toggle must be 0 or 1")]
    NotBool {
        /// Parameter key.
        key: String,
    },
    /// The value is outside the declared range.
    #[error("{key}: {value} is outside {min}..={max}")]
    OutOfRange {
        /// Parameter key.
        key: String,
        /// Offending value.
        value: f64,
        /// Lowest allowed value.
        min: f64,
        /// Highest allowed value.
        max: f64,
    },
    /// The choice index does not exist.
    #[error("{key}: choice {value} does not exist ({count} choices)")]
    BadChoice {
        /// Parameter key.
        key: String,
        /// Offending index.
        value: f64,
        /// Number of choices.
        count: usize,
    },
    /// Reading the file failed.
    #[error("cannot read {path}: {source}")]
    Read {
        /// File that could not be read.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// Writing the file failed.
    #[error(transparent)]
    Fs(#[from] FsError),
}

/// The parameter key for component `component` of uniform `param` of effect `effect_name`.
pub fn param_key(effect_name: &str, param: &str, component: u8) -> String {
    format!("makoShader_{}_{}_{component}", hex(effect_name), hex(param))
}

fn hex(s: &str) -> String {
    s.bytes().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

impl ParamSpec {
    /// The `.conf` key of this parameter for the shader with alias `effect_name`.
    pub fn key(&self, effect_name: &str) -> String {
        param_key(effect_name, &self.name, self.component)
    }
}

// ---------------------------------------------------------------------------
// Uniform parsing
// ---------------------------------------------------------------------------

/// Removes `/* */` and `//` comments (not inside string literals).
fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut quoted = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if quoted {
            out.push(c);
            if c == '"' && !escaped {
                quoted = false;
            }
            escaped = c == '\\' && !escaped;
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                quoted = true;
                escaped = false;
                out.push(c);
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for d in chars.by_ref() {
                    if prev == '*' && d == '/' {
                        break;
                    }
                    prev = d;
                }
                out.push(' ');
            }
            ('/', Some('/')) => while chars.next_if(|d| *d != '\n').is_some() {},
            _ => out.push(c),
        }
    }
    out
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Index of the first `target` outside double quotes at or after `from`.
fn find_unquoted(s: &str, from: usize, target: char) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in s.char_indices().skip_while(|(i, _)| *i < from) {
        if quoted {
            if c == '"' && !escaped {
                quoted = false;
            }
            escaped = c == '\\' && !escaped;
        } else if c == '"' {
            quoted = true;
        } else if c == target {
            return Some(i);
        }
    }
    None
}

fn annotations(body: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut pos = 0;
    while pos < body.len() {
        let end = find_unquoted(body, pos, ';').unwrap_or(body.len());
        if let Some((k, v)) = body[pos..end].split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
        pos = end + 1;
    }
    map
}

fn numbers(s: &str) -> Vec<f64> {
    s.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .filter_map(|t| t.parse::<f64>().ok())
        .collect()
}

/// Concatenates the adjacent string literals of `raw` and splits them at `\0`.
fn unquote_items(raw: &str) -> Vec<String> {
    let mut joined = String::new();
    let mut in_str = false;
    let mut escaped = false;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if !in_str {
            in_str = c == '"';
        } else if c == '"' && !escaped {
            in_str = false;
        } else if c == '\\' && chars.peek() == Some(&'0') {
            chars.next();
            joined.push('\0');
            escaped = false;
            continue;
        } else {
            joined.push(c);
        }
        escaped = in_str && c == '\\' && !escaped;
    }
    joined
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// The numbers of a default initialiser: `0.5`, `float3(1., 2., 3.)`, optionally
/// divided by a number (`float3(255., 0., 0.) / 255.`).
fn default_numbers(init: &str) -> Vec<f64> {
    let init = init.trim();
    let Some((_, after)) = init.split_once('(') else {
        return numbers(init);
    };
    let (args, tail) = after.split_once(')').unwrap_or((after, ""));
    let values = numbers(args);
    match tail.trim().strip_prefix('/').map(numbers).as_deref() {
        Some([div]) if *div != 0.0 => values.into_iter().map(|v| v / div).collect(),
        _ => values,
    }
}

/// Parses the `uniform` declarations with annotations of a shader source into
/// parameter specs for the shader `id`. Declarations it cannot understand are skipped.
pub fn parse_uniforms(shader_id: &str, source: &str) -> Vec<ParamSpec> {
    let src = strip_comments(source);
    let mut specs = Vec::new();
    let mut from = 0;
    while let Some(off) = src[from..].find("uniform") {
        let start = from + off;
        from = start + "uniform".len();
        if src[..start].chars().next_back().is_some_and(is_ident) {
            continue;
        }
        let Some(lt) = src[from..].find('<').map(|i| from + i) else {
            continue;
        };
        let mut words = src[from..lt].split_whitespace();
        let (Some(ty), Some(name), None) = (words.next(), words.next(), words.next()) else {
            continue;
        };
        if !name.chars().all(is_ident) {
            continue;
        }
        let Some(gt) = find_unquoted(&src, lt + 1, '>') else {
            continue;
        };
        let Some(semi) = find_unquoted(&src, gt, ';') else {
            continue;
        };
        let Some(init) = src[gt + 1..semi].trim().strip_prefix('=') else {
            continue;
        };
        let ann = annotations(&src[lt + 1..gt]);
        from = semi;
        if let Some(parsed) = build_specs(shader_id, ty, name, init, &ann) {
            specs.extend(parsed);
        }
    }
    specs
}

fn build_specs(
    shader_id: &str,
    ty: &str,
    name: &str,
    init: &str,
    ann: &HashMap<String, String>,
) -> Option<Vec<ParamSpec>> {
    let (base, components) = match ty {
        "bool" | "int" | "uint" | "float" => (ty, 1u8),
        "float2" => ("float", 2),
        "float3" => ("float", 3),
        "float4" => ("float", 4),
        _ => return None,
    };
    let num = |k: &str| ann.get(k).and_then(|v| numbers(v).first().copied());
    let defaults: Vec<f64> = if base == "bool" {
        vec![if init.contains("true") { 1.0 } else { 0.0 }]
    } else {
        default_numbers(init)
    };
    if defaults.len() != usize::from(components) {
        return None;
    }
    let color = ann.get("ui_type").is_some_and(|t| t.contains("color"));
    let items = ann
        .get("ui_items")
        .map(|v| unquote_items(v))
        .unwrap_or_default();
    let kind = match base {
        "bool" => ParamKind::Bool,
        "float" => ParamKind::Float {
            min: num("ui_min").unwrap_or(if color { 0.0 } else { f64::from(f32::MIN) }),
            max: num("ui_max").unwrap_or(if color { 1.0 } else { f64::from(f32::MAX) }),
            step: num("ui_step").unwrap_or(0.01),
        },
        _ if !items.is_empty() => ParamKind::Choice(items),
        _ => {
            let (lo, hi) = if base == "uint" {
                (0, i64::from(u32::MAX))
            } else {
                (i64::from(i32::MIN), i64::from(i32::MAX))
            };
            ParamKind::Int {
                min: num("ui_min").map_or(lo, |v| v as i64).max(lo),
                max: num("ui_max").map_or(hi, |v| v as i64).min(hi),
            }
        }
    };
    Some(
        defaults
            .into_iter()
            .enumerate()
            .map(|(i, default)| ParamSpec {
                name: name.to_string(),
                component: i as u8,
                components,
                kind: kind.clone(),
                default,
                label_key: format!("shader.{shader_id}.param.{name}.label"),
            })
            .collect(),
    )
}

/// Looks up the shader and parameter a `.conf` key belongs to.
pub fn find_param(key: &str) -> Option<(&'static Shader, &'static ParamSpec)> {
    type Index = HashMap<String, (&'static Shader, &'static ParamSpec)>;
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX
        .get_or_init(|| {
            let mut map = HashMap::new();
            for shader in shaders::catalogue() {
                for spec in &shader.parameters {
                    map.insert(spec.key(shader.effect_name), (shader, spec));
                }
            }
            map
        })
        .get(key)
        .copied()
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// Formats like C's `%.9g`.
pub fn format_g9(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let sci = format!("{value:.8e}");
    let Some((mantissa, exp)) = sci.split_once('e') else {
        return sci;
    };
    let exp: i32 = exp.parse().unwrap_or(0);
    let trim = |s: String| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    if !(-4..9).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim(mantissa.to_string()), exp.abs())
    } else {
        let decimals = (8 - exp).max(0) as usize;
        trim(format!("{value:.decimals$}"))
    }
}

fn validate_one(key: &str, spec: &ParamSpec, change: Option<f64>) -> Result<String, ParamError> {
    let Some(value) = change else {
        return Ok("default".to_string());
    };
    let err_finite = || ParamError::NotFinite {
        key: key.to_string(),
    };
    if !value.is_finite() {
        return Err(err_finite());
    }
    let whole = |v: f64| -> Result<i64, ParamError> {
        if v.fract() != 0.0 {
            return Err(ParamError::NotWhole {
                key: key.to_string(),
            });
        }
        if v.abs() > 4.3e9 {
            return Err(err_finite());
        }
        Ok(v as i64)
    };
    match &spec.kind {
        ParamKind::Bool => match whole(value)? {
            0 | 1 => Ok((value as i64).to_string()),
            _ => Err(ParamError::NotBool {
                key: key.to_string(),
            }),
        },
        ParamKind::Int { min, max } => {
            let v = whole(value)?;
            if v < *min || v > *max {
                return Err(ParamError::OutOfRange {
                    key: key.to_string(),
                    value,
                    min: *min as f64,
                    max: *max as f64,
                });
            }
            Ok(v.to_string())
        }
        ParamKind::Choice(items) => {
            let v = whole(value)?;
            if v < 0 || v as usize >= items.len() {
                return Err(ParamError::BadChoice {
                    key: key.to_string(),
                    value,
                    count: items.len(),
                });
            }
            Ok(v.to_string())
        }
        ParamKind::Float { min, max, .. } => {
            let as32 = value as f32;
            if !as32.is_finite() {
                return Err(err_finite());
            }
            let (lo, hi) = (f64::from(*min as f32), f64::from(*max as f32));
            if f64::from(as32) < lo || f64::from(as32) > hi {
                return Err(ParamError::OutOfRange {
                    key: key.to_string(),
                    value,
                    min: lo,
                    max: hi,
                });
            }
            Ok(format_g9(value))
        }
    }
}

/// Validates `changes` (`None` resets a parameter to its default) and returns the
/// text to write for each key.
pub fn validate_changes(
    changes: &BTreeMap<String, Option<f64>>,
) -> Result<BTreeMap<String, String>, ParamError> {
    if changes.len() > MAX_CHANGES {
        return Err(ParamError::TooManyChanges(changes.len()));
    }
    changes
        .iter()
        .map(|(key, change)| {
            let (_, spec) = find_param(key).ok_or_else(|| ParamError::UnknownKey(key.clone()))?;
            Ok((key.clone(), validate_one(key, spec, *change)?))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// `.conf` text handling
// ---------------------------------------------------------------------------

/// One `key = value` line split into its parts.
struct Assignment<'a> {
    prefix: &'a str,
    key: &'a str,
    /// Value text without trailing comment and trailing whitespace.
    value: &'a str,
    /// Trailing whitespace and comment, verbatim.
    suffix: &'a str,
}

fn parse_assignment(line: &str) -> Option<Assignment<'_>> {
    let lead = line.len() - line.trim_start().len();
    let after = &line[lead..];
    if !after
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
    {
        return None;
    }
    let key_len = after.chars().take_while(|c| is_ident(*c)).count();
    let key = &after[..key_len];
    let rest = after[key_len..].trim_start().strip_prefix('=')?;
    let value_start = line.len() - rest.trim_start().len();
    let prefix = &line[..value_start];
    let rest = &line[value_start..];
    let mut quoted = false;
    let mut escaped = false;
    let mut prev_space = false;
    let mut comment = None;
    for (i, c) in rest.char_indices() {
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        if c == '#' && !quoted && i > 0 && prev_space {
            comment = Some(i);
            break;
        }
        escaped = c == '\\' && !escaped;
        prev_space = c.is_whitespace();
    }
    let value = rest[..comment.unwrap_or(rest.len())].trim_end();
    Some(Assignment {
        prefix,
        key,
        value,
        suffix: &rest[value.len()..],
    })
}

/// Strips quotes and `\\` / `\"` escapes from a `.conf` value.
pub fn unquote_value(value: &str) -> String {
    let v = value.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        let mut out = String::new();
        let mut chars = v[1..v.len() - 1].chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' && matches!(chars.peek(), Some('\\' | '"')) {
                out.extend(chars.next());
            } else {
                out.push(c);
            }
        }
        out
    } else {
        v.to_string()
    }
}

/// Splits `text` into `(body, line ending)` pairs.
fn split_lines(text: &str) -> Vec<(&str, &str)> {
    text.split_inclusive('\n')
        .map(|l| {
            if let Some(b) = l.strip_suffix("\r\n") {
                (b, "\r\n")
            } else if let Some(b) = l.strip_suffix('\n') {
                (b, "\n")
            } else {
                (l, "")
            }
        })
        .collect()
}

/// All assignments of `text` (unquoted values); a later duplicate wins.
pub fn parse_conf(text: &str) -> BTreeMap<String, String> {
    split_lines(text)
        .into_iter()
        .filter_map(|(body, _)| parse_assignment(body))
        .map(|a| (a.key.to_string(), unquote_value(a.value)))
        .collect()
}

/// The raw (still quoted) value of the last assignment of `key`.
pub(crate) fn raw_value(text: &str, key: &str) -> Option<String> {
    split_lines(text)
        .into_iter()
        .filter_map(|(body, _)| parse_assignment(body))
        .filter(|a| a.key == key)
        .map(|a| unquote_value(a.value))
        .next_back()
}

/// Sets `key = value` for each pair: an existing line keeps its position, prefix
/// and trailing comment (later duplicate lines of the key are dropped); missing keys
/// are appended. Everything else, including line endings, is kept.
pub fn set_conf_values(text: &str, pairs: &[(String, String)]) -> String {
    let lines = split_lines(text);
    let eol = lines
        .iter()
        .map(|(_, e)| *e)
        .find(|e| !e.is_empty())
        .unwrap_or("\n");
    let mut remaining: Vec<&(String, String)> = pairs.iter().collect();
    let mut out = String::with_capacity(text.len() + 64);
    for (body, ending) in &lines {
        match parse_assignment(body) {
            Some(a) if pairs.iter().any(|(k, _)| k == a.key) => {
                if let Some(pos) = remaining.iter().position(|(k, _)| k == a.key) {
                    let (_, value) = remaining.remove(pos);
                    out.push_str(a.prefix);
                    out.push_str(value);
                    out.push_str(a.suffix);
                    out.push_str(if ending.is_empty() { eol } else { ending });
                }
            }
            _ => {
                out.push_str(body);
                out.push_str(ending);
            }
        }
    }
    if !remaining.is_empty() && !out.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    for (k, v) in remaining {
        let _ = write!(out, "{k} = {v}{eol}");
    }
    out
}

/// Reads every `key = value` of a vkBasalt `.conf` (values unquoted). A missing file
/// yields an empty map.
pub fn read_params(path: &Path) -> Result<BTreeMap<String, String>, ParamError> {
    Ok(parse_conf(&read_text(path)?))
}

pub(crate) fn read_text(path: &Path) -> Result<String, ParamError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(ParamError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Validates `changes` (`None` = reset to default) and merges them into the `.conf`
/// at `path` through `fsx::write_with_backup`. Nothing is written on a validation
/// error. Returns the written keys.
pub fn write_params(
    path: &Path,
    changes: &BTreeMap<String, Option<f64>>,
) -> Result<Vec<String>, ParamError> {
    let values = validate_changes(changes)?;
    let pairs: Vec<(String, String)> = values.into_iter().collect();
    let text = read_text(path)?;
    let merged = set_conf_values(&text, &pairs);
    fsx::write_with_backup(path, merged.as_bytes())?;
    Ok(pairs.into_iter().map(|(k, _)| k).collect())
}

// ---------------------------------------------------------------------------
// Where the parameter file lives
// ---------------------------------------------------------------------------

/// File name of the vkBasalt config of a profile: `steam-<appid>.conf` for a decimal
/// Steam app id, else `profile-<first 12 hex of sha256(name)>.conf`.
pub fn profile_conf_file_name(profile: &str, steam_app_id: Option<&str>) -> String {
    let id = steam_app_id.map(str::trim).unwrap_or("");
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
        return format!("steam-{id}.conf");
    }
    let digest = Sha256::digest(profile.as_bytes());
    let name = digest.iter().take(6).fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    });
    format!("profile-{name}.conf")
}

/// The vkBasalt config file of `profile`. The default `mako` profile uses the global
/// `<xdg_config_home>/vkBasalt/vkBasalt.conf`; every other profile uses
/// `<mako config dir>/vkbasalt/<file>` (see [`profile_conf_file_name`]).
pub fn profile_conf_path(config: &MakoConfig, profile: &str, xdg_config_home: &Path) -> PathBuf {
    if profile == DEFAULT_PROFILE_NAME {
        return xdg_config_home.join("vkBasalt").join("vkBasalt.conf");
    }
    let app_id = config
        .metadata()
        .profiles
        .get(profile)
        .and_then(|m| m.steam_app_id.as_deref());
    config
        .dir()
        .join(VKBASALT_DIR)
        .join(profile_conf_file_name(profile, app_id))
}

/// The selection-following copy Remote Play uses:
/// `<mako config dir>/vkbasalt/current-profile.conf`.
pub fn current_profile_conf_path(config: &MakoConfig) -> PathBuf {
    config.dir().join(VKBASALT_DIR).join("current-profile.conf")
}
