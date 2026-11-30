import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  Button,
  EmptyState,
  FilterChip,
  FilterGroup,
  GameCard,
  GameCardList,
  GameCover,
  SearchField,
  Select,
  useI18n,
  useT,
  type FilterOption,
} from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useGames, useRuntime } from "../hooks";
import { useMessages } from "../messages";
import { hashFor, useRouter } from "../router";
import { useShell } from "../shell/ShellContext";
import { sortGames, type SortMode } from "../games/cardModel";
import { CARD_TABS, GameEntry, type CardTab } from "../games/GameEntry";
import { GameBanners } from "../games/GameBanners";
import { NoticeBanner, useGameActions } from "../games/useGameActions";
import { useProgressiveCount } from "../games/useProgressiveCount";
import "../games/games.css";

type Game = api.GameDto;
type LauncherId = "steam" | "heroic" | "lutris";
type StatusId = api.GameFilter["status"];

const LAUNCHERS: ReadonlyArray<LauncherId> = ["steam", "heroic", "lutris"];
const STATUS_ORDER: ReadonlyArray<{ id: StatusId; key: string; count: keyof api.ScanSummaryDto["counts"] }> = [
  { id: "all", key: "filter.status.all", count: "all" },
  { id: "configured", key: "filter.status.configured", count: "configured" },
  { id: "not_configured", key: "filter.status.notConfigured", count: "not_configured" },
  { id: "needs_attention", key: "filter.status.needsAttention", count: "needs_attention" },
  { id: "running", key: "filter.status.running", count: "running" },
];
const SEARCH_DELAY_MS = 150;
const SKELETONS = 6;

/** Moves the route to a card (`#/games?game=<id>&tab=<tab>`) without adding history entries. */
function writeRoute(game: string | null, tab: CardTab = "upscale") {
  window.history.replaceState(null, "", hashFor("games", game ? { game, tab } : {}));
  window.dispatchEvent(new HashChangeEvent("hashchange"));
}

const isEditable = (target: EventTarget | null) =>
  target instanceof HTMLElement && (target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName));

/**
 * The games tab (`#/games`, UIUX 4.2 and 4.3): banners, the toolbar (search, status and launcher
 * filters, sort) and the cards, each expandable into the four panels. Long libraries are mounted
 * in batches (`useProgressiveCount`) and the cards are memoised, so several hundred games stay
 * smooth. The expanded card and its tab live in the route (`game`, `tab`).
 */
export function GamesPage() {
  const t = useT();
  const msg = useMessages();
  const message = useErrorMessage();
  const client = useClient();
  const { language } = useI18n();
  const shell = useShell();
  const router = useRouter();
  const runtime = useRuntime();
  const games = useGames();
  const { summary, startup } = shell;

  // ---- search, sort and the extra "other tools" filter --------------------------------------
  const [query, setQuery] = useState(games.filter.query);
  const [sort, setSort] = useState<SortMode>("attention");
  const [foreignOnly, setForeignOnly] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const { setFilter } = games;
  useEffect(() => {
    const timer = setTimeout(() => setFilter({ query }), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [query, setFilter]);

  // Ctrl+F or "/" focus the search, F5 rescans (UIUX 9.1).
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.defaultPrevented) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      } else if (event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey && !isEditable(event.target)) {
        event.preventDefault();
        searchRef.current?.focus();
      } else if (event.key === "F5") {
        event.preventDefault();
        void shell.rescan();
      }
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [shell]);

  // ---- the games, with the ones a panel changed fetched again -------------------------------
  const [fresh, setFresh] = useState<Readonly<Record<string, Game>>>({});
  const listed = games.games;
  useEffect(() => setFresh({}), [listed]);
  const visible = useMemo(() => {
    const merged = listed.map((game) => fresh[game.id] ?? game);
    return sortGames(foreignOnly ? merged.filter((game) => game.status.kind === "foreign_install") : merged, sort, language);
  }, [listed, fresh, foreignOnly, sort, language]);
  const byId = useRef(new Map<string, Game>());
  byId.current = new Map(visible.map((game) => [game.id, game]));
  const gameOf = useCallback((id: string) => byId.current.get(id), []);
  const { refetch } = games;
  const onChanged = useCallback(
    (id: string) => {
      void client.call("games.get", { id }).then((game) => setFresh((current) => ({ ...current, [id]: game })), () => undefined);
      void refetch();
    },
    [client, refetch],
  );

  // ---- the route: which card is open on which tab -------------------------------------------
  const expandedId = router.params.get("game");
  const tabParam = router.params.get("tab");
  const routeTab: CardTab = (CARD_TABS as ReadonlyArray<string>).includes(tabParam ?? "") ? (tabParam as CardTab) : "upscale";
  const expandedRef = useRef(expandedId);
  expandedRef.current = expandedId;
  const onToggle = useCallback((id: string) => writeRoute(expandedRef.current === id ? null : id, "upscale"), []);
  const onOpen = useCallback((id: string, tab: CardTab) => writeRoute(id, tab), []);
  useEffect(() => {
    if (!expandedId) return;
    document.querySelector(`[data-game-id="${expandedId}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [expandedId]);

  // ---- actions ------------------------------------------------------------------------------
  const actions = useGameActions({ gameOf, onChanged });

  // ---- filters ------------------------------------------------------------------------------
  const counts = games.counts;
  const found = (launcher: LauncherId) => summary?.launchers.find((entry) => entry.launcher === launcher)?.found ?? true;
  const statusOptions: FilterOption<StatusId>[] = STATUS_ORDER.map((entry) => ({
    id: entry.id,
    label: t(entry.key as Parameters<typeof t>[0]),
    count: counts ? counts[entry.count] : "…",
    ...(entry.id === "needs_attention" ? { icon: "warn" as const } : entry.id === "running" ? { icon: "play" as const } : {}),
  }));
  const launcherOptions: FilterOption<LauncherId>[] = LAUNCHERS.map((id) => ({
    id,
    label: t(`launcher.${id}`),
    count: counts ? counts[id] : "…",
    disabled: !found(id) && (counts?.[id] ?? 0) === 0,
  }));
  const selectedLaunchers: LauncherId[] = games.filter.launchers.length === 0 ? [...LAUNCHERS] : (games.filter.launchers as LauncherId[]);
  const narrowed = games.filtered || foreignOnly || query.trim() !== "";
  const clearAll = () => {
    setQuery("");
    setForeignOnly(false);
    games.clearFilter();
  };

  // ---- what to show -------------------------------------------------------------------------
  const firstScan = shell.summary === null && startup.phase !== "ready" && startup.phase !== "fatal";
  const loading = firstScan || games.loading;
  const mounted = useProgressiveCount(
    visible.length,
    expandedId ? visible.findIndex((game) => game.id === expandedId) + 1 : 0,
  );
  const libraryEmpty = !loading && !narrowed && counts?.all === 0 && visible.length === 0;

  const listLabel = msg("games.list.label");

  return (
    <section className="games-page" aria-label={listLabel} data-testid="page-page.games">
      <GameBanners
        summary={summary}
        listError={games.error ? message(games.error) : null}
        titleOf={shell.titleOf}
        onRetryList={() => void games.refetch()}
        onRescan={() => void shell.rescan()}
        onViewForeign={() => {
          clearAll();
          setForeignOnly(true);
        }}
        onViewGame={(id) => writeRoute(id, "details")}
        onInstallMako={() => router.navigate("updates", { component: "mako-renderer" })}
      />
      {actions.notice ? (
        <NoticeBanner notice={actions.notice} onDismiss={actions.dismissNotice} onOpen={(id, tab) => writeRoute(id, tab)} />
      ) : null}

      <div className="games-toolbar">
        <SearchField
          ref={searchRef}
          className="games-toolbar__search"
          value={query}
          onChange={setQuery}
          placeholder={t("filter.search.placeholder")}
          shortcut="Ctrl F"
        />
        <FilterGroup
          label={t("filter.status.label")}
          options={statusOptions}
          selected={[games.filter.status]}
          onChange={([status]) => status && games.setFilter({ status })}
        />
        <FilterChip
          label={msg("games.filter.foreignOnly")}
          icon="swap"
          count={summary ? summary.foreign_games : "…"}
          selected={foreignOnly}
          onClick={() => setForeignOnly((current) => !current)}
        />
      </div>
      <div className="games-toolbar">
        <span className="games-toolbar__label" id="games-launchers-label">
          {msg("games.launchers.label")}
        </span>
        <FilterGroup
          multi
          label={msg("games.launchers.label")}
          options={launcherOptions}
          selected={selectedLaunchers}
          onChange={(next) => games.setFilter({ launchers: next.length === LAUNCHERS.length ? [] : next })}
        />
        <span className="games-toolbar__spacer" />
        <Select<SortMode>
          label={t("filter.sort.label")}
          prefix={msg("games.sort.prefix", { label: t("filter.sort.label") })}
          value={sort}
          onChange={setSort}
          options={[
            { value: "attention", label: t("filter.sort.attention") },
            { value: "name", label: t("filter.sort.name") },
          ]}
        />
      </div>

      <p className="fgsa-sr-only" role="status">
        {loading ? t("card.loading") : msg("games.results", { count: visible.length })}
      </p>

      {loading ? (
        <div className="games-list" aria-busy="true">
          {Array.from({ length: SKELETONS }, (_, index) => (
            <GameCard key={index} loading title="" cover={<GameCover title="" loading />} />
          ))}
        </div>
      ) : libraryEmpty ? (
        <EmptyState
          className="games-empty"
          icon="search"
          title={t("empty.noGames.title")}
          body={t("empty.noGames.body")}
          actions={
            <>
              <Button variant="install" icon="refresh" onClick={() => void shell.rescan()}>
                {t("action.rescan")}
              </Button>
              <Button icon="folder" onClick={() => router.navigate("tools", { action: "add-game" })}>
                {t("action.addFolder")}
              </Button>
            </>
          }
        />
      ) : visible.length === 0 ? (
        <EmptyState
          className="games-empty"
          icon="search"
          title={t("empty.noMatches.title")}
          body={t("empty.noMatches.body")}
          actions={
            narrowed ? (
              <Button variant="install" onClick={clearAll}>
                {t("filter.clear")}
              </Button>
            ) : undefined
          }
        />
      ) : (
        <GameCardList label={listLabel} className="games-list">
          {visible.slice(0, mounted).map((game) => {
            const expanded = game.id === expandedId;
            const tab: CardTab = routeTab === "mako" && game.frame_generation.kind === "off" ? "upscale" : routeTab;
            const local = actions.active?.id === game.id ? actions.active.busy : undefined;
            return (
              <GameEntry
                key={game.id}
                game={game}
                expanded={expanded}
                tab={tab}
                mako={runtime.makoFor(game.id)}
                scaler={runtime.upscalerFor(game.id)}
                local={local}
                otherBusy={actions.active !== null && actions.active.id !== game.id}
                launching={actions.launching === game.id}
                onToggle={onToggle}
                onOpen={onOpen}
                onLaunch={actions.launch}
                onRepair={actions.repair}
                onUpdate={actions.update}
                onTakeOver={actions.takeOver}
                onMakoImport={actions.makoImport}
                onMakoEnable={actions.makoEnable}
                onChanged={onChanged}
              />
            );
          })}
        </GameCardList>
      )}
      {actions.dialogs}
    </section>
  );
}
