import "../upscale/upscale.css";
import { useRpc } from "../hooks";
import { useRouter } from "../router";
import { FrameGenColumn } from "../upscale/FrameGenColumn";
import { UpscaleColumn } from "../upscale/UpscaleColumn";
import type { GameDto } from "./types";

/**
 * Frame generation column (MAKO) and upscaling chooser of the expanded game card: the "frame
 * generation & upscaling" tab (UIUX 4.4). Two columns, frame generation on the left; they stack
 * at 1000 px and below. The columns live in `../upscale/`.
 */
export function UpscalePanel(props: { game: GameDto; onChanged(): void }) {
  const { game, onChanged } = props;
  const router = useRouter();
  const triggers = [(event: { type: string; id?: string }) => event.type === "game_changed" && event.id === game.id, "games_rescanned"] as const;
  const options = useRpc("scaler.options", { id: game.id }, { refetchOn: triggers });
  const info = useRpc("scaler.info", { id: game.id }, { refetchOn: triggers });

  // The games page keeps the open card and its tab in the route's query: `{ game, tab }`.
  const openTab = (tab: "mako" | "logs") => router.navigate(router.route, { game: game.id, tab });
  const openUpdates = () => router.navigate("updates");

  return (
    <div className="upscale-panel" data-testid="panel-upscale" data-game={game.id}>
      <FrameGenColumn game={game} options={options} onChanged={onChanged} onOpenUpdates={openUpdates} onOpenMakoSettings={() => openTab("mako")} />
      <UpscaleColumn game={game} options={options} info={info} onChanged={onChanged} onOpenUpdates={openUpdates} onViewLog={() => openTab("logs")} />
    </div>
  );
}
