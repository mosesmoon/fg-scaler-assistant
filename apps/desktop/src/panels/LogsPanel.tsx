import { EmptyState } from "@fgsa/ui";
import { useMessages } from "../messages";
import type { GameDto } from "./types";

/**
 * The logs of the expanded game card (MAKO, OptiScaler, HelixSR logs). Placeholder: its owner (a
 * later task) replaces this file's body and `i18n/logs.{en,zh-TW}.ts`; the props stay.
 */
export function LogsPanel(props: { game: GameDto; onChanged(): void }) {
  const msg = useMessages();
  return <EmptyState data-testid="panel-logs" icon="download" title={msg("logs.panel.name")} data-game={props.game.id} />;
}
