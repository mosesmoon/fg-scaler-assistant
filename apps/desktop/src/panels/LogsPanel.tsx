import { LogView } from "../details/LogView";
import type { GameDto } from "./types";

/**
 * The logs tab of the expanded game card: the end of OptiScaler.log and helixsr.log of this game's
 * install, with refresh, copy and "open file location". (The MAKO diagnostics report is on the tools page.)
 */
export function LogsPanel(props: { game: GameDto; onChanged(): void }) {
  return <LogView game={props.game} onChanged={props.onChanged} />;
}
