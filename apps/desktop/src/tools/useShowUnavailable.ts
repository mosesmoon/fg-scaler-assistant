// "Show unavailable options": the backend's settings have no field for it, so the choice lives
// in this app's own persisted UI state; the upscaling panel's option list follows it (the default is on,
// as the approved decision says: unavailable options are shown with their reason).

import { useCallback, useSyncExternalStore } from "react";

/** The `localStorage` key of the choice. */
export const SHOW_UNAVAILABLE_KEY = "fgsa.showUnavailable";

const listeners = new Set<() => void>();
let memory: boolean | null = null;

function read(): boolean {
  if (memory !== null) return memory;
  try {
    return window.localStorage.getItem(SHOW_UNAVAILABLE_KEY) !== "false";
  } catch {
    return true;
  }
}

function write(value: boolean): void {
  memory = value;
  try {
    window.localStorage.setItem(SHOW_UNAVAILABLE_KEY, String(value));
  } catch {
    // storage may be blocked: the choice then lasts until the page closes
  }
  for (const listener of [...listeners]) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  const onStorage = (event: StorageEvent) => {
    if (event.key === SHOW_UNAVAILABLE_KEY || event.key === null) {
      memory = null;
      listener();
    }
  };
  window.addEventListener("storage", onStorage);
  return () => {
    listeners.delete(listener);
    window.removeEventListener("storage", onStorage);
  };
}

/** Forgets the in-memory copy so the next read asks the storage again (tests). */
export function resetShowUnavailable(): void {
  memory = null;
  for (const listener of [...listeners]) listener();
}

/**
 * Whether options this PC cannot use are listed (with the reason under them) or hidden. Shared by
 * every component that calls it: a change on the settings page reaches the others at once.
 *
 *     const [show, setShow] = useShowUnavailable();
 */
export function useShowUnavailable(): readonly [boolean, (value: boolean) => void] {
  const value = useSyncExternalStore(subscribe, read, () => true);
  const set = useCallback((next: boolean) => write(next), []);
  return [value, set] as const;
}
