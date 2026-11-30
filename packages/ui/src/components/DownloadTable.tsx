import { useT } from "../i18n";
import "./DownloadTable.css";
import { cx } from "./util";

export interface DownloadItem {
  name: string;
  source: string;
  license?: string;
  size: string;
}

export interface DownloadTableProps {
  items: ReadonlyArray<DownloadItem>;
  /** The total shown in the last row (e.g. "38 MB"). */
  total?: string;
  /** Accessible name of the table. */
  label?: string;
  className?: string;
}

/** What will be downloaded: name, source, license and size per file, and a total. */
export function DownloadTable({ items, total, label, className }: DownloadTableProps) {
  const t = useT();
  const showLicense = items.some((i) => i.license);
  return (
    <table className={cx("fgsa-dl", className)} aria-label={label}>
      <thead className="fgsa-sr-only">
        <tr>
          <th scope="col">{t("table.name")}</th>
          <th scope="col">{t("table.source")}</th>
          {showLicense ? <th scope="col">{t("table.license")}</th> : null}
          <th scope="col">{t("table.size")}</th>
        </tr>
      </thead>
      <tbody>
        {items.map((item) => (
          <tr key={`${item.name}-${item.source}`}>
            <th scope="row" className="fgsa-dl__name">
              {item.name}
              <span className="fgsa-dl__source">{item.source}</span>
            </th>
            {showLicense ? <td className="fgsa-dl__license">{item.license}</td> : null}
            <td className="fgsa-dl__size">{item.size}</td>
          </tr>
        ))}
        {total ? (
          <tr className="fgsa-dl__total">
            <th scope="row" colSpan={showLicense ? 2 : 1}>
              {t("dialog.download.total")}
            </th>
            <td className="fgsa-dl__size">{total}</td>
          </tr>
        ) : null}
      </tbody>
    </table>
  );
}
