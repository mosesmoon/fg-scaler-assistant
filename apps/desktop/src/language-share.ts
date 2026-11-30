// The overlay is a second window of the same app and has no backend access of its own. The main
// window leaves the saved language in the webview's storage (shared by both windows) so the
// overlay speaks it too; when the language follows the system nothing is stored and both windows
// detect it the same way.

import { matchLanguage, type Language } from "@fgsa/ui";

const KEY = "fgsa.language";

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

/** The language the main window saved, if any. */
export function sharedLanguage(): Language | undefined {
  try {
    return matchLanguage(window.localStorage.getItem(KEY));
  } catch {
    return undefined;
  }
}
