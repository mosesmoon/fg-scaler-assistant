import type { ReactNode } from "react";
import { useT } from "../i18n";
import { Button } from "./Button";
import { Icon } from "./Icon";
import { ProgressBar } from "./ProgressBar";
import "./PlanBar.css";
import { cx } from "./util";

export interface PlanBarProps {
  /** What will happen: which files change, how much is downloaded, whether launch options change. */
  summary: ReactNode;
  /** The main button: "Switch to FSR 4.1" / "Install FSR 4.1". */
  primaryLabel: string;
  onConfirm: () => void;
  onCancel: () => void;
  /** While applying: 0 to 100, or `null` for an indeterminate bar. The buttons are replaced by the progress. */
  progress?: number | null;
  /** Step text shown with the progress ("Restoring the original file…"). */
  progressLabel?: string;
  /** The change failed: the bar turns into this error text with "View log". */
  error?: string;
  onViewLog?: () => void;
  className?: string;
}

/**
 * The pending-change bar under the upscaling list: says what will happen, then confirm / cancel; while applying
 * it shows progress; on failure it shows the error and "View log". Confirm is the one gradient button.
 */
export function PlanBar({ summary, primaryLabel, onConfirm, onCancel, progress, progressLabel, error, onViewLog, className }: PlanBarProps) {
  const t = useT();
  const applying = progress !== undefined;
  return (
    <section aria-label={t("plan.label")} className={cx("fgsa-plan", error && "is-error", applying && "is-applying", className)}>
      {error ? (
        <div className="fgsa-plan__main" role="alert">
          <Icon name="warn" size="lg" className="fgsa-plan__icon" />
          <div className="fgsa-plan__text">
            <strong>{t("plan.errorTitle")}</strong>
            <span>{error}</span>
          </div>
        </div>
      ) : applying ? (
        <div className="fgsa-plan__main">
          <div className="fgsa-plan__text">
            <span>{progressLabel ?? t("plan.applying")}</span>
            <ProgressBar value={progress === null ? undefined : progress} label={progressLabel ?? t("plan.applying")} showValue={progress !== null} />
          </div>
        </div>
      ) : (
        <div className="fgsa-plan__main">
          <div className="fgsa-plan__steps">{summary}</div>
        </div>
      )}
      <div className="fgsa-plan__buttons">
        {error ? (
          <>
            {onViewLog ? (
              <Button size="sm" onClick={onViewLog}>
                {t("action.viewLog")}
              </Button>
            ) : null}
            <Button size="sm" onClick={onCancel}>
              {t("action.cancel")}
            </Button>
          </>
        ) : applying ? null : (
          <>
            <Button size="sm" onClick={onCancel}>
              {t("action.cancel")}
            </Button>
            <Button size="sm" variant="primary" onClick={onConfirm}>
              {primaryLabel}
            </Button>
          </>
        )}
      </div>
    </section>
  );
}
