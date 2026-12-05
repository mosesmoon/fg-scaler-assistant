// MAKO's settings as Decky fields: the backend sends the schema (`mako.settings`: sections, fields,
// limits, visibility rules), this file turns each field into a control that carries Steam's gamepad
// focus handling (toggle: A, dropdown: A then pick, slider: left / right).

import { DropdownItem, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import { useMsg, type Msg } from "../i18n";
import type { MakoField, MakoSettingValue, MakoSettingsView, MakoValues } from "../types";

// ---- the schema's rules ------------------------------------------------------------------------------

function truthy(value: MakoSettingValue | undefined): boolean {
  if (typeof value === "boolean") return value;
  if (typeof value === "number") return value !== 0;
  if (typeof value === "string") return value !== "" && value !== "false" && value !== "0";
  return false;
}

/** Whether a rule holds for the values (the same rules as `fgsa_mako::settings::Rule::eval`). */
export function ruleHolds(rule: MakoField["visible"], values: MakoValues): boolean {
  switch (rule) {
    case "always":
      return true;
    case "fg_provisioned":
      return values.frame_generation_provisioned === undefined || truthy(values.frame_generation_provisioned);
    case "adaptive":
      return truthy(values.adaptive);
    case "not_adaptive":
      return !truthy(values.adaptive);
    case "mako_fg":
      return values.fg_model === undefined || values.fg_model === "mako-fg";
    case "not_match_refresh":
      return !truthy(values.adaptive_target_refresh_rate);
    case "not_auto_base_cap":
      return !truthy(values.adaptive_auto_base_fps_cap);
    case "dynamic_cadence":
      return truthy(values.dynamic_cadence_recovery);
    case "scaling_on":
      return truthy(values.scaling_enabled);
    case "scaling_on_not_native":
      return truthy(values.scaling_enabled) && values.scaling_method !== "native";
    case "overlay_on":
      return truthy(values.overlay);
    case "overlay_bar":
      return values.overlay_style === "bar";
    case "overlay_not_bar":
      return values.overlay_style !== "bar";
  }
}

/** The fields of a section that are visible for the values. */
export function visibleFields(view: MakoSettingsView, sectionId: string, values: MakoValues = view.values): MakoField[] {
  const section = view.sections.find((entry) => entry.id === sectionId);
  if (!section || !ruleHolds(section.visible, values)) return [];
  return section.fields.filter((field) => ruleHolds(field.visible, values));
}

/** The compact page (UIUX 7.1): mode, target FPS, multiplier, Flow, MAKO FG mode; then scaling. */
export const COMPACT_FIELDS: ReadonlyArray<string> = [
  "adaptive",
  "target_fps",
  "multiplier",
  "adaptive_max_multiplier",
  "flow_scale",
  "mako_fg_mode",
];
export const COMPACT_SCALING_FIELDS: ReadonlyArray<string> = ["scaling_enabled", "scaling_method"];

/** A field when it and its section are visible for the values, else `undefined`. */
export function shownField(view: MakoSettingsView, id: string, values: MakoValues = view.values): MakoField | undefined {
  for (const section of view.sections) {
    const field = section.fields.find((entry) => entry.id === id);
    if (field) return ruleHolds(section.visible, values) && ruleHolds(field.visible, values) ? field : undefined;
  }
  return undefined;
}

export function findField(view: MakoSettingsView, id: string): MakoField | undefined {
  for (const section of view.sections) {
    const field = section.fields.find((entry) => entry.id === id);
    if (field) return field;
  }
  return undefined;
}

// ---- values as text --------------------------------------------------------------------------------

function numeric(value: MakoSettingValue | undefined, fallback: number): number {
  return typeof value === "number" ? value : fallback;
}

function round(value: number, step: number): number {
  const decimals = (String(step).split(".")[1] ?? "").length; // 0.25 -> 2, 0.05 -> 2, 0.1 -> 1
  return Number(value.toFixed(decimals));
}

/** A number with its unit ("75%", "1.5×", "×3", "0.5 s", "120 FPS"). */
export function formatNumber(field: MakoField, value: number): string {
  switch (field.unit) {
    case "percent":
      return `${Math.round(value * 100)}%`;
    case "x":
      return field.kind.type === "ratio" ? `×${value}` : `${value}×`;
    case "seconds":
      return `${value} s`;
    case "fps":
      return `${value} FPS`;
    default:
      return String(value);
  }
}

/** The values a float field offers, from its minimum to its maximum by its step. */
function floatChoices(min: number, max: number, step: number): number[] {
  const out: number[] = [];
  const count = Math.round((max - min) / step);
  for (let index = 0; index <= count; index += 1) out.push(round(min + index * step, step));
  return out;
}

// ---- the control of one field ----------------------------------------------------------------------

export interface FieldControlProps {
  field: MakoField;
  values: MakoValues;
  /** Writes one value (applied at once on Decky). */
  onChange: (key: string, value: MakoSettingValue) => void;
  /** Disables the control (a write is running). */
  disabled?: boolean;
}

function labelOf(msg: Msg, field: MakoField): string {
  return msg(field.label_key);
}

/** The label and, when the setting only takes effect at the next start, a note. */
function descriptionOf(msg: Msg, field: MakoField, enabled: boolean): string {
  const parts: string[] = [];
  if (!enabled) parts.push(msg("decky.mako.notAvailableNow"));
  if (field.needs_restart) parts.push(msg("tag.restartTip"));
  return parts.join(" · ");
}

/** One field as a Decky control. */
export function MakoFieldControl({ field, values, onChange, disabled }: FieldControlProps) {
  const msg = useMsg();
  const enabled = ruleHolds(field.enabled, values);
  const locked = Boolean(disabled) || !enabled;
  const value = values[field.id] ?? field.default;
  const label = labelOf(msg, field);
  const description = descriptionOf(msg, field, enabled) || undefined;
  const kind = field.kind;

  switch (kind.type) {
    case "toggle":
      return (
        <PanelSectionRow>
          <ToggleField label={label} description={description} checked={truthy(value)} disabled={locked} onChange={(checked) => onChange(field.id, checked)} />
        </PanelSectionRow>
      );
    case "choice": {
      const current = kind.options.find((option) => String(option.value) === String(value)) ?? kind.options[0];
      return (
        <PanelSectionRow>
          <DropdownItem
            label={label}
            description={description}
            disabled={locked}
            rgOptions={kind.options.map((option) => ({ data: option.value, label: msg(option.label_key) }))}
            selectedOption={current?.value}
            onChange={(option) => onChange(field.id, option.data as MakoSettingValue)}
          />
        </PanelSectionRow>
      );
    }
    case "ratio": {
      const options = [0, ...Array.from({ length: kind.max - kind.min + 1 }, (_, index) => kind.min + index)];
      return (
        <PanelSectionRow>
          <DropdownItem
            label={label}
            description={description}
            disabled={locked}
            rgOptions={options.map((option) => ({ data: option, label: option === 0 ? msg("decky.fg.paused") : formatNumber(field, option) }))}
            selectedOption={numeric(value, kind.min)}
            onChange={(option) => onChange(field.id, option.data as number)}
          />
        </PanelSectionRow>
      );
    }
    case "int":
      return (
        <PanelSectionRow>
          <SliderField
            label={label}
            description={description}
            disabled={locked}
            value={numeric(value, kind.min)}
            min={kind.min}
            max={kind.max}
            step={kind.max - kind.min > 200 ? Math.max(kind.step, 5) : kind.step}
            showValue
            editableValue
            valueSuffix={field.unit === "fps" ? " FPS" : undefined}
            onChange={(next) => onChange(field.id, next)}
          />
        </PanelSectionRow>
      );
    case "float": {
      const choices = floatChoices(kind.min, kind.max, kind.step);
      const nearest = choices.reduce((best, option) => (Math.abs(option - numeric(value, kind.min)) < Math.abs(best - numeric(value, kind.min)) ? option : best), choices[0] ?? kind.min);
      return (
        <PanelSectionRow>
          <DropdownItem
            label={label}
            description={description}
            disabled={locked}
            rgOptions={choices.map((option) => ({ data: option, label: formatNumber(field, option) }))}
            selectedOption={nearest}
            onChange={(option) => onChange(field.id, option.data as number)}
          />
        </PanelSectionRow>
      );
    }
  }
}
