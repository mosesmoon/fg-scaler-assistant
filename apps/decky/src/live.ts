// What a running game has actually loaded, worked out from `runtime.poll` (shown on the games page
// and used by the game-start toast).

import type { api } from "@fgsa/ui";
import type { Msg } from "./i18n";
import { backendName, fgSlot, srSlot } from "./labels";
import { isGame } from "./selection";
import type { GameDto, MakoRuntimeView, RuntimePoll, ScalerRuntimeView } from "./types";

export type LiveResult = "loaded" | "waiting" | "notLoaded";

export interface ConceptLive {
  result: LiveResult;
  /** "MAKO FG ×3", "FSR 4.1 Lite Lossy loaded". */
  text: string;
  /** What the user has to do next ("select DLSS, FSR or XeSS in the game"). */
  hint?: string;
}

export interface GameLive {
  fg: ConceptLive | null;
  sr: ConceptLive | null;
}

/** Whether this game is expected to have frame generation (MAKO) loaded. */
export function expectsFrameGeneration(game: GameDto): boolean {
  return game.frame_generation.kind === "mako";
}

/** Whether this game is expected to have an upscaler of ours loaded. */
export function expectsUpscaler(game: GameDto): boolean {
  const kind = game.upscaling.kind;
  return kind === "opti_scaler" || kind === "helix_sr" || kind === "anr_fg";
}

type MakoLive = Extract<api.MakoRuntimeSummary, { state: "live" }>;

function makoText(msg: Msg, live: MakoLive): string {
  const fg = live.frame_generation;
  const model = fg.state === "active" && fg.model === "lsfg" ? msg("decky.fgmodel.lsfg") : msg("decky.fgmodel.mako_fg");
  if (fg.state !== "active") return `${model} · ${msg("decky.fg.paused")}`;
  const mode = fg.mode;
  if (mode.mode === "fixed") return `${model} ${msg("decky.fg.times", { x: mode.multiplier ?? "?" })}`;
  if (mode.mode === "adaptive_refresh") return `${model} · ${msg("decky.fg.adaptive")} ${msg("decky.fg.upTo", { x: mode.max_multiplier ?? "?" })}`;
  const target = mode.target_fps ? msg("decky.fg.adaptiveTarget", { fps: mode.target_fps }) : msg("decky.fg.adaptive");
  return `${model} · ${target}`;
}

function makoLive(msg: Msg, view: MakoRuntimeView | undefined): ConceptLive {
  const summary = view?.summary;
  if (!summary || summary.state === "not_loaded") return { result: "notLoaded", text: msg("decky.live.makoNotLoaded") };
  if (summary.state === "waiting_for_state") return { result: "waiting", text: msg("decky.live.makoWaiting") };
  if (summary.phase === "active") return { result: "loaded", text: makoText(msg, summary) };
  if (summary.phase === "failed") return { result: "notLoaded", text: msg("decky.live.makoNotLoaded") };
  return { result: "waiting", text: msg("decky.live.makoWaiting") };
}

const SELECT_HINT: Record<api.ScalerInGameOption, string> = {
  dlss_fsr_or_xess: "upscale.hint.selectInGame",
  dlss: "upscale.hint.selectDlss",
  amd_fsr: "upscale.hint.selectFsr",
};

function scalerName(msg: Msg, game: GameDto, label: api.ScalerUpscalerLabel | undefined): string {
  if (label?.kind === "helix_sr") return backendName(msg, "helixsr:scaler");
  if (label?.kind === "fsr") {
    const choice = label.choice;
    if (choice === "Fsr3") return backendName(msg, "fsr3");
    if (choice === "OptiHelix") return backendName(msg, "opti_helix");
    return backendName(msg, `fsr4:${choice.Fsr4}`);
  }
  return srSlot(msg, game).value ?? "";
}

function scalerLive(msg: Msg, game: GameDto, view: ScalerRuntimeView | undefined): ConceptLive {
  const headline = view?.status.headline;
  if (!headline) return { result: "waiting", text: srSlot(msg, game).value ?? "" };
  switch (headline.kind) {
    case "loaded":
      return { result: "loaded", text: msg("decky.live.srLoaded", { name: scalerName(msg, game, headline.upscaler) }) };
    case "not_loaded_yet":
      return {
        result: "waiting",
        text: msg("decky.live.srWaiting", { name: scalerName(msg, game, headline.upscaler) }),
        hint: msg(SELECT_HINT[headline.select]),
      };
    case "running_without":
      return { result: "notLoaded", text: msg("decky.live.srNotLoaded") };
    default:
      return { result: "waiting", text: srSlot(msg, game).value ?? "" };
  }
}

/** What the running game has loaded of the two slots; a slot the game does not use is `null`. */
export function liveOf(msg: Msg, game: GameDto, poll: RuntimePoll | undefined): GameLive {
  const mako = poll?.mako.find((view) => isGame(game, view.game));
  const scaler = poll?.upscaler.find((view) => isGame(game, view.game));
  return {
    fg: expectsFrameGeneration(game) ? makoLive(msg, mako) : null,
    sr: expectsUpscaler(game) ? scalerLive(msg, game, scaler) : null,
  };
}

/** The slot values for the toast sentence ("MAKO FG ×3" / "FSR 4.1 Lite Lossy"): what the game's slots say. */
export function slotNames(msg: Msg, game: GameDto): { fg: string | null; sr: string | null } {
  return {
    fg: expectsFrameGeneration(game) ? (fgSlot(msg, game).value ?? null) : null,
    sr: expectsUpscaler(game) ? (srSlot(msg, game).value ?? null) : null,
  };
}
