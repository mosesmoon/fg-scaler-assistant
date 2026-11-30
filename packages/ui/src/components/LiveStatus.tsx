import type { HTMLAttributes } from "react";
import { useT } from "../i18n";
import { Icon, type IconName } from "./Icon";
import "./LiveStatus.css";
import { cx } from "./util";
import type { Concept } from "./SlotChip";

export type LiveResult = "loaded" | "waiting" | "notLoaded";

export interface LiveItem {
  concept?: Concept;
  result: LiveResult;
  /** "OptiScaler loaded (winmm.dll)", "MAKO running: adaptive, target 120 (up to x3)". */
  text: string;
  /** Next step for an item that is not loaded yet ("select DLSS in the game"). */
  hint?: string;
}

export interface LiveStatusProps extends Omit<HTMLAttributes<HTMLDivElement>, "children"> {
  items: ReadonlyArray<LiveItem>;
  /** `row` for desktop cards, `stack` for the Decky panel. */
  layout?: "row" | "stack";
}

const ICON: Record<LiveResult, IconName> = { loaded: "check", waiting: "clock", notLoaded: "x" };
const RESULT_KEY = { loaded: "live.loaded", waiting: "live.waiting", notLoaded: "live.notLoaded" } as const;

/**
 * What the running game has actually loaded (`role="status"`): a check, a clock or a cross per item, each with
 * the result spelled out for screen readers; items that are not loaded carry the next step.
 */
export function LiveStatus({ items, layout = "row", className, ...rest }: LiveStatusProps) {
  const t = useT();
  return (
    <div {...rest} role="status" aria-label={t("live.list")} className={cx("fgsa-live", `fgsa-live--${layout}`, className)}>
      <span className="fgsa-live__head">
        <span className="fgsa-live__pulse" aria-hidden="true" />
        {t("live.heading")}
      </span>
      {items.map((item, index) => (
        <span key={`${index}-${item.text}`} className={cx("fgsa-live__item", item.result !== "loaded" && "is-pending", item.result === "notLoaded" && "is-bad")}>
          <Icon name={ICON[item.result]} size="sm" />
          <span>
            {item.text}
            <span className="fgsa-sr-only">{`: ${t(RESULT_KEY[item.result])}`}</span>
            {item.hint ? <span className="fgsa-live__hint"> {item.hint}</span> : null}
          </span>
        </span>
      ))}
    </div>
  );
}
