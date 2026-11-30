import type { HTMLAttributes } from "react";
import { useT } from "../i18n";
import "./Spinner.css";
import { cx } from "./util";

export interface SpinnerProps extends HTMLAttributes<HTMLSpanElement> {
  size?: "sm" | "md" | "lg";
  /** Accessible name; defaults to the translated "Loading". Pass `decorative` when text next to it says it. */
  label?: string;
  decorative?: boolean;
}

/** Indeterminate activity indicator. */
export function Spinner({ size = "md", label, decorative = false, className, ...rest }: SpinnerProps) {
  const t = useT();
  return (
    <span
      {...rest}
      className={cx("fgsa-spinner", `fgsa-spinner--${size}`, className)}
      role={decorative ? undefined : "status"}
      aria-hidden={decorative ? true : undefined}
      aria-label={decorative ? undefined : (label ?? t("common.loading"))}
    >
      <svg viewBox="0 0 24 24" focusable="false" aria-hidden="true">
        <circle className="fgsa-spinner__track" cx="12" cy="12" r="9" />
        <path className="fgsa-spinner__arc" d="M21 12a9 9 0 0 0-9-9" />
      </svg>
    </span>
  );
}
