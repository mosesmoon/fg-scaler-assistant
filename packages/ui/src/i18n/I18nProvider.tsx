import { createContext, useContext, useMemo, type ReactNode } from "react";
import { detectLanguage, type Language } from "./detect";
import { createTranslator, type TFunction, type Translator, type TranslatorOptions } from "./translator";

const defaultTranslator = createTranslator("en");
const I18nContext = createContext<Translator>(defaultTranslator);

export interface I18nProviderProps {
  /** The language to show. Omit to detect it from `navigator.languages`. */
  language?: Language;
  /** Passed to the translator, e.g. to route missing-key reports somewhere other than the console. */
  onMissingKey?: TranslatorOptions["onMissingKey"];
  children: ReactNode;
}

/** Provides `t()` to the tree. Without a provider the components speak English. */
export function I18nProvider({ language, onMissingKey, children }: I18nProviderProps) {
  const resolved = language ?? detectLanguage();
  const translator = useMemo(() => createTranslator(resolved, { onMissingKey }), [resolved, onMissingKey]);
  return <I18nContext.Provider value={translator}>{children}</I18nContext.Provider>;
}

/** The translate function: `const t = useT(); t("action.cancel")`. */
export function useT(): TFunction {
  return useContext(I18nContext).t;
}

/** The whole translator: language, `t`, the dynamic-key `td` and `has`. */
export function useI18n(): Translator {
  return useContext(I18nContext);
}
