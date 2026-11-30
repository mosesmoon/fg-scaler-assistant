import type { HTMLAttributes } from "react";
import { useT, type TranslationKey } from "../i18n";
import "./Pill.css";
import { cx } from "./util";

export type LauncherId = "steam" | "heroic" | "lutris";
export type WriteMode = "live" | "file" | "mustClose";

export interface LauncherState {
  id: LauncherId;
  running: boolean;
  /** How launch options reach this launcher right now; shown as text so users know before being asked to close it. */
  writeMode?: WriteMode;
}

export interface LauncherStatusPillProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  launchers: ReadonlyArray<LauncherState>;
}

/** Top-bar pill: one dot per launcher (solid = running, hollow = not running) plus its write mode. */
export function LauncherStatusPill({ launchers, className, ...rest }: LauncherStatusPillProps) {
  const t = useT();
  return (
    <span {...rest} role="group" aria-label={t("launcher.pill.label")} className={cx("fgsa-pill", className)}>
      {launchers.map((l, index) => (
        <span key={l.id} className="fgsa-pill__part">
          {index > 0 ? <span className="fgsa-pill__sep" aria-hidden="true" /> : null}
          <span className={cx("fgsa-pill__dot", l.running ? "fgsa-pill__dot--ok" : "fgsa-pill__dot--off")} aria-hidden="true" />
          <span>
            {l.writeMode
              ? t("launcher.pill.entry", { launcher: t(`launcher.${l.id}` as TranslationKey), mode: t(`launcher.mode.${l.writeMode}` as TranslationKey) })
              : t(`launcher.${l.id}` as TranslationKey)}
            <span className="fgsa-sr-only">{`, ${t(l.running ? "launcher.state.running" : "launcher.state.notRunning")}`}</span>
          </span>
        </span>
      ))}
    </span>
  );
}
