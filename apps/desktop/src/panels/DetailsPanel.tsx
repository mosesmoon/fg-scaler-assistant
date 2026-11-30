import { DangerSection } from "../details/DangerSection";
import { FactsSection, LaunchSection } from "../details/FactsSection";
import { FolderSection } from "../details/FolderSection";
import { ForeignSection } from "../details/ForeignSection";
import { HelixSettingsSection } from "../details/HelixSettingsSection";
import { LeftoversSection } from "../details/LeftoversSection";
import { OptiNameSection } from "../details/OptiNameSection";
import { RecordingSection } from "../details/RecordingSection";
import { WriteTargetSection } from "../details/WriteTargetSection";
import { optiScalerApplies } from "../details/applies";
import { useMessages } from "../messages";
import type { GameDto } from "./types";

/**
 * The details tab of the expanded game card: the facts of the game and its launch settings, where
 * launch settings are written, the game folder, OptiScaler's file name, HelixSR's settings, frame
 * recording, other tools' installs and leftovers, and the danger zone. Each block appears only
 * where it applies.
 */
export function DetailsPanel(props: { game: GameDto; onChanged(): void }) {
  const { game, onChanged } = props;
  const msg = useMessages();
  return (
    <div className="fgsa-det" data-testid="panel-details" data-game={game.id} role="region" aria-label={msg("details.panel.name")}>
      <div className="fgsa-det__cols">
        <FactsSection game={game} />
        <LaunchSection game={game} />
        <FolderSection game={game} onChanged={onChanged} />
        <WriteTargetSection game={game} onChanged={onChanged} />
        {optiScalerApplies(game) ? <OptiNameSection game={game} onChanged={onChanged} /> : null}
        {game.upscaling.kind === "helix_sr" ? <HelixSettingsSection game={game} onChanged={onChanged} /> : null}
        <RecordingSection game={game} onChanged={onChanged} />
        <ForeignSection game={game} onChanged={onChanged} />
        <LeftoversSection game={game} onChanged={onChanged} />
      </div>
      <DangerSection game={game} onChanged={onChanged} />
    </div>
  );
}
