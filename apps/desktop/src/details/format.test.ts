import { describe, expect, it } from "vitest";
import { baseName, formatSize, logLines, problemOf, proxyKey, textKiB } from "./format";

describe("formatSize and names", () => {
  it("writes sizes with binary units", () => {
    expect(formatSize(12)).toBe("12 B");
    expect(formatSize(2048)).toBe("2 KiB");
    expect(formatSize(9 * 1024 * 1024)).toBe("9.0 MiB");
  });
  it("takes the last path segment and the key of a proxy name", () => {
    expect(baseName("/a/b/OptiScaler.log")).toBe("OptiScaler.log");
    expect(proxyKey("dxgi.dll")).toBe("dxgi");
    expect(proxyKey("OptiScaler.asi")).toBe("optiscaler");
    expect(textKiB("")).toBe(1);
    expect(textKiB("x".repeat(64 * 1024))).toBe(64);
  });
});

describe("log lines", () => {
  it("marks the lines that report a problem by their first phrase", () => {
    expect(problemOf("Error: boom")).toBe("error");
    expect(problemOf("shader failed to compile")).toBe("failed");
    expect(problemOf("the network is not running")).toBe("not_running");
    expect(problemOf("a red border appears")).toBe("red_frame");
    expect(problemOf("all fine, no terror here")).toBeNull();
    const lines = logLines("ok\nError: x\r\nlast\n");
    expect(lines.map((line) => line.problem)).toEqual([null, "error", null]);
  });

  it("marks exactly the backend's problem lines when it summarised the log", () => {
    const text = ["HelixSR 3.4.1 starting", "error one", "  failed three  ", "all fine"].join("\n");
    const lines = logLines(text, ["failed three"]);
    expect(lines.map((line) => line.problem)).toEqual([null, null, "failed", null]);
  });
});
