import type { CSSProperties } from "react";
import "./Slider.css";
import { cx, useId } from "./util";

export interface SliderProps {
  min: number;
  max: number;
  step?: number;
  value: number;
  onChange: (value: number) => void;
  /** Accessible name. */
  label: string;
  /** Formats the read-out and `aria-valuetext`, e.g. `(v) => v + "x"`. */
  format?: (value: number) => string;
  /** Show the value read-out next to the slider (default true). */
  showValue?: boolean;
  disabled?: boolean;
  className?: string;
}

/**
 * Slider with a value read-out. A native `input[type=range]`, so Left/Right/Up/Down/Home/End/PageUp/PageDown
 * work and the focus ring follows the thumb; the filled part uses the slider gradient.
 */
export function Slider({ min, max, step = 1, value, onChange, label, format, showValue = true, disabled = false, className }: SliderProps) {
  const id = useId();
  const text = format ? format(value) : String(value);
  const span = max - min;
  const fill = span > 0 ? Math.min(100, Math.max(0, ((value - min) / span) * 100)) : 0;
  return (
    <div className={cx("fgsa-slider", disabled && "is-disabled", className)}>
      <input
        id={id}
        type="range"
        className="fgsa-slider__input"
        min={min}
        max={max}
        step={step}
        value={value}
        disabled={disabled}
        aria-label={label}
        aria-valuetext={text}
        style={{ "--fgsa-fill": `${fill}%` } as CSSProperties}
        onChange={(event) => onChange(Number(event.target.value))}
      />
      {showValue ? (
        <output htmlFor={id} className="fgsa-slider__value">
          {text}
        </output>
      ) : null}
    </div>
  );
}
