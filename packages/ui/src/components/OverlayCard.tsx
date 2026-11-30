import { useEffect, useRef, useState, type CSSProperties, type HTMLAttributes } from "react";
import { useT } from "../i18n";
import { motion } from "../tokens";
import { Icon, type IconName } from "./Icon";
import "./OverlayCard.css";
import type { LiveItem, LiveResult } from "./LiveStatus";
import { cx } from "./util";

export interface OverlayCardProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  /** Game name. */
  game: string;
  /** One row per concept: result, text and the next-step hint. */
  items: ReadonlyArray<LiveItem>;
  /** `warning`: the game has been running 90 s and something did not load (red frame, `role="alert"`). */
  variant?: "normal" | "warning";
  /** How long it stays before fading out. Default 10 s. */
  durationMs?: number;
  /** Called after the fade-out. */
  onDone?: () => void;
  /** Small text at the right of the header (the app name). */
  appName?: string;
}

const ICON: Record<LiveResult, IconName> = { loaded: "check", waiting: "clock", notLoaded: "x" };

/**
 * The game-start card (desktop overlay window, always on the dark palette): game name, one row per concept with
 * icon + concept label + result + next step, and a countdown bar. It has no buttons: the window is click-through
 * and never takes focus.
 */
export function OverlayCard({ game, items, variant = "normal", durationMs = motion.toastHold, onDone, appName, className, ...rest }: OverlayCardProps) {
  const t = useT();
  const [leaving, setLeaving] = useState(false);
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    const hide = setTimeout(() => setLeaving(true), durationMs);
    const end = setTimeout(() => done.current?.(), durationMs + motion.toastOut);
    return () => {
      clearTimeout(hide);
      clearTimeout(end);
    };
  }, [durationMs]);
  return (
    <div
      {...rest}
      role={variant === "warning" ? "alert" : "status"}
      aria-label={t("overlay.label")}
      data-fgsa-theme="dark"
      className={cx("fgsa-root", "fgsa-overlay", variant === "warning" && "is-warning", leaving && "is-leaving", className)}
    >
      <div className="fgsa-overlay__head">
        <span className="fgsa-overlay__logo" aria-hidden="true">
          <Icon name="fg" size="sm" />
        </span>
        <span className="fgsa-overlay__game">{game}</span>
        <span className="fgsa-overlay__app">{appName ?? t("app.name")}</span>
      </div>
      <ul className="fgsa-overlay__list">
        {items.map((item, index) => (
          <li key={`${index}-${item.text}`} className={cx("fgsa-overlay__row", `is-${item.result}`)}>
            <Icon name={ICON[item.result]} className="fgsa-overlay__icon" />
            <span>
              {item.concept ? <b className={cx("fgsa-overlay__concept", `is-${item.concept}`)}>{t(item.concept === "fg" ? "slot.fgFull" : "slot.srFull")}</b> : null} {item.text}
              <span className="fgsa-sr-only">{`: ${t(item.result === "loaded" ? "live.loaded" : item.result === "waiting" ? "live.waiting" : "live.notLoaded")}`}</span>
            </span>
            {item.hint ? <small>{item.hint}</small> : null}
          </li>
        ))}
      </ul>
      <div className="fgsa-overlay__timer" aria-hidden="true">
        <i style={{ animationDuration: `${durationMs}ms` } as CSSProperties} />
      </div>
    </div>
  );
}
