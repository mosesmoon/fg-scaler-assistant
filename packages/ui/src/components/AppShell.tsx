import type { ReactNode } from "react";
import { useT } from "../i18n";
import { Icon } from "./Icon";
import "./AppShell.css";
import { cx } from "./util";

export interface AppShellProps {
  /** Replaces the default brand (name and subtitle from the dictionary). */
  brand?: ReactNode;
  /** The main navigation (`TopNav`). */
  nav: ReactNode;
  /** Right side of the top bar: launcher pill, GPU pill, Update all, Rescan. Wraps to a second row when narrow. */
  statusSlot?: ReactNode;
  /** Banners between the top bar and the page. */
  banners?: ReactNode;
  /** The page. */
  children: ReactNode;
  /** The activity drawer at the bottom (`LogDrawer`). */
  drawer?: ReactNode;
  className?: string;
}

/** Window layout: brand, navigation and status in the top bar, banners, the page, the activity drawer. */
export function AppShell({ brand, nav, statusSlot, banners, children, drawer, className }: AppShellProps) {
  const t = useT();
  return (
    <div className={cx("fgsa-app", className)}>
      <header className="fgsa-topbar">
        {brand ?? (
          <div className="fgsa-brand">
            <span className="fgsa-brand__logo" aria-hidden="true">
              <Icon name="fg" size="sm" />
            </span>
            <div className="fgsa-brand__text">
              <h1 className="fgsa-brand__name">{t("app.name")}</h1>
              <span className="fgsa-brand__sub">{t("app.subtitle")}</span>
            </div>
          </div>
        )}
        {nav}
        <div className="fgsa-topbar__spacer" />
        {statusSlot ? <div className="fgsa-topbar__status">{statusSlot}</div> : null}
      </header>
      {banners ? <div className="fgsa-app__banners">{banners}</div> : null}
      <main className="fgsa-app__main">{children}</main>
      {drawer ? <div className="fgsa-app__drawer">{drawer}</div> : null}
    </div>
  );
}
