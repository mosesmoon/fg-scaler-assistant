// Words for what the backend sends as data: the two slots of a game, backend ids, reasons an option
// cannot be used, plan steps. Everything goes through the message files.

import type { Msg } from "./i18n";
import type {
  BackendBlock,
  BackendId,
  BackendOption,
  ForeignToolKind,
  FgSummary,
  GameDto as Game,
  IssueKind,
  PlanStep,
} from "./types";
type SlotState = "on" | "off" | "unavailable" | "external" | "installing";

export interface SlotView {
  state: SlotState;
  value?: string;
  reason?: string;
}

/** `fsr4:lite_lossy` -> `backend.fsr4:lite_lossy` (the shared names in `@fgsa/ui`). */
export function backendKey(id: BackendId): string {
  return `backend.${id}`;
}

/** The name of a backend ("FSR 4.1 Lite Lossy"). */
export function backendName(msg: Msg, id: BackendId): string {
  const key = backendKey(id);
  return msg.has(key) ? msg(key) : id;
}

/** The family of a backend id: `fsr4`, `fsr3`, `helixsr`, `opti_helix`, `anr_fg` (the part before the colon). */
export function familyOf(id: BackendId): string {
  return id.split(":")[0] ?? id;
}

const MODEL_NAME: Record<string, string> = {
  mako_fg: "decky.fgmodel.mako_fg",
  lsfg_quality: "decky.fgmodel.lsfg_quality",
  lsfg_performance: "decky.fgmodel.lsfg_performance",
};

/** "MAKO FG ×3" / "MAKO FG · Adaptive 120 FPS" (the model, then how it runs). */
export function makoSummaryText(msg: Msg, summary: FgSummary): string {
  const model = msg(MODEL_NAME[summary.model] ?? "decky.fgmodel.mako_fg");
  if (summary.paused) return `${model} · ${msg("decky.fg.paused")}`;
  if (summary.adaptive) {
    return summary.target_fps
      ? `${model} · ${msg("decky.fg.adaptiveTarget", { fps: summary.target_fps })}`
      : `${model} · ${msg("decky.fg.adaptive")}`;
  }
  return `${model} · ${msg("decky.fg.fixed", { x: summary.multiplier })}`;
}

/** The frame generation slot of a game. */
export function fgSlot(msg: Msg, game: Game): SlotView {
  const slot = game.frame_generation;
  switch (slot.kind) {
    case "mako":
      return { state: "on", value: makoSummaryText(msg, slot.summary) };
    case "wrapper_without_profile":
      return { state: "off", value: msg("status.noProfile") };
    case "profile_only":
      return { state: "off", value: msg("status.profileOnly") };
    default:
      return { state: "off" };
  }
}

/** The upscaling slot of a game. */
export function srSlot(msg: Msg, game: Game): SlotView {
  const slot = game.upscaling;
  switch (slot.kind) {
    case "none":
      return { state: "off" };
    case "opti_scaler":
      if (slot.upscaler === "fsr3") return { state: "on", value: backendName(msg, "fsr3") };
      if (slot.upscaler === "opti_helix") return { state: "on", value: backendName(msg, "opti_helix") };
      return { state: "on", value: backendName(msg, `fsr4:${slot.variant ?? "exact"}`) };
    case "helix_sr":
      return { state: "on", value: backendName(msg, `helixsr:${slot.install === "opti_scaler" ? "optiscaler" : slot.install}`) };
    case "anr_fg":
      return { state: "on", value: backendName(msg, "anr_fg") };
    case "foreign":
      return { state: "external", value: foreignName(msg, slot.tool) };
    case "unavailable":
      return { state: "unavailable", reason: msg(`upscaleBlock.${slot.reason}`) };
  }
}

export function foreignName(msg: Msg, tool: ForeignToolKind): string {
  return msg(`foreign.${tool}`);
}

/** Why a backend option cannot be used (UIUX 5.3). */
export function blockReason(msg: Msg, block: BackendBlock): string {
  switch (block.kind) {
    case "wrong_api":
      return msg("reason.needsApi", {
        api: block.needs.map((name) => msg(`decky.api.${name}`)).join(" / "),
        current: block.game ? msg(`decky.api.${block.game}`) : "?",
      });
    case "native_linux":
    case "folder_unknown":
    case "no_executable":
    case "game_unavailable":
      return msg(`upscaleBlock.${block.kind === "game_unavailable" ? "game_unavailable" : block.kind}`);
    case "no_upscaler_to_take_over":
    case "no_fsr31":
      return msg("reason.noUpscalerInGame");
    case "no_dlss_frame_generation":
      return msg("reason.noDlssFg");
    case "gpu_not_supported":
      return msg(`decky.gpu.${block.why}`);
    case "needs_helix_sr_build":
      return msg("reason.needsBuild");
    case "foreign_install":
      return msg("decky.block.foreign_install", { tool: foreignName(msg, block.tool) });
    default:
      return msg(`decky.block.${block.kind}`);
  }
}

/** The reason of an option, when it has one. */
export function optionReason(msg: Msg, option: BackendOption): string | null {
  return option.availability.kind === "unavailable" ? blockReason(msg, option.availability.reason) : null;
}

/** Whether the game's launch settings, an upscaler or MAKO are changing right now. */
export function isWorking(game: Game): boolean {
  return game.status.kind === "working";
}

/** The text of an issue of an install. */
export function issueText(msg: Msg, issue: IssueKind): string {
  return msg(`issue.${issue}`);
}

/** The line of one step of a plan. */
export function planStepText(msg: Msg, step: PlanStep): string | null {
  switch (step.kind) {
    case "download":
      return msg("decky.plan.download", { count: step.components.length, size: formatBytes(step.total_bytes) });
    case "build_helix_sr":
      return msg("decky.plan.buildHelixSr");
    case "remove_backend":
      return msg("decky.plan.remove", { name: backendName(msg, step.backend) });
    case "place_files":
      return msg("decky.plan.place", { name: backendName(msg, step.backend), count: step.files.length });
    case "add_launch_override":
      return msg("decky.plan.addOverride", { dll: step.dll });
    case "remove_launch_override":
      return msg("decky.plan.removeOverride", { dll: step.dll });
    case "close_steam":
      return msg("decky.plan.closeSteam");
    case "close_launcher":
      return msg("decky.plan.closeLauncher", { launcher: msg(`launcher.${step.launcher}`) });
    case "opti_scaler_name":
      return null;
  }
}

/** A size in bytes as "9 MB" (numbers and units are not translated). */
export function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
  if (bytes >= 1024 * 1024) return `${Math.round(bytes / 1024 / 1024)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}
