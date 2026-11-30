// The first-run flag lives in the backend's settings (`first_run_done`). Earlier builds kept it in
// the webview's `localStorage`; that old flag is read once and moved into the settings
// (`useFirstRun` in `App.tsx`), then removed.

const KEY = "fgsa.firstRunDone";

function storage(): Storage | null {
  try {
    return typeof window !== "undefined" ? window.localStorage : null;
  } catch {
    return null;
  }
}

/** True when the old `localStorage` flag says the guide was completed. */
export function legacyFirstRunDone(): boolean {
  try {
    return storage()?.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

/** Removes the old flag (after it was written to the settings). */
export function clearLegacyFirstRun(): void {
  try {
    storage()?.removeItem(KEY);
  } catch {
    // nothing to do: it is read (and moved) again next time
  }
}

/**
 * Whether the first-run guide is due: the settings say it is not done and the old flag does not
 * say it was. `null` settings (not loaded yet) never open the guide.
 */
export function guideDue(settings: { first_run_done: boolean } | null): boolean {
  return settings !== null && !settings.first_run_done && !legacyFirstRunDone();
}
