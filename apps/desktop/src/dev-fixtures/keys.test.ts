// The fake backend sends only the progress keys the real one can send, so what the screens show
// in the browser (and in tests) is the real text, not the generic "Working…".

import { describe, expect, it } from "vitest";
import { api } from "@fgsa/ui";
import { createDevTransport } from "../dev-fixture";

const sources = import.meta.glob(["./*.ts", "../dev-fixture.ts", "../upscale/fakeBackend.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const known = new Set<string>([...api.PROGRESS_KEYS, "progress.generic"]);

describe("the fake backend's progress events", () => {
  it("name only keys of PROGRESS_KEYS in literals", () => {
    const unknown: string[] = [];
    for (const [path, text] of Object.entries(sources)) {
      if (path.endsWith(".test.ts")) continue;
      for (const match of text.matchAll(/"(progress\.[a-z_.]+)"/g)) if (!known.has(match[1] as string)) unknown.push(`${path}: ${match[1]}`);
    }
    expect(unknown).toEqual([]);
  });

  it("send known keys while scanning", async () => {
    const transport = createDevTransport({ scanDelayMs: 0 });
    const keys: string[] = [];
    transport.subscribe((event) => {
      if (event.type === "progress") keys.push(event.text_key);
    });
    await transport.call("games.scan", { task_id: "t" });
    expect(keys.length).toBeGreaterThan(0);
    expect(keys.filter((key) => !known.has(key))).toEqual([]);
  });
});
