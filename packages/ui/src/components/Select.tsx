import { useEffect, useRef, type KeyboardEvent } from "react";
import { useT } from "../i18n";
import { Icon, type IconName } from "./Icon";
import "./Select.css";
import { cx, handleRovingKeys, useControllable, useDismiss, useId } from "./util";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
  icon?: IconName;
  disabled?: boolean;
  /** Why it cannot be chosen. */
  reason?: string;
}

export interface SelectProps<T extends string = string> {
  options: ReadonlyArray<SelectOption<T>>;
  value?: T;
  defaultValue?: T;
  onChange?: (value: T) => void;
  /** Accessible name of the control. */
  label: string;
  /** Visible text in front of the value, e.g. "Sort:". */
  prefix?: string;
  placeholder?: string;
  disabled?: boolean;
  size?: "md" | "sm";
  className?: string;
}

/**
 * Drop-down list (select-only combobox with a `listbox`). Enter, Space and Down open it; Up/Down/Home/End move;
 * Enter or Space chooses; Escape closes and keeps the old value. Disabled options show their reason.
 */
export function Select<T extends string = string>({
  options,
  value,
  defaultValue,
  onChange,
  label,
  prefix,
  placeholder,
  disabled = false,
  size = "md",
  className,
}: SelectProps<T>) {
  const t = useT();
  const [current, setCurrent] = useControllable<T | undefined>(value, defaultValue, onChange as ((v: T | undefined) => void) | undefined);
  const [open, setOpen] = useControllable<boolean>(undefined, false);
  const host = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const id = useId();
  const selected = options.find((o) => o.value === current);

  useDismiss(open, () => setOpen(false), [host]);

  useEffect(() => {
    if (!open) return;
    const items = list.current?.querySelectorAll<HTMLElement>('[role="option"]');
    const target =
      Array.from(items ?? []).find((el) => el.getAttribute("aria-selected") === "true") ??
      Array.from(items ?? []).find((el) => el.getAttribute("aria-disabled") !== "true");
    target?.focus();
  }, [open]);

  function choose(option: SelectOption<T>) {
    if (option.disabled) return;
    setCurrent(option.value);
    setOpen(false);
    button.current?.focus();
  }

  function onButtonKeyDown(event: KeyboardEvent<HTMLButtonElement>) {
    if (disabled) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      setOpen(true);
    }
  }

  function onListKeyDown(event: KeyboardEvent<HTMLUListElement>) {
    if (event.key === "Escape") {
      event.preventDefault();
      setOpen(false);
      button.current?.focus();
      return;
    }
    if (event.key === "Tab") {
      setOpen(false);
      return;
    }
    handleRovingKeys(event, list.current, "vertical");
  }

  return (
    <div ref={host} className={cx("fgsa-select", size === "sm" && "fgsa-select--sm", className)}>
      <button
        ref={button}
        type="button"
        className="fgsa-select__button"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        aria-label={`${label}: ${selected?.label ?? placeholder ?? t("common.select")}`}
        onClick={() => setOpen(!open)}
        onKeyDown={onButtonKeyDown}
      >
        {prefix ? <span className="fgsa-select__prefix">{prefix}</span> : null}
        <span className={cx("fgsa-select__value", !selected && "is-placeholder")}>{selected?.label ?? placeholder ?? t("common.select")}</span>
        <Icon name="chev" size="sm" className="fgsa-select__caret" />
      </button>
      {open ? (
        <ul ref={list} id={id} role="listbox" aria-label={label} className="fgsa-popup fgsa-select__list" onKeyDown={onListKeyDown}>
          {options.map((option) => (
            <li
              key={option.value}
              role="option"
              tabIndex={-1}
              data-fgsa-item=""
              data-fgsa-disabled={option.disabled ? "true" : undefined}
              aria-selected={option.value === current}
              aria-disabled={option.disabled || undefined}
              className={cx("fgsa-select__option", option.value === current && "is-selected", option.disabled && "is-disabled")}
              onClick={() => choose(option)}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  event.preventDefault();
                  choose(option);
                }
              }}
            >
              {option.icon ? <Icon name={option.icon} /> : null}
              <span className="fgsa-select__option-text">
                <span>{option.label}</span>
                {option.disabled && option.reason ? <span className="fgsa-select__reason">{option.reason}</span> : null}
              </span>
              {option.value === current ? <Icon name="check" size="sm" className="fgsa-select__check" /> : null}
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
