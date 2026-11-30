// Each RPC method of the fake backend must be owned by exactly one area's fixture file.
// Otherwise the file that loads last silently replaces the other's answer.
import { api } from "@fgsa/ui";
import type { DevFixture, DevFixtureContext } from "../dev-fixture";
import { fixtureGame } from "../dev-fixture";

const modules = import.meta.glob<{ default: DevFixture }>(["./*.ts", "!./*.test.ts"], { eager: true });

describe("area fixtures of the fake backend", () => {
  it("never define the same method in two areas", () => {
    const owners = new Map<string, string>();
    const clashes: string[] = [];
    for (const [path, module] of Object.entries(modules)) {
      if (path.endsWith(".test.ts")) continue;
      const context: DevFixtureContext = {
        transport: api.mockTransport({}),
        games: [fixtureGame("steam:1", "Game One")],
        getSettings: () => ({}) as api.SettingsDto,
      };
      for (const method of Object.keys(module.default(context))) {
        const owner = owners.get(method);
        if (owner) clashes.push(`${method}: ${owner} and ${path}`);
        else owners.set(method, path);
      }
    }
    expect(clashes).toEqual([]);
  });
});
