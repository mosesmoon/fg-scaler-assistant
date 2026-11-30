import type { ReactNode } from "react";
import { useT } from "../i18n";
import { Icon } from "./Icon";
import { ProgressBar } from "./ProgressBar";
import "./StepList.css";
import { cx } from "./util";

export type StepState = "done" | "now" | "todo" | "ask";

export interface Step {
  label: string;
  state: StepState;
  /** 0 to 100 for the step in progress. */
  progress?: number;
  note?: ReactNode;
}

export interface StepListProps {
  steps: ReadonlyArray<Step>;
  /** Accessible name of the list. */
  label: string;
  className?: string;
}

/** Ordered build steps: done = check, now = number with a progress bar, ask = dashed "?", todo = number. */
export function StepList({ steps, label, className }: StepListProps) {
  const t = useT();
  return (
    <ol className={cx("fgsa-steps", className)} aria-label={label}>
      {steps.map((step, index) => (
        <li key={`${index}-${step.label}`} className={cx("fgsa-step", `fgsa-step--${step.state}`)} aria-current={step.state === "now" ? "step" : undefined}>
          <span className="fgsa-step__mark" aria-hidden="true">
            {step.state === "done" ? <Icon name="check" size="sm" /> : step.state === "ask" ? "?" : index + 1}
          </span>
          <span className="fgsa-step__body">
            <span className="fgsa-step__label">
              {step.label}
              <span className="fgsa-sr-only">{`: ${t(`updates.step.${step.state}`)}`}</span>
            </span>
            {step.note ? <span className="fgsa-step__note">{step.note}</span> : null}
            {step.state === "now" && step.progress !== undefined ? <ProgressBar value={step.progress} label={step.label} showValue /> : null}
          </span>
        </li>
      ))}
    </ol>
  );
}
