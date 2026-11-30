import type { HTMLAttributes } from "react";
import { useT } from "../i18n";
import "./ProgressBar.css";
import { cx } from "./util";

export interface ProgressBarProps extends Omit<HTMLAttributes<HTMLDivElement>, "children"> {
  /** 0 to 100. Omit for an indeterminate bar. */
  value?: number;
  /** Accessible name. */
  label?: string;
  /** Show the percentage as text next to the bar. */
  showValue?: boolean;
}

/** Progress bar (`role="progressbar"`); the fill is the text-free accent gradient. */
export function ProgressBar({ value, label, showValue = false, className, ...rest }: ProgressBarProps) {
  const t = useT();
  const determinate = value !== undefined && Number.isFinite(value);
  const clamped = determinate ? Math.min(100, Math.max(0, value)) : undefined;
  return (
    <div {...rest} className={cx("fgsa-progress-wrap", className)}>
      <div
        className={cx("fgsa-progress", !determinate && "fgsa-progress--indeterminate")}
        role="progressbar"
        aria-label={label ?? t("common.progress")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={clamped === undefined ? undefined : Math.round(clamped)}
        aria-valuetext={clamped === undefined ? t("common.indeterminate") : `${Math.round(clamped)}%`}
      >
        <i style={clamped === undefined ? undefined : { width: `${clamped}%` }} />
      </div>
      {showValue && clamped !== undefined ? <span className="fgsa-progress__value">{Math.round(clamped)}%</span> : null}
    </div>
  );
}
