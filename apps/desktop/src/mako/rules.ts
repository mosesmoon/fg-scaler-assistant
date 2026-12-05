// The visibility / enabled rules of the MAKO settings schema, evaluated against the EDITED values
// (the backend sends the rules as data, `MakoRule` in `runtime-types.ts`; it never evaluates them
// for the UI). Mirrors `fgsa_mako::settings::Rule::eval`.

import type { api } from "@fgsa/ui";

export type MakoRule = api.MakoRule;
export type MakoValue = api.MakoSettingValue;
export type MakoValues = Readonly<Record<string, MakoValue>>;

const truthy = (values: MakoValues, key: string): boolean => {
  const value = values[key];
  return value === true || value === "true" || (typeof value === "number" && value !== 0);
};

/** The key of the virtual model picker (it is derived from two profile keys). */
export const FG_MODEL_KEY = "fg_model";

/** The picker's value (`mako-fg`, `lsfg-quality`, `lsfg-performance`) from the values as stored. */
export function fgModelOf(values: MakoValues): string {
  const given = values[FG_MODEL_KEY];
  if (typeof given === "string") return given;
  if (values["frame_generation_model"] !== "lossless-scaling") return "mako-fg";
  return truthy(values, "performance_mode") ? "lsfg-performance" : "lsfg-quality";
}

/**
 * Evaluates a rule. A rule this version does not know counts as true, so a field a newer backend
 * adds is shown rather than hidden.
 */
export function evaluateRule(rule: MakoRule | string, values: MakoValues): boolean {
  switch (rule) {
    case "always":
      return true;
    case "fg_provisioned":
      return values["frame_generation_provisioned"] === undefined || truthy(values, "frame_generation_provisioned");
    case "adaptive":
      return truthy(values, "adaptive");
    case "not_adaptive":
      return !truthy(values, "adaptive");
    case "mako_fg":
      return fgModelOf(values) === "mako-fg";
    case "not_match_refresh":
      return !truthy(values, "adaptive_target_refresh_rate");
    case "not_auto_base_cap":
      return !truthy(values, "adaptive_auto_base_fps_cap");
    case "dynamic_cadence":
      return truthy(values, "dynamic_cadence_recovery");
    case "scaling_on":
      return truthy(values, "scaling_enabled");
    case "scaling_on_not_native":
      return truthy(values, "scaling_enabled") && values["scaling_method"] !== "native";
    case "overlay_on":
      return truthy(values, "overlay");
    case "overlay_bar":
      return values["overlay_style"] === "bar";
    case "overlay_not_bar":
      return values["overlay_style"] !== "bar";
    default:
      return true;
  }
}
