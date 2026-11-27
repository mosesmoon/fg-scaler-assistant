//! What MAKO is actually doing inside running games.
//!
//! Nothing here reads `conf.toml`. The sources are the process snapshot (the
//! caller supplies it: environment ties a process to a Steam app, the mapped
//! libraries prove the MAKO layer and vkBasalt were loaded) and the layer's
//! `runtime-state/<pid>-*.json` files with the *applied* settings. The layer
//! leaves those files behind when a game exits, so a file only counts when its
//! `process_start_ticks` equals the start ticks of a live process with that pid.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use fgsa_core::procscan::{ProcessInfo, steam_app_id};
use serde::Serialize;
use serde_json::{Map, Value};

const MAKO_LIBRARY: &str = "libmako-render.so";
const VKBASALT_LIBRARY: &str = "vkbasalt";
/// State files larger than this are ignored (the layer's own reader limit).
const MAX_STATE_BYTES: u64 = 64 * 1024;

/// The role of one layer context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextRole {
    /// Frame generation context.
    FrameGeneration,
    /// Spatial scaling context.
    SpatialScaling,
    /// Anything else (the raw text).
    Other(String),
}

/// Lifecycle phase of a context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Running.
    Active,
    /// Preparing a transition.
    Preparing,
    /// Waiting for changes to settle.
    Debouncing,
    /// Draining in-flight work.
    Draining,
    /// Failed.
    Failed,
    /// Recreating the swapchain.
    SwapchainRecreation,
    /// Needs a process restart.
    ProcessRestart,
    /// Anything else (the raw text).
    Other(String),
}

impl Phase {
    fn parse(text: &str) -> Self {
        match text {
            "active" => Self::Active,
            "preparing" => Self::Preparing,
            "debouncing" => Self::Debouncing,
            "draining" => Self::Draining,
            "failed" => Self::Failed,
            "swapchain-recreation" => Self::SwapchainRecreation,
            "process-restart" => Self::ProcessRestart,
            other => Self::Other(other.to_string()),
        }
    }
}

/// A scaling method as reported by the layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalingMethod {
    /// Native resolution.
    Native,
    /// MAKO's own scaler.
    Mako,
    /// Lossless Scaling LS1.
    Ls1,
    /// LS1 performance variant.
    Ls1Performance,
    /// Anything else (the raw text).
    Other(String),
}

impl ScalingMethod {
    fn parse(text: &str) -> Self {
        match text {
            "native" => Self::Native,
            "mako" => Self::Mako,
            "ls1" => Self::Ls1,
            "ls1-performance" => Self::Ls1Performance,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Pending-change flags of a context.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Pending {
    /// Frame generation private resources are being swapped.
    pub frame_generation_private: bool,
    /// Spatial private resources are being swapped.
    pub spatial_private: bool,
    /// The swapchain will be recreated.
    pub swapchain_recreation: bool,
    /// The process must be restarted.
    pub process_restart: bool,
}

/// One pending change worth telling the user about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingChange {
    /// Frame generation private swap.
    FrameGenerationPrivate,
    /// Spatial private swap.
    SpatialPrivate,
    /// Swapchain recreation.
    SwapchainRecreation,
    /// Process restart.
    ProcessRestart,
}

impl Pending {
    /// The set flags in display order.
    pub fn changes(&self) -> Vec<PendingChange> {
        [
            (
                self.frame_generation_private,
                PendingChange::FrameGenerationPrivate,
            ),
            (self.spatial_private, PendingChange::SpatialPrivate),
            (
                self.swapchain_recreation,
                PendingChange::SwapchainRecreation,
            ),
            (self.process_restart, PendingChange::ProcessRestart),
        ]
        .into_iter()
        .filter_map(|(set, change)| set.then_some(change))
        .collect()
    }
}

/// Spatial scaling state of a context.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SpatialState {
    /// Scaling is running.
    pub active: bool,
    /// Method in use.
    pub active_method: Option<ScalingMethod>,
    /// Scale factor in effect.
    pub effective_factor: Option<f64>,
    /// Source (render) width.
    pub source_width: Option<u32>,
    /// Source (render) height.
    pub source_height: Option<u32>,
    /// Presentation width.
    pub presentation_width: Option<u32>,
    /// Presentation height.
    pub presentation_height: Option<u32>,
    /// Supersampling is active.
    pub supersampling_active: bool,
    /// Why scaling is inactive.
    pub inactive_reason: Option<String>,
    /// Why the layer fell back.
    pub fallback_reason: Option<String>,
    /// Which constraint applies.
    pub constraint_reason: Option<String>,
}

/// The applied profile snapshot of a context (the fields the summary uses).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Applied {
    /// Profile name.
    pub name: Option<String>,
    /// Frame generation is enabled (false while paused or absent).
    pub frame_generation_enabled: bool,
    /// Adaptive mode.
    pub adaptive: bool,
    /// Adaptive mode follows the display refresh rate.
    pub adaptive_target_refresh_rate: bool,
    /// Adaptive maximum multiplier.
    pub adaptive_max_multiplier: Option<i64>,
    /// Adaptive target fps.
    pub target_fps: Option<f64>,
    /// Fixed multiplier.
    pub multiplier: Option<i64>,
    /// Raw `frame_generation_model` (absent before MAKO 5.0).
    pub frame_generation_model: Option<String>,
    /// Flow scale: `effective_flow_scale`, else `flow_scale`.
    pub flow_scale: Option<f64>,
    /// `effective_performance_mode`.
    pub effective_performance_mode: bool,
    /// Ultra performance.
    pub ultra_performance: bool,
    /// GPU headroom percent.
    pub gpu_headroom_percent: Option<i64>,
    /// Scaling is enabled in the profile.
    pub scaling_enabled: bool,
}

/// One layer context read from a state file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuntimeContext {
    /// Process id.
    pub pid: u32,
    /// Role.
    pub role: ContextRole,
    /// Phase.
    pub phase: Phase,
    /// Last update, unix milliseconds.
    pub updated_ms: u64,
    /// Frame generation is running.
    pub frame_generation_active: bool,
    /// Spatial scaling state.
    pub spatial: SpatialState,
    /// Applied settings.
    pub applied: Applied,
    /// Pending changes.
    pub pending: Pending,
    /// Error text reported by the layer.
    pub error: Option<String>,
}

/// A running game and what was detected about it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunningGame {
    /// Steam app id (`None` for non-Steam games).
    pub app_id: Option<u32>,
    /// Pids of its processes.
    pub pids: Vec<u32>,
    /// `libmako-render.so` is mapped.
    pub mako_loaded: bool,
    /// vkBasalt is mapped.
    pub vkbasalt_loaded: bool,
    /// Zink is in use (only counted once MAKO is loaded).
    pub zink: bool,
    /// SDL uses ALSA (only counted once MAKO is loaded).
    pub alsa: bool,
    /// Live state files.
    pub contexts: Vec<RuntimeContext>,
}

impl RunningGame {
    fn new(app_id: Option<u32>) -> Self {
        Self {
            app_id,
            pids: Vec::new(),
            mako_loaded: false,
            vkbasalt_loaded: false,
            zink: false,
            alsa: false,
            contexts: Vec::new(),
        }
    }

    /// The most recently updated frame generation context.
    pub fn frame_generation(&self) -> Option<&RuntimeContext> {
        self.contexts
            .iter()
            .filter(|c| c.role == ContextRole::FrameGeneration)
            .max_by_key(|c| c.updated_ms)
    }

    /// The most recently updated context of any role.
    pub fn latest(&self) -> Option<&RuntimeContext> {
        self.contexts.iter().max_by_key(|c| c.updated_ms)
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        Some(Value::Null) | None => false,
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

fn integer(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|f| f.fract() == 0.0 && f.abs() < 9.0e15)
            .map(|f| f as i64)
    })
}

fn dimension(value: Option<&Value>) -> Option<u32> {
    value
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn object(value: Option<&Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

fn parse_context(pid: u32, data: &Value) -> RuntimeContext {
    let spatial = object(data.get("spatial_scaling"));
    let applied = object(data.get("applied"));
    let pending = object(data.get("pending"));
    let role = match data.get("role").and_then(Value::as_str).unwrap_or("") {
        "frame-generation" => ContextRole::FrameGeneration,
        "spatial-scaling" => ContextRole::SpatialScaling,
        other => ContextRole::Other(other.to_string()),
    };
    let flow = if applied.contains_key("effective_flow_scale") {
        applied.get("effective_flow_scale")
    } else {
        applied.get("flow_scale")
    };
    RuntimeContext {
        pid,
        role,
        phase: Phase::parse(data.get("phase").and_then(Value::as_str).unwrap_or("")),
        updated_ms: data
            .get("updated_unix_ms")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        frame_generation_active: truthy(data.get("frame_generation_active")),
        spatial: SpatialState {
            active: truthy(spatial.get("active")),
            active_method: text(spatial.get("active_method")).map(|m| ScalingMethod::parse(&m)),
            effective_factor: number(spatial.get("effective_factor")),
            source_width: dimension(spatial.get("source_width")),
            source_height: dimension(spatial.get("source_height")),
            presentation_width: dimension(spatial.get("presentation_width")),
            presentation_height: dimension(spatial.get("presentation_height")),
            supersampling_active: truthy(spatial.get("supersampling_active")),
            inactive_reason: text(spatial.get("inactive_reason")),
            fallback_reason: text(spatial.get("fallback_reason")),
            constraint_reason: text(spatial.get("constraint_reason")),
        },
        applied: Applied {
            name: text(applied.get("name")),
            frame_generation_enabled: truthy(applied.get("frame_generation_enabled")),
            adaptive: truthy(applied.get("adaptive")),
            adaptive_target_refresh_rate: truthy(applied.get("adaptive_target_refresh_rate")),
            adaptive_max_multiplier: integer(applied.get("adaptive_max_multiplier")),
            target_fps: number(applied.get("target_fps")),
            multiplier: integer(applied.get("multiplier")),
            frame_generation_model: text(applied.get("frame_generation_model")),
            flow_scale: number(flow),
            effective_performance_mode: truthy(applied.get("effective_performance_mode")),
            ultra_performance: truthy(applied.get("ultra_performance")),
            gpu_headroom_percent: match applied.get("gpu_headroom_percent") {
                Some(v) if v.is_i64() || v.is_u64() => v.as_i64(),
                _ => None,
            },
            scaling_enabled: truthy(applied.get("scaling_enabled")),
        },
        pending: Pending {
            frame_generation_private: truthy(pending.get("frame_generation_private")),
            spatial_private: truthy(pending.get("spatial_private")),
            swapchain_recreation: truthy(pending.get("swapchain_recreation")),
            process_restart: truthy(pending.get("process_restart")),
        },
        error: text(data.get("error")),
    }
}

fn apply_process(game: &mut RunningGame, process: &ProcessInfo) {
    game.pids.push(process.pid);
    let has = |needle: &str| process.libraries.iter().any(|l| l.contains(needle));
    let mako = has(MAKO_LIBRARY);
    game.mako_loaded |= mako;
    game.vkbasalt_loaded |= has(VKBASALT_LIBRARY);
    if mako {
        game.zink |= process
            .env
            .get("MESA_LOADER_DRIVER_OVERRIDE")
            .map(String::as_str)
            == Some("zink");
        game.alsa |= process.env.get("SDL_AUDIODRIVER").map(String::as_str) == Some("alsa");
    }
}

/// State files named `<pid>-*.json` in `dir`, sorted by path.
fn state_files(dir: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(u32, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !name.ends_with(".json") {
                return None;
            }
            let pid = name.split_once('-')?.0.parse().ok()?;
            Some((pid, entry.path()))
        })
        .collect();
    files.sort();
    files
}

fn read_state(path: &Path) -> Option<Value> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_STATE_BYTES {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Shared detection: `keyed` maps a key to the game of its processes.
fn detect<K: Ord + Copy>(
    keyed: Vec<(K, Option<u32>, &ProcessInfo)>,
    state_dir: &Path,
) -> BTreeMap<K, RunningGame> {
    let mut games: BTreeMap<K, RunningGame> = BTreeMap::new();
    let mut owner: BTreeMap<u32, (K, u64)> = BTreeMap::new();
    for (key, app_id, process) in keyed {
        let game = games.entry(key).or_insert_with(|| RunningGame::new(app_id));
        apply_process(game, process);
        owner.insert(process.pid, (key, process.start_ticks));
    }
    for (pid, path) in state_files(state_dir) {
        let Some((key, ticks)) = owner.get(&pid) else {
            continue;
        };
        let Some(data) = read_state(&path) else {
            continue;
        };
        let file_ticks = data.get("process_start_ticks").and_then(Value::as_u64);
        if file_ticks != Some(*ticks) {
            continue; // stale file from an earlier process that reused this pid
        }
        if let Some(game) = games.get_mut(key) {
            game.contexts.push(parse_context(pid, &data));
        }
    }
    games
}

/// Running Steam games keyed by app id, with their live MAKO state. Only
/// processes with a Steam app id count; state files must match the start
/// ticks of their process.
pub fn detect_running(processes: &[ProcessInfo], state_dir: &Path) -> BTreeMap<u32, RunningGame> {
    let keyed = processes
        .iter()
        .filter_map(|p| steam_app_id(p).map(|id| (id, Some(id), p)))
        .collect();
    detect(keyed, state_dir)
}

/// As [`detect_running`] for non-Steam games: every given process is its own
/// game, keyed by pid (the caller selects the processes).
pub fn detect_running_by_pid(
    processes: &[ProcessInfo],
    state_dir: &Path,
) -> BTreeMap<u32, RunningGame> {
    let keyed = processes.iter().map(|p| (p.pid, None, p)).collect();
    detect(keyed, state_dir)
}

/// How frame generation runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum FgMode {
    /// A fixed multiplier.
    Fixed {
        /// Multiplier.
        multiplier: Option<i64>,
    },
    /// Adaptive, following the display refresh rate.
    AdaptiveRefresh {
        /// Maximum multiplier.
        max_multiplier: Option<i64>,
    },
    /// Adaptive towards a target fps.
    Adaptive {
        /// Target fps.
        target_fps: Option<f64>,
        /// Maximum multiplier.
        max_multiplier: Option<i64>,
    },
}

/// The frame generation model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FgModelKind {
    /// MAKO FG.
    MakoFg,
    /// Lossless Scaling frame generation.
    Lsfg,
}

/// Why frame generation is not running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FgInactiveReason {
    /// Paused or disabled in the profile.
    Disabled,
    /// Enabled but not running.
    Inactive,
}

/// Frame generation part of the summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum FrameGenerationSummary {
    /// Running.
    Active {
        /// Fixed or adaptive.
        mode: FgMode,
        /// Model, when the layer reports one (and 4.x: absent, LSFG only).
        model: Option<FgModelKind>,
        /// Flow scale.
        flow_scale: Option<f64>,
        /// The lighter LSFG model is in use (only shown for LSFG / 4.x).
        performance_mode: bool,
        /// Ultra performance.
        ultra_performance: bool,
        /// GPU headroom percent (only when above zero).
        gpu_headroom_percent: Option<i64>,
    },
    /// Not running.
    Inactive {
        /// Why.
        reason: FgInactiveReason,
    },
}

/// Spatial scaling part of the summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ScalingSummary {
    /// Running.
    Active {
        /// Method.
        method: Option<ScalingMethod>,
        /// Factor.
        factor: Option<f64>,
        /// Source size, when known.
        source: Option<(u32, u32)>,
        /// Presentation size, when known.
        presentation: Option<(u32, u32)>,
        /// Supersampling on.
        supersampling: bool,
    },
    /// Enabled in the profile but not running.
    Inactive {
        /// The layer's reason, when it gave one.
        reason: Option<String>,
    },
}

/// Other layers seen in the process.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct OtherLayers {
    /// vkBasalt loaded.
    pub vkbasalt: bool,
    /// Zink in use.
    pub zink: bool,
    /// ALSA audio forced.
    pub alsa: bool,
}

/// Summary of a live context.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveSummary {
    /// Phase of the context.
    pub phase: Phase,
    /// Profile name in use.
    pub profile: Option<String>,
    /// Frame generation.
    pub frame_generation: FrameGenerationSummary,
    /// Scaling (absent when neither running nor enabled).
    pub scaling: Option<ScalingSummary>,
    /// Other layers.
    pub layers: OtherLayers,
    /// Pending changes.
    pub pending: Vec<PendingChange>,
    /// Error from the layer.
    pub error: Option<String>,
}

/// What the UI shows for a running game.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RuntimeSummary {
    /// MAKO is installed but not loaded in the game.
    NotLoaded,
    /// MAKO is loaded but wrote no state yet.
    WaitingForState,
    /// Live state.
    Live(Box<LiveSummary>),
}

fn describe_frame_generation(context: &RuntimeContext) -> FrameGenerationSummary {
    let applied = &context.applied;
    if !context.frame_generation_active {
        let reason = if applied.frame_generation_enabled {
            FgInactiveReason::Inactive
        } else {
            FgInactiveReason::Disabled
        };
        return FrameGenerationSummary::Inactive { reason };
    }
    let mode = if applied.adaptive && applied.adaptive_target_refresh_rate {
        FgMode::AdaptiveRefresh {
            max_multiplier: applied.adaptive_max_multiplier,
        }
    } else if applied.adaptive {
        FgMode::Adaptive {
            target_fps: applied.target_fps,
            max_multiplier: applied.adaptive_max_multiplier,
        }
    } else {
        FgMode::Fixed {
            multiplier: applied.multiplier,
        }
    };
    let model_text = applied.frame_generation_model.as_deref();
    let lsfg = model_text == Some("lossless-scaling");
    let model = match model_text {
        Some("mako-fg") => Some(FgModelKind::MakoFg),
        Some("lossless-scaling") => Some(FgModelKind::Lsfg),
        _ => None,
    };
    FrameGenerationSummary::Active {
        mode,
        model,
        flow_scale: applied.flow_scale,
        // The lighter model is an LSFG setting; before 5.0 there was only LSFG.
        performance_mode: applied.effective_performance_mode && (lsfg || model_text.is_none()),
        ultra_performance: applied.ultra_performance,
        gpu_headroom_percent: applied.gpu_headroom_percent.filter(|h| *h > 0),
    }
}

fn size(width: Option<u32>, height: Option<u32>) -> Option<(u32, u32)> {
    match (width, height) {
        (Some(w), Some(h)) if w != 0 && h != 0 => Some((w, h)),
        _ => None,
    }
}

fn describe_scaling(context: &RuntimeContext) -> Option<ScalingSummary> {
    let spatial = &context.spatial;
    if spatial.active {
        Some(ScalingSummary::Active {
            method: spatial.active_method.clone(),
            factor: spatial.effective_factor,
            source: size(spatial.source_width, spatial.source_height),
            presentation: size(spatial.presentation_width, spatial.presentation_height),
            supersampling: spatial.supersampling_active,
        })
    } else if context.applied.scaling_enabled {
        let reason = spatial
            .inactive_reason
            .clone()
            .or_else(|| spatial.fallback_reason.clone())
            .or_else(|| spatial.constraint_reason.clone());
        Some(ScalingSummary::Inactive { reason })
    } else {
        None
    }
}

/// Describe a running game as typed data for the UI to format.
pub fn describe(game: &RunningGame) -> RuntimeSummary {
    if !game.mako_loaded {
        return RuntimeSummary::NotLoaded;
    }
    let Some(context) = game.frame_generation().or_else(|| game.latest()) else {
        return RuntimeSummary::WaitingForState;
    };
    RuntimeSummary::Live(Box::new(LiveSummary {
        phase: context.phase.clone(),
        profile: context.applied.name.clone(),
        frame_generation: describe_frame_generation(context),
        scaling: describe_scaling(context),
        layers: OtherLayers {
            vkbasalt: game.vkbasalt_loaded,
            zink: game.zink,
            alsa: game.alsa,
        },
        pending: context.pending.changes(),
        error: context.error.clone(),
    }))
}
