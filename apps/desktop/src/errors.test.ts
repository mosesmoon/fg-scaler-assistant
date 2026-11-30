import { describe, expect, it } from "vitest";
import { api, createTranslator } from "@fgsa/ui";
import { errorMessage } from "./errors";
import { messagesEn, messagesZhTW } from "./messages";

const en = createTranslator("en", { onMissingKey: () => {} });
const zh = createTranslator("zh-TW", { onMissingKey: () => {} });

describe("errorMessage", () => {
  it("translates the message key with the params of the error", () => {
    const error = new api.RpcCallError(api.makeRpcError("busy", { running: "games.scan" }), "mako.install");
    expect(errorMessage(error, en)).toBe("Another change is still running (games.scan)");
    expect(errorMessage(error, zh)).toBe("另一項變更還在進行（games.scan）");
  });

  it("accepts a bare error object as the backend sends it", () => {
    expect(errorMessage(api.makeRpcError("game_running", { game: "steam:1" }), en)).toBe("The game is running. Close it first.");
  });

  it("names a launcher in its own words", () => {
    const error = api.makeRpcError("launcher_must_close", { launcher: "heroic" });
    expect(errorMessage(error, en)).toBe("Heroic has to be closed first");
  });

  it("joins list params and leaves nested objects out", () => {
    const error: api.RpcError = { code: "x", params: { paths: ["/a", "/b"], deep: { a: 1 } }, message_key: "error.not_found" };
    // "{kind}" and "{id}" are missing: they stay visible instead of silently empty
    expect(errorMessage(error, en)).toBe("{kind} {id} was not found");
    const withParams = api.makeRpcError("not_found", { kind: "game", id: "steam:9" });
    expect(errorMessage(withParams, en)).toBe("game steam:9 was not found");
  });

  it("falls back to a sentence with the code when no dictionary has the key", () => {
    const error = api.makeRpcError("shader_failed", { reason: "x" });
    expect(errorMessage(error, en)).toBe("Something went wrong (shader_failed)");
    expect(errorMessage(error, zh)).toBe("發生錯誤（shader_failed）");
  });

  it("prefers the shared dictionary when it has the key", () => {
    const shared = { ...en, has: (key: string) => key === "error.busy", td: () => "from the shared dictionary" };
    expect(errorMessage(api.makeRpcError("busy", { running: "x" }), shared)).toBe("from the shared dictionary");
  });

  it("turns anything else into the internal error", () => {
    expect(errorMessage(new Error("boom"), en)).toBe("An internal error occurred");
    expect(errorMessage("a string from Tauri", en)).toBe("An internal error occurred");
    expect(errorMessage(undefined, en)).toBe("An internal error occurred");
  });

  it("has the same keys in both languages", () => {
    expect(Object.keys(messagesZhTW).sort()).toEqual(Object.keys(messagesEn).sort());
  });
});
