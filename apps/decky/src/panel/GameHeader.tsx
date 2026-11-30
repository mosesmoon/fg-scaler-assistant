// The top of the games and MAKO pages: which game the panel is about and why (running, library page
// or chosen), and the list the user picks another game from.

import { ButtonItem, Focusable, ModalRoot, PanelSection, PanelSectionRow } from "@decky/ui";
import { SlotChip, StatusChip } from "@fgsa/ui";
import { useMemo } from "react";
import { fgSlot, srSlot } from "../labels";
import { useMsg } from "../i18n";
import { chooseGame, clearOverride, type Selection, type SelectionSource } from "../selection";
import { useStore } from "../store/createStore";
import { ensureScanned, scanStore } from "../store/scan";
import type { GameDto } from "../types";
import { openCustom } from "../ui/dialogs";
import { Note } from "./common";

const SOURCE_KEY: Record<SelectionSource, string> = {
  running: "decky.source.running",
  library: "decky.source.library",
  chosen: "decky.source.chosen",
};

/** Running games first, then games with something set up, then the rest by name. */
export function sortForPicker(games: ReadonlyArray<GameDto>): GameDto[] {
  const rank = (game: GameDto) => (game.running ? 0 : game.frame_generation.kind === "mako" || game.upscaling.kind !== "none" ? 1 : 2);
  return [...games].sort((a, b) => rank(a) - rank(b) || a.display_title.localeCompare(b.display_title));
}

/** One game in a list: its name and what is set up, as a button. */
export function GameRow({ game, onPick }: { game: GameDto; onPick: (game: GameDto) => void }) {
  const msg = useMsg();
  const fg = fgSlot(msg, game);
  const sr = srSlot(msg, game);
  const summary = [fg.state === "on" ? fg.value : null, sr.state === "on" || sr.state === "external" ? sr.value : null].filter(Boolean).join(" · ");
  return (
    <PanelSectionRow>
      <ButtonItem
        layout="below"
        onClick={() => onPick(game)}
        description={
          <span>
            {game.running ? <StatusChip tone="ok" live>{msg("status.running")}</StatusChip> : null} {summary || msg("decky.picker.nothingSetUp")}
          </span>
        }
      >
        {game.display_title}
      </ButtonItem>
    </PanelSectionRow>
  );
}

/** "Rescan games": the library list is rebuilt (the list is read from the last scan). */
function RescanButton() {
  const msg = useMsg();
  const scan = useStore(scanStore);
  return (
    <PanelSectionRow>
      <ButtonItem layout="below" disabled={scan.status === "scanning"} onClick={() => void ensureScanned(true)}>
        {scan.status === "scanning" ? msg("topbar.rescanning") : msg("topbar.rescan")}
      </ButtonItem>
    </PanelSectionRow>
  );
}

/** The list of games, as the page's own content or inside the picker modal. */
export function GameList({ games, onPick }: { games: ReadonlyArray<GameDto>; onPick: (game: GameDto) => void }) {
  const msg = useMsg();
  const sorted = useMemo(() => sortForPicker(games), [games]);
  if (sorted.length === 0) {
    return (
      <PanelSection title={msg("decky.picker.title")}>
        <Note>{msg("empty.noGames.body")}</Note>
        <RescanButton />
      </PanelSection>
    );
  }
  return (
    <PanelSection title={msg("decky.picker.title")}>
      {sorted.map((game) => (
        <GameRow key={game.id} game={game} onPick={onPick} />
      ))}
      <RescanButton />
    </PanelSection>
  );
}

let lastOpened = 0;

/** Opens the list of games in a modal; picking one makes it the chosen game. */
export async function openPicker(games: ReadonlyArray<GameDto>): Promise<void> {
  // A on the header fires both onActivate and onClick on some Steam builds: the second one is ignored.
  const now = Date.now();
  if (now - lastOpened < 400) return;
  lastOpened = now;
  await showPicker(games);
}

function showPicker(games: ReadonlyArray<GameDto>): Promise<void> {
  return openCustom((close) => (
    <ModalRoot closeModal={close}>
      <GameList
        games={games}
        onPick={(game) => {
          chooseGame(game.id);
          close();
        }}
      />
    </ModalRoot>
  ));
}

/** The game's name with the reason it was chosen; activating it opens the list of games. */
export function GameHeader({ selection, steamName, games, showBack }: { selection: Selection; steamName: string | null; games: ReadonlyArray<GameDto>; showBack: boolean }) {
  const msg = useMsg();
  const title = selection.game?.display_title ?? steamName ?? msg("decky.game.unknown");
  const open = () => void openPicker(games);
  return (
    <PanelSection>
      <PanelSectionRow>
        <Focusable
          onActivate={open}
          onClick={open}
          style={{ display: "flex", flexDirection: "column", gap: "4px", width: "100%", padding: "4px 0" }}
          aria-label={`${msg(SOURCE_KEY[selection.source])}: ${title}. ${msg("decky.picker.open")}`}
        >
          <div>
            <StatusChip tone={selection.source === "running" ? "ok" : "info"} live={selection.source === "running"}>
              {msg(SOURCE_KEY[selection.source])}
            </StatusChip>
          </div>
          <div style={{ fontSize: "17px", fontWeight: 600, overflowWrap: "anywhere" }}>{title}</div>
        </Focusable>
      </PanelSectionRow>
      {showBack ? (
        <PanelSectionRow>
          <ButtonItem layout="below" onClick={clearOverride}>
            {msg("decky.picker.back")}
          </ButtonItem>
        </PanelSectionRow>
      ) : null}
    </PanelSection>
  );
}

/** The two slots of a game, stacked. */
export function GameSlots({ game }: { game: GameDto }) {
  const msg = useMsg();
  const fg = fgSlot(msg, game);
  const sr = srSlot(msg, game);
  return (
    <PanelSectionRow>
      <div role="group" aria-label={msg("card.slots")} style={{ display: "flex", flexDirection: "column", gap: "6px", width: "100%" }}>
        <SlotChip concept="fg" state={fg.state} value={fg.value} reason={fg.reason} />
        <SlotChip concept="sr" state={sr.state} value={sr.value} reason={sr.reason} />
      </div>
    </PanelSectionRow>
  );
}
