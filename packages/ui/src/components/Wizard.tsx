import type { ReactNode } from "react";
import { useT } from "../i18n";
import { Button } from "./Button";
import { Icon } from "./Icon";
import "./Wizard.css";
import { cx, useId } from "./util";

export interface WizardStepInfo {
  id: string;
  label: string;
}

export interface WizardProps {
  steps: ReadonlyArray<WizardStepInfo>;
  /** Id of the current step. */
  current: string;
  /** The step content (a `WizardStep`). */
  children: ReactNode;
  onBack?: () => void;
  /** "Later": skip this step. */
  onSkip?: () => void;
  onNext: () => void;
  /** Label of the main button ("Next", "Download and install (38 MB)", "Get started"). */
  nextLabel: string;
  nextDisabled?: boolean;
  nextLoading?: boolean;
  /** App name shown at the top of the step list. */
  title?: string;
  className?: string;
}

/**
 * First-run wizard: the step list at the left (done = check, current = gradient circle, later = number),
 * the content, and Back / Later / main action at the bottom. The current step is marked `aria-current="step"`.
 */
export function Wizard({ steps, current, children, onBack, onSkip, onNext, nextLabel, nextDisabled, nextLoading, title, className }: WizardProps) {
  const t = useT();
  const currentIndex = Math.max(0, steps.findIndex((s) => s.id === current));
  return (
    <section className={cx("fgsa-wizard", className)} aria-label={t("wizard.title")}>
      <aside className="fgsa-wizard__side">
        <h1 className="fgsa-wizard__brand">{title ?? t("app.name")}</h1>
        <ol className="fgsa-wizard__steps" aria-label={t("wizard.title")}>
          {steps.map((step, index) => {
            const state = index < currentIndex ? "done" : index === currentIndex ? "now" : "todo";
            return (
              <li key={step.id} className={cx("fgsa-wstep", `fgsa-wstep--${state}`)} aria-current={state === "now" ? "step" : undefined}>
                <span className="fgsa-wstep__n" aria-hidden="true">
                  {state === "done" ? <Icon name="check" size="sm" /> : index + 1}
                </span>
                <span>
                  {step.label}
                  {state !== "todo" ? <span className="fgsa-sr-only">{`: ${t(state === "done" ? "wizard.stepDone" : "wizard.stepCurrent")}`}</span> : null}
                </span>
              </li>
            );
          })}
        </ol>
      </aside>
      <div className="fgsa-wizard__main">
        <div className="fgsa-wizard__content">{children}</div>
        <div className="fgsa-wizard__footer">
          {onBack ? <Button onClick={onBack}>{t("action.back")}</Button> : null}
          <span className="fgsa-wizard__spacer" />
          {onSkip ? (
            <Button variant="ghost" onClick={onSkip}>
              {t("action.later")}
            </Button>
          ) : null}
          <Button variant="primary" onClick={onNext} disabled={nextDisabled} loading={nextLoading}>
            {nextLabel}
          </Button>
        </div>
      </div>
    </section>
  );
}

export interface WizardStepProps {
  title: string;
  /** One line under the title. */
  description?: ReactNode;
  children?: ReactNode;
}

/** The heading and content of one wizard step. */
export function WizardStep({ title, description, children }: WizardStepProps) {
  const id = useId();
  return (
    <div className="fgsa-wizard__step" role="group" aria-labelledby={id}>
      <h2 id={id} className="fgsa-wizard__title">
        {title}
      </h2>
      {description ? <p className="fgsa-wizard__desc">{description}</p> : null}
      {children}
    </div>
  );
}
