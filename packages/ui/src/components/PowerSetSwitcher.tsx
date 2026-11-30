import { useT, type TranslationKey } from "../i18n";
import "./PowerSetSwitcher.css";
import { Icon } from "./Icon";
import { Segmented } from "./Segmented";
import { cx } from "./util";

/** The setting sets of a MAKO profile (as in the backend's `PowerSet`): base, handheld (battery), docked (AC). */
export type PowerSetId = "base" | "handheld" | "docked";

const LABEL: Record<PowerSetId, TranslationKey> = {
  base: "power.base",
  handheld: "power.handheld",
  docked: "power.docked",
};

export interface PowerSetSwitcherProps {
  /** The sets this profile has: only `["base"]`, or all three. A single set renders as a plain label. */
  sets: ReadonlyArray<PowerSetId>;
  /** The set being edited. */
  editing: PowerSetId;
  /** The set MAKO is using right now (battery or AC), shown as a hint. */
  active?: PowerSetId;
  onChange: (set: PowerSetId) => void;
  /** Unapplied changes exist: switching is intercepted and `onBlocked` is called instead (ask Apply or Discard). */
  pending?: boolean;
  onBlocked?: (target: PowerSetId) => void;
  className?: string;
}

/** "Editing: Base / Handheld (battery) / Docked (AC)" segmented control with the set MAKO is using right now. */
export function PowerSetSwitcher({ sets, editing, active, onChange, pending = false, onBlocked, className }: PowerSetSwitcherProps) {
  const t = useT();
  return (
    <div className={cx("fgsa-powerset", className)}>
      <span className="fgsa-powerset__label">{t("power.label")}</span>
      {sets.length > 1 ? (
        <Segmented<PowerSetId>
          variant="crystal"
          label={t("power.aria")}
          value={editing}
          options={sets.map((set) => ({ value: set, label: t(LABEL[set]), icon: set === "handheld" ? "battery" : set === "docked" ? "plug" : undefined }))}
          onChange={(next) => {
            if (next === editing) return;
            if (pending) onBlocked?.(next);
            else onChange(next);
          }}
        />
      ) : (
        <strong className="fgsa-powerset__single">{t(LABEL[sets[0] ?? "base"])}</strong>
      )}
      {active && sets.length > 1 ? (
        <span className="fgsa-powerset__using">
          <Icon name={active === "handheld" ? "battery" : active === "docked" ? "plug" : "pulse"} size="sm" />
          {t("power.using", { mode: t(LABEL[active]) })}
        </span>
      ) : null}
      {pending && sets.length > 1 ? <span className="fgsa-powerset__locked">{t("power.locked")}</span> : null}
    </div>
  );
}
