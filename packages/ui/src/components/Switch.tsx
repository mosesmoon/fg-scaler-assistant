import { forwardRef, type ButtonHTMLAttributes } from "react";
import "./Switch.css";
import { cx, useControllable } from "./util";

export interface SwitchProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onChange" | "role" | "aria-checked" | "aria-label" | "aria-labelledby"> {
  checked?: boolean;
  defaultChecked?: boolean;
  onChange?: (checked: boolean) => void;
  /** Accessible name. Give this or `labelledBy`. */
  label?: string;
  labelledBy?: string;
}

/** On/off switch (`role="switch"`). Space and Enter toggle it. */
export const Switch = forwardRef<HTMLButtonElement, SwitchProps>(function Switch(
  { checked, defaultChecked = false, onChange, label, labelledBy, disabled, className, onClick, type = "button", ...rest },
  ref,
) {
  const [on, setOn] = useControllable(checked, defaultChecked, onChange);
  return (
    <button
      {...rest}
      ref={ref}
      type={type}
      role="switch"
      aria-checked={on}
      aria-label={labelledBy ? undefined : label}
      aria-labelledby={labelledBy}
      disabled={disabled}
      className={cx("fgsa-switch", on && "is-on", className)}
      onClick={(event) => {
        onClick?.(event);
        if (!event.defaultPrevented) setOn(!on);
      }}
    >
      <span className="fgsa-switch__thumb" aria-hidden="true" />
    </button>
  );
});
