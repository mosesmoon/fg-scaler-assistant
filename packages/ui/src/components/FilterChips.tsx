import type { ReactNode } from "react";
import "./FilterChips.css";
import { Icon, type IconName } from "./Icon";
import { cx } from "./util";

export interface FilterChipProps {
  label: string;
  /** Number of matches; a string such as "…" while loading. */
  count?: number | string;
  selected: boolean;
  /** Icon shown while not selected (selected chips show a check). */
  icon?: IconName;
  onClick: () => void;
  disabled?: boolean;
  className?: string;
}

/** One filter toggle (`aria-pressed`). Selected state shows a check mark and a raised look, not colour alone. */
export function FilterChip({ label, count, selected, icon, onClick, disabled, className }: FilterChipProps) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      disabled={disabled}
      className={cx("fgsa-fchip", selected && "is-on", className)}
      onClick={onClick}
    >
      {selected ? <Icon name="check" size="sm" /> : icon ? <Icon name={icon} size="sm" /> : null}
      <span>{label}</span>
      {count !== undefined ? <span className="fgsa-fchip__n">{count}</span> : null}
    </button>
  );
}

export interface FilterOption<T extends string = string> {
  id: T;
  label: string;
  count?: number | string;
  icon?: IconName;
  disabled?: boolean;
}

export interface FilterGroupProps<T extends string = string> {
  options: ReadonlyArray<FilterOption<T>>;
  /** Selected ids. For a single-choice group pass one. */
  selected: ReadonlyArray<T>;
  /** Called with the new selection. */
  onChange: (selected: T[]) => void;
  /** Several chips can be on at once (launchers). Otherwise exactly one is on (status). */
  multi?: boolean;
  /** Accessible name of the group. */
  label: string;
  className?: string;
  children?: ReactNode;
}

/** A row of filter chips: single choice, or multiple choice that never ends up empty. */
export function FilterGroup<T extends string = string>({ options, selected, onChange, multi = false, label, className }: FilterGroupProps<T>) {
  function toggle(id: T) {
    if (!multi) {
      onChange([id]);
      return;
    }
    const on = selected.includes(id);
    if (on && selected.length === 1) return; // keep at least one
    onChange(on ? selected.filter((s) => s !== id) : [...selected, id]);
  }
  return (
    <div role="group" aria-label={label} className={cx("fgsa-filters", className)}>
      {options.map((option) => (
        <FilterChip
          key={option.id}
          label={option.label}
          count={option.count}
          icon={option.icon}
          disabled={option.disabled}
          selected={selected.includes(option.id)}
          onClick={() => toggle(option.id)}
        />
      ))}
    </div>
  );
}

export { FilterGroup as FilterChips };
