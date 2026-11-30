// Whether the first-run guide has been completed. The backend keeps no such flag (its state file
// has no field for it), so the flag lives in the webview's storage: it survives restarts, and a
// cleared profile only means the guide is offered once more.

const KEY = "fgsa.firstRunDone";

function storage(): Storage | null {
  try {
    return typeof window !== "undefined" ? window.localStorage : null;
  } catch {
    return null;
  }
}

/** True until the guide has been completed or skipped once. */
export function isFirstRun(): boolean {
  try {
    return storage()?.getItem(KEY) !== "1";
  } catch {
    return false; // storage is blocked: never trap the user in the guide
  }
}

/** Remembers that the guide is done (finished or skipped with "Later"). */
export function markFirstRunDone(): void {
  try {
    storage()?.setItem(KEY, "1");
  } catch {
    // nothing to do: the guide is offered again next time
  }
}

/** Makes the next start offer the guide again (the settings page's "run first-time setup again"). */
export function resetFirstRun(): void {
  try {
    storage()?.removeItem(KEY);
  } catch {
    // nothing to do
  }
}
