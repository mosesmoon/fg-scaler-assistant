import { describe, expect, it, vi } from "vitest";
import { makeMsg } from "../i18n";
import { liveOf } from "../live";
import { emptyPoll, installBackend, makeGame, makoGame } from "../test/fixtures";
import type { GameDto, RuntimePoll } from "../types";
import { POLL_MS, startWatching, stopWatching, toastFor, watchGameStart, WATCH_SECONDS, type ToastText } from "./startToast";

const upscaled = (overrides: Partial<GameDto> = {}) =>
  makoGame({
    id: "steam:1001",
    display_title: "Neon Run",
    upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "lite_lossy", proxy_dll: "dxgi.dll", legacy_variant: false },
    ...overrides,
  });

const makoLive = (game: string): RuntimePoll["mako"][number] => ({
  game,
  pids: [1],
  summary: {
    state: "live",
    phase: "active",
    profile: "test",
    frame_generation: { state: "active", mode: { mode: "fixed", multiplier: 3 }, model: "mako_fg", flow_scale: 0.75, performance_mode: false, ultra_performance: false, gpu_headroom_percent: null },
    scaling: null,
    layers: { vkbasalt: false, zink: false, alsa: false },
    pending: [],
    error: null,
  },
});

const scalerLive = (game: string, headline: RuntimePoll["upscaler"][number]["status"]["headline"]): RuntimePoll["upscaler"][number] => ({
  game,
  backend: "fsr4:lite_lossy",
  status: { headline, tone: "good", lines: [], notes: [], pids: [1] },
});

const fsr = { kind: "fsr", choice: { Fsr4: "lite_lossy" } } as const;

/** A fake clock: sleeping moves time forward. */
function clock() {
  let now = 0;
  return {
    now: () => now,
    sleep: async (ms: number) => {
      now += ms;
    },
    seconds: () => now / 1000,
  };
}

function backend(game: GameDto, polls: RuntimePoll[], overlay = true) {
  let index = 0;
  return installBackend({
    "settings.get": () => ({ language: null, theme: "auto", overlay, helixsr_folder: null, fsr4_pack: "auto", accepted_warnings: [], component_roots: [], helixsr_roots: [], first_run_done: true }),
    "games.list": () => [game],
    "games.get": () => game,
    "runtime.poll": () => polls[Math.min(index++, polls.length - 1)] ?? emptyPoll(),
  });
}

describe("the toast sentence", () => {
  const msg = makeMsg("en");
  it("says both slots loaded, in one line", () => {
    const game = upscaled();
    const live = liveOf(msg, game, { ...emptyPoll(), mako: [makoLive(game.id)], upscaler: [scalerLive(game.id, { kind: "loaded", upscaler: fsr })] });
    expect(toastFor(msg, game, live, false)).toEqual({ title: "Neon Run", body: "Frame generation MAKO FG · Fixed ×3 · Upscaling FSR 4.1 Lite Lossy — both loaded", problem: false });
  });

  it("is in Traditional Chinese when the language is", () => {
    const game = upscaled();
    const zh = makeMsg("zh-TW");
    const live = liveOf(zh, game, { ...emptyPoll(), mako: [makoLive(game.id)], upscaler: [scalerLive(game.id, { kind: "loaded", upscaler: fsr })] });
    expect(toastFor(zh, game, live, false)?.body).toContain("都已載入");
    expect(toastFor(zh, game, live, false)?.body).toContain("補幀");
    expect(toastFor(zh, game, live, false)?.body).toContain("升頻");
  });

  it("says nothing yet while something is missing, and reports it at the end", () => {
    const game = upscaled();
    const poll = { ...emptyPoll(), mako: [makoLive(game.id)], upscaler: [scalerLive(game.id, { kind: "not_loaded_yet", upscaler: fsr, select: "dlss_fsr_or_xess" })] };
    const live = liveOf(msg, game, poll);
    expect(toastFor(msg, game, live, false)).toBeNull();
    const last = toastFor(msg, game, live, true);
    expect(last?.problem).toBe(true);
    expect(last?.body).toContain("Upscaling is not loaded yet.");
    expect(last?.body).toContain("select DLSS, FSR or XeSS");
  });

  it("names MAKO when it did not load", () => {
    const game = upscaled();
    const live = liveOf(msg, game, emptyPoll());
    expect(toastFor(msg, game, live, true)?.body).toContain("MAKO did not load");
  });
});

describe("watching a game start", () => {
  it("shows one toast as soon as both are loaded", async () => {
    const game = upscaled();
    const loaded = { ...emptyPoll(), mako: [makoLive(game.id)], upscaler: [scalerLive(game.id, { kind: "loaded", upscaler: fsr })] };
    backend(game, [emptyPoll(), loaded]);
    const toasts: ToastText[] = [];
    const time = clock();
    expect(await watchGameStart(1001, { toast: (toast) => toasts.push(toast), ...time })).toBe("toasted");
    expect(toasts).toHaveLength(1);
    expect(toasts[0]?.problem).toBe(false);
    expect(time.seconds()).toBe((POLL_MS * 2) / 1000); // two polls
  });

  it("polls for up to 90 seconds and then reports what is missing", async () => {
    const game = upscaled();
    backend(game, [{ ...emptyPoll(), mako: [makoLive(game.id)], upscaler: [scalerLive(game.id, { kind: "not_loaded_yet", upscaler: fsr, select: "amd_fsr" })] }]);
    const toasts: ToastText[] = [];
    const time = clock();
    expect(await watchGameStart(1001, { toast: (toast) => toasts.push(toast), ...time })).toBe("toasted");
    expect(toasts).toHaveLength(1);
    expect(toasts[0]?.problem).toBe(true);
    expect(toasts[0]?.body).toContain("select AMD FSR");
    expect(time.seconds()).toBeGreaterThanOrEqual(WATCH_SECONDS);
    expect(time.seconds()).toBeLessThan(WATCH_SECONDS + POLL_MS / 1000 + 1);
  });

  it("shows nothing when the setting is off", async () => {
    const game = upscaled();
    const transport = backend(game, [emptyPoll()], false);
    const toasts: ToastText[] = [];
    expect(await watchGameStart(1001, { toast: (toast) => toasts.push(toast), ...clock() })).toBe("off");
    expect(toasts).toEqual([]);
    expect(transport.calls.some((call) => call.method === "runtime.poll")).toBe(false);
  });

  it("shows nothing for an app that is not one of our games, or one with nothing set up", async () => {
    const game = makeGame({ id: "steam:1001" });
    backend(game, [emptyPoll()]);
    expect(await watchGameStart(555, { toast: () => undefined, ...clock() })).toBe("unknown");
    expect(await watchGameStart(1001, { toast: () => undefined, ...clock() })).toBe("nothing");
  });

  it("only watches for what is set up: MAKO alone", async () => {
    const game = makoGame({ id: "steam:1001", display_title: "Solo" });
    backend(game, [{ ...emptyPoll(), mako: [makoLive(game.id)] }]);
    const toasts: ToastText[] = [];
    await watchGameStart(1001, { toast: (toast) => toasts.push(toast), ...clock() });
    expect(toasts[0]?.body).toBe("Frame generation MAKO FG · Fixed ×3 — loaded");
  });

  it("finds a game by the shortcut that starts it", async () => {
    const game = upscaled({ id: "heroic:legendary:abc", badges: [{ kind: "shortcut", source: "shortcut:2147483650", write_target: true, flatpak: false }] });
    backend(game, [{ ...emptyPoll(), mako: [makoLive(game.id)], upscaler: [scalerLive(game.id, { kind: "loaded", upscaler: fsr })] }]);
    const toasts: ToastText[] = [];
    expect(await watchGameStart(2147483650, { toast: (toast) => toasts.push(toast), ...clock() })).toBe("toasted");
  });

  it("stops when the game ends", async () => {
    const game = upscaled();
    backend(game, [emptyPoll()]);
    const signal = { aborted: false };
    const toasts: ToastText[] = [];
    const time = clock();
    const sleep = async (ms: number) => {
      await time.sleep(ms);
      signal.aborted = true; // the game ended during the first wait
    };
    expect(await watchGameStart(1001, { toast: (toast) => toasts.push(toast), sleep, now: time.now, signal })).toBe("stopped");
    expect(toasts).toEqual([]);
  });

  it("keeps one watch per app: a second start replaces the first, and stopWatching ends it", async () => {
    const game = upscaled();
    backend(game, [emptyPoll()]);
    const toasts: ToastText[] = [];
    vi.useFakeTimers();
    try {
      const first = startWatching(1001, (toast) => toasts.push(toast));
      const second = startWatching(1001, (toast) => toasts.push(toast));
      stopWatching(1001);
      await vi.advanceTimersByTimeAsync(POLL_MS + 10);
      await Promise.all([first, second]);
    } finally {
      vi.useRealTimers();
    }
    expect(toasts).toEqual([]);
  });
});
