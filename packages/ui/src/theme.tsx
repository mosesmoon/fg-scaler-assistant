import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useState,
  type HTMLAttributes,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { cx } from "./components/util";

/** What the user picked: follow the desktop (`auto`) or force one. */
export type ThemePreference = "auto" | "dark" | "light";
/** What is actually applied. */
export type ResolvedTheme = "dark" | "light";

export const THEME_ATTRIBUTE = "data-fgsa-theme";

/** `auto` follows the system colour scheme; `dark` and `light` are taken as given. */
export function resolveTheme(preference: ThemePreference, systemPrefersDark: boolean): ResolvedTheme {
  if (preference === "auto") return systemPrefersDark ? "dark" : "light";
  return preference;
}

const DARK_QUERY = "(prefers-color-scheme: dark)";

function readPrefersDark(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return true;
  return window.matchMedia(DARK_QUERY).matches;
}

/** Whether the system asks for a dark colour scheme (dark when it cannot be asked). Updates live. */
export function usePrefersDark(): boolean {
  const [dark, setDark] = useState(readPrefersDark);
  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return undefined;
    const query = window.matchMedia(DARK_QUERY);
    const onChange = () => setDark(query.matches);
    onChange();
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, []);
  return dark;
}

/** The theme to apply for a preference, following `prefers-color-scheme` when it is `auto`. */
export function useResolvedTheme(preference: ThemePreference = "auto"): ResolvedTheme {
  const prefersDark = usePrefersDark();
  return resolveTheme(preference, prefersDark);
}

const ThemeContext = createContext<ResolvedTheme>("dark");

/** The theme applied by the nearest `ThemeProvider` (dark without one). */
export function useTheme(): ResolvedTheme {
  return useContext(ThemeContext);
}

export interface ThemeProviderProps extends Omit<HTMLAttributes<HTMLDivElement>, "children"> {
  /** `auto` (default) follows the system. The Decky panel passes `dark`. */
  theme?: ThemePreference;
  /** `decky` enlarges the type one step for the quick-access panel. */
  density?: "desktop" | "decky";
  /** Paint the window background with the three soft glows (the desktop app does, Decky does not). */
  backdrop?: boolean;
  children: ReactNode;
}

/**
 * The wrapper element every component must live in: it carries the token custom properties
 * (`.fgsa-root`) and `data-fgsa-theme="dark|light"`. All the CSS of the package is scoped to it.
 */
export function ThemeProvider({
  theme = "auto",
  density = "desktop",
  backdrop = false,
  className,
  children,
  ...rest
}: ThemeProviderProps) {
  const resolved = useResolvedTheme(theme);
  return (
    <ThemeContext.Provider value={resolved}>
      <div
        {...rest}
        className={cx("fgsa-root", backdrop && "fgsa-root--backdrop", density === "decky" && "fgsa-root--decky", className)}
        {...{ [THEME_ATTRIBUTE]: resolved }}
      >
        {children}
      </div>
    </ThemeContext.Provider>
  );
}

/**
 * Renders children into a fresh element at the end of `document.body` that carries the same wrapper class
 * and theme, so tokens and CSS keep applying outside the app's root (dialogs, toasts).
 */
export function Portal({ children, className }: { children: ReactNode; className?: string }) {
  const theme = useTheme();
  const [container, setContainer] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => {
    const el = document.createElement("div");
    el.className = "fgsa-root fgsa-portal";
    document.body.appendChild(el);
    setContainer(el);
    return () => {
      el.remove();
      setContainer(null);
    };
  }, []);
  useLayoutEffect(() => {
    if (!container) return;
    container.setAttribute(THEME_ATTRIBUTE, theme);
    container.className = cx("fgsa-root", "fgsa-portal", className);
  }, [container, theme, className]);
  return container ? createPortal(children, container) : null;
}
