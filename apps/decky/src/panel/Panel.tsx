// The Quick Access panel: four pages (games, MAKO, updates, settings) behind a row of tab buttons.
// L1 and R1 switch the page when Steam passes them on.

import { DialogButton, Focusable, GamepadButton, PanelSection } from "@decky/ui";
import { I18nProvider, Icon, ThemeProvider, type IconName } from "@fgsa/ui";
import { useEffect, useMemo } from "react";
import { GAME_EVENTS, useRpc } from "../hooks/useRpc";
import { useLanguage, useMsg } from "../i18n";
import { useSelection } from "../selection";
import { createStore, useStore } from "../store/createStore";
import { ensureScanned, scanStore } from "../store/scan";
import { ErrorNote, Note } from "./common";
import { GamesPage } from "./GamesPage";
import { MakoPage } from "./MakoPage";
import { SettingsPage } from "./SettingsPage";
import { UpdatesPage } from "./UpdatesPage";

export type TabId = "games" | "mako" | "updates" | "settings";

export const TABS: ReadonlyArray<{ id: TabId; icon: IconName; label: string }> = [
  { id: "games", icon: "gamepad", label: "decky.tab.games" },
  { id: "mako", icon: "sliders", label: "decky.tab.mako" },
  { id: "updates", icon: "box", label: "decky.tab.updates" },
  { id: "settings", icon: "tool", label: "decky.tab.settings" },
];

/** The page the panel was on when it was closed (the panel opens on it again). */
export const tabStore = createStore<TabId>("games");

/** The next or previous tab (wrapping around). */
export function stepTab(current: TabId, direction: 1 | -1): TabId {
  const index = TABS.findIndex((tab) => tab.id === current);
  const next = (index + direction + TABS.length) % TABS.length;
  return TABS[next]?.id ?? current;
}

/** `DialogButton` types no ARIA props but passes them on to its element. */
const a11y = (attributes: Record<string, string | boolean>): object => attributes;

function TabBar({ tab, onChange }: { tab: TabId; onChange: (tab: TabId) => void }) {
  const msg = useMsg();
  return (
    <Focusable flow-children="horizontal" role="tablist" aria-label={msg("decky.tabs.label")} style={{ display: "flex", gap: "4px", width: "100%", padding: "4px 0 8px" }}>
      {TABS.map((entry) => (
        <DialogButton
          key={entry.id}
          {...a11y({ role: "tab", "aria-selected": entry.id === tab })}
          onClick={() => onChange(entry.id)}
          style={{
            minWidth: 0,
            flex: 1,
            height: "auto",
            minHeight: "52px",
            padding: "6px 2px",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: "2px",
            fontSize: "12px",
            fontWeight: entry.id === tab ? 700 : 400,
            borderBottom: entry.id === tab ? "2px solid #5cc8ff" : "2px solid transparent",
          }}
        >
          <Icon name={entry.icon} />
          <span>{msg(entry.label)}</span>
        </DialogButton>
      ))}
    </Focusable>
  );
}

function PanelContent() {
  const msg = useMsg();
  const tab = useStore(tabStore);
  const scan = useStore(scanStore);
  const games = useRpc("games.list", {}, { refetchOn: GAME_EVENTS });
  const list = useMemo(() => games.data ?? [], [games.data]);
  const { selection, detected, override } = useSelection(list);

  // The libraries are scanned when the plugin loads; ask again when the list is still empty.
  useEffect(() => {
    if (scan.status === "idle") void ensureScanned();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const reload = () => void games.refetch();
  const common = { games: list, selection, steamName: detected.running?.name ?? null, overridden: override !== null };

  return (
    <Focusable
      onButtonDown={(event: { detail?: { button?: number } }) => {
        const button = event.detail?.button;
        if (button === GamepadButton.BUMPER_LEFT) tabStore.set(stepTab(tabStore.get(), -1));
        else if (button === GamepadButton.BUMPER_RIGHT) tabStore.set(stepTab(tabStore.get(), 1));
      }}
      style={{ width: "100%" }}
    >
      <TabBar tab={tab} onChange={(next) => tabStore.set(next)} />
      {tab === "games" || tab === "mako" ? (
        scan.status === "scanning" && list.length === 0 ? (
          <PanelSection>
            <Note>{msg("topbar.rescanning")}</Note>
          </PanelSection>
        ) : scan.status === "failed" && list.length === 0 ? (
          <PanelSection>
            <ErrorNote error={scan.error} onRetry={() => void ensureScanned(true)} />
          </PanelSection>
        ) : null
      ) : null}
      {tab === "games" ? (
        <GamesPage {...common} gamesError={games.error} gamesLoading={games.loading} reloadGames={reload} goToMako={() => tabStore.set("mako")} />
      ) : null}
      {tab === "mako" ? <MakoPage {...common} reloadGames={reload} /> : null}
      {tab === "updates" ? <UpdatesPage games={list} /> : null}
      {tab === "settings" ? <SettingsPage /> : null}
    </Focusable>
  );
}

/** The whole panel: language and theme providers around the pages. */
export function Panel() {
  const language = useLanguage();
  return (
    <I18nProvider language={language}>
      <ThemeProvider theme="dark" density="decky">
        <PanelContent />
      </ThemeProvider>
    </I18nProvider>
  );
}
