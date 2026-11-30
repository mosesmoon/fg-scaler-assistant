import type { api } from "@fgsa/ui";

/** The game a panel shows (`GameDto` of the games list). */
export type GameDto = api.GameDto;

/**
 * The props of every panel of the expanded game card. `game` is the card's current game;
 * `onChanged` must be called after the panel changed something about the game (an install,
 * a setting, a removal) so the games page refetches the game.
 */
export interface PanelProps {
  game: GameDto;
  onChanged(): void;
}
