import { MakoSettings } from "../mako/MakoSettings";
import type { GameDto } from "./types";

/**
 * Full MAKO settings and shaders of the expanded game card: the per-game form with the setting
 * sets, staged changes and the vkBasalt shader list (see `../mako/`).
 */
export function MakoPanel(props: { game: GameDto; onChanged(): void }) {
  return <MakoSettings game={props.game} onChanged={props.onChanged} />;
}
