// The game list is empty until the backend has scanned Steam, Heroic and Lutris once. The plugin asks
// for that scan when it loads, and the panel asks again when it finds the list empty or the user taps
// "Rescan games".

import { getClient } from "../backend/client";
import { createStore } from "./createStore";

export interface ScanState {
  status: "idle" | "scanning" | "done" | "failed";
  error: unknown;
}

export const scanStore = createStore<ScanState>({ status: "idle", error: null });

let running: Promise<void> | null = null;

/** Scans the libraries (once at start; `force` scans again). The answer is the `games_rescanned` event. */
export function ensureScanned(force = false): Promise<void> {
  if (running) return running;
  if (!force && scanStore.get().status === "done") return Promise.resolve();
  scanStore.set({ status: "scanning", error: null });
  running = getClient()
    .task("games.scan", {})
    .then(
      () => {
        scanStore.set({ status: "done", error: null });
      },
      (error: unknown) => {
        scanStore.set({ status: "failed", error });
      },
    )
    .finally(() => {
      running = null;
    });
  return running;
}

/** Forgets that a scan happened (tests). */
export function resetScan(): void {
  running = null;
  scanStore.set({ status: "idle", error: null });
}
