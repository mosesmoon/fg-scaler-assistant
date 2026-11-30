import { type Language } from "./detect";
import { en } from "./en";
import { format, type Params } from "./translate";
import { zhTW } from "./zh-TW";

/** Every key of the English dictionary: the typed keys of `t()`. */
export type TranslationKey = keyof typeof en;

export type Dictionary = Readonly<Record<string, string>>;

export const dictionaries: Readonly<Record<Language, Dictionary>> = { en, "zh-TW": zhTW };

/** `t("slot.off")`, `t("topbar.updateAll", { count: 3 })`. Keys are checked against the English dictionary. */
export type TFunction = (key: TranslationKey, params?: Params) => string;

/** For keys that arrive as data (the backend sends `setting.<id>.label`, `shader.<id>.label`, ...). */
export type DynamicTFunction = (key: string, params?: Params) => string;

export interface Translator {
  language: Language;
  t: TFunction;
  /** Like `t`, for keys known only at run time. A missing key returns the key itself. */
  td: DynamicTFunction;
  /** Whether `key` exists in the current language (without falling back). */
  has: (key: string) => boolean;
}

export interface TranslatorOptions {
  /** Called once per missing key. The default warns on the console in development builds only. */
  onMissingKey?: (key: string, language: Language) => void;
}

function isDevelopment(): boolean {
  try {
    return Boolean(import.meta.env?.DEV);
  } catch {
    return false;
  }
}

/**
 * A translator for one language. A key missing from that language falls back to English (and is reported
 * once); a key missing everywhere comes back as the key text so the gap is visible on screen.
 */
export function createTranslator(language: Language, options: TranslatorOptions = {}): Translator {
  const primary = dictionaries[language];
  const reported = new Set<string>();
  const report =
    options.onMissingKey ??
    ((key: string, lang: Language) => {
      if (isDevelopment()) console.warn(`[fgsa-ui] missing translation "${key}" for ${lang}`);
    });

  const td: DynamicTFunction = (key, params) => {
    let message = primary[key];
    if (message === undefined) {
      if (!reported.has(key)) {
        reported.add(key);
        report(key, language);
      }
      message = en[key as TranslationKey];
    }
    return format(message ?? key, params, language);
  };

  return {
    language,
    t: td as TFunction,
    td,
    has: (key) => primary[key] !== undefined,
  };
}
