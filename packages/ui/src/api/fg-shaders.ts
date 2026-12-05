// MAKO FG shader preparation (MAKO Renderer 5.5+) as both apps show it: when the line and its button
// exist, the one line of text and which button the state offers.

import type { MakoFgShadersDto } from "../generated/MakoFgShadersDto";
import type { MakoGeneration } from "../generated/MakoGeneration";

/** The generations in order, oldest first. */
const GENERATIONS: ReadonlyArray<MakoGeneration> = ["v4_0", "v4_5", "v4_6", "v5_0", "v5_5"];

/** The first generation whose `mako-cli` has `prepare-mako-fg`. */
export const FG_SHADERS_MIN_GENERATION: MakoGeneration = "v5_5";

/** What of `mako.status` decides whether the line is shown. */
export interface FgShadersGate {
  installed: boolean;
  cli: string | null;
  generation: MakoGeneration | null;
}

/**
 * Whether the line and button are shown: a Renderer is installed, `mako-cli` is there to start the
 * preparation, and the Renderer is of generation 5.5 or later (an unknown version is not).
 */
export function fgShadersAvailable(status: FgShadersGate): boolean {
  if (!status.installed || status.cli === null || status.generation === null) return false;
  return GENERATIONS.indexOf(status.generation) >= GENERATIONS.indexOf(FG_SHADERS_MIN_GENERATION);
}

/** The line: "MAKO FG shaders: Ready / Preparing (n of m) / Not prepared / Failed (reason)". */
export function fgShadersText(status: MakoFgShadersDto, msg: (key: string, params?: Record<string, string | number>) => string): string {
  switch (status.state) {
    case "ready":
      return msg("mako.fgShaders.ready");
    case "preparing":
      return msg("mako.fgShaders.preparing", { done: status.completed_steps, total: status.total_steps });
    case "not_prepared":
      return msg("mako.fgShaders.notPrepared");
    case "unavailable":
      return msg("mako.fgShaders.unavailable");
    case "failed": {
      const reason = status.error?.trim();
      return reason ? msg("mako.fgShaders.failed", { reason }) : msg("mako.fgShaders.failedNoReason");
    }
  }
}

/**
 * The button: "retry" after a failure, otherwise "prepare" (the command returns at once when the
 * saved preparation still matches the install, the graphics card and its driver, and compiles again
 * when it does not); none while a preparation runs.
 */
export function fgShadersAction(state: MakoFgShadersDto["state"]): "prepare" | "retry" | null {
  if (state === "preparing") return null;
  return state === "failed" ? "retry" : "prepare";
}
