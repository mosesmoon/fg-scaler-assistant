import { useEffect, useRef, type InputHTMLAttributes, type ReactNode } from "react";
import "./Checkbox.css";
import { cx, useId } from "./util";

interface ChoiceBase extends Omit<InputHTMLAttributes<HTMLInputElement>, "onChange" | "type" | "checked" | "defaultChecked" | "size"> {
  label: ReactNode;
  description?: ReactNode;
  checked: boolean;
  onChange: (checked: boolean) => void;
}

export interface CheckboxProps extends ChoiceBase {
  /** Neither on nor off (a parent of partly selected children). */
  indeterminate?: boolean;
}

/** Checkbox with a label and an optional description; the real input is the focus target. */
export function Checkbox({ label, description, checked, onChange, indeterminate = false, className, id, ...rest }: CheckboxProps) {
  const generated = useId();
  const inputId = id ?? generated;
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = indeterminate;
  }, [indeterminate]);
  return (
    <label className={cx("fgsa-choice", rest.disabled && "is-disabled", className)} htmlFor={inputId}>
      <input
        {...rest}
        ref={ref}
        id={inputId}
        type="checkbox"
        className="fgsa-choice__input fgsa-choice__input--check"
        checked={checked}
        aria-describedby={description ? `${inputId}-desc` : undefined}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span className="fgsa-choice__text">
        <span className="fgsa-choice__label">{label}</span>
        {description ? (
          <span id={`${inputId}-desc`} className="fgsa-choice__desc">
            {description}
          </span>
        ) : null}
      </span>
    </label>
  );
}

export interface RadioProps extends ChoiceBase {
  name: string;
  value: string;
}

/** Radio button with a label and an optional description. Group radios with the same `name`. */
export function Radio({ label, description, checked, onChange, className, id, ...rest }: RadioProps) {
  const generated = useId();
  const inputId = id ?? generated;
  return (
    <label className={cx("fgsa-choice", rest.disabled && "is-disabled", className)} htmlFor={inputId}>
      <input
        {...rest}
        id={inputId}
        type="radio"
        className="fgsa-choice__input fgsa-choice__input--radio"
        checked={checked}
        aria-describedby={description ? `${inputId}-desc` : undefined}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span className="fgsa-choice__text">
        <span className="fgsa-choice__label">{label}</span>
        {description ? (
          <span id={`${inputId}-desc`} className="fgsa-choice__desc">
            {description}
          </span>
        ) : null}
      </span>
    </label>
  );
}
