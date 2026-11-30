// Staged edits of the MAKO settings form: what the form shows, what counts as changed, what Apply sends.

import type { api } from "@fgsa/ui";
import { evaluateRule, fgModelOf, FG_MODEL_KEY, type MakoValue, type MakoValues } from "./rules";

export type MakoSection = api.MakoSection;
export type MakoField = api.MakoField;

/** The values as the controls show them: the model picker and the paused multiplier are derived. */
export function shownValues(raw: MakoValues, sections: ReadonlyArray<MakoSection>): Record<string, MakoValue> {
  const shown: Record<string, MakoValue> = { ...raw };
  shown[FG_MODEL_KEY] = fgModelOf(raw);
  if (raw["frame_generation_enabled"] === false) {
    for (const section of sections) {
      for (const field of section.fields) if (field.kind.type === "ratio") shown[field.id] = 0;
    }
  }
  return shown;
}

/** Same value (numbers compare with a small tolerance, a slider's steps are not exact). */
export function sameValue(a: MakoValue | undefined, b: MakoValue | undefined): boolean {
  if (typeof a === "number" && typeof b === "number") return Math.abs(a - b) < 1e-9;
  return a === b;
}

/** Looks a field up by id. */
export function findField(sections: ReadonlyArray<MakoSection>, id: string): MakoField | undefined {
  for (const section of sections) {
    const field = section.fields.find((candidate) => candidate.id === id);
    if (field) return field;
  }
  return undefined;
}

/** What is on screen: the saved values with the staged edits on top. */
export function editedValues(base: MakoValues, edits: MakoValues): Record<string, MakoValue> {
  return { ...base, ...edits };
}

/** Ids of the fields that are shown (their section and the field itself are visible) for these values. */
export function visibleFieldIds(sections: ReadonlyArray<MakoSection>, values: MakoValues): Set<string> {
  const ids = new Set<string>();
  for (const section of sections) {
    if (!evaluateRule(section.visible, values)) continue;
    for (const field of section.fields) if (evaluateRule(field.visible, values)) ids.add(field.id);
  }
  return ids;
}

/**
 * The edits that really change something and that the user can see: an edit equal to the saved
 * value is no change, and an edit of a field that is hidden by a rule (adaptive-only fields in fixed
 * mode) stays in the form's state but is neither counted nor sent.
 */
export function effectiveEdits(
  sections: ReadonlyArray<MakoSection>,
  base: MakoValues,
  edits: MakoValues,
): Record<string, MakoValue> {
  const visible = visibleFieldIds(sections, editedValues(base, edits));
  const out: Record<string, MakoValue> = {};
  for (const [key, value] of Object.entries(edits)) {
    if (visible.has(key) && !sameValue(value, base[key])) out[key] = value;
  }
  return out;
}
