import { useT } from "../i18n";
import { Button } from "./Button";
import { Icon } from "./Icon";
import "./PendingBar.css";
import { cx } from "./util";

export interface PendingBarProps {
  /** Number of unsaved changes. The bar is not rendered at 0 unless there is an `error`. */
  count: number;
  /** What is being edited (the profile or set name). */
  target?: string;
  onApply: () => void;
  onDiscard: () => void;
  /** MAKO rejected the values and they were rolled back: shown in red with the details. */
  error?: string;
  /** Apply is running. */
  applying?: boolean;
  className?: string;
}

/** Sticky bar of the MAKO settings page: "N changes are not applied yet", Discard, Apply (Ctrl+Enter in the app). */
export function PendingBar({ count, target, onApply, onDiscard, error, applying = false, className }: PendingBarProps) {
  const t = useT();
  if (count <= 0 && !error) return null;
  return (
    <section aria-label={t("pending.label")} className={cx("fgsa-pending", error && "is-error", className)}>
      <span className="fgsa-pending__count" role={error ? "alert" : "status"}>
        <Icon name={error ? "warn" : "pulse"} />
        {error ? t("pending.errorTitle") : t("pending.count", { count })}
      </span>
      {target && !error ? <span className="fgsa-pending__target">{t("pending.editing", { target })}</span> : null}
      {error ? <span className="fgsa-pending__error">{error}</span> : null}
      <span className="fgsa-pending__buttons">
        <Button size="sm" onClick={onDiscard} disabled={applying}>
          {t("action.discard")}
        </Button>
        <Button size="sm" variant="primary" onClick={onApply} loading={applying}>
          {t("action.apply")}
        </Button>
      </span>
    </section>
  );
}
