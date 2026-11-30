// The overlay is a second window of the same app and has no backend access of its own. The main
// window leaves the saved language in the webview's storage (shared by both windows) so the
// overlay speaks it too; when the language follows the system nothing is stored and both windows
// detect it the same way.

import { matchLanguage, type Language } from "@fgsa/ui";

const KEY = "fgsa.language";
const SYSTEM_KEY = "fgsa.systemLanguage";

/** Remembers the language for the overlay (`null`: follow the system). */
export function shareLanguage(language: string | null | undefined): void {
  try {
    const lang = matchLanguage(language ?? undefined);
    if (lang) window.localStorage.setItem(KEY, lang);
    else window.localStorage.removeItem(KEY);
  } catch {
    // storage is blocked: the overlay detects the language itself
  }
}

/** Remembers the desktop's own language (from the Rust side) for the overlay. */
export function shareSystemLanguage(locale: string | null | undefined): void {
  try {
    const lang = matchLanguage(locale ?? undefined);
    if (lang) window.localStorage.setItem(SYSTEM_KEY, lang);
    else window.localStorage.removeItem(SYSTEM_KEY);
  } catch {
    // storage is blocked: the overlay detects the language itself
  }
}

/** The language the main window saved, if any: the user's choice, else the desktop's language. */
export function sharedLanguage(): Language | undefined {
  try {
    return matchLanguage(window.localStorage.getItem(KEY)) ?? matchLanguage(window.localStorage.getItem(SYSTEM_KEY));
  } catch {
    return undefined;
  }
}
