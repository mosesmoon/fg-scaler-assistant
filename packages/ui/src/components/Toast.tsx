import { useEffect, useRef, type HTMLAttributes, type ReactNode } from "react";
import { useT } from "../i18n";
import { Icon, type IconName } from "./Icon";
import { IconButton } from "./IconButton";
import "./Toast.css";
import { cx } from "./util";

export type ToastTone = "info" | "ok" | "warn" | "danger";

export interface ToastProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  tone?: ToastTone;
  icon?: IconName;
  title: ReactNode;
  body?: ReactNode;
  /** A button inside the toast. */
  action?: ReactNode;
  /** Hide after this many ms (calls `onDismiss`). Omit to stay until dismissed. */
  duration?: number;
  onDismiss?: () => void;
}

const ICONS: Record<ToastTone, IconName> = { info: "info", ok: "check-c", warn: "warn", danger: "warn" };

/** In-app notification (`role="status"`; danger uses `role="alert"`). Dismiss button and optional timer. */
export function Toast({ tone = "info", icon, title, body, action, duration, onDismiss, className, ...rest }: ToastProps) {
  const t = useT();
  const dismiss = useRef(onDismiss);
  dismiss.current = onDismiss;
  useEffect(() => {
    if (duration === undefined) return undefined;
    const timer = setTimeout(() => dismiss.current?.(), duration);
    return () => clearTimeout(timer);
  }, [duration]);
  return (
    <div {...rest} role={tone === "danger" ? "alert" : "status"} className={cx("fgsa-toast", `fgsa-toast--${tone}`, className)}>
      <Icon name={icon ?? ICONS[tone]} size="lg" className="fgsa-toast__icon" />
      <div className="fgsa-toast__text">
        <div className="fgsa-toast__title">{title}</div>
        {body ? <div className="fgsa-toast__body">{body}</div> : null}
        {action ? <div className="fgsa-toast__action">{action}</div> : null}
      </div>
      {onDismiss ? <IconButton icon="x" label={t("action.dismiss")} variant="ghost" size="sm" onClick={onDismiss} /> : null}
    </div>
  );
}
