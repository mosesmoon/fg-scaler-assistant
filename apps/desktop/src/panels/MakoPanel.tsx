import { EmptyState } from "@fgsa/ui";
import { useMessages } from "../messages";
import type { GameDto } from "./types";

/**
 * Full MAKO settings and shaders of the expanded game card. Placeholder: its owner (a later task)
 * replaces this file's body and `i18n/mako.{en,zh-TW}.ts`; the props stay.
 */
export function MakoPanel(props: { game: GameDto; onChanged(): void }) {
  const msg = useMessages();
  return <EmptyState data-testid="panel-mako" icon="tool" title={msg("mako.panel.name")} data-game={props.game.id} />;
}
