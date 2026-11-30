import { describe, expect, it } from "vitest";
import { api, createTranslator } from "@fgsa/ui";
import { clockTime, errorLogEntry, formatLogEntry } from "./activity";

const en = createTranslator("en", { onMissingKey: () => {} });
const zh = createTranslator("zh-TW", { onMissingKey: () => {} });
const now = new Date(2026, 0, 2, 3, 4, 5);

describe("the activity log entries", () => {
  it("formats the time as hours, minutes and seconds", () => {
    expect(clockTime(now)).toBe("03:04:05");
  });

  it("reads a successful method as done, with the game's name", () => {
    const entry = formatLogEntry(
      { type: "log", level: "info", key: "log.scaler.apply.ok", params: { game: "steam:1" } },
      "log-1",
      now,
      en,
      (id) => (id === "steam:1" ? "Thornveil Crown" : undefined),
    );
    expect(entry).toEqual({ id: "log-1", time: "03:04:05", game: "Thornveil Crown", message: "Upscaling changed", level: "info" });
  });

  it("marks a failure as an error and keeps the code as the monospace detail", () => {
    const entry = formatLogEntry(
      { type: "log", level: "error", key: "log.mako.enable.failed", params: { game: "steam:2", code: "game_running" } },
      "log-2",
      now,
      zh,
    );
    expect(entry.level).toBe("error");
    expect(entry.detail).toBe("game_running");
    expect(entry.game).toBe("steam:2");
    expect(entry.message).toBe("開啟 MAKO 失敗");
    // a key of a newer backend reads as the method
    const newer = formatLogEntry({ type: "log", level: "error", key: "log.future.thing.failed", params: { code: "busy" } }, "log-5", now, zh);
    expect(newer.message).toBe("future.thing 失敗（busy）");
  });

  it("uses the shared dictionary once it has the key", () => {
    const shared = { ...en, has: (key: string) => key === "log.games.scan.ok", td: (key: string) => `translated ${key}` };
    const entry = formatLogEntry({ type: "log", level: "info", key: "log.games.scan.ok", params: {} }, "log-3", now, shared);
    expect(entry.message).toBe("translated log.games.scan.ok");
    expect(entry.game).toBeUndefined();
  });

  it("makes an entry from an error that is not a log event", () => {
    const entry = errorLogEntry(api.makeRpcError("busy", { running: "x" }, "details"), "log-4", now, en);
    expect(entry).toMatchObject({ level: "error", detail: "details", message: "Another change is still running (x)." });
  });
});
