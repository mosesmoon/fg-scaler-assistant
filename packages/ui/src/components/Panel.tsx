import type { HTMLAttributes, ReactNode } from "react";
import { useT } from "../i18n";
import { Icon, type IconName } from "./Icon";
import "./Panel.css";
import { cx, useId } from "./util";
import type { Concept } from "./SlotChip";

export interface PanelProps extends Omit<HTMLAttributes<HTMLElement>, "title"> {
  title?: ReactNode;
  icon?: IconName;
  /** Disables everything inside (native `fieldset`) and shows this text as the reason. `true` disables without text. */
  disabled?: boolean | string;
  children?: ReactNode;
}

/** Glass panel with an optional title (a section named by it). */
export function Panel({ title, icon, disabled = false, className, children, ...rest }: PanelProps) {
  const titleId = useId();
  return (
    <section {...rest} aria-labelledby={title ? titleId : undefined} className={cx("fgsa-panel", disabled && "is-disabled", className)}>
      {title ? (
        <h4 id={titleId} className="fgsa-panel__title">
          {icon ? <Icon name={icon} /> : <span className="fgsa-panel__bullet" aria-hidden="true" />}
          {title}
        </h4>
      ) : null}
      {typeof disabled === "string" ? <p className="fgsa-panel__reason">{disabled}</p> : null}
      <fieldset className="fgsa-panel__body" disabled={Boolean(disabled)}>
        {children}
      </fieldset>
    </section>
  );
}

export interface ConceptPanelProps extends Omit<PanelProps, "title" | "icon"> {
  concept: Concept;
  /** Override of the title; defaults to "Frame generation" / "Upscaling". */
  title?: string;
  /** One line under the title; defaults to the concept's tagline. */
  description?: ReactNode;
}

/** The frame-generation (purple) or upscaling (blue) column of an expanded card: coloured icon, title, tagline. */
export function ConceptPanel({ concept, title, description, disabled = false, className, children, ...rest }: ConceptPanelProps) {
  const t = useT();
  const titleId = useId();
  return (
    <section
      {...rest}
      aria-labelledby={titleId}
      className={cx("fgsa-panel", "fgsa-panel--concept", `fgsa-panel--${concept}`, disabled && "is-disabled", className)}
    >
      <div className="fgsa-concept-head">
        <span className={cx("fgsa-concept-icon", `fgsa-concept-icon--${concept}`)} aria-hidden="true">
          <Icon name={concept} size="lg" />
        </span>
        <div>
          <h4 id={titleId} className="fgsa-concept-head__title">
            {title ?? t(concept === "fg" ? "slot.fgFull" : "slot.srFull")}
          </h4>
          <p className="fgsa-concept-head__text">{description ?? t(concept === "fg" ? "concept.fg.tagline" : "concept.sr.tagline")}</p>
        </div>
      </div>
      {typeof disabled === "string" ? <p className="fgsa-panel__reason">{disabled}</p> : null}
      <fieldset className="fgsa-panel__body" disabled={Boolean(disabled)}>
        {children}
      </fieldset>
    </section>
  );
}
