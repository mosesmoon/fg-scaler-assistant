import { forwardRef, type InputHTMLAttributes } from "react";
import { useT } from "../i18n";
import { Icon } from "./Icon";
import "./SearchField.css";
import { cx } from "./util";

export interface SearchFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange" | "type" | "size"> {
  value: string;
  onChange: (value: string) => void;
  /** Text shown while empty. */
  placeholder?: string;
  /** Accessible name; defaults to the translated "Search games". */
  label?: string;
  /** Keyboard hint shown at the right while empty, e.g. "Ctrl F". */
  shortcut?: string;
}

/** Search box with a search icon, a shortcut hint, a clear button when it has text, and Escape to clear. */
export const SearchField = forwardRef<HTMLInputElement, SearchFieldProps>(function SearchField(
  { value, onChange, placeholder, label, shortcut, className, onKeyDown, ...rest },
  ref,
) {
  const t = useT();
  return (
    <div className={cx("fgsa-search", className)} role="search">
      <Icon name="search" />
      <input
        {...rest}
        ref={ref}
        type="search"
        className="fgsa-search__input"
        value={value}
        placeholder={placeholder}
        aria-label={label ?? t("filter.search.label")}
        aria-keyshortcuts={shortcut ? shortcut.replace(/\s+/g, "+") : undefined}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          onKeyDown?.(event);
          if (!event.defaultPrevented && event.key === "Escape" && value !== "") {
            event.preventDefault();
            event.stopPropagation();
            onChange("");
          }
        }}
      />
      {value !== "" ? (
        <button type="button" className="fgsa-search__clear" aria-label={t("action.clear")} onClick={() => onChange("")}>
          <Icon name="x" size="sm" />
        </button>
      ) : shortcut ? (
        <kbd className="fgsa-search__kbd" aria-hidden="true">
          {shortcut}
        </kbd>
      ) : null}
    </div>
  );
});
