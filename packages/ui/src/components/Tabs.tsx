import { useRef, type KeyboardEvent, type ReactNode } from "react";
import "./Tabs.css";
import { Icon, type IconName } from "./Icon";
import { cx, handleRovingKeys, useControllable, useId } from "./util";

export interface TabItem<T extends string = string> {
  id: T;
  label: string;
  icon?: IconName;
  /** A small count (e.g. updates available). Read out after the label. */
  badge?: string | number;
  disabled?: boolean;
}

export interface TabsProps<T extends string = string> {
  items: ReadonlyArray<TabItem<T>>;
  active?: T;
  defaultActive?: T;
  onChange?: (id: T) => void;
  /** Accessible name of the tab list. */
  label: string;
  /** `underline` for in-card tabs, `pill` for the top navigation. */
  variant?: "underline" | "pill";
  /** Base for the ids that link tabs to panels (`tabDomId` / `panelDomId`); generated when omitted. */
  idBase?: string;
  className?: string;
}

export const tabDomId = (base: string, id: string) => `${base}-tab-${id}`;
export const panelDomId = (base: string, id: string) => `${base}-panel-${id}`;

/**
 * Tab list (`role="tablist"`). Left/Right (and Home/End) move between tabs and activate them; only the active
 * tab is in the tab order. Pair with `TabPanel` using the same `idBase`.
 */
export function Tabs<T extends string = string>({
  items,
  active,
  defaultActive,
  onChange,
  label,
  variant = "underline",
  idBase,
  className,
}: TabsProps<T>) {
  const generated = useId();
  const base = idBase ?? generated;
  const [current, setCurrent] = useControllable<T | undefined>(active, defaultActive ?? items[0]?.id, onChange as ((v: T | undefined) => void) | undefined);
  const ref = useRef<HTMLDivElement>(null);

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    handleRovingKeys(event, ref.current, "horizontal", (index) => {
      const item = items[index];
      if (item && !item.disabled) setCurrent(item.id);
    });
  }

  return (
    <div ref={ref} role="tablist" aria-label={label} className={cx("fgsa-tabs", `fgsa-tabs--${variant}`, className)} onKeyDown={onKeyDown}>
      {items.map((item) => {
        const selected = item.id === current;
        return (
          <button
            key={item.id}
            id={tabDomId(base, item.id)}
            type="button"
            role="tab"
            aria-selected={selected}
            aria-controls={panelDomId(base, item.id)}
            aria-disabled={item.disabled || undefined}
            tabIndex={selected ? 0 : -1}
            data-fgsa-item=""
            data-fgsa-disabled={item.disabled ? "true" : undefined}
            className={cx("fgsa-tab", selected && "is-active", item.disabled && "is-disabled")}
            onClick={() => {
              if (!item.disabled) setCurrent(item.id);
            }}
          >
            {item.icon ? <Icon name={item.icon} /> : null}
            <span>{item.label}</span>
            {item.badge !== undefined && item.badge !== "" ? <span className="fgsa-tab__badge">{item.badge}</span> : null}
          </button>
        );
      })}
    </div>
  );
}

export interface TabPanelProps {
  idBase: string;
  id: string;
  active: boolean;
  children: ReactNode;
  className?: string;
}

/** The panel of a tab. Hidden (and not rendered) while its tab is not active. */
export function TabPanel({ idBase, id, active, children, className }: TabPanelProps) {
  return (
    <div
      role="tabpanel"
      id={panelDomId(idBase, id)}
      aria-labelledby={tabDomId(idBase, id)}
      hidden={!active}
      tabIndex={0}
      className={cx("fgsa-tabpanel", className)}
    >
      {active ? children : null}
    </div>
  );
}
