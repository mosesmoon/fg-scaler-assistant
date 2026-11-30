import type { HTMLAttributes } from "react";
import { useT, type TranslationKey } from "../i18n";
import "./LauncherBadge.css";
import { cx } from "./util";

/** Same strings as the generated `BadgeKind`. */
export type LauncherKind =
  | "steam"
  | "shortcut"
  | "heroic_epic"
  | "heroic_gog"
  | "heroic_amazon"
  | "heroic_sideload"
  | "lutris";

const MONOGRAM: Record<LauncherKind, string> = {
  steam: "S",
  shortcut: "S",
  heroic_epic: "H",
  heroic_gog: "H",
  heroic_amazon: "H",
  heroic_sideload: "H",
  lutris: "L",
};

export interface LauncherBadgeProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  kind: LauncherKind;
  /** Launch settings are written to this entry: brighter frame and "· writes here". */
  writeTarget?: boolean;
}

/**
 * Launcher badge: a monogram box (S / H / L) and the source text. Never a logo (UIUX section 6).
 */
export function LauncherBadge({ kind, writeTarget = false, className, ...rest }: LauncherBadgeProps) {
  const t = useT();
  const source = t(`launcher.badge.${kind}` as TranslationKey);
  const text = writeTarget ? `${source} · ${t("launcher.writesHere")}` : source;
  return (
    <span
      {...rest}
      className={cx("fgsa-lb", writeTarget && "fgsa-lb--write", className)}
      data-launcher={kind}
      aria-label={text}
    >
      <b className="fgsa-lb__mono" aria-hidden="true">
        {MONOGRAM[kind]}
      </b>
      <span className="fgsa-lb__text" aria-hidden="true">
        {text}
      </span>
    </span>
  );
}

export interface MergedLaunchersProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  /** Entries of one game that exist in several launchers, e.g. a Heroic game added to Steam. */
  entries: ReadonlyArray<LauncherBadgeProps>;
}

/** Two or more badges joined with a plus sign; the one that is written to has the brighter frame. */
export function MergedLaunchers({ entries, className, ...rest }: MergedLaunchersProps) {
  const t = useT();
  return (
    <span {...rest} role="group" aria-label={t("launcher.merged")} className={cx("fgsa-lb-merge", className)}>
      {entries.map((entry, index) => (
        <span key={`${entry.kind}-${index}`} className="fgsa-lb-merge__item">
          {index > 0 ? (
            <span className="fgsa-lb-merge__plus" aria-hidden="true">
              +
            </span>
          ) : null}
          <LauncherBadge {...entry} />
        </span>
      ))}
    </span>
  );
}
