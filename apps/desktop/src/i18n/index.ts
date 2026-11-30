// The desktop app's own strings, one pair of files per area (`<area>.en.ts`, `<area>.zh-TW.ts`).
// Every file that matches the two globs below is picked up; nothing has to be registered. See
// `README.md`. The loader merges the areas per language; keys that `@fgsa/ui` defines still win
// (see `messages.ts`, which does the look-up).

import type { Language } from "@fgsa/ui";

/** A flat dictionary: message key to text. */
export type FlatMessages = Readonly<Record<string, string>>;

interface MessageModule {
  default: FlatMessages;
}

// Vite resolves these at build time; `eager` makes them plain imports, no async loading.
const englishFiles = import.meta.glob<MessageModule>("./*.en.ts", { eager: true });
const chineseFiles = import.meta.glob<MessageModule>("./*.zh-TW.ts", { eager: true });

/** The two dictionaries of one area (`undefined`: that language's file is missing). */
export interface AreaMessages {
  en: FlatMessages | undefined;
  "zh-TW": FlatMessages | undefined;
}

function areaOf(path: string, language: Language): string | null {
  const match = new RegExp(`^\\./(.+)\\.${language}\\.ts$`).exec(path);
  return match?.[1] ?? null;
}

function collect(): Record<string, AreaMessages> {
  const areas: Record<string, AreaMessages> = {};
  const add = (files: Record<string, MessageModule>, language: Language) => {
    for (const [path, module] of Object.entries(files)) {
      const area = areaOf(path, language);
      if (area === null) continue;
      (areas[area] ??= { en: undefined, "zh-TW": undefined })[language] = module.default;
    }
  };
  add(englishFiles, "en");
  add(chineseFiles, "zh-TW");
  return areas;
}

/** Every area found, by name (the part of the file name before `.en.ts` / `.zh-TW.ts`). */
export const areas: Readonly<Record<string, AreaMessages>> = collect();

function merged(language: Language): FlatMessages {
  const all: Record<string, string> = {};
  for (const name of Object.keys(areas).sort()) Object.assign(all, areas[name]?.[language]);
  return all;
}

/** All areas' English strings. */
export const messagesEn: FlatMessages = merged("en");

/** All areas' Taiwan Traditional Chinese strings. */
export const messagesZhTW: FlatMessages = merged("zh-TW");

/** The merged dictionary of a language. */
export const dictionaryOf: Readonly<Record<Language, FlatMessages>> = { en: messagesEn, "zh-TW": messagesZhTW };
