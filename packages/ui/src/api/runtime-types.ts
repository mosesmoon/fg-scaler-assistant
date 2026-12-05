// Hand-written TypeScript for the deep, serialize-only structures of `fgsa-mako` and `fgsa-scaler`
// that the backend carries as JSON (`MakoSettingsView.sections`, `MakoRuntimeView.summary`,
// `ScalerRuntimeView.status`). They have no ts-rs bindings because the crates below the service
// do not depend on ts-rs. The shapes follow their serde output exactly; `crates/fgsa-backend/
// tests/types.rs` serialises real values to keep these in step.

// ---- MAKO settings schema (fgsa_mako::settings) --------------------------------------------------

/** One value of a profile key. */
export type MakoSettingValue = boolean | number | string;

/** When a section or field is shown or editable, evaluated against the current values. */
export type MakoRule =
  | "always"
  | "fg_provisioned"
  | "adaptive"
  | "not_adaptive"
  | "mako_fg"
  | "not_match_refresh"
  | "not_auto_base_cap"
  | "dynamic_cadence"
  | "scaling_on"
  | "scaling_on_not_native"
  | "overlay_on"
  | "overlay_bar"
  | "overlay_not_bar";

/** Unit of a number field. */
export type MakoUnit = "none" | "percent" | "x" | "fps" | "seconds";

/** The renderer generation that introduced a field. */
export type MakoFieldGeneration = "V4_0" | "V4_5" | "V4_6" | "V5_0" | "V5_5";

/** One choice of a choice field. */
export interface MakoChoiceOption {
  value: MakoSettingValue;
  label_key: string;
}

/** Control kind and its limits. */
export type MakoFieldKind =
  | { type: "toggle" }
  | { type: "choice"; options: MakoChoiceOption[] }
  | { type: "ratio"; min: number; max: number }
  | { type: "int"; min: number; max: number; step: number; off_at_zero: boolean }
  | { type: "float"; min: number; max: number; step: number };

/** One setting. */
export interface MakoField {
  /** Profile key (or `fg_model`). */
  id: string;
  kind: MakoFieldKind;
  unit: MakoUnit;
  /** Fallback when neither profile has the key. */
  default: MakoSettingValue;
  /** Takes effect on the next game launch. */
  needs_restart: boolean;
  min_generation: MakoFieldGeneration;
  visible: MakoRule;
  enabled: MakoRule;
  label_key: string;
  desc_key: string;
}

/** A group of fields. */
export interface MakoSection {
  id: string;
  label_key: string;
  icon: string;
  visible: MakoRule;
  fields: MakoField[];
}

// ---- MAKO live state (fgsa_mako::runtime) -----------------------------------------------------

/** A phase of a layer context; an unknown phase arrives as `{ other: "<text>" }`. */
export type MakoPhase =
  | "active"
  | "preparing"
  | "debouncing"
  | "draining"
  | "failed"
  | "swapchain_recreation"
  | "process_restart"
  | { other: string };

/** A scaling method; an unknown one arrives as `{ other: "<text>" }`. */
export type MakoScalingMethod = "native" | "mako" | "ls1" | "ls1_performance" | { other: string };

/** A change that waits for the next frame, swapchain or process restart. */
export type MakoPendingChange =
  | "frame_generation_private"
  | "spatial_private"
  | "swapchain_recreation"
  | "process_restart";

/** How frame generation runs. */
export type MakoFgMode =
  | { mode: "fixed"; multiplier: number | null }
  | { mode: "adaptive_refresh"; max_multiplier: number | null }
  | { mode: "adaptive"; target_fps: number | null; max_multiplier: number | null };

/** The frame generation model. */
export type MakoFgModelKind = "mako_fg" | "lsfg";

/** Frame generation part of the summary. */
export type MakoFrameGenerationSummary =
  | {
      state: "active";
      mode: MakoFgMode;
      model: MakoFgModelKind | null;
      flow_scale: number | null;
      performance_mode: boolean;
      ultra_performance: boolean;
      gpu_headroom_percent: number | null;
    }
  | { state: "inactive"; reason: "disabled" | "inactive" };

/** Spatial scaling part of the summary. */
export type MakoScalingSummary =
  | {
      state: "active";
      method: MakoScalingMethod | null;
      factor: number | null;
      source: [number, number] | null;
      presentation: [number, number] | null;
      supersampling: boolean;
    }
  | { state: "inactive"; reason: string | null };

/** Other layers seen in the process. */
export interface MakoOtherLayers {
  vkbasalt: boolean;
  zink: boolean;
  alsa: boolean;
}

/** Summary of a live context. */
export interface MakoLiveSummary {
  phase: MakoPhase;
  profile: string | null;
  frame_generation: MakoFrameGenerationSummary;
  scaling: MakoScalingSummary | null;
  layers: MakoOtherLayers;
  pending: MakoPendingChange[];
  error: string | null;
}

/** What the UI shows for a running game. */
export type MakoRuntimeSummary =
  | { state: "not_loaded" }
  | { state: "waiting_for_state" }
  | ({ state: "live" } & MakoLiveSummary);

// ---- Upscaler card status (fgsa_scaler::status) -------------------------------------------------

/** How serious the status is. */
export type ScalerTone = "good" | "info" | "warning" | "error";

/** An FSR 4 variant. */
export type ScalerFsr4Variant =
  | "exact"
  | "lossy"
  | "lite"
  | "lite_lossy"
  | "native"
  | "valve_deck"
  | "amd_lite";

/** An FSR choice for a game. */
export type ScalerChoice = { Fsr4: ScalerFsr4Variant } | "Fsr3" | "OptiHelix";

/** The way a HelixSR install works. */
export type ScalerHelixSrWay = "scaler" | "opti_scaler" | "dlss" | "direct";

/** The upscaler a headline is about. */
export type ScalerUpscalerLabel =
  | { kind: "fsr"; choice: ScalerChoice }
  | { kind: "helix_sr"; way: ScalerHelixSrWay; version: string | null };

/** The upscaler option to pick in the game's graphics settings. */
export type ScalerInGameOption = "dlss_fsr_or_xess" | "dlss" | "amd_fsr";

/** The first thing the card says. */
export type ScalerHeadline =
  | { kind: "not_installed" }
  | { kind: "installed"; upscaler: ScalerUpscalerLabel }
  | { kind: "running_without" }
  | { kind: "loaded"; upscaler: ScalerUpscalerLabel }
  | { kind: "not_loaded_yet"; upscaler: ScalerUpscalerLabel; select: ScalerInGameOption };

/** What a line under the headline is about. */
export type ScalerLineKind =
  | { kind: "opti_scaler"; name: string | null }
  | { kind: "helix_sr_scaler"; name: string | null }
  | { kind: "dlss_loader" }
  | { kind: "wave_size"; lanes: number };

/** A line item and whether the live game shows it active. */
export interface ScalerStatusLine {
  kind: ScalerLineKind;
  active: boolean;
}

/** A problem with an install. */
export type ScalerIssue = "files_replaced" | "game_updated" | "no_backup" | "outdated";

/** A problem line from `helixsr.log`. */
export interface ScalerLogProblem {
  kind: "error" | "failed" | "not_running" | "red_frame";
  line: string;
}

/** A note under the lines. */
export type ScalerNote =
  | { kind: "issue"; issue: ScalerIssue }
  | { kind: "log_problem"; problem: ScalerLogProblem }
  | { kind: "wave32"; suggest_wave_size: number };

/** The status of one game card. */
export interface ScalerCardStatus {
  headline: ScalerHeadline;
  tone: ScalerTone;
  lines: ScalerStatusLine[];
  notes: ScalerNote[];
  /** The game's process ids (empty when it is not running). */
  pids: number[];
}
