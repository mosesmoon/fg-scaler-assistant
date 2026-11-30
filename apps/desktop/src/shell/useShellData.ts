import { useMemo } from "react";
import { useRpc } from "../hooks/useRpc";
import type { UpdateCounts } from "./ShellContext";

const REFRESH = ["games_rescanned", "game_changed", "task_finished"] as const;

/**
 * What the top bar needs from the backend besides the scan: the number of components and games
 * that can be updated (for "Update all (N)", counted as the components page counts them: the store's
 * components plus MAKO Renderer when this tool can update it) and the games' names (for the
 * activity log). Nothing is asked before `enabled` (the scan is done).
 */
export function useShellData(enabled: boolean): { updateCounts: UpdateCounts; titleOf: (game: string) => string | undefined } {
  const components = useRpc("components.status", {}, { refetchOn: REFRESH, enabled });
  const games = useRpc("games.list", {}, { refetchOn: REFRESH, enabled });
  const mako = useRpc("mako.status", {}, { refetchOn: REFRESH, enabled });
  const updateCounts = useMemo<UpdateCounts>(() => {
    const store = (components.data ?? []).filter((component) => component.state === "update_available" && component.key !== "mako-renderer").length;
    const makoUpdate = mako.data && mako.data.policy.kind === "can_update" && mako.data.update.kind === "update_available" ? 1 : 0;
    const componentCount = store + makoUpdate;
    const gameCount = (games.data ?? []).filter((game) => game.status.kind === "update_available").length;
    return { components: componentCount, games: gameCount, total: componentCount + gameCount };
  }, [components.data, games.data, mako.data]);
  const titles = useMemo(() => new Map((games.data ?? []).map((game) => [game.id, game.display_title])), [games.data]);
  const titleOf = useMemo(() => (game: string) => titles.get(game), [titles]);
  return { updateCounts, titleOf };
}
