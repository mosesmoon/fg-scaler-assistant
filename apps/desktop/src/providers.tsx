import { useEffect, useState, type ReactNode } from "react";
import { I18nProvider, ThemeProvider, matchLanguage, type ThemePreference } from "@fgsa/ui";
import { shareLanguage } from "./language-share";
import { systemTheme } from "./platform";

/**
 * The theme to give `ThemeProvider`: the saved choice, with `auto` resolved from the system. The
 * webview's `prefers-color-scheme` follows the desktop; where the toolkit can say it more
 * reliably (the `system_theme` command) that answer wins, and it is asked again when the window
 * gains focus. Outside Tauri `auto` is left to `prefers-color-scheme`.
 */
export function useThemePreference(saved: ThemePreference): ThemePreference {
  const [system, setSystem] = useState<"dark" | "light" | null>(null);
  useEffect(() => {
    let alive = true;
    const refresh = () => {
      void systemTheme().then((theme) => {
        if (alive) setSystem(theme);
      });
    };
    refresh();
    window.addEventListener("focus", refresh);
    const query = typeof window.matchMedia === "function" ? window.matchMedia("(prefers-color-scheme: dark)") : null;
    query?.addEventListener("change", refresh);
    return () => {
      alive = false;
      window.removeEventListener("focus", refresh);
      query?.removeEventListener("change", refresh);
    };
  }, []);
  return saved === "auto" ? (system ?? "auto") : saved;
}

/** Theme and language providers for the saved settings (`null` language: detect from the system). */
export function Providers({
  theme,
  language,
  children,
}: {
  theme: ThemePreference;
  language: string | null | undefined;
  children: ReactNode;
}) {
  const resolved = useThemePreference(theme);
  const lang = matchLanguage(language ?? undefined);
  useEffect(() => {
    document.documentElement.lang = lang ?? "en";
  }, [lang]);
  // Only a saved choice is shared with the overlay window; the first render has no settings yet.
  useEffect(() => {
    if (language !== undefined) shareLanguage(language);
  }, [language]);
  return (
    <I18nProvider {...(lang ? { language: lang } : {})}>
      <ThemeProvider theme={resolved} backdrop>
        {children}
      </ThemeProvider>
    </I18nProvider>
  );
}
