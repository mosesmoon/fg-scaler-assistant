import type { HTMLAttributes, ReactNode } from "react";
import "./Pill.css";
import { Icon, type IconName } from "./Icon";
import { cx } from "./util";

export interface PillProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  icon?: IconName;
  /** Solid green dot = on/running, amber dot = attention, hollow dot = off. */
  dot?: "ok" | "warn" | "off";
  children: ReactNode;
}

/** Status pill of the top bar (GPU, version list, ...): an optional icon or dot and a label. */
export function Pill({ icon, dot, className, children, ...rest }: PillProps) {
  return (
    <span {...rest} className={cx("fgsa-pill", className)}>
      {dot ? <span className={cx("fgsa-pill__dot", `fgsa-pill__dot--${dot}`)} aria-hidden="true" /> : null}
      {icon ? <Icon name={icon} size="sm" /> : null}
      <span>{children}</span>
    </span>
  );
}
