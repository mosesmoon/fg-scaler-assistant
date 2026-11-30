import type { HTMLAttributes, ReactNode } from "react";
import { Icon, type IconName } from "./Icon";
import "./EmptyState.css";
import { cx } from "./util";

export interface EmptyStateProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  icon: IconName;
  title: string;
  body?: ReactNode;
  /** Buttons (e.g. Rescan, Add game folder…). */
  actions?: ReactNode;
}

/** Centered icon, title, text and actions for lists with nothing to show. */
export function EmptyState({ icon, title, body, actions, className, ...rest }: EmptyStateProps) {
  return (
    <div {...rest} className={cx("fgsa-empty", className)}>
      <span className="fgsa-empty__icon" aria-hidden="true">
        <Icon name={icon} size="xl" />
      </span>
      <h3 className="fgsa-empty__title">{title}</h3>
      {body ? <p className="fgsa-empty__body">{body}</p> : null}
      {actions ? <div className="fgsa-empty__actions">{actions}</div> : null}
    </div>
  );
}
