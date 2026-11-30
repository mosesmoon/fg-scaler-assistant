import type { HTMLAttributes } from "react";
import "./WarningText.css";
import { cx } from "./util";

export interface WarningTextProps extends Omit<HTMLAttributes<HTMLPreElement>, "children"> {
  /** The upstream text, shown exactly as given (never reworded). */
  text: string;
  /** Accessible name of the box. */
  label: string;
}

/** Scrollable monospace box for an upstream text (a WARNING.txt). Focusable so it can be scrolled by keyboard. */
export function WarningText({ text, label, className, ...rest }: WarningTextProps) {
  return (
    // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
    <pre {...rest} tabIndex={0} role="region" aria-label={label} className={cx("fgsa-quote", className)}>
      {text}
    </pre>
  );
}
