import { EmptyState } from "@fgsa/ui";
import { useMessages } from "../messages";
import type { GameDto } from "./types";

/**
 * Frame generation column and upscaling chooser of the expanded game card. Placeholder: its owner
 * (a later task) replaces this file's body and `i18n/upscale.{en,zh-TW}.ts`; the props stay.
 */
export function UpscalePanel(props: { game: GameDto; onChanged(): void }) {
  const msg = useMessages();
  return <EmptyState data-testid="panel-upscale" icon="sliders" title={msg("upscale.panel.name")} data-game={props.game.id} />;
}
