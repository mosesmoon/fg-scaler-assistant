import { useRef, type KeyboardEvent } from "react";
import "./Segmented.css";
import { Icon, type IconName } from "./Icon";
import { cx, handleRovingKeys, useControllable } from "./util";

export interface SegmentedOption<T extends string = string> {
  value: T;
  label: string;
  icon?: IconName;
  disabled?: boolean;
  /** Why it is disabled; shown as the title and read as the description. */
  reason?: string;
}

export interface SegmentedProps<T extends string = string> {
  options: ReadonlyArray<SegmentedOption<T>>;
  value?: T;
  defaultValue?: T;
  onChange?: (value: T) => void;
  /** `gradient` for values (selected = gradient), `crystal` for views (selected = raised glass). */
  variant?: "gradient" | "crystal";
  /** Accessible name of the group. */
  label: string;
  /** Stretch to the full width and share it equally. */
  full?: boolean;
  disabled?: boolean;
  className?: string;
}

/**
 * Single-choice segmented control (`role="radiogroup"`). Arrow keys move the selection (Home/End jump),
 * wrapping around and skipping disabled segments; only the selected one is in the tab order.
 */
export function Segmented<T extends string = string>({
  options,
  value,
  defaultValue,
  onChange,
  variant = "gradient",
  label,
  full = false,
  disabled = false,
  className,
}: SegmentedProps<T>) {
  const [current, setCurrent] = useControllable<T | undefined>(value, defaultValue, onChange as ((v: T | undefined) => void) | undefined);
  const ref = useRef<HTMLDivElement>(null);
  const firstEnabled = options.find((o) => !o.disabled)?.value;
  const tabStop = options.some((o) => o.value === current && !o.disabled) ? current : firstEnabled;

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (disabled) return;
    handleRovingKeys(event, ref.current, "horizontal", (index) => {
      const option = options[index];
      if (option && !option.disabled) setCurrent(option.value);
    });
  }

  return (
    <div
      ref={ref}
      role="radiogroup"
      aria-label={label}
      aria-disabled={disabled || undefined}
      className={cx("fgsa-seg", `fgsa-seg--${variant}`, full && "fgsa-seg--full", className)}
      onKeyDown={onKeyDown}
    >
      {options.map((option) => {
        const selected = option.value === current;
        const off = disabled || option.disabled === true;
        return (
          <button
            key={option.value}
            type="button"
            role="radio"
            aria-checked={selected}
            aria-disabled={off || undefined}
            title={option.disabled ? option.reason : undefined}
            tabIndex={option.value === tabStop && !off ? 0 : -1}
            data-fgsa-item=""
            data-fgsa-disabled={off ? "true" : undefined}
            className={cx("fgsa-seg__item", selected && "is-selected", off && "is-disabled")}
            onClick={() => {
              if (!off) setCurrent(option.value);
            }}
          >
            {option.icon ? <Icon name={option.icon} size="sm" /> : null}
            <span>{option.label}</span>
            {option.disabled && option.reason ? <span className="fgsa-sr-only">{option.reason}</span> : null}
          </button>
        );
      })}
    </div>
  );
}
