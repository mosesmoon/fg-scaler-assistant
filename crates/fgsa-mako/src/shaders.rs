//! The bundled vkBasalt shader catalogue, its installation, and per-profile enablement.
//!
//! Enablement lives where vkBasalt reads it: the `effects` line of the profile's
//! vkBasalt `.conf` (see [`crate::shader_params::profile_conf_path`]). MAKO's own
//! `conf.toml` has no field for it (the engine would drop an unknown key), and the
//! Decky wrapper-settings field `vkbasalt_shader` is derived from this line. Every
//! entry of `effects` this module does not own (anti-aliasing, sharpening, custom
//! shaders, hand-added effects) is kept in place.

use std::path::Path;
use std::sync::OnceLock;

use fgsa_core::fsx::{self, FsError};

use crate::shader_params::{self, ParamError, ParamSpec};

/// One bundled file: `(file name, contents)`.
pub type AssetFile = (&'static str, &'static str);

macro_rules! asset {
    ($name:literal) => {
        ($name, include_str!(concat!("../assets/shaders/", $name)))
    };
}

/// Every bundled file (shaders, the `ReShade.fxh` header, licences and the source note).
pub const ASSETS: &[AssetFile] = &[
    asset!("BleachBypass.fx"),
    asset!("Cartoon.fx"),
    asset!("ChromaticAberration.fx"),
    asset!("Clarity.fx"),
    asset!("Colourfulness.fx"),
    asset!("CropStretch.fx"),
    asset!("Curves.fx"),
    asset!("DPX.fx"),
    asset!("FakeHDR.fx"),
    asset!("FilmGrain.fx"),
    asset!("LevelsPlus.fx"),
    asset!("Monochrome.fx"),
    asset!("Noir.fx"),
    asset!("Nostalgia.fx"),
    asset!("ReShade.fxh"),
    asset!("Sepia.fx"),
    asset!("Technicolor.fx"),
    asset!("Technicolor2.fx"),
    asset!("Vibrance.fx"),
    asset!("Vignette.fx"),
    asset!("LICENSE-SweetFX"),
    asset!("LICENSE-Colourfulness"),
    asset!("SOURCE.md"),
];

/// `(id, vkBasalt effect alias, file)` in the order the UI offers them; `None` = built into vkBasalt.
const ENTRIES: &[(&str, &str, Option<&str>)] = &[
    ("hdr_look", "makoHDRLook", Some("FakeHDR.fx")),
    ("clarity", "makoClarity", Some("Clarity.fx")),
    ("levels_plus", "makoLevelsPlus", Some("LevelsPlus.fx")),
    ("vibrance", "makoVibrance", Some("Vibrance.fx")),
    (
        "colourfulness",
        "makoColourfulness",
        Some("Colourfulness.fx"),
    ),
    ("curves", "makoCurves", Some("Curves.fx")),
    // Open question 4 of the specification: no file is bundled, vkBasalt provides `deband`.
    ("deband", "makoDeband", None),
    ("technicolor2", "makoTechnicolor2", Some("Technicolor2.fx")),
    ("dpx", "makoDPX", Some("DPX.fx")),
    ("bleach_bypass", "makoBleachBypass", Some("BleachBypass.fx")),
    ("noir", "makoNoir", Some("Noir.fx")),
    ("technicolor", "makoTechnicolor", Some("Technicolor.fx")),
    ("monochrome", "makoMonochrome", Some("Monochrome.fx")),
    ("sepia", "makoSepia", Some("Sepia.fx")),
    ("film_grain", "makoFilmGrain", Some("FilmGrain.fx")),
    ("vignette", "makoVignette", Some("Vignette.fx")),
    ("cartoon", "makoCartoon", Some("Cartoon.fx")),
    ("nostalgia", "makoNostalgia", Some("Nostalgia.fx")),
    (
        "chromatic_aberration",
        "makoChromaticAberration",
        Some("ChromaticAberration.fx"),
    ),
    ("crop_stretch", "makoCropStretch", Some("CropStretch.fx")),
];

/// A shader a profile can enable.
#[derive(Debug, Clone, PartialEq)]
pub struct Shader {
    /// Stable id (`vibrance`, ...), as stored by MAKO Decky.
    pub id: &'static str,
    /// vkBasalt effect alias used in the `effects` line.
    pub effect_name: &'static str,
    /// Bundled source file; `None` for effects built into vkBasalt.
    pub file_name: Option<&'static str>,
    /// Translation key of the label: `shader.<id>.label`.
    pub label_key: String,
    /// `true` for effects built into vkBasalt (no file to install).
    pub built_in: bool,
    /// Exposed parameters, in source order.
    pub parameters: Vec<ParamSpec>,
}

/// The bundled contents of `file_name`.
pub fn asset(file_name: &str) -> Option<&'static str> {
    ASSETS
        .iter()
        .find(|(name, _)| *name == file_name)
        .map(|(_, contents)| *contents)
}

/// All shaders, in UI order.
pub fn catalogue() -> &'static [Shader] {
    static CATALOGUE: OnceLock<Vec<Shader>> = OnceLock::new();
    CATALOGUE.get_or_init(|| {
        ENTRIES
            .iter()
            .map(|&(id, effect_name, file_name)| Shader {
                id,
                effect_name,
                file_name,
                label_key: format!("shader.{id}.label"),
                built_in: file_name.is_none(),
                parameters: file_name
                    .and_then(asset)
                    .map(|src| shader_params::parse_uniforms(id, src))
                    .unwrap_or_default(),
            })
            .collect()
    })
}

/// The shader with this id.
pub fn by_id(id: &str) -> Option<&'static Shader> {
    catalogue().iter().find(|s| s.id == id)
}

fn by_alias(alias: &str) -> Option<&'static Shader> {
    catalogue()
        .iter()
        .find(|s| s.effect_name.eq_ignore_ascii_case(alias))
}

/// Errors from shader installation and enablement.
#[derive(Debug, thiserror::Error)]
pub enum ShaderError {
    /// The id is not in the catalogue.
    #[error("unknown shader {0}")]
    UnknownShader(String),
    /// The id appears twice.
    #[error("shader {0} listed twice")]
    DuplicateShader(String),
    /// Reading or writing the vkBasalt config failed.
    #[error(transparent)]
    Params(#[from] ParamError),
    /// A file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
}

/// What [`install_shader_files`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallReport {
    /// Files written (new or changed).
    pub written: Vec<String>,
    /// Files that were already identical.
    pub unchanged: Vec<String>,
}

/// Writes every bundled file into `dest_dir` (created if missing), skipping files that
/// are already identical. Other files in the directory are never touched.
pub fn install_shader_files(dest_dir: &Path) -> Result<InstallReport, ShaderError> {
    let mut report = InstallReport::default();
    for (name, contents) in ASSETS {
        let target = dest_dir.join(name);
        if std::fs::read(&target).is_ok_and(|have| have == contents.as_bytes()) {
            report.unchanged.push((*name).to_string());
        } else {
            fsx::atomic_write(&target, contents.as_bytes())?;
            report.written.push((*name).to_string());
        }
    }
    Ok(report)
}

fn effects_entries(value: &str) -> Vec<String> {
    value
        .split(':')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_string)
        .collect()
}

/// The catalogue ids enabled by the `effects` line of the vkBasalt config at `conf_path`,
/// in chain order. Entries that are not catalogue shaders are ignored; a missing file
/// means none.
pub fn enabled(conf_path: &Path) -> Result<Vec<String>, ShaderError> {
    let text = shader_params::read_text(conf_path)?;
    let mut ids: Vec<String> = Vec::new();
    for entry in effects_entries(&shader_params::raw_value(&text, "effects").unwrap_or_default()) {
        if let Some(shader) = by_alias(&entry)
            && !ids.iter().any(|id| id == shader.id)
        {
            ids.push(shader.id.to_string());
        }
    }
    Ok(ids)
}

fn quote_path(dir: &Path, file: &str) -> String {
    let path = dir.join(file).to_string_lossy().into_owned();
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Merges the effects chain: the shader aliases replace the existing shader aliases at
/// the position of the first one; without any, they go before sharpening (`cas`/`dls`)
/// or at the end. Every other entry stays where it is.
fn merge_effects(existing: &[String], selected: &[&str]) -> Vec<String> {
    let owned = |e: &str| by_alias(e).is_some();
    let at = existing
        .iter()
        .position(|e| owned(e))
        .or_else(|| {
            existing
                .iter()
                .position(|e| e.eq_ignore_ascii_case("cas") || e.eq_ignore_ascii_case("dls"))
        })
        .unwrap_or(existing.len());
    let mut merged: Vec<String> = Vec::new();
    let mut inserted = false;
    for (i, entry) in existing.iter().enumerate() {
        if i == at && !inserted {
            merged.extend(selected.iter().map(|s| (*s).to_string()));
            inserted = true;
        }
        if !owned(entry) {
            merged.push(entry.clone());
        }
    }
    if !inserted {
        merged.extend(selected.iter().map(|s| (*s).to_string()));
    }
    merged
}

const NEW_FILE_HEADER: &str = "# MAKO Decky merges its visible controls; other settings are preserved.\neffects = \nenableOnLaunch = True\ntoggleKey = Home\n";

/// Sets the enabled shaders of the vkBasalt config at `conf_path` to `ids`, in order.
///
/// Ids are validated against the catalogue (unknown or repeated ids are an error and
/// nothing is written). The `effects` line keeps every entry this module does not own;
/// the file's comments, other keys and line endings are untouched. Each bundled file's
/// alias gets `<alias> = "<shader_dir>/<file>"`. A missing config is created with the
/// standard header (only when `ids` is not empty). Written through `fsx::write_with_backup`,
/// and not at all when nothing would change.
pub fn set_enabled(
    conf_path: &Path,
    shader_dir: &Path,
    ids: &[impl AsRef<str>],
) -> Result<(), ShaderError> {
    let mut selected: Vec<&'static Shader> = Vec::with_capacity(ids.len());
    for id in ids {
        let id = id.as_ref();
        let shader = by_id(id).ok_or_else(|| ShaderError::UnknownShader(id.to_string()))?;
        if selected.iter().any(|s| s.id == id) {
            return Err(ShaderError::DuplicateShader(id.to_string()));
        }
        selected.push(shader);
    }
    let existing = shader_params::read_text(conf_path)?;
    if existing.is_empty() && selected.is_empty() {
        return Ok(());
    }
    let base = if existing.trim().is_empty() {
        NEW_FILE_HEADER
    } else {
        existing.as_str()
    };
    let current = effects_entries(&shader_params::raw_value(base, "effects").unwrap_or_default());
    let aliases: Vec<&str> = selected.iter().map(|s| s.effect_name).collect();
    let mut pairs = vec![(
        "effects".to_string(),
        merge_effects(&current, &aliases).join(":"),
    )];
    for shader in catalogue() {
        if let Some(file) = shader.file_name {
            pairs.push((shader.effect_name.to_string(), quote_path(shader_dir, file)));
        }
    }
    let merged = shader_params::set_conf_values(base, &pairs);
    if merged != existing {
        fsx::write_with_backup(conf_path, merged.as_bytes())?;
    }
    Ok(())
}
