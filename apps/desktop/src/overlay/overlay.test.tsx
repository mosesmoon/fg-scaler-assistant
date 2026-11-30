import { act, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { demoPayload, type OverlayBridge } from "./bridge";
import { overlayItems, upscalerName, type OverlayPayload } from "./lines";
import { OverlayApp } from "./OverlayApp";

describe("upscalerName", () => {
  it("names FSR variants, FSR 3 and HelixSR", () => {
    expect(upscalerName({ kind: "fsr", choice: { Fsr4: "lite_lossy" } })).toBe("FSR 4.1 Lite Lossy");
    expect(upscalerName({ kind: "fsr", choice: { Fsr4: "exact" } })).toBe("FSR 4.1 Exact");
    expect(upscalerName({ kind: "fsr", choice: "Fsr3" })).toBe("FSR 3");
    expect(upscalerName({ kind: "fsr", choice: "OptiHelix" })).toBe("HelixSR");
    expect(upscalerName({ kind: "helix_sr", way: "dlss", version: "2.0" })).toBe("HelixSR 2.0");
    expect(upscalerName({ kind: "helix_sr", way: "dlss", version: null })).toBe("HelixSR");
    expect(upscalerName(undefined)).toBeUndefined();
    expect(upscalerName({ kind: "other" })).toBeUndefined();
  });
});

describe("overlayItems", () => {
  const payload = (lines: OverlayPayload["lines"], tone: OverlayPayload["tone"] = "normal"): OverlayPayload => ({
    game: "g",
    title: "Game",
    tone,
    seconds: 10,
    lines,
  });

  it("writes MAKO's mode and the upscaler's next step", () => {
    const items = overlayItems(demoPayload, "en");
    expect(items).toEqual([
      { concept: "fg", result: "loaded", text: "MAKO FG adaptive 120 FPS (up to ×3)" },
      {
        concept: "sr",
        result: "waiting",
        text: "FSR 4.1 Lite Lossy installed",
        hint: "Select DLSS, FSR or XeSS in the game's graphics settings; it loads after that.",
      },
    ]);
    expect(overlayItems(demoPayload, "zh-TW")[1]?.hint).toBe("在遊戲的畫面設定選擇 DLSS、FSR 或 XeSS 後才會載入。");
  });

  it("covers every kind of row", () => {
    const rows = overlayItems(
      payload([
        { concept: "fg", result: "loaded", kind: "mako_loaded", params: { mode: "fixed", multiplier: 3 } },
        { concept: "fg", result: "loaded", kind: "mako_loaded", params: { mode: "adaptive_refresh", max_multiplier: 4 } },
        { concept: "fg", result: "loaded", kind: "mako_loaded", params: { mode: "inactive" } },
        { concept: "fg", result: "loaded", kind: "mako_loaded", params: {} },
        { concept: "fg", result: "waiting", kind: "mako_waiting", params: {} },
        { concept: "fg", result: "notLoaded", kind: "mako_not_loaded", params: {} },
        { concept: "sr", result: "loaded", kind: "upscaler_loaded", params: { upscaler: { kind: "fsr", choice: "Fsr3" } } },
        { concept: "sr", result: "notLoaded", kind: "upscaler_not_loaded", params: {} },
      ]),
      "en",
    );
    expect(rows.map((row) => row.text)).toEqual([
      "MAKO FG ×3",
      "MAKO FG adaptive to the display (up to ×4)",
      "MAKO running (frame generation is off)",
      "MAKO FG running",
      "MAKO loaded, waiting for the game",
      "MAKO did not load",
      "FSR 3 loaded",
      "Upscaler did not load",
    ]);
    expect(rows[5]?.hint).toBeDefined();
    expect(rows[6]?.hint).toBeUndefined();
    expect(rows[7]?.hint).toBeDefined();
  });

  it("ignores an unknown in-game option instead of showing its key", () => {
    const [row] = overlayItems(
      payload([{ concept: "sr", result: "waiting", kind: "upscaler_waiting", params: { select: "something_new" } }]),
      "en",
    );
    expect(row?.hint).toBeUndefined();
  });
});

function fakeBridge(payload: OverlayPayload | null) {
  let replace: ((next: OverlayPayload) => void) | undefined;
  const bridge: OverlayBridge & { ready: ReturnType<typeof vi.fn>; close: ReturnType<typeof vi.fn> } = {
    getPayload: async () => payload,
    onPayload: async (handler) => {
      replace = handler;
      return () => {};
    },
    ready: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
  };
  return { bridge, replace: (next: OverlayPayload) => replace?.(next) };
}

describe("OverlayApp", () => {
  beforeEach(() => {
    window.localStorage.clear();
    window.localStorage.setItem("fgsa.language", "en");
  });
  afterEach(() => vi.useRealTimers());

  it("draws nothing without a payload", async () => {
    const { bridge } = fakeBridge(null);
    render(<OverlayApp bridge={bridge} />);
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(bridge.ready).not.toHaveBeenCalled();
  });

  it("draws the card, reports its height and closes the window when the countdown ends", async () => {
    const { bridge } = fakeBridge({ ...demoPayload, seconds: 1 });
    render(<OverlayApp bridge={bridge} />);
    const card = await screen.findByRole("status");
    expect(card).toHaveAccessibleName("Game start notice");
    expect(card).toHaveTextContent("Sample Game");
    expect(card).toHaveTextContent("MAKO FG adaptive 120 FPS (up to ×3)");
    expect(card).toHaveTextContent("FSR 4.1 Lite Lossy installed");
    await waitFor(() => expect(bridge.ready).toHaveBeenCalledTimes(1));
    expect(bridge.close).not.toHaveBeenCalled();
    await waitFor(() => expect(bridge.close).toHaveBeenCalledTimes(1), { timeout: 3000 });
  });

  it("draws the warning variant as an alert", async () => {
    const { bridge } = fakeBridge({
      game: "g",
      title: "Stuck Game",
      tone: "warning",
      seconds: 15,
      lines: [{ concept: "fg", result: "notLoaded", kind: "mako_not_loaded", params: {} }],
    });
    render(<OverlayApp bridge={bridge} />);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Stuck Game");
    expect(alert).toHaveTextContent("Nothing has loaded after 90 seconds");
    expect(alert).toHaveTextContent("MAKO did not load");
  });

  it("speaks the language the main window saved", async () => {
    window.localStorage.setItem("fgsa.language", "zh-TW");
    const { bridge } = fakeBridge(demoPayload);
    render(<OverlayApp bridge={bridge} />);
    const card = await screen.findByRole("status");
    expect(card).toHaveTextContent("FSR 4.1 Lite Lossy 已安裝");
  });

  it("redraws, and reports the height again, when a newer card replaces the one on display", async () => {
    const { bridge, replace } = fakeBridge(demoPayload);
    render(<OverlayApp bridge={bridge} />);
    await screen.findByText("Sample Game");
    await waitFor(() => expect(bridge.ready).toHaveBeenCalledTimes(1));
    act(() => replace({ ...demoPayload, title: "Another Game" }));
    expect(await screen.findByText("Another Game")).toBeInTheDocument();
    await waitFor(() => expect(bridge.ready).toHaveBeenCalledTimes(2));
  });
});
