import type { ReactNode } from "react";
import { Tag } from "./Tag";
import "./Field.css";
import { cx, useId } from "./util";

export interface FieldIds {
  labelId: string;
  descriptionId: string;
}

export interface FieldProps {
  label: string;
  /** One line of help under the label. */
  help?: ReactNode;
  /** Shows the "needs restart" tag. */
  restart?: boolean;
  /** Shows the "modified" (unsaved) marker. */
  modified?: boolean;
  /** `inline`: the control sits to the right of the label (switches). `stacked`: below it (sliders, lists). */
  layout?: "inline" | "stacked";
  /** The control, or a function receiving the ids to wire `aria-labelledby` / `aria-describedby`. */
  children: ReactNode | ((ids: FieldIds) => ReactNode);
  /** The value text at the right of the label row (stacked layout). */
  value?: ReactNode;
  className?: string;
}

/** A settings row: label, one-line help, tags and the control. The label and help are linked to the control. */
export function Field({ label, help, restart, modified, layout = "inline", children, value, className }: FieldProps) {
  const base = useId();
  const ids: FieldIds = { labelId: `${base}-label`, descriptionId: `${base}-desc` };
  return (
    <div role="group" aria-labelledby={ids.labelId} aria-describedby={help ? ids.descriptionId : undefined} className={cx("fgsa-field", `fgsa-field--${layout}`, className)}>
      <div className="fgsa-field__head">
        <span id={ids.labelId} className="fgsa-field__label">
          {label}
        </span>
        {restart ? <Tag kind="restart" /> : null}
        {modified ? <Tag kind="modified" /> : null}
        {value !== undefined ? <span className="fgsa-field__value">{value}</span> : null}
        {layout === "inline" ? <span className="fgsa-field__control">{typeof children === "function" ? children(ids) : children}</span> : null}
      </div>
      {help ? (
        <p id={ids.descriptionId} className="fgsa-field__help">
          {help}
        </p>
      ) : null}
      {layout === "stacked" ? <div className="fgsa-field__control fgsa-field__control--stacked">{typeof children === "function" ? children(ids) : children}</div> : null}
    </div>
  );
}
