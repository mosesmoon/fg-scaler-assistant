import { useRef, type KeyboardEvent, type ReactNode } from "react";
import { Icon } from "./Icon";
import "./RadioCardList.css";
import { Tag } from "./Tag";
import { cx, handleRovingKeys, useId } from "./util";

export interface RadioCardOption {
  id: string;
  name: string;
  /** Small text after the name ("Lossy"). */
  qualifier?: string;
  /** Right-aligned meta: the version, or "Needs a 9 MB download". */
  side?: ReactNode;
  /** One line: what to select in the game, or how this differs from the others. */
  description?: ReactNode;
  /** `unavailable` options are dashed, cannot be chosen and always show `reason` as text under them. */
  availability?: "available" | "unavailable";
  reason?: string;
  /** A link or button that can solve the reason ("Go to Updates to build"). */
  reasonAction?: ReactNode;
  /** The option in use now ("In use" tag). */
  current?: boolean;
  recommended?: boolean;
  experimental?: boolean;
  /** Marks a technology of the other concept ("frame generation tech"). */
  conceptHint?: "fg" | "sr";
  /** Known issue shown under a sub-option. */
  note?: ReactNode;
  /** Second level: shown while this option or one of its children is selected. */
  children?: ReadonlyArray<RadioCardOption>;
}

export interface RadioCardListProps {
  options: ReadonlyArray<RadioCardOption>;
  /** Id of the selected option (a parent id or one of its children). */
  value?: string;
  onChange?: (id: string) => void;
  /** Accessible name of the group. */
  label: string;
  /** Disables every option (the game is running). */
  disabled?: boolean;
  className?: string;
}

function isSelected(option: RadioCardOption, value: string | undefined): boolean {
  return option.id === value || (option.children?.some((c) => c.id === value) ?? false);
}

interface OptionButtonProps {
  option: RadioCardOption;
  level: 0 | 1;
  selected: boolean;
  tabStop: boolean;
  disabled: boolean;
  onSelect: (id: string) => void;
}

function OptionBody({ option, level, selected, tabStop, disabled, onSelect }: OptionButtonProps) {
  const base = useId();
  const unavailable = option.availability === "unavailable";
  const off = unavailable || disabled;
  const descId = option.description ? `${base}-desc` : undefined;
  const reasonId = unavailable && option.reason ? `${base}-reason` : undefined;
  return (
    <>
      <button
        type="button"
        role="radio"
        aria-checked={selected}
        aria-disabled={off || undefined}
        aria-describedby={[descId, reasonId].filter(Boolean).join(" ") || undefined}
        tabIndex={tabStop ? 0 : -1}
        data-fgsa-level={level}
        data-fgsa-option={option.id}
        className="fgsa-opt__radio-btn"
        onClick={() => {
          if (!off) onSelect(option.id);
        }}
      >
        <span className="fgsa-opt__radio" aria-hidden="true" />
        <span className="fgsa-opt__name">
          <span className="fgsa-opt__name-text">{option.name}</span>
          {option.qualifier ? <span className="fgsa-opt__qualifier">{option.qualifier}</span> : null}
        </span>
      </button>
      <span className="fgsa-opt__tags">
        {option.current ? <Tag kind="inUse" /> : null}
        {option.recommended ? <Tag kind="recommended" /> : null}
        {option.experimental ? <Tag kind="experimental" /> : null}
        {option.conceptHint === "fg" ? <Tag kind="fgTech" /> : null}
      </span>
      {option.side ? <span className="fgsa-opt__side">{option.side}</span> : null}
      {option.description ? (
        <span id={descId} className="fgsa-opt__desc">
          {option.description}
        </span>
      ) : null}
      {unavailable && option.reason ? (
        <span id={reasonId} className="fgsa-opt__why">
          <Icon name="ban" size="sm" />
          <span>{option.reason}</span>
          {option.reasonAction ? <span className="fgsa-opt__why-action">{option.reasonAction}</span> : null}
        </span>
      ) : null}
      {option.note && selected ? <span className="fgsa-opt__note">{option.note}</span> : null}
    </>
  );
}

/**
 * The upscaling chooser: cards you select with the mouse or the keyboard (`radiogroup`; arrow keys move and
 * select, Home/End jump). Unavailable options are dashed, not selectable, still focusable and announced with
 * the reason that is also printed under them. Two levels: sub-options appear under the selected parent.
 */
export function RadioCardList({ options, value, onChange, label, disabled = false, className }: RadioCardListProps) {
  const top = useRef<HTMLDivElement>(null);
  const firstAvailable = options.find((o) => o.availability !== "unavailable")?.id ?? options[0]?.id;
  const topStop = options.find((o) => isSelected(o, value))?.id ?? firstAvailable;

  function select(id: string) {
    if (!disabled) onChange?.(id);
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>, container: HTMLElement | null, level: 0 | 1, list: ReadonlyArray<RadioCardOption>) {
    const handled = handleRovingKeys(
      event,
      container,
      "vertical",
      (_index, element) => {
        const id = element.getAttribute("data-fgsa-option");
        const option = list.find((o) => o.id === id);
        if (option && option.availability !== "unavailable") select(option.id);
      },
      `[data-fgsa-level="${level}"]`,
    );
    if (handled) event.stopPropagation();
  }

  return (
    <div
      ref={top}
      role="radiogroup"
      aria-label={label}
      aria-disabled={disabled || undefined}
      className={cx("fgsa-opts", disabled && "is-disabled", className)}
      onKeyDown={(event) => {
        if (event.target instanceof HTMLElement && event.target.getAttribute("data-fgsa-level") === "0") onKeyDown(event, top.current, 0, options);
      }}
    >
      {options.map((option) => {
        const selected = isSelected(option, value);
        const unavailable = option.availability === "unavailable";
        return (
          <div
            key={option.id}
            className={cx("fgsa-opt", selected && "is-on", unavailable && "is-na", option.current && "is-current")}
            data-option={option.id}
          >
            <OptionBody
              option={option}
              level={0}
              selected={selected}
              tabStop={option.id === topStop}
              disabled={disabled}
              onSelect={select}
            />
            {selected && option.children && option.children.length > 0 ? (
              <SubOptions parent={option} value={value} disabled={disabled} onSelect={select} onKeyDown={onKeyDown} />
            ) : null}
          </div>
        );
      })}
    </div>
  );
}

interface SubProps {
  parent: RadioCardOption;
  value: string | undefined;
  disabled: boolean;
  onSelect: (id: string) => void;
  onKeyDown: (event: KeyboardEvent<HTMLDivElement>, container: HTMLElement | null, level: 0 | 1, list: ReadonlyArray<RadioCardOption>) => void;
}

function SubOptions({ parent, value, disabled, onSelect, onKeyDown }: SubProps) {
  const ref = useRef<HTMLDivElement>(null);
  const children = parent.children ?? [];
  const stop = children.find((c) => c.id === value)?.id ?? children.find((c) => c.availability !== "unavailable")?.id ?? children[0]?.id;
  return (
    <div
      ref={ref}
      role="radiogroup"
      aria-label={parent.name}
      className="fgsa-subopts"
      onKeyDown={(event) => {
        if (event.target instanceof HTMLElement && event.target.getAttribute("data-fgsa-level") === "1") onKeyDown(event, ref.current, 1, children);
      }}
    >
      {children.map((child) => (
        <div
          key={child.id}
          className={cx("fgsa-subopt", child.id === value && "is-on", child.availability === "unavailable" && "is-na", child.current && "is-current")}
          data-option={child.id}
        >
          <OptionBody option={child} level={1} selected={child.id === value} tabStop={child.id === stop} disabled={disabled} onSelect={onSelect} />
        </div>
      ))}
    </div>
  );
}
