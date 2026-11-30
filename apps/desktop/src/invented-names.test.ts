// The fake backend ships inside the bundle (the page uses it outside the desktop shell), and the
// fixtures, tests and harnesses are what screenshots and demos show: they must use invented game
// titles only. This test fails when a well-known real title (or its Steam App ID) shows up in the
// sources of the desktop app or the Decky plugin.

import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";

const REAL_TITLES: ReadonlyArray<string> = [
  "Elden Ring",
  "Cyberpunk 2077",
  "Hades",
  "Baldur's Gate",
  "Fortnite",
  "The Witcher",
  "Starfield",
  "Red Dead Redemption",
  "Hogwarts Legacy",
  "Helldivers",
  "Black Myth",
  "Stardew Valley",
  "God of War",
  "Alan Wake",
  "Monster Hunter",
  "Final Fantasy",
  "Counter-Strike",
  // Steam App IDs of the two titles the fixtures used before.
  "1245620",
  "1091500",
];

const here = resolve(__dirname);
const roots = [here, resolve(here, "../../decky/src")];
const self = resolve(here, "invented-names.test.ts");

function filesUnder(dir: string): string[] {
  const out: string[] = [];
  for (const name of readdirSync(dir)) {
    if (name === "node_modules" || name === "dist") continue;
    const path = join(dir, name);
    if (statSync(path).isDirectory()) out.push(...filesUnder(path));
    else if (/\.(ts|tsx|html|css|json|md)$/.test(name) && path !== self) out.push(path);
  }
  return out;
}

function escape(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

describe("fixtures and tests use invented game titles", () => {
  const pattern = new RegExp(`\\b(${REAL_TITLES.map(escape).join("|")})\\b`, "i");

  it("scans both apps", () => {
    const files = roots.flatMap(filesUnder);
    expect(files.some((file) => file.endsWith("dev-fixture.ts"))).toBe(true);
    expect(files.some((file) => file.includes(join("decky", "src")))).toBe(true);
  });

  it("finds no well-known real title anywhere under apps/desktop/src or apps/decky/src", () => {
    const hits: string[] = [];
    for (const file of roots.flatMap(filesUnder)) {
      readFileSync(file, "utf8")
        .split("\n")
        .forEach((line, index) => {
          const match = pattern.exec(line);
          if (match) hits.push(`${relative(resolve(here, "../.."), file)}:${index + 1}: ${match[0]}`);
        });
    }
    expect(hits).toEqual([]);
  });

  it("would catch one", () => {
    expect(pattern.test('fixtureGame("steam:1", "elden ring")')).toBe(true);
    expect(pattern.test("Neon Harbor Nights")).toBe(false);
  });
});
