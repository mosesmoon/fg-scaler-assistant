import { describe, expect, it } from "vitest";
import { en as uiEn } from "@fgsa/ui";
import { areas, messagesEn, messagesZhTW } from "./index";

/** Index of the brace that closes the one opened at `open`, or -1. */
function closing(text: string, open: number): number {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    if (text[i] === "{") depth += 1;
    else if (text[i] === "}" && --depth === 0) return i;
  }
  return -1;
}

/**
 * The placeholder names of a message: `{name}` and the argument of `{count, plural, ...}`,
 * including the placeholders inside the plural branches (the branches' own text is not one).
 */
function placeholders(text: string): string[] {
  const names = new Set<string>();
  const scan = (source: string) => {
    for (let i = 0; i < source.length; i += 1) {
      if (source[i] !== "{") continue;
      const end = closing(source, i);
      if (end < 0) return;
      const inner = source.slice(i + 1, end);
      const simple = /^\s*([A-Za-z_]\w*)\s*$/.exec(inner);
      const plural = /^\s*([A-Za-z_]\w*)\s*,\s*plural\s*,([\s\S]*)$/.exec(inner);
      if (simple) names.add(simple[1] ?? "");
      if (plural) {
        names.add(plural[1] ?? "");
        const rest = plural[2] ?? "";
        for (let j = 0; j < rest.length; j += 1) {
          if (rest[j] !== "{") continue;
          const stop = closing(rest, j);
          if (stop < 0) break;
          scan(rest.slice(j + 1, stop));
          j = stop;
        }
      }
      i = end;
    }
  };
  scan(text);
  return [...names].sort();
}

const names = Object.keys(areas).sort();

describe("the area files of the app's strings", () => {
  it("finds the shell's own strings and the panel areas", () => {
    for (const area of ["shell", "upscale", "mako", "details", "logs"]) expect(names).toContain(area);
  });

  it.each(names)("%s has both language files", (area) => {
    expect(areas[area]?.en, `${area}.en.ts`).toBeDefined();
    expect(areas[area]?.["zh-TW"], `${area}.zh-TW.ts`).toBeDefined();
  });

  it.each(names)("%s has the same keys in both languages", (area) => {
    const en = Object.keys(areas[area]?.en ?? {}).sort();
    const zh = Object.keys(areas[area]?.["zh-TW"] ?? {}).sort();
    expect(zh).toEqual(en);
  });

  it.each(names)("%s has the same {placeholders} in both languages", (area) => {
    const en = areas[area]?.en ?? {};
    const zh = areas[area]?.["zh-TW"] ?? {};
    for (const key of Object.keys(en)) {
      expect(placeholders(zh[key] ?? ""), `placeholders of ${key}`).toEqual(placeholders(en[key] ?? ""));
    }
  });

  it("defines no key in two areas", () => {
    const owner = new Map<string, string>();
    const clashes: string[] = [];
    for (const area of names) {
      for (const language of ["en", "zh-TW"] as const) {
        for (const key of Object.keys(areas[area]?.[language] ?? {})) {
          const first = owner.get(key);
          if (first !== undefined && first !== area) clashes.push(`${key}: ${first} and ${area}`);
          owner.set(key, first ?? area);
        }
      }
    }
    expect(clashes).toEqual([]);
  });

  it("defines no key that @fgsa/ui has (the backend's keys and the shared labels live there)", () => {
    const shared = uiEn as Record<string, string>;
    expect(Object.keys(messagesEn).filter((key) => key in shared)).toEqual([]);
  });

  it("merges every area into one dictionary per language", () => {
    const total = names.reduce((sum, area) => sum + Object.keys(areas[area]?.en ?? {}).length, 0);
    expect(Object.keys(messagesEn)).toHaveLength(total);
    expect(Object.keys(messagesZhTW).sort()).toEqual(Object.keys(messagesEn).sort());
  });
});

describe("placeholders()", () => {
  it("reads simple and plural placeholders", () => {
    expect(placeholders("{page} is not built yet")).toEqual(["page"]);
    expect(placeholders("no placeholders")).toEqual([]);
    expect(placeholders("{count, plural, =0 {None} one {# game of {owner}} other {# games}}")).toEqual(["count", "owner"]);
  });

  it("tells a mismatch", () => {
    expect(placeholders("{a} and {b}")).not.toEqual(placeholders("{a} und {c}"));
  });
});
