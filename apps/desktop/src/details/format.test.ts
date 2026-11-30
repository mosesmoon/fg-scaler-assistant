import { describe, expect, it } from "vitest";
import { baseName, formatSize, logLines, problemOf, proxyKey, summarizeHelixLog, textKiB } from "./format";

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

  it("summarises a helixsr.log: version, wave size and the last four distinct problems", () => {
    const text = [
      "HelixSR 3.4.1 starting",
      "wave size: network kernels wave32",
      "error one",
      "error one",
      "error two",
      "failed three",
      "failed four",
      "failed five",
    ].join("\n");
    const summary = summarizeHelixLog(text);
    expect(summary.version).toBe("3.4.1");
    expect(summary.wave).toBe(32);
    expect(summary.problems.map((problem) => problem.line)).toEqual(["error two", "failed three", "failed four", "failed five"]);
    expect(summarizeHelixLog("nothing here").wave).toBeNull();
  });
});
