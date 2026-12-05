import { useState, type ReactNode } from "react";
import { CollapsibleSection, Field, NumberField, Panel, Segmented, Select, Slider, Switch, type SegmentedOption } from "@fgsa/ui";
import { useMessages, type MessageFunction } from "../messages";
import { evaluateRule, type MakoValue, type MakoValues } from "./rules";
import { editedValues, type MakoField, type MakoSection } from "./staging";

/** Sections that start folded away (the mockup shows them as one line). */
const FOLDED = new Set(["scaling", "compat", "overlay"]);
/** Which column of the three a section sits in; unknown sections go to the middle one. */
const COLUMN: Record<string, 0 | 1 | 2> = { fg: 0, adaptive: 1, pacing: 1, scaling: 2, compat: 2, overlay: 2 };

export interface SettingsFormProps {
  sections: ReadonlyArray<MakoSection>;
  /** The saved values as the controls show them. */
  base: MakoValues;
  /** The staged edits that count (see `effectiveEdits`). */
  changes: MakoValues;
  /** All staged edits, including those of hidden fields (they are shown again when the field is). */
  edits: MakoValues;
  onEdit: (key: string, value: MakoValue) => void;
  /** Error text by field id (from a rejected Apply). */
  errors: Readonly<Record<string, string>>;
  /** Content for the top of the third column (the shaders). */
  shaders?: ReactNode;
}

/** The sections of the schema in three columns, each field as its kind says. */
export function SettingsForm({ sections, base, changes, edits, onEdit, errors, shaders }: SettingsFormProps) {
  const msg = useMessages();
  const values = editedValues(base, edits);
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const columns: ReactNode[][] = [[], [], []];

  for (const section of sections) {
    if (!evaluateRule(section.visible, values)) continue;
    const fields = section.fields.filter((field) => evaluateRule(field.visible, values));
    if (fields.length === 0) continue;
    const title = msg(section.label_key);
    const body = fields.map((field) => (
      <SettingField key={field.id} field={field} values={values} modified={field.id in changes} error={errors[field.id]} onEdit={onEdit} />
    ));
    const target = COLUMN[section.id] ?? 1;
    if (FOLDED.has(section.id)) {
      const hasError = fields.some((field) => errors[field.id] !== undefined);
      const modified = fields.filter((field) => field.id in changes).length;
      columns[target]?.push(
        <CollapsibleSection
          key={section.id}
          title={title}
          summary={modified > 0 ? msg("mako.form.modifiedCount", { count: modified }) : foldedSummary(section, values, msg)}
          open={hasError || (open[section.id] ?? false)}
          onToggle={(next) => setOpen((current) => ({ ...current, [section.id]: next }))}
          className="mako-fold"
        >
          {body}
        </CollapsibleSection>,
      );
    } else {
      columns[target]?.push(
        <Panel key={section.id} title={title} data-section={section.id}>
          {body}
        </Panel>,
      );
    }
  }

  return (
    <div className="mako-columns">
      <div className="mako-column">{columns[0]}</div>
      <div className="mako-column">{columns[1]}</div>
      <div className="mako-column">
        {shaders}
        {columns[2]}
      </div>
    </div>
  );
}

/** The one line a folded section shows: what it is set to. */
function foldedSummary(section: MakoSection, values: MakoValues, msg: MessageFunction): string | undefined {
  if (section.id === "scaling") {
    if (values["scaling_enabled"] !== true) return msg("setting.value.off");
    const field = section.fields.find((candidate) => candidate.id === "scaling_method");
    const option = field?.kind.type === "choice" ? field.kind.options.find((candidate) => candidate.value === values["scaling_method"]) : undefined;
    return option ? msg(option.label_key) : msg("setting.value.on");
  }
  return undefined;
}

interface SettingFieldProps {
  field: MakoField;
  values: MakoValues;
  modified: boolean;
  error: string | undefined;
  onEdit: (key: string, value: MakoValue) => void;
}

function formatUnit(msg: MessageFunction, unit: MakoField["unit"], value: number): string {
  switch (unit) {
    case "percent":
      return `${Math.round(value * 100)}%`;
    case "x":
      return `${Number(value.toFixed(2))}x`;
    case "seconds":
      return `${Number(value.toFixed(1))} ${msg("setting.unit.seconds")}`;
    case "fps":
      return `${value} ${msg("setting.unit.fps")}`;
    default:
      return String(value);
  }
}

/** One setting: label, description, tags and the control of its kind. */
function SettingField({ field, values, modified, error, onEdit }: SettingFieldProps) {
  const msg = useMessages();
  const label = msg(field.label_key);
  const enabled = evaluateRule(field.enabled, values);
  const value = values[field.id] ?? field.default;
  const set = (next: MakoValue) => onEdit(field.id, next);
  const help = (
    <>
      {msg(field.desc_key)}
      {enabled ? null : <span className="mako-locked"> {msg("mako.form.locked")}</span>}
    </>
  );
  const errorLine = error ? (
    <p role="alert" className="mako-field-error">
      {error}
    </p>
  ) : null;
  const common = { label: label, help, restart: field.needs_restart, modified, className: "mako-field" } as const;
  const kind = field.kind;

  switch (kind.type) {
    case "toggle":
      return (
        <Field {...common}>
          <Switch label={label} checked={value === true} disabled={!enabled} onChange={set} />
          {errorLine}
        </Field>
      );
    case "choice": {
      const options: SegmentedOption[] = kind.options.map((option) => ({
        value: String(option.value),
        label: msg(option.label_key),
        disabled: !enabled,
      }));
      const chosen = kind.options.find((option) => String(option.value) === String(value));
      const pick = (text: string) => {
        const option = kind.options.find((candidate) => String(candidate.value) === text);
        if (option) set(option.value);
      };
      const short = options.length <= 3 || (options.length <= 5 && options.reduce((sum, option) => sum + option.label.length, 0) <= 30);
      return (
        <Field {...common} layout="stacked">
          {short ? (
            <Segmented label={label} options={options} value={chosen ? String(chosen.value) : undefined} disabled={!enabled} onChange={pick} full />
          ) : (
            <Select label={label} options={options} value={chosen ? String(chosen.value) : undefined} disabled={!enabled} onChange={pick} />
          )}
          {errorLine}
        </Field>
      );
    }
    case "ratio": {
      const number = typeof value === "number" ? value : Number(value);
      const steps = [0, ...Array.from({ length: kind.max - kind.min + 1 }, (_, index) => kind.min + index)];
      return (
        <Field {...common} layout="stacked" value={number === 0 ? msg("setting.ratio.paused") : formatUnit(msg, "x", number)}>
          <Segmented
            label={label}
            full
            options={steps.map((step) => ({ value: String(step), label: msg("mako.form.times", { n: step }), disabled: !enabled }))}
            value={String(number)}
            disabled={!enabled}
            onChange={(text) => set(Number(text))}
          />
          {errorLine}
        </Field>
      );
    }
    case "int": {
      const number = typeof value === "number" ? value : Number(value);
      return (
        <Field {...common}>
          <NumberField
            label={label}
            value={number}
            min={kind.off_at_zero ? 0 : kind.min}
            max={kind.max}
            step={kind.step}
            unit={field.unit === "fps" ? msg("setting.unit.fps") : undefined}
            offLabel={kind.off_at_zero ? msg("setting.value.off") : undefined}
            disabled={!enabled}
            error={error}
            onChange={set}
          />
        </Field>
      );
    }
    case "float": {
      const number = typeof value === "number" ? value : Number(value);
      return (
        <Field {...common} layout="stacked">
          <Slider
            label={label}
            min={kind.min}
            max={kind.max}
            step={kind.step}
            value={number}
            disabled={!enabled}
            format={(next) => formatUnit(msg, field.unit, next)}
            onChange={(next) => set(Number(next.toFixed(6)))}
          />
          {errorLine}
        </Field>
      );
    }
  }
}
