import { useCallback, useSyncExternalStore } from "react";
import { useStores } from "../client";
import type { RuntimeSnapshot } from "../stores";

/** What `useRuntime` returns. */
export interface UseRuntime extends RuntimeSnapshot {
  /** MAKO's state in a running game (`undefined` when the game is not in the latest event). */
  makoFor: (game: string) => RuntimeSnapshot["mako"][number] | undefined;
  /** The upscaler's state in a running game. */
  upscalerFor: (game: string) => RuntimeSnapshot["upscaler"][number] | undefined;
  /** The game appears in the latest event (a process of it is running). */
  isRunning: (game: string) => boolean;
}

/**
 * The latest `runtime` event: what MAKO and the upscaler layer do in each running game. The event
 * arrives every 3 s while the window is in use; a component that mounts later still gets the
 * last one at once. Before the first event everything is empty and `updatedAt` is `null`.
 */
export function useRuntime(): UseRuntime {
  const { runtime } = useStores();
  const snapshot = useSyncExternalStore(runtime.subscribe, runtime.getSnapshot, runtime.getSnapshot);
  const makoFor = useCallback((game: string) => snapshot.mako.find((view) => view.game === game), [snapshot]);
  const upscalerFor = useCallback((game: string) => snapshot.upscaler.find((view) => view.game === game), [snapshot]);
  const isRunning = useCallback(
    (game: string) => snapshot.mako.some((view) => view.game === game) || snapshot.upscaler.some((view) => view.game === game),
    [snapshot],
  );
  return { ...snapshot, makoFor, upscalerFor, isRunning };
}
