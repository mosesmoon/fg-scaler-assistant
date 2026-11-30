import { useT } from "../i18n";
import { Button } from "./Button";
import { Icon } from "./Icon";
import "./LogDrawer.css";
import { cx, useControllable, useId } from "./util";

export interface LogEntry {
  id: string;
  /** Preformatted time ("12:04:31"). */
  time: string;
  game?: string;
  message: string;
  /** Monospace details (paths, command output). */
  detail?: string;
  level?: "info" | "error";
}

export interface LogDrawerProps {
  entries: ReadonlyArray<LogEntry>;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** For error entries: opens the full log. */
  onViewLog?: (entry: LogEntry) => void;
  className?: string;
}

/** Activity drawer at the bottom: collapsed it shows the last entry, expanded a scrollable list. */
export function LogDrawer({ entries, open, defaultOpen = false, onOpenChange, onViewLog, className }: LogDrawerProps) {
  const t = useT();
  const [isOpen, setOpen] = useControllable(open, defaultOpen, onOpenChange);
  const id = useId();
  const last = entries[entries.length - 1];
  return (
    <section aria-label={t("activity.title")} className={cx("fgsa-drawer", isOpen && "is-open", className)}>
      <button type="button" className="fgsa-drawer__bar" aria-expanded={isOpen} aria-controls={id} aria-label={isOpen ? t("activity.collapse") : t("activity.expand")} onClick={() => setOpen(!isOpen)}>
        <Icon name="list" />
        <b>{t("activity.title")}</b>
        {!isOpen ? (
          <span className={cx("fgsa-drawer__msg", last?.level === "error" && "is-error")}>
            {last ? (
              <>
                {last.level === "error" ? <Icon name="warn" size="sm" /> : null}
                {last.time} {last.game ? `· ${last.game} ` : ""}· {last.message}
              </>
            ) : (
              t("activity.empty")
            )}
          </span>
        ) : (
          <span className="fgsa-drawer__msg" />
        )}
        <Icon name={isOpen ? "chev" : "chev-up"} className="fgsa-drawer__chev" />
      </button>
      <div id={id} hidden={!isOpen} className="fgsa-drawer__list-wrap">
        {isOpen ? (
          entries.length === 0 ? (
            <p className="fgsa-drawer__empty">{t("activity.empty")}</p>
          ) : (
            <ol className="fgsa-drawer__list" aria-label={t("activity.title")} tabIndex={0}>
              {entries.map((entry) => (
                <li key={entry.id} className={cx("fgsa-drawer__entry", entry.level === "error" && "is-error")}>
                  <time className="fgsa-drawer__time">{entry.time}</time>
                  <span className="fgsa-drawer__game">{entry.game ?? ""}</span>
                  <span className="fgsa-drawer__text">
                    {entry.level === "error" ? <Icon name="warn" size="sm" /> : null}
                    <span>
                      {entry.level === "error" ? <span className="fgsa-sr-only">{t("banner.error")}: </span> : null}
                      {entry.message}
                    </span>
                    {entry.detail ? <code className="fgsa-mono fgsa-drawer__detail">{entry.detail}</code> : null}
                  </span>
                  {entry.level === "error" && onViewLog ? (
                    <Button size="sm" variant="ghost" onClick={() => onViewLog(entry)}>
                      {t("action.viewLog")}
                    </Button>
                  ) : null}
                </li>
              ))}
            </ol>
          )
        ) : null}
      </div>
    </section>
  );
}
