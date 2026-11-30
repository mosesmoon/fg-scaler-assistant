import type { HTMLAttributes, ReactNode } from "react";
import { useT } from "../i18n";
import { Icon, type IconName } from "./Icon";
import { IconButton } from "./IconButton";
import "./Banner.css";
import { cx } from "./util";

export type BannerTone = "info" | "warn" | "danger";

export interface BannerProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  tone?: BannerTone;
  /** Defaults per tone: info, warn, warn. */
  icon?: IconName;
  title: ReactNode;
  body?: ReactNode;
  /** A button or link (right side). */
  action?: ReactNode;
  dismissible?: boolean;
  onDismiss?: () => void;
}

const ICONS: Record<BannerTone, IconName> = { info: "info", warn: "warn", danger: "warn" };

/** Notice strip: info (offline, MAKO missing, other-tool installs), warn (anti-cheat, scan errors) or danger. */
export function Banner({ tone = "info", icon, title, body, action, dismissible = false, onDismiss, className, ...rest }: BannerProps) {
  const t = useT();
  return (
    <div {...rest} role={tone === "danger" ? "alert" : "status"} className={cx("fgsa-banner", `fgsa-banner--${tone}`, className)}>
      <Icon name={icon ?? ICONS[tone]} size="lg" className="fgsa-banner__icon" />
      <div className="fgsa-banner__text">
        <div className="fgsa-banner__title">{title}</div>
        {body ? <div className="fgsa-banner__body">{body}</div> : null}
      </div>
      {action ? <div className="fgsa-banner__action">{action}</div> : null}
      {dismissible ? <IconButton icon="x" label={t("action.dismiss")} variant="ghost" size="sm" onClick={onDismiss} /> : null}
    </div>
  );
}
