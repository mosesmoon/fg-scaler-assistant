// How the app's own strings are looked up. The strings themselves live in `i18n/<area>.en.ts` and
// `i18n/<area>.zh-TW.ts` (see `i18n/README.md`; the shell's own are the `shell` area). Keys that
// `@fgsa/ui` defines win over them. The texts of the keys the backend sends (`error.*`, `log.*`,
// `progress.*`, `backend.*`, `helixsr.known_issue.*`, `hx_fg.setting.*`) are in `@fgsa/ui`.

import { format, useI18n, type Language, type Params } from "@fgsa/ui";
import { dictionaryOf, messagesEn, messagesZhTW } from "./i18n";

export { messagesEn, messagesZhTW };

/** A key of the merged area files (every area's keys; the areas are found at build time). */
export type MessageKey = string;

/** Looks a key up in the merged area files; `undefined` when there is none. */
export function lookupMessage(language: Language, key: string, params?: Params): string | undefined {
  const text = dictionaryOf[language][key];
  return text === undefined ? undefined : format(text, params, language);
}

/** `msg("startup.scan")`: the app's own strings for the current language. */
export type MessageFunction = (key: MessageKey, params?: Params) => string;

/**
 * The app's strings (`startup.*`, `fatal.*`, `overlay.*`, every area's keys) for the language of the
 * provider. A key that `@fgsa/ui` defines is answered by `@fgsa/ui`; a key nobody knows reads as itself.
 */
export function useMessages(): MessageFunction {
  const i18n = useI18n();
  return (key, params) => (i18n.has(key) ? i18n.td(key, params) : (lookupMessage(i18n.language, key, params) ?? key));
}
