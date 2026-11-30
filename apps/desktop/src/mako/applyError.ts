// Turning a failed Apply into words: one line for the pending bar and, when the backend names the
// field it rejected, one for that field.

import { api } from "@fgsa/ui";
import type { MessageFunction } from "../messages";
import { findField, type MakoSection } from "./staging";

export interface ApplyFailure {
  /** For the pending bar. */
  bar: string;
  /** The field the backend rejected, with its message. */
  field?: { id: string; text: string };
}

const REJECTED_REASONS = new Set(["unknown_field", "expected_bool", "expected_number", "expected_whole", "not_allowed", "out_of_range"]);
const CONFIG_REASONS = new Set(["rejected", "validator_failed", "reserved_key", "io", "metadata"]);

/**
 * `setting_rejected` (a value out of range, not a number, not allowed), `mako_config_invalid` (MAKO
 * rejected the written file and it was restored) and `shader_failed` get their own wording; any
 * other error is shown through `fallback` (the shell's error texts).
 */
export function describeApplyError(
  error: unknown,
  msg: MessageFunction,
  sections: ReadonlyArray<MakoSection>,
  fallback: (error: unknown) => string,
): ApplyFailure {
  if (api.isErrorCode(error, "setting_rejected")) {
    const { reason, field, min, max } = error.params;
    const known = findField(sections, field);
    const name = known ? msg(known.label_key) : field;
    const text = REJECTED_REASONS.has(reason) ? msg(`mako.error.${reason}`, { min: min ?? "", max: max ?? "" }) : fallback(error);
    return { bar: `${name}: ${text}`, field: { id: field, text } };
  }
  if (api.isErrorCode(error, "mako_config_invalid")) {
    const { reason, key } = error.params;
    const text = CONFIG_REASONS.has(reason) ? msg(`mako.error.config.${reason}`) : fallback(error);
    const field = key !== undefined && findField(sections, key) ? { id: key, text } : undefined;
    return { bar: text, ...(field ? { field } : {}) };
  }
  if (api.isErrorCode(error, "shader_failed")) {
    return { bar: msg("mako.error.shader", { reason: error.params.reason }) };
  }
  return { bar: fallback(error) };
}
