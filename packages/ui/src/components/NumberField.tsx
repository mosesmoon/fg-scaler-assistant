import { useState, type InputHTMLAttributes } from "react";
import "./NumberField.css";
import { cx, useId } from "./util";

export interface NumberFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange" | "type" | "min" | "max" | "step" | "size"> {
  value: number;
  onChange: (value: number) => void;
  /** Accessible name. */
  label: string;
  min?: number;
  max?: number;
  step?: number;
  /** Unit shown after the number ("FPS", "s", "%"). */
  unit?: string;
  /** Text shown when the value is 0 and 0 means "off". */
  offLabel?: string;
  /** Error text; also sets `aria-invalid`. Out-of-range values are flagged automatically. */
  error?: string;
}

/** Numeric input with a unit, an optional "Off" meaning for 0 and an invalid state. */
export function NumberField({ value, onChange, label, min, max, step = 1, unit, offLabel, error, className, ...rest }: NumberFieldProps) {
  const id = useId();
  const [text, setText] = useState(String(value));
  // A new value from the parent replaces the text, decided while rendering (not in an effect): an
  // effect runs after the commit, possibly late, and a late one would overwrite what the user typed
  // in the meantime with the value the field was mounted with. A value that equals what is typed
  // (the parent echoing `onChange`) leaves the text as it is.
  const [shown, setShown] = useState(value);
  if (shown !== value) {
    setShown(value);
    if (text.trim() === "" || Number(text) !== value) setText(String(value));
  }
  const parsed = Number(text);
  const outOfRange = text.trim() !== "" && Number.isFinite(parsed) && ((min !== undefined && parsed < min) || (max !== undefined && parsed > max));
  const invalid = Boolean(error) || outOfRange || text.trim() === "" || !Number.isFinite(parsed);
  return (
    <span className={cx("fgsa-number", invalid && "is-invalid", className)}>
      <input
        {...rest}
        id={id}
        type="number"
        inputMode="decimal"
        className="fgsa-number__input"
        value={text}
        min={min}
        max={max}
        step={step}
        aria-label={label}
        aria-invalid={invalid || undefined}
        aria-errormessage={error ? `${id}-error` : undefined}
        onChange={(event) => {
          setText(event.target.value);
          const next = Number(event.target.value);
          if (event.target.value.trim() !== "" && Number.isFinite(next)) onChange(next);
        }}
        onBlur={() => setText(String(value))}
      />
      {unit ? <span className="fgsa-number__unit">{unit}</span> : null}
      {offLabel && value === 0 ? <span className="fgsa-number__off">{offLabel}</span> : null}
      {error ? (
        <span id={`${id}-error`} className="fgsa-number__error" role="alert">
          {error}
        </span>
      ) : null}
    </span>
  );
}
