// Fake backend of the `mako` area: the settings schema (every field kind and rule kind), the values
// of the three setting sets, apply with the backend's validation errors, and the shader catalogue.
// Owns `mako.settings`, `mako.apply_settings`, `mako.reset_settings`, `mako.shaders`, `mako.set_shaders`,
// `mako.set_shader_params` only (`mako.enable` / `disable` / `import` / `status` belong to another area).

import { api } from "@fgsa/ui";
import type { DevFixture } from "../dev-fixture";

type Section = api.MakoSection;
type Field = api.MakoField;
type Value = api.MakoSettingValue;
type PowerSet = "base" | "handheld" | "docked";
type Rule = api.MakoRule;
type Kind = api.MakoFieldKind;
type Gen = api.MakoFieldGeneration;

const GEN_ORDER: Gen[] = ["V4_0", "V4_5", "V4_6", "V5_0", "V5_5"];

function field(id: string, kind: Kind, def: Value, extra: Partial<Field> = {}): Field {
  return {
    id,
    kind,
    unit: "none",
    default: def,
    needs_restart: false,
    min_generation: "V4_0",
    visible: "always",
    enabled: "always",
    label_key: `setting.${id}.label`,
    desc_key: `setting.${id}.desc`,
    ...extra,
  };
}

const toggle = (id: string, def: boolean, extra: Partial<Field> = {}) => field(id, { type: "toggle" }, def, extra);
const choice = (id: string, values: Value[], def: Value, extra: Partial<Field> = {}) =>
  field(id, { type: "choice", options: values.map((value) => ({ value, label_key: `setting.${id}.option.${String(value)}` })) }, def, extra);
const ratio = (id: string, def: number, extra: Partial<Field> = {}) => field(id, { type: "ratio", min: 2, max: 5 }, def, { unit: "x", ...extra });
const fps = (id: string, min: number, max: number, offAtZero: boolean, def: number, extra: Partial<Field> = {}) =>
  field(id, { type: "int", min, max, step: 1, off_at_zero: offAtZero }, def, { unit: "fps", ...extra });
const float = (id: string, min: number, max: number, step: number, def: number, extra: Partial<Field> = {}) =>
  field(id, { type: "float", min, max, step }, def, extra);

function section(id: string, icon: string, visible: Rule, fields: Field[]): Section {
  return { id, label_key: `setting.section.${id}.label`, icon, visible, fields };
}

/** The schema as `fgsa_mako::settings` builds it (every field kind and every rule kind appear). */
export const makoSchema: Section[] = [
  section("fg", "spark", "always", [
    toggle("frame_generation_provisioned", true, { needs_restart: true }),
    choice("fg_model", ["mako-fg", "lsfg-quality", "lsfg-performance"], "mako-fg", { needs_restart: true, min_generation: "V5_0" }),
    choice("adaptive", [false, true], false, { enabled: "fg_provisioned" }),
    ratio("multiplier", 2, { enabled: "fg_provisioned", visible: "not_adaptive" }),
    ratio("adaptive_max_multiplier", 3, { enabled: "fg_provisioned", visible: "adaptive" }),
    float("flow_scale", 0.25, 1, 0.05, 0.8, { unit: "percent", enabled: "fg_provisioned" }),
    choice("mako_fg_mode", ["quality", "balanced", "performance", "extra-performance"], "balanced", {
      min_generation: "V5_0",
      visible: "mako_fg",
      enabled: "fg_provisioned",
    }),
    toggle("ultra_performance", false, { needs_restart: true, enabled: "fg_provisioned" }),
    choice("gpu_headroom_percent", [0, 5, 10, 15, 20], 0, { min_generation: "V4_5", enabled: "fg_provisioned" }),
  ]),
  section("adaptive", "gauge", "adaptive", [
    toggle("adaptive_target_refresh_rate", false, { min_generation: "V4_6" }),
    fps("target_fps", 10, 1000, false, 120, { enabled: "not_match_refresh" }),
    toggle("adaptive_auto_base_fps_cap", false),
    choice("adaptive_fractional_real_frame_priority", ["auto", "low", "medium", "high", "very-high"], "auto", { enabled: "not_auto_base_cap" }),
    toggle("adaptive_stable_cadence", true),
    toggle("dynamic_cadence_recovery", false),
    float("dynamic_cadence_probe_interval_seconds", 0.1, 3, 0.1, 2, { unit: "seconds", enabled: "dynamic_cadence" }),
  ]),
  section("pacing", "pulse", "always", [
    fps("base_fps_cap", 0, 1000, true, 0),
    choice("gamescope_vrr_mode", ["follow-steam", "on", "off"], "follow-steam"),
    fps("frame_generation_refresh_threshold", 0, 1000, true, 0),
  ]),
  section("scaling", "expand", "always", [
    toggle("scaling_enabled", false, { needs_restart: true }),
    choice("scaling_method", ["native", "mako", "ls1", "ls1-performance"], "mako", { enabled: "scaling_on" }),
    float("scaling_factor", 1, 2, 0.05, 1.5, { unit: "x", enabled: "scaling_on" }),
    float("scaling_sharpness", 0, 1, 0.05, 0.8, { unit: "percent", enabled: "scaling_on_not_native" }),
    toggle("scaling_supersampling", false, { enabled: "scaling_on" }),
  ]),
  section("compat", "shield", "always", [
    toggle("mailbox_presentation_compatibility", false, { needs_restart: true, min_generation: "V5_0" }),
    choice("hdr_quality", ["quality", "balanced", "performance"], "performance", { min_generation: "V4_6" }),
    toggle("swapchain_image_count_compatibility", false, { needs_restart: true }),
  ]),
];

/** The schema as a renderer of this generation has it (fields it lacks are not sent). */
export function schemaFor(generation: Gen): Section[] {
  const rank = GEN_ORDER.indexOf(generation);
  return makoSchema
    .map((entry) => ({ ...entry, fields: entry.fields.filter((candidate) => GEN_ORDER.indexOf(candidate.min_generation) <= rank) }))
    .filter((entry) => entry.fields.length > 0);
}

/** What the profile stores (the model picker is derived from two keys, a paused multiplier is `frame_generation_enabled: false`). */
function profileDefaults(): Record<string, Value> {
  const values: Record<string, Value> = {
    frame_generation_enabled: true,
    frame_generation_model: "mako-fg",
    performance_mode: false,
  };
  for (const entry of makoSchema) {
    for (const item of entry.fields) if (item.id !== "fg_model") values[item.id] = item.default;
  }
  return values;
}

const GENERATION: Record<Gen, "v4_0" | "v4_5" | "v4_6" | "v5_0" | "v5_5"> = { V4_0: "v4_0", V4_5: "v4_5", V4_6: "v4_6", V5_0: "v5_0", V5_5: "v5_5" };

/** The catalogue of shaders (a few of the bundled ones, with parameters of every kind). */
export const makoShaderCatalogue: api.ResultOf<"mako.shaders">["catalogue"] = [
  {
    id: "vibrance",
    label_key: "shader.vibrance.label",
    built_in: false,
    parameters: [
      { name: "Vibrance", key: "makoShader_vibrance_Vibrance_0", kind: { kind: "float", min: -1, max: 1, step: 0.05 }, default: 0.15, label_key: "shader.vibrance.param.Vibrance.label" },
      { name: "VibranceRGBBalance", key: "makoShader_vibrance_VibranceRGBBalance_0", kind: { kind: "float", min: 0, max: 10, step: 0.1 }, default: 1, label_key: "shader.vibrance.param.VibranceRGBBalance.label" },
    ],
  },
  {
    id: "clarity",
    label_key: "shader.clarity.label",
    built_in: false,
    parameters: [{ name: "Strength", key: "makoShader_clarity_Strength_0", kind: { kind: "int", min: 0, max: 5 }, default: 2, label_key: "shader.clarity.param.Strength.label" }],
  },
  { id: "deband", label_key: "shader.deband.label", built_in: true, parameters: [] },
  {
    id: "film_grain",
    label_key: "shader.film_grain.label",
    built_in: false,
    parameters: [{ name: "Intensity", key: "makoShader_film_grain_Intensity_0", kind: { kind: "float", min: 0, max: 1, step: 0.01 }, default: 0.3, label_key: "shader.film_grain.param.Intensity.label" }],
  },
  {
    id: "sepia",
    label_key: "shader.sepia.label",
    built_in: false,
    parameters: [
      { name: "Tint", key: "makoShader_sepia_Tint_0", kind: { kind: "bool" }, default: 0, label_key: "shader.sepia.param.Tint.label" },
      { name: "Strength", key: "makoShader_sepia_Strength_0", kind: { kind: "float", min: 0, max: 1, step: 0.05 }, default: 0.5, label_key: "shader.sepia.param.Strength.label" },
    ],
  },
  {
    id: "vignette",
    label_key: "shader.vignette.label",
    built_in: false,
    parameters: [
      { name: "Type", key: "makoShader_vignette_Type_0", kind: { kind: "choice", items: ["Original", "New", "TV style", "Untitled 1", "Untitled 2"] }, default: 0, label_key: "shader.vignette.param.Type.label" },
      { name: "Amount", key: "makoShader_vignette_Amount_0", kind: { kind: "float", min: -2, max: 1, step: 0.05 }, default: -1, label_key: "shader.vignette.param.Amount.label" },
    ],
  },
  { id: "noir", label_key: "shader.noir.label", built_in: false, parameters: [{ name: "Strength", key: "makoShader_noir_Strength_0", kind: { kind: "float", min: 0, max: 1, step: 0.05 }, default: 1, label_key: "shader.noir.param.Strength.label" }] },
];

interface GameState {
  /** The base profile values; the two power tables override them. */
  base: Record<string, Value>;
  handheld: Record<string, Value> | null;
  docked: Record<string, Value> | null;
  enabled: string[];
  params: Record<string, string>;
}

function newState(): GameState {
  return {
    base: { ...profileDefaults(), adaptive: true, adaptive_max_multiplier: 3, target_fps: 90, flow_scale: 0.75, mako_fg_mode: "performance" },
    handheld: { target_fps: 60, flow_scale: 0.6, adaptive_max_multiplier: 2 },
    docked: { target_fps: 120, flow_scale: 0.85, scaling_enabled: true },
    enabled: ["vibrance", "clarity"],
    params: { makoShader_vibrance_Vibrance_0: "0.35" },
  };
}

function check(key: string, raw: Value): void {
  const found = makoSchema.flatMap((entry) => entry.fields).find((candidate) => candidate.id === key);
  if (!found) {
    if (["frame_generation_enabled", "frame_generation_model", "performance_mode"].includes(key)) return;
    throw api.makeRpcError("setting_rejected", { reason: "unknown_field", field: key });
  }
  const kind = found.kind;
  switch (kind.type) {
    case "toggle":
      if (typeof raw !== "boolean") throw api.makeRpcError("setting_rejected", { reason: "expected_bool", field: key });
      return;
    case "choice":
      if (!kind.options.some((option) => option.value === raw)) throw api.makeRpcError("setting_rejected", { reason: "not_allowed", field: key });
      return;
    case "ratio":
      if (typeof raw !== "number") throw api.makeRpcError("setting_rejected", { reason: "expected_number", field: key });
      if (raw !== 0 && (raw < kind.min || raw > kind.max)) throw api.makeRpcError("setting_rejected", { reason: "out_of_range", field: key, min: kind.min, max: kind.max });
      return;
    case "int":
    case "float":
      if (typeof raw !== "number") throw api.makeRpcError("setting_rejected", { reason: "expected_number", field: key });
      if (kind.type === "int" && !Number.isInteger(raw)) throw api.makeRpcError("setting_rejected", { reason: "expected_whole", field: key });
      if (!(kind.type === "int" && kind.off_at_zero && raw === 0) && (raw < kind.min || raw > kind.max)) {
        throw api.makeRpcError("setting_rejected", { reason: "out_of_range", field: key, min: kind.min, max: kind.max });
      }
      return;
  }
}

const fixture: DevFixture = ({ games }) => {
  const states = new Map<string, GameState>();
  const stateOf = (id: string): GameState => {
    const game = games.find((candidate) => candidate.id === id);
    if (!game) throw api.makeRpcError("not_found", { kind: "game", id });
    if (!game.mako_managed) throw api.makeRpcError("no_game_profile", { game: id });
    let state = states.get(id);
    if (!state) {
      state = newState();
      states.set(id, state);
    }
    return state;
  };
  const shadersOf = (state: GameState): api.ResultOf<"mako.shaders"> => ({
    available: true,
    catalogue: makoShaderCatalogue,
    enabled: [...state.enabled],
    values: { ...state.params },
    conf_path: "/home/user/.config/mako/vkbasalt/profile.conf",
  });
  const layered = (state: GameState, set: PowerSet): Record<string, Value> => ({
    ...state.base,
    ...(set === "handheld" ? state.handheld : set === "docked" ? state.docked : null),
  });

  /** The game's own MAKO profile (the name its card shows), or one named after the game. */
  const profileOf = (id: string): string => {
    const game = games.find((candidate) => candidate.id === id);
    const slot = game?.frame_generation;
    if (slot && (slot.kind === "mako" || slot.kind === "profile_only")) return slot.profile;
    return (game?.display_title ?? id).toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  };

  return {
    "mako.settings": ({ id, power_set }) => {
      const state = stateOf(id);
      const separate = state.handheld !== null && state.docked !== null;
      const sets: PowerSet[] = separate ? ["base", "handheld", "docked"] : ["base"];
      const active: PowerSet = separate ? "docked" : "base";
      const chosen: PowerSet = separate && power_set && sets.includes(power_set) ? power_set : separate ? active : "base";
      const generation: Gen = "V5_0";
      return {
        game: id,
        profile: profileOf(id),
        generation: GENERATION[generation],
        capabilities: {
          mako_fg: true,
          power_sets: true,
          gpu_headroom: true,
          adaptive_target_refresh_rate: true,
          hdr_quality: true,
          mailbox_presentation_compatibility: true,
        },
        sections: schemaFor(generation),
        values: layered(state, chosen),
        power_set: chosen,
        power_sets: sets,
        active_power: active,
      };
    },
    "mako.apply_settings": ({ id, power_set, values }) => {
      const state = stateOf(id);
      for (const [key, raw] of Object.entries(values)) {
        if (key !== "fg_model") check(key, raw);
      }
      // MAKO's own validator refuses this combination; the profile stays as it was.
      const after = { ...layered(state, power_set), ...values };
      if (after["mailbox_presentation_compatibility"] === true && after["swapchain_image_count_compatibility"] === true) {
        throw api.makeRpcError("mako_config_invalid", { reason: "rejected", key: "mailbox_presentation_compatibility" });
      }
      const target = power_set === "handheld" ? state.handheld : power_set === "docked" ? state.docked : state.base;
      if (!target) throw api.makeRpcError("no_power_sets", {});
      const changed: string[] = [];
      for (const [key, raw] of Object.entries(values)) {
        if (key === "fg_model") {
          target["frame_generation_model"] = raw === "mako-fg" ? "mako-fg" : "lossless-scaling";
          target["performance_mode"] = raw === "lsfg-performance";
        } else if (makoSchema.some((entry) => entry.fields.some((candidate) => candidate.id === key && candidate.kind.type === "ratio"))) {
          if (raw === 0) target["frame_generation_enabled"] = false;
          else {
            target[key] = raw;
            target["frame_generation_enabled"] = true;
          }
        } else {
          target[key] = raw;
        }
        changed.push(key);
      }
      const restart = changed.some((key) => makoSchema.some((entry) => entry.fields.some((candidate) => candidate.id === key && candidate.needs_restart)));
      return { profile: profileOf(id), power_set, changed, needs_restart: restart };
    },
    "mako.reset_settings": ({ id }) => {
      const state = stateOf(id);
      const defaults = profileDefaults();
      const changed = Object.keys(defaults).filter((key) => state.base[key] !== defaults[key]);
      const removed = state.handheld !== null || state.docked !== null;
      const cleared = state.enabled.length > 0;
      state.base = defaults;
      state.handheld = null;
      state.docked = null;
      state.enabled = [];
      const restart = changed.some((key) => makoSchema.some((entry) => entry.fields.some((candidate) => candidate.id === key && candidate.needs_restart)));
      return { profile: profileOf(id), changed, power_sets_removed: removed, shaders_cleared: cleared, needs_restart: restart };
    },
    "mako.shaders": ({ id }) => shadersOf(stateOf(id)),
    "mako.set_shaders": ({ id, enabled }) => {
      const state = stateOf(id);
      const unknown = enabled.find((name) => !makoShaderCatalogue.some((shader) => shader.id === name));
      if (unknown) throw api.makeRpcError("shader_failed", { reason: "unknown_shader", name: unknown });
      state.enabled = [...enabled];
      return shadersOf(state);
    },
    "mako.set_shader_params": ({ id, changes }) => {
      const state = stateOf(id);
      for (const [key, value] of Object.entries(changes)) {
        if (!makoShaderCatalogue.some((shader) => shader.parameters.some((param) => param.key === key))) {
          throw api.makeRpcError("shader_failed", { reason: "unknown_parameter", key });
        }
        if (value === null) delete state.params[key];
        else state.params[key] = String(value);
      }
      return shadersOf(state);
    },
  };
};

export default fixture;
