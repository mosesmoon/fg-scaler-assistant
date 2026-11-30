// Which blocks of the details panel apply to a game.

import type { GameDto } from "../panels/types";

/**
 * OptiScaler's file name matters when OptiScaler is installed (alone or under HelixSR) or could be:
 * the game takes an upscaler and nothing of another tool sits in that slot.
 */
export function optiScalerApplies(game: GameDto): boolean {
  const slot = game.upscaling;
  switch (slot.kind) {
    case "opti_scaler":
      return true;
    case "helix_sr":
      return slot.install === "scaler" || slot.install === "opti_scaler";
    case "none":
      return game.can_upscale;
    default:
      return false;
  }
}
