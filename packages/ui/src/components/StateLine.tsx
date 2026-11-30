import type { ReactNode } from "react";
import { StatusPill, type StatusPillProps } from "./StatusPill";
import "./StateLine.css";
import { cx } from "./util";

export interface StateLineProps extends StatusPillProps {
  /** One line saying why ("dxgi.dll was replaced by the game's own file"). */
  reason?: ReactNode;
  /** Extra content after the reason (a link). */
  children?: ReactNode;
}

/** The status line of a card: the status pill and the reason next to it. */
export function StateLine({ reason, children, className, ...pill }: StateLineProps) {
  return (
    <div className={cx("fgsa-state-line", className)}>
      <StatusPill {...pill} />
      {reason ? <span className="fgsa-state-line__why">{reason}</span> : null}
      {children}
    </div>
  );
}
