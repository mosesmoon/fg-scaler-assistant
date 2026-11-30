// Every message key the panel's code names exists in both languages (in this area's files or in
// `@fgsa/ui`), and this area defines nothing that the code does not use.

import { describe, expect, it } from "vitest";
import { api, en, zhTW } from "@fgsa/ui";
import upscaleEn from "../i18n/upscale.en";
import upscaleZh from "../i18n/upscale.zh-TW";

const sources = import.meta.glob(["./*.ts", "./*.tsx", "../panels/UpscalePanel.tsx"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const files = Object.entries(sources).filter(([path]) => !/\.test\.tsx?$/.test(path) && !path.endsWith("testing.tsx") && !path.endsWith("harness.tsx"));

const literal = /"((?:upscale|action|banner|concept|dialog|issue|foreign|launcher|mako|plan|power|reason|slot|status|tag|work|common|upscaleBlock|setting|error)\.[A-Za-z0-9_.-]+)"/g;
const used = new Set<string>();
const methods = new Set(Object.keys(api.methodInfo));
for (const [, text] of files) for (const match of text.matchAll(literal)) if (!methods.has(match[1] as string)) used.add(match[1] as string);

const ui = { en: en as Record<string, string>, "zh-TW": zhTW as Record<string, string> };
const own = { en: upscaleEn as Record<string, string>, "zh-TW": upscaleZh as Record<string, string> };

describe("message keys of the upscaling panel", () => {
  it("found a good number of keys in the code", () => {
    expect(used.size).toBeGreaterThan(150);
  });

  it.each(["en", "zh-TW"] as const)("every key the code names has a text in %s", (language) => {
    const missing = [...used].filter((key) => !(key in own[language]) && !(key in ui[language]));
    // `error.*` keys the code names belong to the shell's files.
    expect(missing.filter((key) => !key.startsWith("error."))).toEqual([]);
  });

  it("defines no key of its own that @fgsa/ui already has, and none the code never names", () => {
    const clashes = Object.keys(own.en).filter((key) => key in ui.en);
    expect(clashes).toEqual([]);
    // Keys built from a table of literals are found above; this catches texts nobody shows.
    const unused = Object.keys(own.en).filter((key) => !used.has(key) && key !== "upscale.panel.name");
    expect(unused).toEqual([]);
  });
});
