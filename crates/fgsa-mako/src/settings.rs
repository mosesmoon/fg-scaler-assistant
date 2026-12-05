//! Per-game MAKO Renderer settings: what each `[[profile]]` field accepts.
//!
//! The schema is plain data (serialisable for the UI); visibility and enabled
//! rules are [`Rule`] values evaluated against the current values; labels are
//! stable keys (`setting.<id>.label`) the UI translates. Values travel as a
//! `BTreeMap<String, SettingValue>`; a later layer connects them to `conf.toml`.
//!
//! Every field maps to one profile key, except the "ratio" fields: the UI's
//! "0x" is not a multiplier but `frame_generation_enabled = false` (a live
//! pause), and the virtual `fg_model` picker, which writes
//! `frame_generation_model` plus `performance_mode`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// One value of a profile key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SettingValue {
    /// Boolean.
    Bool(bool),
    /// Integer.
    Int(i64),
    /// Floating point number.
    Float(f64),
    /// String.
    Str(String),
}

impl SettingValue {
    /// The boolean, if this is one.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The string, if this is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Any number (not a boolean) as a float.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(i) => Some(*i as f64),
            Self::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// An integer, or a float without fractional part.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::Float(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 => {
                Some(*f as i64)
            }
            _ => None,
        }
    }

    /// Python-style truthiness (`false`, `0`, `0.0`, `""` are falsy).
    pub fn truthy(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Int(i) => *i != 0,
            Self::Float(f) => *f != 0.0,
            Self::Str(s) => !s.is_empty(),
        }
    }
}

impl From<bool> for SettingValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}
impl From<i64> for SettingValue {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}
impl From<f64> for SettingValue {
    fn from(v: f64) -> Self {
        Self::Float(v)
    }
}
impl From<&str> for SettingValue {
    fn from(v: &str) -> Self {
        Self::Str(v.to_string())
    }
}

/// Setting values by profile key.
pub type Values = BTreeMap<String, SettingValue>;

/// Why a value was rejected.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SettingError {
    /// The key is not a per-game setting.
    #[error("{0}: not a per-game setting")]
    UnknownField(String),
    /// A boolean was required.
    #[error("{0}: expected true or false")]
    ExpectedBool(String),
    /// A number was required.
    #[error("{0}: expected a number")]
    ExpectedNumber(String),
    /// A whole number was required.
    #[error("{0}: expected a whole number")]
    ExpectedWhole(String),
    /// The value is not one of the allowed choices.
    #[error("{0}: not one of the allowed values")]
    NotAllowed(String),
    /// The number is outside the allowed range.
    #[error("{id}: must be between {min} and {max}")]
    OutOfRange {
        /// Field id.
        id: String,
        /// Lowest accepted value.
        min: f64,
        /// Highest accepted value.
        max: f64,
    },
}

/// Which renderer generation introduced a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Generation {
    /// MAKO Renderer 4.0 and later (the baseline).
    V4_0,
    /// 4.5 additions.
    V4_5,
    /// 4.6 additions.
    V4_6,
    /// 5.0 additions.
    V5_0,
    /// 5.5 additions (MAKO Overlay, Anti-Lag).
    V5_5,
}

/// Unit a number is shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// No unit.
    None,
    /// Fraction shown as a percentage.
    Percent,
    /// Multiplier ("2x").
    X,
    /// Frames per second.
    Fps,
    /// Seconds.
    Seconds,
}

/// One allowed choice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChoiceOption {
    /// The stored value.
    pub value: SettingValue,
    /// i18n key of its label (`setting.<id>.option.<value>`).
    pub label_key: String,
}

/// What kind of control a field is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FieldKind {
    /// On/off switch.
    Toggle,
    /// One of a fixed list.
    Choice {
        /// Allowed values.
        options: Vec<ChoiceOption>,
    },
    /// Frame generation multiplier; the UI adds "0x" (paused).
    Ratio {
        /// Lowest multiplier.
        min: i64,
        /// Highest multiplier.
        max: i64,
    },
    /// Whole number range.
    Int {
        /// Lowest value.
        min: i64,
        /// Highest value.
        max: i64,
        /// Step.
        step: i64,
        /// 0 means "Off".
        off_at_zero: bool,
    },
    /// Float range.
    Float {
        /// Lowest value.
        min: f64,
        /// Highest value.
        max: f64,
        /// Step (also decides the rounding).
        step: f64,
    },
}

/// A visibility / enabled rule, a function of the current values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// Always true.
    Always,
    /// Frame generation is provisioned (default true).
    FgProvisioned,
    /// Adaptive mode is on.
    Adaptive,
    /// Adaptive mode is off.
    NotAdaptive,
    /// The MAKO FG model is selected.
    MakoFg,
    /// Not matching the display refresh rate.
    NotMatchRefresh,
    /// Steady base fps cap is off.
    NotAutoBaseCap,
    /// Dynamic cadence recovery is on.
    DynamicCadence,
    /// Scaling is enabled.
    ScalingOn,
    /// Scaling is enabled with a method other than `native`.
    ScalingOnNotNative,
    /// The MAKO Overlay is on.
    OverlayOn,
    /// The overlay style is the horizontal bar.
    OverlayBar,
    /// The overlay style is the rectangle or the FPS counter.
    OverlayNotBar,
}

fn overlay_is_bar(values: &Values) -> bool {
    values.get("overlay_style").and_then(SettingValue::as_str) == Some("bar")
}

fn truthy(values: &Values, key: &str) -> bool {
    values.get(key).is_some_and(SettingValue::truthy)
}

impl Rule {
    /// Evaluate the rule against `values`.
    pub fn eval(self, values: &Values) -> bool {
        match self {
            Self::Always => true,
            Self::FgProvisioned => values
                .get("frame_generation_provisioned")
                .is_none_or(SettingValue::truthy),
            Self::Adaptive => truthy(values, "adaptive"),
            Self::NotAdaptive => !truthy(values, "adaptive"),
            Self::MakoFg => fg_model(values) == FgModel::MakoFg,
            Self::NotMatchRefresh => !truthy(values, "adaptive_target_refresh_rate"),
            Self::NotAutoBaseCap => !truthy(values, "adaptive_auto_base_fps_cap"),
            Self::DynamicCadence => truthy(values, "dynamic_cadence_recovery"),
            Self::ScalingOn => truthy(values, "scaling_enabled"),
            Self::ScalingOnNotNative => {
                truthy(values, "scaling_enabled")
                    && values.get("scaling_method").and_then(SettingValue::as_str) != Some("native")
            }
            Self::OverlayOn => truthy(values, "overlay"),
            Self::OverlayBar => overlay_is_bar(values),
            Self::OverlayNotBar => !overlay_is_bar(values),
        }
    }
}

/// One setting.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Field {
    /// Profile key (or `fg_model`).
    pub id: &'static str,
    /// Control kind and its limits.
    pub kind: FieldKind,
    /// Unit of a number.
    pub unit: Unit,
    /// Fallback when neither profile has the key.
    pub default: SettingValue,
    /// Takes effect on the next game launch.
    pub needs_restart: bool,
    /// Renderer generation that introduced the field.
    pub min_generation: Generation,
    /// Shown only while this holds.
    pub visible: Rule,
    /// Editable only while this holds.
    pub enabled: Rule,
    /// i18n key of the label.
    pub label_key: String,
    /// i18n key of the description.
    pub desc_key: String,
}

impl Field {
    fn new(id: &'static str, kind: FieldKind) -> Self {
        Self {
            id,
            kind,
            unit: Unit::None,
            default: defaults()
                .get(id)
                .cloned()
                .unwrap_or(SettingValue::Bool(false)),
            needs_restart: false,
            min_generation: Generation::V4_0,
            visible: Rule::Always,
            enabled: Rule::Always,
            label_key: format!("setting.{id}.label"),
            desc_key: format!("setting.{id}.desc"),
        }
    }

    fn restart(mut self) -> Self {
        self.needs_restart = true;
        self
    }
    fn since(mut self, generation: Generation) -> Self {
        self.min_generation = generation;
        self
    }
    fn unit(mut self, unit: Unit) -> Self {
        self.unit = unit;
        self
    }
    fn visible(mut self, rule: Rule) -> Self {
        self.visible = rule;
        self
    }
    fn enabled(mut self, rule: Rule) -> Self {
        self.enabled = rule;
        self
    }

    /// Whether the field is shown for `values`.
    pub fn is_visible(&self, values: &Values) -> bool {
        self.visible.eval(values)
    }

    /// Whether the field is editable for `values`.
    pub fn is_enabled(&self, values: &Values) -> bool {
        self.enabled.eval(values)
    }
}

/// A group of fields.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    /// Section id.
    pub id: &'static str,
    /// i18n key of the title.
    pub label_key: String,
    /// Icon name.
    pub icon: &'static str,
    /// Shown only while this holds.
    pub visible: Rule,
    /// Fields in display order.
    pub fields: Vec<Field>,
}

/// Virtual key of the model picker.
pub const FG_MODEL_KEY: &str = "fg_model";

/// Fallbacks for keys a profile lacks (consulted after the default profile).
/// Also holds the picker's default under `fg_model`.
pub fn defaults() -> &'static Values {
    static DEFAULTS: OnceLock<Values> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        let b = |k: &str, v: bool| (k.to_string(), SettingValue::Bool(v));
        let i = |k: &str, v: i64| (k.to_string(), SettingValue::Int(v));
        let f = |k: &str, v: f64| (k.to_string(), SettingValue::Float(v));
        let s = |k: &str, v: &str| (k.to_string(), SettingValue::Str(v.to_string()));
        [
            b("frame_generation_provisioned", true),
            b("frame_generation_enabled", true),
            b("adaptive", false),
            i("multiplier", 2),
            i("adaptive_max_multiplier", 3),
            i("target_fps", 120),
            b("adaptive_target_refresh_rate", false),
            b("adaptive_auto_base_fps_cap", false),
            s("adaptive_fractional_real_frame_priority", "auto"),
            b("adaptive_stable_cadence", true),
            b("dynamic_cadence_recovery", false),
            f("dynamic_cadence_probe_interval_seconds", 2.0),
            f("flow_scale", 0.8),
            b("performance_mode", false),
            b("ultra_performance", false),
            i("gpu_headroom_percent", 0),
            s("frame_generation_model", "mako-fg"),
            s("mako_fg_mode", "balanced"),
            i("base_fps_cap", 0),
            s("gamescope_vrr_mode", "follow-steam"),
            i("frame_generation_refresh_threshold", 0),
            b("scaling_enabled", false),
            s("scaling_method", "mako"),
            f("scaling_factor", 1.5),
            f("scaling_sharpness", 0.8),
            b("scaling_supersampling", false),
            b("swapchain_image_count_compatibility", false),
            s("hdr_quality", "performance"),
            b("mailbox_presentation_compatibility", false),
            b("anti_lag", false),
            b("overlay", false),
            s("overlay_style", "rectangle"),
            s("overlay_bar_position", "top"),
            s("overlay_position", "top-left"),
            s("overlay_size", "medium"),
            i("overlay_opacity", 100),
            s(FG_MODEL_KEY, "mako-fg"),
        ]
        .into_iter()
        .collect()
    })
}

/// The model picker's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum FgModel {
    /// MAKO FG.
    #[serde(rename = "mako-fg")]
    MakoFg,
    /// LSFG Quality.
    #[serde(rename = "lsfg-quality")]
    LsfgQuality,
    /// LSFG Performance (the lighter model).
    #[serde(rename = "lsfg-performance")]
    LsfgPerformance,
}

impl FgModel {
    const ALL: [Self; 3] = [Self::MakoFg, Self::LsfgQuality, Self::LsfgPerformance];

    /// The picker value as the UI stores it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MakoFg => "mako-fg",
            Self::LsfgQuality => "lsfg-quality",
            Self::LsfgPerformance => "lsfg-performance",
        }
    }

    /// Parse a picker value.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == text)
    }
}

/// The model picker's value derived from `frame_generation_model` and `performance_mode`.
pub fn fg_model(values: &Values) -> FgModel {
    let lsfg = values
        .get("frame_generation_model")
        .and_then(SettingValue::as_str)
        == Some("lossless-scaling");
    match (lsfg, truthy(values, "performance_mode")) {
        (true, true) => FgModel::LsfgPerformance,
        (true, false) => FgModel::LsfgQuality,
        _ => FgModel::MakoFg,
    }
}

/// Which power-setting set is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerSet {
    /// The profile's own values.
    Base,
    /// `[profile.handheld]` (battery).
    Handheld,
    /// `[profile.docked]` (mains).
    Docked,
}

impl PowerSet {
    /// The set's name.
    pub fn key(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Handheld => "handheld",
            Self::Docked => "docked",
        }
    }
}

/// The sets a profile can be edited in: all three when it has both power
/// tables, otherwise just the base.
pub fn power_sets(profile_has_handheld: bool, profile_has_docked: bool) -> Vec<PowerSet> {
    if profile_has_handheld && profile_has_docked {
        vec![PowerSet::Base, PowerSet::Handheld, PowerSet::Docked]
    } else {
        vec![PowerSet::Base]
    }
}

fn choices(id: &str, values: &[SettingValue]) -> FieldKind {
    FieldKind::Choice {
        options: values
            .iter()
            .map(|value| {
                let name = match value {
                    SettingValue::Bool(b) => b.to_string(),
                    SettingValue::Int(i) => i.to_string(),
                    SettingValue::Float(f) => f.to_string(),
                    SettingValue::Str(s) => s.clone(),
                };
                ChoiceOption {
                    value: value.clone(),
                    label_key: format!("setting.{id}.option.{name}"),
                }
            })
            .collect(),
    }
}

fn strs(id: &str, values: &[&str]) -> FieldKind {
    let values: Vec<SettingValue> = values.iter().map(|v| SettingValue::from(*v)).collect();
    choices(id, &values)
}

fn toggle(id: &'static str) -> Field {
    Field::new(id, FieldKind::Toggle)
}

fn section(id: &'static str, icon: &'static str, visible: Rule, fields: Vec<Field>) -> Section {
    Section {
        id,
        label_key: format!("setting.section.{id}.label"),
        icon,
        visible,
        fields,
    }
}

fn ratio(id: &'static str) -> Field {
    Field::new(id, FieldKind::Ratio { min: 2, max: 5 }).unit(Unit::X)
}

fn float(id: &'static str, min: f64, max: f64, step: f64) -> Field {
    Field::new(id, FieldKind::Float { min, max, step })
}

fn int_fps(id: &'static str, min: i64, max: i64, off_at_zero: bool) -> Field {
    Field::new(
        id,
        FieldKind::Int {
            min,
            max,
            step: 1,
            off_at_zero,
        },
    )
    .unit(Unit::Fps)
}

fn build_sections() -> Vec<Section> {
    use Rule::{Always, FgProvisioned};
    let model_names: Vec<&str> = FgModel::ALL.iter().map(|m| m.as_str()).collect();
    vec![
        section(
            "fg",
            "spark",
            Always,
            vec![
                toggle("frame_generation_provisioned").restart(),
                Field::new(FG_MODEL_KEY, strs(FG_MODEL_KEY, &model_names))
                    .restart()
                    .since(Generation::V5_0),
                Field::new(
                    "adaptive",
                    choices("adaptive", &[false.into(), true.into()]),
                )
                .enabled(FgProvisioned),
                ratio("multiplier")
                    .enabled(FgProvisioned)
                    .visible(Rule::NotAdaptive),
                ratio("adaptive_max_multiplier")
                    .enabled(FgProvisioned)
                    .visible(Rule::Adaptive),
                float("flow_scale", 0.25, 1.0, 0.05)
                    .unit(Unit::Percent)
                    .enabled(FgProvisioned),
                Field::new(
                    "mako_fg_mode",
                    strs(
                        "mako_fg_mode",
                        &["quality", "balanced", "performance", "extra-performance"],
                    ),
                )
                .since(Generation::V5_0)
                .visible(Rule::MakoFg)
                .enabled(FgProvisioned),
                toggle("ultra_performance").restart().enabled(FgProvisioned),
                Field::new(
                    "gpu_headroom_percent",
                    choices(
                        "gpu_headroom_percent",
                        &[0.into(), 5.into(), 10.into(), 15.into(), 20.into()],
                    ),
                )
                .since(Generation::V4_5)
                .enabled(FgProvisioned),
            ],
        ),
        section(
            "adaptive",
            "gauge",
            Rule::Adaptive,
            vec![
                toggle("adaptive_target_refresh_rate").since(Generation::V4_6),
                int_fps("target_fps", 10, 1000, false).enabled(Rule::NotMatchRefresh),
                toggle("adaptive_auto_base_fps_cap"),
                Field::new(
                    "adaptive_fractional_real_frame_priority",
                    strs(
                        "adaptive_fractional_real_frame_priority",
                        &["auto", "low", "medium", "high", "very-high"],
                    ),
                )
                .enabled(Rule::NotAutoBaseCap),
                toggle("adaptive_stable_cadence"),
                toggle("dynamic_cadence_recovery"),
                float("dynamic_cadence_probe_interval_seconds", 0.1, 3.0, 0.1)
                    .unit(Unit::Seconds)
                    .enabled(Rule::DynamicCadence),
            ],
        ),
        section(
            "pacing",
            "pulse",
            Always,
            vec![
                int_fps("base_fps_cap", 0, 1000, true),
                Field::new(
                    "gamescope_vrr_mode",
                    strs("gamescope_vrr_mode", &["follow-steam", "on", "off"]),
                ),
                int_fps("frame_generation_refresh_threshold", 0, 1000, true),
                toggle("anti_lag").restart().since(Generation::V5_5),
            ],
        ),
        section(
            "scaling",
            "expand",
            Always,
            vec![
                toggle("scaling_enabled").restart(),
                Field::new(
                    "scaling_method",
                    strs(
                        "scaling_method",
                        &["native", "mako", "ls1", "ls1-performance"],
                    ),
                )
                .enabled(Rule::ScalingOn),
                float("scaling_factor", 1.0, 2.0, 0.05)
                    .unit(Unit::X)
                    .enabled(Rule::ScalingOn),
                float("scaling_sharpness", 0.0, 1.0, 0.05)
                    .unit(Unit::Percent)
                    .enabled(Rule::ScalingOnNotNative),
                toggle("scaling_supersampling").enabled(Rule::ScalingOn),
            ],
        ),
        section(
            "compat",
            "shield",
            Always,
            vec![
                toggle("mailbox_presentation_compatibility")
                    .restart()
                    .since(Generation::V5_0),
                Field::new(
                    "hdr_quality",
                    strs("hdr_quality", &["quality", "balanced", "performance"]),
                )
                .since(Generation::V4_6),
                toggle("swapchain_image_count_compatibility").restart(),
            ],
        ),
        section(
            "overlay",
            "gauge",
            Always,
            vec![
                toggle("overlay").since(Generation::V5_5),
                Field::new(
                    "overlay_style",
                    strs("overlay_style", &["rectangle", "bar", "fps-only"]),
                )
                .since(Generation::V5_5)
                .enabled(Rule::OverlayOn),
                Field::new(
                    "overlay_position",
                    strs(
                        "overlay_position",
                        &[
                            "top-left",
                            "top-center",
                            "top-right",
                            "center",
                            "bottom-left",
                            "bottom-center",
                            "bottom-right",
                        ],
                    ),
                )
                .since(Generation::V5_5)
                .visible(Rule::OverlayNotBar)
                .enabled(Rule::OverlayOn),
                Field::new(
                    "overlay_bar_position",
                    strs("overlay_bar_position", &["top", "bottom"]),
                )
                .since(Generation::V5_5)
                .visible(Rule::OverlayBar)
                .enabled(Rule::OverlayOn),
                Field::new(
                    "overlay_size",
                    strs("overlay_size", &["small", "medium", "large"]),
                )
                .since(Generation::V5_5)
                .enabled(Rule::OverlayOn),
                Field::new(
                    "overlay_opacity",
                    FieldKind::Int {
                        min: 10,
                        max: 100,
                        step: 5,
                        off_at_zero: false,
                    },
                )
                .since(Generation::V5_5)
                .enabled(Rule::OverlayOn),
            ],
        ),
    ]
}

/// The whole schema, in display order.
pub fn sections() -> &'static [Section] {
    static SECTIONS: OnceLock<Vec<Section>> = OnceLock::new();
    SECTIONS.get_or_init(build_sections)
}

/// Look up a field by id (including the virtual `fg_model`).
pub fn field(id: &str) -> Option<&'static Field> {
    sections()
        .iter()
        .flat_map(|s| s.fields.iter())
        .find(|f| f.id == id)
}

/// Whether this module may write `key` to a profile: every field except the
/// virtual picker, plus the live pause and the two keys behind the picker.
pub fn is_writable(key: &str) -> bool {
    matches!(
        key,
        "frame_generation_enabled" | "frame_generation_model" | "performance_mode"
    ) || (key != FG_MODEL_KEY && field(key).is_some())
}

fn layered(layers: &[&Values]) -> Values {
    let mut out = defaults().clone();
    out.remove(FG_MODEL_KEY);
    for layer in layers {
        for (k, v) in layer.iter() {
            if out.contains_key(k) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

/// The values the panel shows: the power set's own, else the profile's, else
/// the MAKO defaults. Keys MAKO does not know are dropped.
pub fn effective_values(profile_values: &Values, power_set_values: Option<&Values>) -> Values {
    match power_set_values {
        Some(set) => layered(&[profile_values, set]),
        None => layered(&[profile_values]),
    }
}

/// As [`effective_values`], with the default profile (`mako`) consulted
/// between the MAKO defaults and the profile.
pub fn effective_values_over(
    default_profile: &Values,
    profile_values: &Values,
    power_set_values: Option<&Values>,
) -> Values {
    match power_set_values {
        Some(set) => layered(&[default_profile, profile_values, set]),
        None => layered(&[default_profile, profile_values]),
    }
}

/// What a control shows for `key` (the picker is derived from two keys).
pub fn shown_value(values: &Values, key: &str) -> Option<SettingValue> {
    if key == FG_MODEL_KEY {
        Some(SettingValue::from(fg_model(values).as_str()))
    } else {
        values.get(key).cloned()
    }
}

/// What a ratio field shows: 0 while generation is paused, else the multiplier.
pub fn ratio_value(values: &Values, key: &str) -> i64 {
    let enabled = values
        .get("frame_generation_enabled")
        .is_none_or(SettingValue::truthy);
    if !enabled {
        return 0;
    }
    values.get(key).and_then(SettingValue::as_i64).unwrap_or(2)
}

fn round_to(value: f64, decimals: i32) -> f64 {
    let scale = 10f64.powi(decimals);
    (value * scale).round() / scale
}

fn out_of_range(id: &str, min: f64, max: f64) -> SettingError {
    SettingError::OutOfRange {
        id: id.to_string(),
        min,
        max,
    }
}

fn number_of(id: &str, raw: &SettingValue) -> Result<f64, SettingError> {
    raw.as_f64()
        .ok_or_else(|| SettingError::ExpectedNumber(id.into()))
}

fn whole(
    id: &str,
    raw: &SettingValue,
    min: i64,
    max: i64,
    off_at_zero: bool,
) -> Result<SettingValue, SettingError> {
    number_of(id, raw)?;
    let value = raw
        .as_i64()
        .ok_or_else(|| SettingError::ExpectedWhole(id.into()))?;
    if off_at_zero && value == 0 {
        return Ok(SettingValue::Int(0));
    }
    if value < min || value > max {
        return Err(out_of_range(id, min as f64, max as f64));
    }
    Ok(SettingValue::Int(value))
}

/// Validate `raw` against `field`; returns it in the type `conf.toml` expects.
pub fn coerce(field: &Field, raw: &SettingValue) -> Result<SettingValue, SettingError> {
    let id = field.id;
    match &field.kind {
        FieldKind::Toggle => match raw {
            SettingValue::Bool(_) => Ok(raw.clone()),
            _ => Err(SettingError::ExpectedBool(id.into())),
        },
        FieldKind::Choice { options } => options
            .iter()
            .find(|o| match (&o.value, raw) {
                (SettingValue::Int(a), other) => other.as_i64() == Some(*a),
                (a, b) => a == b,
            })
            .map(|o| o.value.clone())
            .ok_or_else(|| SettingError::NotAllowed(id.into())),
        FieldKind::Ratio { min, max } => whole(id, raw, *min, *max, false),
        FieldKind::Int {
            min,
            max,
            off_at_zero,
            ..
        } => whole(id, raw, *min, *max, *off_at_zero),
        FieldKind::Float { min, max, step } => {
            let number = number_of(id, raw)?;
            let value = round_to(number, if *step < 0.1 { 2 } else { 1 });
            if value.is_nan() || value < *min || value > *max {
                return Err(out_of_range(id, *min, *max));
            }
            Ok(SettingValue::Float(value))
        }
    }
}

/// As [`coerce`], by key; also accepts the three non-field keys this module
/// writes (`frame_generation_enabled`, `performance_mode`,
/// `frame_generation_model`).
pub fn coerce_key(key: &str, raw: &SettingValue) -> Result<SettingValue, SettingError> {
    match key {
        "frame_generation_enabled" | "performance_mode" => match raw {
            SettingValue::Bool(_) => Ok(raw.clone()),
            _ => Err(SettingError::ExpectedBool(key.into())),
        },
        "frame_generation_model" => match raw.as_str() {
            Some("mako-fg" | "lossless-scaling") => Ok(raw.clone()),
            _ => Err(SettingError::NotAllowed(key.into())),
        },
        _ => coerce(
            field(key).ok_or_else(|| SettingError::UnknownField(key.into()))?,
            raw,
        ),
    }
}

/// The profile writes needed to go from `current` (effective values) to the
/// `edited` control values. Unchanged values write nothing; ratio 0 writes
/// `frame_generation_enabled = false`; a non-zero ratio also resumes
/// generation; the `fg_model` picker writes the keys behind it and is never
/// written itself.
pub fn changes_for(current: &Values, edited: &Values) -> Result<Values, SettingError> {
    let mut out = Values::new();
    let mut picker = None;
    for (key, raw) in edited {
        if key == FG_MODEL_KEY {
            picker = Some(raw);
            continue;
        }
        if matches!(field(key).map(|f| &f.kind), Some(FieldKind::Ratio { .. })) {
            if raw.as_i64() == Some(0) {
                if ratio_value(current, key) != 0 {
                    out.insert("frame_generation_enabled".into(), false.into());
                }
                continue;
            }
            let value = coerce_key(key, raw)?;
            if ratio_value(current, key) != value.as_i64().unwrap_or(0) {
                out.insert(key.clone(), value);
                out.insert("frame_generation_enabled".into(), true.into());
            }
            continue;
        }
        let value = coerce_key(key, raw)?;
        let same = current
            .get(key)
            .or_else(|| defaults().get(key))
            .is_some_and(|c| *c == value);
        if !same {
            out.insert(key.clone(), value);
        }
    }
    if let Some(raw) = picker {
        let model = raw
            .as_str()
            .and_then(FgModel::parse)
            .ok_or_else(|| SettingError::NotAllowed(FG_MODEL_KEY.into()))?;
        if model != fg_model(current) {
            if model == FgModel::MakoFg {
                out.insert("frame_generation_model".into(), "mako-fg".into());
            } else {
                out.insert("frame_generation_model".into(), "lossless-scaling".into());
                out.insert(
                    "performance_mode".into(),
                    (model == FgModel::LsfgPerformance).into(),
                );
            }
        }
    }
    Ok(out)
}
