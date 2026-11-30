import { EmptyState } from "@fgsa/ui";
import { useMessages } from "../messages";
import type { GameDto } from "./types";

/**
 * The details of the expanded game card (folder, launchers, issues, install state). Placeholder:
 * its owner (a later task) replaces this file's body and `i18n/details.{en,zh-TW}.ts`; the props stay.
 */
export function DetailsPanel(props: { game: GameDto; onChanged(): void }) {
  const msg = useMessages();
  return <EmptyState data-testid="panel-details" icon="gamepad" title={msg("details.panel.name")} data-game={props.game.id} />;
}
