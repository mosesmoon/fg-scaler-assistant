// The game-start notification (UIUX 4.12, Game Mode): when a game starts, watch what it has loaded for
// up to 90 seconds and tell the user in one Steam toast whether frame generation and upscaling loaded.
// There is no overlay window under gamescope, so this replaces it. Driven by Steam's app lifetime
// notifications and `runtime.poll` (as the old plugin did, only the poll is every 3 seconds).

import { getClient } from "../backend/client";
import { makeMsg, type Msg } from "../i18n";
import { liveOf, slotNames, type GameLive } from "../live";
import { findGame } from "../selection";
import { steamGameId } from "../steam/steam";
import type { GameDto } from "../types";

export const WATCH_SECONDS = 90;
export const POLL_MS = 3000;

export interface ToastText {
  title: string;
  body: string;
  /** Something did not load (or not yet): the toast is a warning. */
  problem: boolean;
}

/** The toast for what is loaded; `final` is the end of the watch (what is still missing is reported). */
export function toastFor(msg: Msg, game: GameDto, live: GameLive, final: boolean): ToastText | null {
  const concepts = [live.fg, live.sr].filter((entry): entry is NonNullable<typeof entry> => entry !== null);
  if (concepts.length === 0) return null;
  const names = slotNames(msg, game);
  const allLoaded = concepts.every((entry) => entry.result === "loaded");
  if (allLoaded) {
    const parts = [
      live.fg && names.fg ? `${msg("slot.fgFull")} ${names.fg}` : null,
      live.sr && names.sr ? `${msg("slot.srFull")} ${names.sr}` : null,
    ].filter(Boolean);
    return { title: game.display_title, body: msg(concepts.length > 1 ? "decky.toast.bothLoaded" : "decky.toast.oneLoaded", { summary: parts.join(" · ") }), problem: false };
  }
  if (!final) return null;
  const lines: string[] = [];
  if (live.fg && live.fg.result !== "loaded") lines.push(msg("decky.toast.makoNotLoaded"));
  if (live.sr && live.sr.result === "waiting") lines.push(msg("decky.toast.srWaiting", { hint: live.sr.hint ?? "" }).trim());
  else if (live.sr && live.sr.result === "notLoaded") lines.push(msg("decky.toast.srNotLoaded"));
  return { title: game.display_title, body: lines.join("\n"), problem: true };
}

export interface WatchDeps {
  toast: (toast: ToastText) => void;
  sleep?: (ms: number) => Promise<void>;
  now?: () => number;
  signal?: { aborted: boolean };
}

const defaults = () => ({
  sleep: (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)),
  now: () => Date.now(),
});

/** What a watch did: `toasted`, or why it did not (`off`: the setting, `unknown`: not a game of ours, `nothing`: nothing of ours set up, `stopped`). */
export type WatchResult = "toasted" | "off" | "unknown" | "nothing" | "stopped";

/** Watches one game start. */
export async function watchGameStart(appId: number, deps: WatchDeps): Promise<WatchResult> {
  const { toast, signal } = deps;
  const sleep = deps.sleep ?? defaults().sleep;
  const now = deps.now ?? defaults().now;
  const client = getClient();
  const msg = () => makeMsg();
  try {
    const settings = await client.call("settings.get");
    if (!settings.overlay) return "off";
    const games = await client.call("games.list", {});
    const known = findGame(games, steamGameId(appId));
    if (!known) return "unknown";
    // The list is from the last scan: ask for the game as it is now.
    let game = known;
    try {
      game = await client.call("games.get", { id: known.id });
    } catch {
      // the list's copy will do
    }
    const none = liveOf(msg(), game, undefined);
    if (!none.fg && !none.sr) return "nothing";

    const started = now();
    for (;;) {
      await sleep(POLL_MS);
      if (signal?.aborted) return "stopped";
      const final = now() - started >= WATCH_SECONDS * 1000;
      let live: GameLive;
      try {
        live = liveOf(msg(), game, await client.call("runtime.poll"));
      } catch {
        return "stopped"; // the backend went away: nothing to report
      }
      const text = toastFor(msg(), game, live, final);
      if (text) {
        toast(text);
        return "toasted";
      }
      if (final) return "stopped";
    }
  } catch {
    return "stopped";
  }
}

// ---- one watch per app ---------------------------------------------------------------------------

const watches = new Map<number, { aborted: boolean }>();

/** Starts the watch for a game that started (a watch of the same app that is still running is replaced). */
export function startWatching(appId: number, toast: WatchDeps["toast"]): Promise<WatchResult> {
  const previous = watches.get(appId);
  if (previous) previous.aborted = true;
  const signal = { aborted: false };
  watches.set(appId, signal);
  return watchGameStart(appId, { toast, signal }).finally(() => {
    if (watches.get(appId) === signal) watches.delete(appId);
  });
}

/** The game ended: its watch stops. */
export function stopWatching(appId: number): void {
  const watch = watches.get(appId);
  if (watch) watch.aborted = true;
  watches.delete(appId);
}
