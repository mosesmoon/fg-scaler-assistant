import { useState, type ReactNode } from "react";
import { useT } from "../i18n";
import { IconButton } from "./IconButton";
import "./KeyValueList.css";
import { cx } from "./util";

export interface KeyValueRow {
  key: string;
  value: ReactNode;
  /** Monospace (paths, launch options). */
  mono?: boolean;
  /** Offer a copy button; the text copied is `copyText` or the value when it is a string. */
  copy?: boolean;
  copyText?: string;
}

export interface KeyValueListProps {
  rows: ReadonlyArray<KeyValueRow>;
  className?: string;
}

function CopyButton({ text }: { text: string }) {
  const t = useT();
  const [done, setDone] = useState(false);
  return (
    <IconButton
      icon={done ? "check" : "copy"}
      label={done ? t("action.copied") : t("action.copy")}
      variant="ghost"
      size="sm"
      onClick={() => {
        void navigator.clipboard?.writeText(text).then(
          () => {
            setDone(true);
            setTimeout(() => setDone(false), 1500);
          },
          () => undefined,
        );
      }}
    />
  );
}

/** Key/value table (`dl`): graphics API, folders, launch options, ... */
export function KeyValueList({ rows, className }: KeyValueListProps) {
  return (
    <dl className={cx("fgsa-kv", className)}>
      {rows.map((row) => (
        <div key={row.key} className="fgsa-kv__row">
          <dt>{row.key}</dt>
          <dd className={cx(row.mono && "fgsa-mono")}>
            <span className="fgsa-kv__value">{row.value}</span>
            {row.copy ? <CopyButton text={row.copyText ?? (typeof row.value === "string" ? row.value : "")} /> : null}
          </dd>
        </div>
      ))}
    </dl>
  );
}
