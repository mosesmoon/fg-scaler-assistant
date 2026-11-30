// Error texts of the upscaling panel. The shell's `error.*` files cover only a few codes; this
// panel adds the ones its calls can answer (`upscale.err.<code>`) and falls back to the shell's
// text for everything else. Typed parameters (a block, a cause) are translated before they are
// put into the sentence.

import { useCallback } from "react";
import { api } from "@fgsa/ui";
import { useErrorMessage } from "../errors";
import { useMessages, type MessageFunction } from "../messages";
import { hxBlockText, reasonOf } from "./names";
import type { BackendBlock, HxFgBlock } from "./types";

/** The codes this panel has its own wording for, with the literal message key of each. */
export const ERROR_KEYS: Readonly<Record<string, string>> = {
  unavailable: "upscale.err.unavailable",
  rolled_back: "upscale.err.rolled_back",
  needs_helixsr: "upscale.err.needs_helixsr",
  needs_helixsr_build: "upscale.err.needs_helixsr_build",
  needs_download: "upscale.err.needs_download",
  not_an_upscaler: "upscale.err.not_an_upscaler",
  not_installed: "upscale.err.not_installed",
  nothing_to_take_over: "upscale.err.nothing_to_take_over",
  game_unavailable: "upscale.err.game_unavailable",
  no_write_target: "upscale.err.no_write_target",
  steam_not_found: "upscale.err.steam_not_found",
  steam_did_not_close: "upscale.err.steam_did_not_close",
  launch_write_failed: "upscale.err.launch_write_failed",
  dll_conflict: "upscale.err.dll_conflict",
  folder_missing: "upscale.err.folder_missing",
  engine_failed: "upscale.err.engine_failed",
  mako_not_installed: "upscale.err.mako_not_installed",
  mako_launcher_missing: "upscale.err.mako_launcher_missing",
  mako_config_missing: "upscale.err.mako_config_missing",
  mako_config_invalid: "upscale.err.mako_config_invalid",
  no_game_profile: "upscale.err.no_game_profile",
  no_power_sets: "upscale.err.no_power_sets",
  setting_rejected: "upscale.err.setting_rejected",
  already_managed: "upscale.err.already_managed",
  not_managed: "upscale.err.not_managed",
  no_wrapper_to_import: "upscale.err.no_wrapper_to_import",
  lossless_scaling_not_found: "upscale.err.lossless_scaling_not_found",
  frame_generation_unavailable: "upscale.err.frame_generation_unavailable",
  frame_generation_files_missing: "upscale.err.frame_generation_files_missing",
  frame_generation_multiplier_invalid: "upscale.err.frame_generation_multiplier_invalid",
  frame_generation_target_fps_invalid: "upscale.err.frame_generation_target_fps_invalid",
  frame_generation_cap_invalid: "upscale.err.frame_generation_cap_invalid",
};

/** The rolled-back variant when the game could not be put back as it was. */
const PARTLY_KEY = "upscale.err.rolled_back_partly";

type Flat = Record<string, string | number | boolean>;

function paramsOf(msg: MessageFunction, rpc: api.RpcError, text: (error: unknown) => string): Flat {
  const flat: Flat = {};
  for (const [key, value] of Object.entries(rpc.params)) {
    if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") flat[key] = value;
  }
  const params = rpc.params as Record<string, unknown>;
  if (rpc.code === "unavailable" && params.reason) {
    flat.reason = reasonOf(msg, params.reason as BackendBlock, null).text;
  }
  if (rpc.code === "frame_generation_unavailable" && typeof params.block === "string") {
    flat.block = hxBlockText(msg, params.block as HxFgBlock);
  }
  if (rpc.code === "rolled_back" && params.cause) flat.cause = text(params.cause);
  if (typeof params.launcher === "string") flat.launcher = msg(`launcher.${params.launcher}`);
  return flat;
}

/**
 * Turns an error of a call into words: this panel's wording for the codes in [`ERROR_KEYS`], the
 * shell's text for the rest. Never throws; unknown errors read as "Something went wrong (code)".
 */
export function useUpscaleError(): (error: unknown) => string {
  const msg = useMessages();
  const fallback = useErrorMessage();
  return useCallback(
    function text(error: unknown): string {
      const rpc: api.RpcError = error instanceof api.RpcCallError ? error : api.toRpcError(error);
      const key = rpc.code === "rolled_back" && (rpc.params as { restored?: boolean }).restored === false ? PARTLY_KEY : ERROR_KEYS[rpc.code];
      if (!key) return fallback(error);
      return msg(key, paramsOf(msg, rpc, text));
    },
    [msg, fallback],
  );
}
