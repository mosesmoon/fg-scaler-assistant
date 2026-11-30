import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

// One word per thing: the interface says "graphics card" / 「顯示卡」, never "GPU".
const here = dirname(fileURLToPath(import.meta.url));
const dirs = [here, join(here, "../../../../apps/desktop/src/i18n"), join(here, "../../../../apps/decky/src/i18n")];

describe("interface wording", () => {
  it('says "graphics card" / 「顯示卡」 instead of "GPU" in every message file', () => {
    const found: string[] = [];
    for (const dir of dirs) {
      for (const name of readdirSync(dir)) {
        if (!name.endsWith(".ts") || name.endsWith(".test.ts")) continue;
        readFileSync(join(dir, name), "utf8")
          .split("\n")
          .forEach((line, i) => {
            const text = line.trim();
            if (text.startsWith("//") || text.startsWith("*") || text.startsWith("/*")) return;
            if (/GPUs?(?![A-Za-z])/.test(text.replace(/^"[^"]*":/, ""))) found.push(`${name}:${i + 1}`);
          });
      }
    }
    expect(found).toEqual([]);
  });
});
