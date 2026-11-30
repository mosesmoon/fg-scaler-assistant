import { cloneElement, isValidElement, useState, type ReactElement, type ReactNode } from "react";
import "./Tooltip.css";
import { cx, useId } from "./util";

export interface TooltipProps {
  content: ReactNode;
  /** The element that triggers it (a focusable one, so keyboard users get it too). */
  children: ReactElement<{ "aria-describedby"?: string }>;
  placement?: "top" | "bottom";
  className?: string;
  /** Show nothing (and add no wrapper behaviour) when false. */
  disabled?: boolean;
}

/**
 * Hover/focus description. The tooltip text is linked to the child with `aria-describedby`, so it is read
 * by screen readers; Escape hides it. Content that must not be missed belongs on screen, not here.
 */
export function Tooltip({ content, children, placement = "top", className, disabled = false }: TooltipProps) {
  const id = useId();
  const [open, setOpen] = useState(false);
  if (disabled || content === null || content === undefined || content === "") return children;
  const child = isValidElement(children)
    ? cloneElement(children, {
        "aria-describedby": [children.props["aria-describedby"], id].filter(Boolean).join(" "),
      })
    : children;
  return (
    <span
      className={cx("fgsa-tooltip-host", className)}
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => setOpen(false)}
      onFocus={() => setOpen(true)}
      onBlur={() => setOpen(false)}
      onKeyDown={(event) => {
        if (event.key === "Escape" && open) {
          setOpen(false);
        }
      }}
    >
      {child}
      <span
        id={id}
        role="tooltip"
        className={cx("fgsa-tooltip", `fgsa-tooltip--${placement}`, open && "is-open")}
        hidden={!open}
      >
        {content}
      </span>
    </span>
  );
}
