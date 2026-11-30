import { cloneElement, useEffect, useRef, type KeyboardEvent, type ReactElement } from "react";
import "./Menu.css";
import { Icon, type IconName } from "./Icon";
import { cx, handleRovingKeys, useControllable, useDismiss, useId } from "./util";

export type MenuEntry =
  | {
      id: string;
      label: string;
      icon?: IconName;
      onSelect: () => void;
      disabled?: boolean;
      /** Why it is disabled (shown under the label and read as the description). */
      reason?: string;
      tone?: "danger";
    }
  | { id: string; separator: true };

type TriggerProps = {
  onClick?: (event: never) => void;
  "aria-haspopup"?: string;
  "aria-expanded"?: boolean;
  "aria-controls"?: string;
};

export interface MenuProps {
  /** The button that opens the menu. It gets `aria-haspopup`, `aria-expanded`, `aria-controls` and the click handler. */
  trigger: ReactElement<TriggerProps>;
  items: ReadonlyArray<MenuEntry>;
  /** Accessible name of the menu. */
  label: string;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  align?: "start" | "end";
  className?: string;
}

/**
 * Action menu (`role="menu"`). Opens from the trigger; Up/Down/Home/End move, Enter/Space choose, Escape
 * closes and returns focus to the trigger, Tab and outside clicks close. Disabled entries are announced with
 * their reason but cannot be chosen.
 */
export function Menu({ trigger, items, label, open, defaultOpen = false, onOpenChange, align = "start", className }: MenuProps) {
  const [isOpen, setOpen] = useControllable(open, defaultOpen, onOpenChange);
  const host = useRef<HTMLSpanElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const id = useId();

  useDismiss(isOpen, () => setOpen(false), [host]);

  useEffect(() => {
    if (!isOpen) return;
    const first = list.current?.querySelector<HTMLElement>('[role="menuitem"]:not([aria-disabled="true"])');
    first?.focus();
  }, [isOpen]);

  function close(returnFocus: boolean) {
    setOpen(false);
    if (returnFocus) host.current?.querySelector<HTMLElement>("[data-fgsa-menu-trigger]")?.focus();
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === "Escape") {
      event.preventDefault();
      close(true);
      return;
    }
    if (event.key === "Tab") {
      close(false);
      return;
    }
    handleRovingKeys(event, list.current, "vertical");
  }

  const triggerElement = cloneElement(trigger, {
    "aria-haspopup": "menu",
    "aria-expanded": isOpen,
    "aria-controls": isOpen ? id : undefined,
    "data-fgsa-menu-trigger": "",
    onClick: (event: never) => {
      trigger.props.onClick?.(event);
      setOpen(!isOpen);
    },
  } as Partial<TriggerProps>);

  return (
    <span ref={host} className={cx("fgsa-menu-host", className)}>
      {triggerElement}
      {isOpen ? (
        <div
          ref={list}
          id={id}
          role="menu"
          aria-label={label}
          className={cx("fgsa-popup", "fgsa-menu", align === "end" && "fgsa-popup--end")}
          onKeyDown={onKeyDown}
        >
          {items.map((item) =>
            "separator" in item ? (
              <div key={item.id} role="separator" className="fgsa-menu__sep" />
            ) : (
              <button
                key={item.id}
                type="button"
                role="menuitem"
                tabIndex={-1}
                data-fgsa-item=""
                data-fgsa-disabled={item.disabled ? "true" : undefined}
                aria-disabled={item.disabled || undefined}
                aria-describedby={item.disabled && item.reason ? `${id}-${item.id}-reason` : undefined}
                className={cx("fgsa-menu__item", item.tone === "danger" && "is-danger", item.disabled && "is-disabled")}
                onClick={() => {
                  if (item.disabled) return;
                  close(true);
                  item.onSelect();
                }}
              >
                {item.icon ? <Icon name={item.icon} /> : <span className="fgsa-menu__icon-gap" aria-hidden="true" />}
                <span className="fgsa-menu__text">
                  <span>{item.label}</span>
                  {item.disabled && item.reason ? (
                    <span id={`${id}-${item.id}-reason`} className="fgsa-menu__reason">
                      {item.reason}
                    </span>
                  ) : null}
                </span>
              </button>
            ),
          )}
        </div>
      ) : null}
    </span>
  );
}
