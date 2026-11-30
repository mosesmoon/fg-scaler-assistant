export type Language = "zh-TW" | "en";

export const languages: ReadonlyArray<{ code: Language; nativeName: string }> = [
  { code: "zh-TW", nativeName: "台灣正體中文" },
  { code: "en", nativeName: "English" },
];

/**
 * Maps one locale tag to a supported language, or `undefined` when it is not one we translate.
 * `zh-TW`, `zh_TW`, `zh-Hant`, `zh-Hant-TW`, `zh-HK`, `zh-MO` (any case, `-` or `_`) and a bare `zh` that
 * carries no Simplified marker are Traditional Chinese; `en` and `en-*` are English.
 */
export function matchLanguage(tag: string | null | undefined): Language | undefined {
  if (!tag) return undefined;
  const parts = tag
    .trim()
    .replace(/_/g, "-")
    .replace(/[.@].*$/, "") // "zh_TW.UTF-8", "en_US@euro"
    .toLowerCase()
    .split("-");
  const base = parts[0];
  if (base === "zh") {
    const rest = parts.slice(1);
    if (rest.includes("hant") || rest.includes("tw") || rest.includes("hk") || rest.includes("mo")) return "zh-TW";
    return undefined; // zh-CN, zh-Hans, zh-SG and a bare "zh": Simplified is not translated in v1
  }
  if (base === "en") return "en";
  return undefined;
}

/**
 * The language to use for a list of preferred locale tags (defaults to `navigator.languages`): the first
 * supported one wins; English otherwise (v1 ships only these two).
 */
export function detectLanguage(preferred?: string | ReadonlyArray<string> | null): Language {
  const list: ReadonlyArray<string> =
    typeof preferred === "string"
      ? [preferred]
      : preferred ?? (typeof navigator !== "undefined" ? (navigator.languages?.length ? navigator.languages : [navigator.language]) : []);
  for (const tag of list) {
    const match = matchLanguage(tag);
    if (match) return match;
  }
  return "en";
}
