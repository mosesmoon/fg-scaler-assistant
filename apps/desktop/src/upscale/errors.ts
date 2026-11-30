// Error texts of the upscaling panel. Every code has its text in `@fgsa/ui` (`error.<code>`, through
// the shell's `useErrorMessage`); this panel words only the three codes whose typed parameters it
// can say more about: why an option is unavailable, what caused a rolled-back change (and whether
// the game could be put back), and why HelixSR's frame generation cannot be switched.

import { useCallback } from "react";
import { api } from "@fgsa/ui";
import { useErrorMessage } from "../errors";
import { useMessages, type MessageFunction } from "../messages";
import { hxBlockText, reasonOf } from "./names";
import type { BackendBlock, HxFgBlock } from "./types";

/** The codes this panel words itself (deliberately more specific), with the literal message key of each. */
export const ERROR_KEYS: Readonly<Record<string, string>> = {
  unavailable: "upscale.err.unavailable",
  rolled_back: "upscale.err.rolled_back",
  frame_generation_unavailable: "upscale.err.frame_generation_unavailable",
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
 * shared text for the rest. Never throws; unknown errors read as "Something went wrong (code)".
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
