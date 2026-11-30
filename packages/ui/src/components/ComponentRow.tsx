import type { ReactNode } from "react";
import { useT } from "../i18n";
import { Icon } from "./Icon";
import "./ComponentRow.css";
import type { Concept } from "./SlotChip";
import { cx } from "./util";

export interface ComponentRowProps {
  /** Frame generation (purple) or upscaling (blue) icon; neutral when omitted (build tools). */
  concept?: Concept;
  name: string;
  /** Tags after the name: experimental, chosen for your GPU, for a backend. */
  tags?: ReactNode;
  /** One line about what it is for. */
  description?: ReactNode;
  /** "N games use it" text. */
  usedBy?: ReactNode;
  installed?: string;
  latest?: string;
  /** A newer version exists: the latest version is amber with an up arrow. */
  hasUpdate?: boolean;
  /** The status (`StatusPill`). */
  status?: ReactNode;
  /** Buttons: Download, Update, Cancel, Retry. */
  actions?: ReactNode;
  /** Full-width content under the row: build steps (`StepList`) and optional checkboxes. */
  extra?: ReactNode;
  className?: string;
}

/** A row of the components page: icon, name and tags, purpose, installed and latest version, status and actions. */
export function ComponentRow({ concept, name, tags, description, usedBy, installed, latest, hasUpdate = false, status, actions, extra, className }: ComponentRowProps) {
  const t = useT();
  return (
    <div role="group" aria-label={name} className={cx("fgsa-comp", className)}>
      <span className={cx("fgsa-comp__icon", concept && `fgsa-comp__icon--${concept}`)} aria-hidden="true">
        <Icon name={concept ?? "box"} size="lg" />
      </span>
      <div className="fgsa-comp__id">
        <div className="fgsa-comp__name">
          {name}
          {tags}
        </div>
        {description || usedBy ? (
          <div className="fgsa-comp__desc">
            {description}
            {description && usedBy ? " · " : null}
            {usedBy}
          </div>
        ) : null}
      </div>
      <div className="fgsa-comp__ver" data-label={t("updates.col.installed")}>
        {installed ?? ""}
      </div>
      <div className={cx("fgsa-comp__ver", hasUpdate && "is-new")} data-label={t("updates.col.latest")}>
        {hasUpdate ? <Icon name="up" size="sm" /> : null}
        {latest ?? ""}
        {hasUpdate ? <span className="fgsa-sr-only">{`: ${t("status.updateAvailable")}`}</span> : null}
      </div>
      <div className="fgsa-comp__act">
        {status}
        {actions}
      </div>
      {extra ? <div className="fgsa-comp__extra">{extra}</div> : null}
    </div>
  );
}
