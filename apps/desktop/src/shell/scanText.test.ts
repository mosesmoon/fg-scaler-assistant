import { describe, expect, it } from "vitest";
import { createTranslator } from "@fgsa/ui";
import { scanStepText } from "./scanText";

const en = createTranslator("en", { onMissingKey: () => {} });
const zh = createTranslator("zh-TW", { onMissingKey: () => {} });
const progress = (text_key: string) => ({ type: "progress" as const, task_id: "t", stage: "x", done: 1, total: 5, text_key });

describe("the scan's step text", () => {
  it("says which library the scan reads, from the backend's stage", () => {
    expect(scanStepText({ phase: "scan", progress: progress("progress.games.scan.steam") }, en)).toBe("Reading the Steam library…");
    expect(scanStepText({ phase: "scan", progress: progress("progress.games.scan.layouts") }, zh)).toBe("正在檢查遊戲資料夾…");
  });

  it("falls back to the general sentence before the first event, and names the sync after the scan", () => {
    expect(scanStepText({ phase: "scan", progress: null }, en)).toBe("Scanning Steam, Heroic and Lutris…");
    expect(scanStepText({ phase: "scan", progress: progress("progress.games.scan.newer") }, en)).toBe("Scanning Steam, Heroic and Lutris…");
    expect(scanStepText({ phase: "sync", progress: progress("progress.games.scan.done") }, en)).toBe("Updating MAKO profiles…");
  });
});
