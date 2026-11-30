import { useCallback, useMemo, useState } from "react";
import { api } from "@fgsa/ui";
import { useRpc } from "./useRpc";

/** The list's filter: status, launchers (empty: all) and search text. */
export type GameFilter = api.GameFilter;

/** Everything, nothing narrowed. */
export const emptyFilter: GameFilter = { status: "all", launchers: [], query: "" };

/** True when the filter shows every game. */
export function isUnfiltered(filter: GameFilter): boolean {
  return filter.status === "all" && filter.launchers.length === 0 && filter.query.trim() === "";
}

/** What `useGames` returns. */
export interface UseGames {
  /** The games that match the filter; empty until the first answer. */
  games: ReadonlyArray<api.GameDto>;
  /** Counts for the filter chips, over the whole list (not the filtered one). */
  counts: api.ScanSummaryDto["counts"] | undefined;
  /** The filter in use. */
  filter: GameFilter;
  /** Changes some parts of the filter. */
  setFilter: (patch: Partial<GameFilter>) => void;
  /** Back to everything. */
  clearFilter: () => void;
  /** True when the filter narrows the list. */
  filtered: boolean;
  /** The first answer has not arrived yet. */
  loading: boolean;
  /** A fetch is running. */
  fetching: boolean;
  /** The error of the latest fetch of the list or the counts. */
  error: api.RpcCallError | null;
  /** Fetches the list and the counts again. */
  refetch: () => Promise<void>;
}

const GAME_EVENTS = ["games_rescanned", "game_changed"] as const;

/**
 * The game list with its filter state and the chip counts. Refetches on `games_rescanned` and
 * `game_changed`, so a card always shows what the backend has now.
 */
export function useGames(initial: Partial<GameFilter> = {}): UseGames {
  const [filter, setFilterState] = useState<GameFilter>({ ...emptyFilter, ...initial });
  const list = useRpc("games.list", { filter }, { refetchOn: GAME_EVENTS });
  const counts = useRpc("games.counts", {}, { refetchOn: GAME_EVENTS });
  const setFilter = useCallback((patch: Partial<GameFilter>) => setFilterState((current) => ({ ...current, ...patch })), []);
  const clearFilter = useCallback(() => setFilterState(emptyFilter), []);
  const { refetch: refetchList } = list;
  const { refetch: refetchCounts } = counts;
  const refetch = useCallback(async () => {
    await Promise.all([refetchList(), refetchCounts()]);
  }, [refetchList, refetchCounts]);
  const games = useMemo(() => list.data ?? [], [list.data]);
  return {
    games,
    counts: counts.data,
    filter,
    setFilter,
    clearFilter,
    filtered: !isUnfiltered(filter),
    loading: list.loading,
    fetching: list.fetching || counts.fetching,
    error: list.error ?? counts.error,
    refetch,
  };
}
