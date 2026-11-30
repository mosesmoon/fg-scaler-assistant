// What a game card shows, worked out from a `GameDto` without any React: the slots, the status
// line, the stripe, the meta line, the live status of a running game and the default sort order.

import type { api, CardStripe, LiveItem, SlotState, StatusKind } from "@fgsa/ui";
import type { MessageFunction } from "../messages";

type Game = api.GameDto;
type UpscaleSlot = Game["upscaling"];
type WorkKind = Extract<Game["status"], { kind: "working" }>["operation"];
type UpdateInfo = NonNullable<api.ResultOf<"scaler.info">["update"]>;
type RuntimePoll = api.ResultOf<"runtime.poll">;

/** What the two slots of a card show. */
export interface SlotView {
  state: SlotState;
  value?: string;
  reason?: string;
  progress?: number;
}

/** The operation a card is busy with (from the backend's status or from an action of this page). */
export interface Busy {
  operation: WorkKind;
  progress: number | null;
  /** The step's text, when the backend sent one. */
  text?: string;
}

/** The work shown on a card: the backend's `working` status first, then the page's own. */
export function busyOf(game: Game, local: Busy | undefined): Busy | undefined {
  if (game.status.kind === "working") return { operation: game.status.operation, progress: game.status.progress, ...(local?.text ? { text: local.text } : {}) };
  return local;
}

/** Name of what the upscaling slot holds (`FSR 4.1 Lite Lossy`); `undefined` when nothing. */
export function upscalerName(slot: UpscaleSlot, msg: MessageFunction): string | undefined {
  const id = backendIdOf(slot);
  if (id === null) return slot.kind === "opti_scaler" ? msg("games.sr.fsr4Plain") : undefined;
  const key = `backend.${id}`;
  const text = msg(key);
  return text === key ? id : text;
}

const HELIX_WAYS: Record<Extract<UpscaleSlot, { kind: "helix_sr" }>["install"], string> = {
  scaler: "helixsr:scaler",
  opti_scaler: "helixsr:optiscaler",
  dlss: "helixsr:dlss",
  direct: "helixsr:direct",
};

/** The backend id of an installed upscaler (named with the shared `backend.<id>` texts); `null` when it has none. */
export function backendIdOf(slot: UpscaleSlot): string | null {
  switch (slot.kind) {
    case "opti_scaler":
      if (slot.upscaler === "fsr3") return "fsr3";
      if (slot.upscaler === "opti_helix") return "opti_helix";
      return slot.variant ? `fsr4:${slot.variant}` : null;
    case "helix_sr":
      return HELIX_WAYS[slot.install] ?? null;
    case "anr_fg":
      return "anr_fg";
    default:
      return null;
  }
}

/** The frame-generation slot. */
export function fgSlot(game: Game, msg: MessageFunction, busy: Busy | undefined): SlotView {
  const slot = game.frame_generation;
  if (busy && busy.operation === "applying" && slot.kind === "off") return { state: "installing", ...(busy.progress === null ? {} : { progress: busy.progress }) };
  switch (slot.kind) {
    case "off":
      return { state: "off" };
    case "mako": {
      const summary = slot.summary;
      const model = msg(`games.fgModel.${summary.model}`);
      if (summary.paused) return { state: "off", value: msg("games.slot.fg.paused", { model }) };
      const mode = summary.adaptive
        ? summary.target_fps === null
          ? msg("games.fgMode.adaptiveRefresh")
          : msg("games.fgMode.adaptive", { target: summary.target_fps })
        : msg("games.fgMode.fixed", { multiplier: summary.multiplier });
      return { state: "on", value: msg("games.slot.fg.value", { model, mode }) };
    }
    case "wrapper_without_profile":
      return { state: "off", value: msg("games.slot.fg.noProfile") };
    case "profile_only":
      return { state: "off", value: msg("games.slot.fg.profileOnly") };
  }
}

/** The upscaling slot. */
export function srSlot(game: Game, msg: MessageFunction, busy: Busy | undefined): SlotView {
  const slot = game.upscaling;
  const name = upscalerName(slot, msg);
  if (busy && busy.operation !== "applying") {
    return { state: "installing", ...(name ? { value: name } : {}), ...(busy.progress === null ? {} : { progress: busy.progress }) };
  }
  switch (slot.kind) {
    case "none":
      return { state: "off" };
    case "unavailable":
      return { state: "unavailable", reason: msg(`upscaleBlock.${slot.reason}`) };
    case "foreign":
      return { state: "external", value: msg("games.slot.sr.external", { what: msg(`games.foreignKind.${slot.install}`) }) };
    default:
      return { state: "on", ...(name ? { value: name } : {}) };
  }
}

/** What the status line says. */
export interface StatusView {
  kind: StatusKind;
  tool?: string;
  operation?: string;
  percent?: number;
  label?: string;
  reason?: string;
}

/** What a card says it is doing before (or without) a progress event of its own (`@fgsa/ui` texts). */
const WORK_STEP: Record<WorkKind, string> = {
  installing: "progress.scaler.apply.start",
  removing: "progress.scaler.uninstall.start",
  updating: "progress.scaler.update.start",
  repairing: "progress.scaler.repair.start",
  taking_over: "progress.tools.takeover.start",
  applying: "progress.mako.enable.start",
};

/**
 * The one status the card's line shows: working, needs repair, another tool's install, update
 * available, unavailable, then the MAKO leftovers and "not set up" (UIUX 4.3). `null` when there
 * is nothing to say (a configured game).
 */
export function statusView(game: Game, msg: MessageFunction, busy: Busy | undefined, update: UpdateInfo | null | undefined): StatusView | null {
  if (busy) {
    return {
      kind: "working",
      operation: msg(`work.${busy.operation}`),
      ...(busy.progress === null ? {} : { percent: Math.round(busy.progress) }),
      reason: busy.text ?? msg(WORK_STEP[busy.operation]),
    };
  }
  const status = game.status;
  switch (status.kind) {
    case "needs_repair": {
      const first = game.issues[0];
      const more = game.issues.length - 1;
      const text = first ? msg(`issue.${first}`) + (more > 0 ? ` ${msg("games.status.moreIssues", { count: more })}` : "") : undefined;
      return { kind: "needsRepair", ...(text ? { reason: text } : {}) };
    }
    case "foreign_install":
      return { kind: "foreignInstall", tool: msg(`foreign.${status.tool}`), reason: msg("games.status.foreignHint") };
    case "update_available":
      return {
        kind: "updateAvailable",
        reason: update ? msg("games.status.updateFromTo", { from: update.from, to: update.to }) : msg(`updateReason.${status.reason}`),
      };
    case "unavailable":
      return status.reason === "library_offline"
        ? { kind: "libraryOffline" }
        : { kind: "unavailable", label: msg(`unavailable.${status.reason}`) };
    default:
      break;
  }
  if (game.frame_generation.kind === "wrapper_without_profile") return { kind: "noProfile" };
  if (game.frame_generation.kind === "profile_only") return { kind: "profileOnly" };
  if (status.kind === "not_configured") return { kind: "notSetUp" };
  return null;
}

/** The left-edge stripe. */
export function stripeOf(game: Game): CardStripe {
  switch (game.status.kind) {
    case "needs_repair":
      return "repair";
    case "foreign_install":
      return "foreign";
    case "update_available":
      return "update";
    default:
      return game.running ? "running" : "none";
  }
}

/** A library that is not connected, or a game nothing can be done with, is faded. */
export function isDimmed(game: Game): boolean {
  return game.status.kind === "unavailable" || (game.upscaling.kind === "unavailable" && game.frame_generation.kind === "off");
}

/** The pieces of the meta line: API, built-in upscalers (with DLSS frame generation). */
export function metaText(game: Game, msg: MessageFunction): string[] {
  const parts: string[] = [];
  if (game.api) parts.push(msg(`games.api.${game.api}`));
  const upscalers = game.builtin_upscalers.map((upscaler) => msg(`games.builtin.${upscaler}`));
  if (game.dlss_frame_generation) upscalers.push(msg("games.builtin.dlssFg"));
  parts.push(upscalers.length > 0 ? msg("games.builtin.some", { list: upscalers.join(msg("common.listSeparator")) }) : msg("games.builtin.none"));
  return parts;
}

/** The names of the anti-cheat vendors, comma separated. */
export function antiCheatNames(game: Game, msg: MessageFunction): string {
  return game.anti_cheat.map((vendor) => msg(`games.ac.${vendor}`)).join(msg("common.listSeparator"));
}

/** The Steam App ID of a Steam entry (`steam:910001` gives `910001`). */
export function steamAppId(game: Game): string | undefined {
  const entry = game.badges.find((badge) => badge.kind === "steam");
  const match = entry ? /^steam:(\d+)$/.exec(entry.source) : null;
  return match?.[1];
}

/** The game needs the user's attention (repair, update, another tool's install). */
export function needsAttention(game: Game): boolean {
  return ["needs_repair", "update_available", "foreign_install"].includes(game.status.kind);
}

/** The group a game sorts into by default: attention, working, running, set up, can upscale, other. */
export function sortGroup(game: Game): number {
  if (needsAttention(game)) return 0;
  if (game.status.kind === "working") return 1;
  if (game.running) return 2;
  if (game.status.kind === "configured") return 3;
  if (game.can_upscale && game.status.kind !== "unavailable") return 4;
  return 5;
}

export type SortMode = "attention" | "name";

/** A copy of the list in the chosen order; names compare by stroke count in Chinese. */
export function sortGames(games: ReadonlyArray<Game>, mode: SortMode, language: string): Game[] {
  const collator = new Intl.Collator(language === "zh-TW" ? "zh-TW-u-co-stroke" : language, { numeric: true, sensitivity: "base" });
  const byName = (a: Game, b: Game) => collator.compare(a.display_title, b.display_title) || a.id.localeCompare(b.id);
  const list = [...games];
  if (mode === "name") return list.sort(byName);
  return list.sort((a, b) => sortGroup(a) - sortGroup(b) || byName(a, b));
}

// ---- the live status of a running game ---------------------------------------------------------

type MakoView = RuntimePoll["mako"][number] | undefined;
type ScalerView = RuntimePoll["upscaler"][number] | undefined;

function fgModeText(mode: api.MakoFgMode, msg: MessageFunction): string {
  switch (mode.mode) {
    case "fixed":
      return msg("games.live.mode.fixed", { multiplier: mode.multiplier ?? 2 });
    case "adaptive_refresh":
      return msg("games.live.mode.adaptiveRefresh", { max: mode.max_multiplier ?? 2 });
    case "adaptive":
      return mode.target_fps === null
        ? msg("games.live.mode.adaptiveNoTarget", { max: mode.max_multiplier ?? 2 })
        : msg("games.live.mode.adaptive", { target: mode.target_fps, max: mode.max_multiplier ?? 2 });
  }
}

/** Name of the upscaler a live headline is about. */
function liveUpscalerName(label: api.ScalerUpscalerLabel, msg: MessageFunction): string {
  const id =
    label.kind === "helix_sr"
      ? HELIX_WAYS[label.way]
      : label.choice === "Fsr3"
        ? "fsr3"
        : label.choice === "OptiHelix"
          ? "opti_helix"
          : `fsr4:${label.choice.Fsr4}`;
  const key = `backend.${id}`;
  const text = msg(key);
  return text === key ? id : text;
}

/**
 * What the running game really has loaded (UIUX 4.3): MAKO's state, the upscaler's headline and
 * the OptiScaler / HelixSR lines, each as a check, a clock ("not loaded yet" with its next step)
 * or a cross. Empty when the runtime event says nothing about the game.
 */
export function liveItems(mako: MakoView, scaler: ScalerView, msg: MessageFunction): LiveItem[] {
  const items: LiveItem[] = [];
  if (mako) {
    const summary = mako.summary;
    if (summary.state === "not_loaded") {
      items.push({ concept: "fg", result: "notLoaded", text: msg("games.live.makoNotLoaded"), hint: msg("games.live.makoNotLoadedHint") });
    } else if (summary.state === "waiting_for_state") {
      items.push({ concept: "fg", result: "waiting", text: msg("games.live.makoWaiting") });
    } else if (summary.error) {
      items.push({ concept: "fg", result: "notLoaded", text: msg("games.live.makoError", { error: summary.error }) });
    } else if (summary.frame_generation.state === "active") {
      items.push({ concept: "fg", result: "loaded", text: msg("games.live.makoRunning", { mode: fgModeText(summary.frame_generation.mode, msg) }) });
    } else {
      items.push({ concept: "fg", result: "loaded", text: msg("games.live.makoFgOff") });
    }
    if (summary.state === "live" && summary.pending.length > 0) {
      items.push({ result: "waiting", text: msg("games.live.pending", { count: summary.pending.length }) });
    }
  }
  if (scaler) {
    const headline = scaler.status.headline;
    if (headline.kind === "loaded") {
      items.push({ concept: "sr", result: "loaded", text: msg("games.live.upscalerLoaded", { name: liveUpscalerName(headline.upscaler, msg) }) });
    } else if (headline.kind === "not_loaded_yet") {
      items.push({
        concept: "sr",
        result: "waiting",
        text: msg("games.live.upscalerInstalled", { name: liveUpscalerName(headline.upscaler, msg) }),
        hint: msg(`games.live.select.${headline.select}`),
      });
    } else if (headline.kind === "installed") {
      items.push({ concept: "sr", result: "waiting", text: msg("games.live.upscalerInstalled", { name: liveUpscalerName(headline.upscaler, msg) }) });
    }
    if (headline.kind === "loaded" || headline.kind === "not_loaded_yet") {
      for (const line of scaler.status.lines) {
        if (line.kind.kind === "wave_size") continue;
        const what = msg(`games.live.what.${line.kind.kind}`);
        const file = "name" in line.kind ? line.kind.name : null;
        items.push(
          line.active
            ? { result: "loaded", text: file ? msg("games.live.fileLoaded", { what, file }) : msg("games.live.fileLoadedPlain", { what }) }
            : { result: "waiting", text: msg("games.live.fileWaiting", { what }) },
        );
      }
    }
  }
  return items;
}
