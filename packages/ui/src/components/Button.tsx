import { forwardRef, type ButtonHTMLAttributes, type MouseEvent, type ReactNode } from "react";
import "./Button.css";
import { Icon, type IconName } from "./Icon";
import { Spinner } from "./Spinner";
import { Tooltip } from "./Tooltip";
import { cx } from "./util";

/**
 * install = teal (install, repair), switch = blue (switch, take over), update = amber, remove/danger = red,
 * primary = the gradient (at most one per screen), running = the disabled "Running" state of a game.
 */
export type ButtonVariant =
  | "neutral"
  | "primary"
  | "install"
  | "switch"
  | "update"
  | "remove"
  | "danger"
  | "ghost"
  | "running";

export interface ButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "disabled"> {
  variant?: ButtonVariant;
  size?: "md" | "sm";
  icon?: IconName;
  /** Busy: shows a spinner, sets `aria-busy` and ignores clicks, but keeps focus. */
  loading?: boolean;
  disabled?: boolean;
  /**
   * Why the button is disabled. With a reason the button stays focusable (`aria-disabled`), shows the reason
   * in a tooltip that is linked as the accessible description.
   */
  disabledReason?: string;
  children?: ReactNode;
}

const VARIANT_CLASS: Record<ButtonVariant, string> = {
  neutral: "neutral",
  primary: "primary",
  install: "install",
  switch: "switch",
  update: "update",
  remove: "danger",
  danger: "danger",
  ghost: "ghost",
  running: "running",
};

/** Crystal button. */
export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  {
    variant = "neutral",
    size = "md",
    icon,
    loading = false,
    disabled = false,
    disabledReason,
    className,
    children,
    onClick,
    type = "button",
    "aria-describedby": describedBy,
    ...rest
  },
  ref,
) {
  const hasReason = disabled && Boolean(disabledReason);
  // A disabled button with a reason stays in the tab order so the reason can be reached.
  const softDisabled = hasReason || loading;
  const hardDisabled = disabled && !hasReason;

  function handleClick(event: MouseEvent<HTMLButtonElement>) {
    if (softDisabled || disabled) {
      event.preventDefault();
      return;
    }
    onClick?.(event);
  }

  const button = (
    <button
      {...rest}
      ref={ref}
      type={type}
      className={cx(
        "fgsa-btn",
        `fgsa-btn--${VARIANT_CLASS[variant]}`,
        size === "sm" && "fgsa-btn--sm",
        (disabled || loading) && "is-disabled",
        loading && "is-loading",
        className,
      )}
      disabled={hardDisabled}
      aria-disabled={softDisabled || undefined}
      aria-busy={loading || undefined}
      aria-describedby={describedBy}
      onClick={handleClick}
    >
      {loading ? <Spinner size="sm" decorative /> : icon ? <Icon name={icon} size={size === "sm" ? "sm" : "md"} /> : null}
      {children !== undefined && children !== null && children !== false ? (
        <span className="fgsa-btn__label">{children}</span>
      ) : null}
    </button>
  );
  return hasReason ? <Tooltip content={disabledReason}>{button}</Tooltip> : button;
});
