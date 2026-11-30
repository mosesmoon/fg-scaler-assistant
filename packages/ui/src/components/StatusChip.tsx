import type { HTMLAttributes, ReactNode } from "react";
import "./StatusChip.css";
import { Icon, type IconName } from "./Icon";
import { cx } from "./util";

export type ChipTone = "ok" | "warn" | "danger" | "info" | "idle" | "fg" | "sr";

export interface StatusChipProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  tone: ChipTone;
  icon?: IconName;
  /** A pulsing dot in front of the text: the item is live (running). */
  live?: boolean;
  /** `idle` chips have a dashed border; `dashed` forces it for other tones (e.g. "not set up"). */
  dashed?: boolean;
  children: ReactNode;
}

/** Small label with a tone; always carries text, and an icon where the meaning must not rely on colour. */
export function StatusChip({ tone, icon, live = false, dashed, className, children, ...rest }: StatusChipProps) {
  return (
    <span
      {...rest}
      className={cx("fgsa-chip", `fgsa-chip--${tone}`, (dashed ?? tone === "idle") && "fgsa-chip--dashed", className)}
    >
      {live ? <span className="fgsa-chip__live" aria-hidden="true" /> : null}
      {icon ? <Icon name={icon} size="sm" /> : null}
      <span className="fgsa-chip__text">{children}</span>
    </span>
  );
}
