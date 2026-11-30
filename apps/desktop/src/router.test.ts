import { describe, expect, it } from "vitest";
import { hashFor, parseHash, resolveRoute, tabRoutes } from "./router";

describe("the hash router", () => {
  it("parses the four tabs and the guide", () => {
    for (const route of [...tabRoutes, "first-run"] as const) {
      expect(parseHash(`#/${route}`).route).toBe(route);
    }
    expect(parseHash("#/games/").route).toBe("games");
    expect(parseHash("#games").route).toBe("games");
  });

  it("reads the query", () => {
    const { route, params } = parseHash("#/updates?action=update-all&x=1");
    expect(route).toBe("updates");
    expect(params.get("action")).toBe("update-all");
    expect(params.get("x")).toBe("1");
  });

  it("builds hashes that parse back", () => {
    expect(hashFor("tools")).toBe("#/tools");
    expect(hashFor("updates", { action: "update-all" })).toBe("#/updates?action=update-all");
    expect(parseHash(hashFor("updates", { a: "b c" })).params.get("a")).toBe("b c");
  });

  it("shows the games page for an empty or unknown hash", () => {
    expect(resolveRoute("", false).route).toBe("games");
    expect(resolveRoute("#/nowhere", false).route).toBe("games");
  });

  it("opens the guide instead of the games page on the first run, but honours an explicit route", () => {
    expect(resolveRoute("", true).route).toBe("first-run");
    expect(resolveRoute("#/nowhere", true).route).toBe("first-run");
    expect(resolveRoute("#/settings", true).route).toBe("settings");
  });
});
