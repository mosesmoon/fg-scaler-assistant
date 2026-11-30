// The panel's texts. Own strings live in `decky.en.ts` / `decky.zh-TW.ts` (same keys and placeholders in
// both; `i18n.test.ts` checks it); labels that `@fgsa/ui` already has (`slot.*`, `status.*`, `dialog.*`,
// `setting.*`, ...) are taken from its dictionaries, and so are the texts of the backend's keys
// (`error.<code>`, `progress.*`, `backend.<id>`, `component.<key>`), shared with the desktop app. An
// error that has to be worded differently in Game Mode has a `decky.error.<code>` text, which wins.

import { api, dictionaries, format, type Language, type Params } from "@fgsa/ui";
import { createStore, readStored, useStore, writeStored } from "../store/createStore";
import deckyEn from "./decky.en";
import deckyZhTW from "./decky.zh-TW";

export type { Language, Params };

/** What the user chose for the language: follow Steam (default) or one language. */
export type LanguagePreference = "steam" | Language;

export const own: Readonly<Record<Language, Readonly<Record<string, string>>>> = { en: deckyEn, "zh-TW": deckyZhTW };

const LANGUAGE_KEY = "fgsa:language";

function storedPreference(): LanguagePreference {
  const value = readStored(LANGUAGE_KEY);
  return value === "en" || value === "zh-TW" ? value : "steam";
}

/** The language setting of the panel (kept in the page's local storage; Steam's language is the default). */
export const languagePreferenceStore = createStore<LanguagePreference>(storedPreference());
/** Steam's own language, mapped to one of ours (set at start-up). */
export const steamLanguageStore = createStore<Language>("en");

export function setLanguagePreference(preference: LanguagePreference): void {
  writeStored(LANGUAGE_KEY, preference === "steam" ? null : preference);
  languagePreferenceStore.set(preference);
}

export function effectiveLanguage(): Language {
  const preference = languagePreferenceStore.get();
  return preference === "steam" ? steamLanguageStore.get() : preference;
}

/** The language in use; components that call it render again when it changes. */
export function useLanguage(): Language {
  const preference = useStore(languagePreferenceStore);
  const steam = useStore(steamLanguageStore);
  return preference === "steam" ? steam : preference;
}

/** Whether a key has a text (own files first, then `@fgsa/ui`). */
export function hasMessage(key: string, language: Language = effectiveLanguage()): boolean {
  return own[language][key] !== undefined || dictionaries[language][key] !== undefined;
}

/** A text for a key. A key nobody knows reads as itself, so a gap is visible. */
export function translate(key: string, params?: Params, language: Language = effectiveLanguage()): string {
  const text =
    own[language][key] ?? dictionaries[language][key] ?? own.en[key] ?? dictionaries.en[key] ?? key;
  return format(text, params, language);
}

export type Msg = ((key: string, params?: Params) => string) & { language: Language; has: (key: string) => boolean };

/** A `msg` function for a language, for code outside React (flows, the game-start toast). */
export function makeMsg(language: Language = effectiveLanguage()): Msg {
  const fn = ((key: string, params?: Params) => translate(key, params, language)) as Msg;
  fn.language = language;
  fn.has = (key) => hasMessage(key, language);
  return fn;
}

/** `const msg = useMsg(); msg("decky.tab.games")`. */
export function useMsg(): Msg {
  return makeMsg(useLanguage());
}

// ---- errors ------------------------------------------------------------------------------------

type Flat = Record<string, string | number | boolean>;

/** Placeholder values from an error's `params`: scalars as they are, lists joined, objects left out. */
function flatten(params: Record<string, unknown>, msg: Pick<Msg, "has">, text: (key: string) => string): Flat {
  const flat: Flat = {};
  for (const [key, value] of Object.entries(params)) {
    if (typeof value === "string") {
      flat[key] = key === "launcher" && msg.has(`launcher.${value}`) ? text(`launcher.${value}`) : value;
    } else if (typeof value === "number" || typeof value === "boolean") {
      flat[key] = value;
    } else if (Array.isArray(value) && value.every((item) => typeof item === "string" || typeof item === "number")) {
      flat[key] = value.join(", ");
    }
  }
  return flat;
}

/**
 * The text for an error: the translation of its `message_key` (the panel's Game Mode wording
 * `decky.<message_key>` first) with its `params` as placeholders. An error with no translation reads
 * "Something went wrong (<code>)", so the code is never lost.
 */
export function errorText(error: unknown, language: Language = effectiveLanguage()): string {
  const rpc = error instanceof api.RpcCallError ? error : api.toRpcError(error);
  const has = (key: string) => hasMessage(key, language);
  const params = flatten(rpc.params, { has }, (key) => translate(key, undefined, language));
  const gameMode = `decky.${rpc.message_key}`;
  if (has(gameMode)) return translate(gameMode, params, language);
  if (has(rpc.message_key)) return translate(rpc.message_key, params, language);
  return translate("error.fallback", { code: rpc.code }, language);
}

/** `const errorMessage = useErrorMessage(); errorMessage(error)`. */
export function useErrorMessage(): (error: unknown) => string {
  const language = useLanguage();
  return (error) => errorText(error, language);
}
