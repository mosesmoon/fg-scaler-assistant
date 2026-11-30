import { useT } from "../i18n";
import { Tabs, type TabItem } from "./Tabs";

export interface TopNavProps<T extends string = string> {
  /** `{id, label, icon?, badge?}`, e.g. games / updates (badge = number of updates) / tools / settings. */
  items: ReadonlyArray<TabItem<T>>;
  active: T;
  onChange: (id: T) => void;
  /** Accessible name of the navigation; defaults to the translated "Main navigation". */
  label?: string;
  idBase?: string;
}

/** The top navigation: a pill-shaped tab list inside a `<nav>`. */
export function TopNav<T extends string = string>({ items, active, onChange, label, idBase }: TopNavProps<T>) {
  const t = useT();
  const name = label ?? t("nav.label");
  return (
    <nav className="fgsa-nav" aria-label={name}>
      <Tabs items={items} active={active} onChange={onChange} label={name} variant="pill" idBase={idBase} />
    </nav>
  );
}
