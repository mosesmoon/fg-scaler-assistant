import { createContext, useContext } from "react";
import type { api } from "@fgsa/ui";
import type { AppStatus } from "../platform";
import type { StartupState } from "../startup";

/** The counts behind the "Update all (N)" button. */
export interface UpdateCounts {
  /** Components with a newer version in the manifest. */
  components: number;
  /** Games whose install is older than the manifest. */
  games: number;
  /** `components + games`. */
  total: number;
}

/** What the app shell shares with the screens (`useShell()`). */
export interface ShellValue {
  /** What the Rust side reported at start: version, overlay support, GPU. */
  status: AppStatus;
  /** The start-up sequence and the scan state. */
  startup: StartupState;
  /** The last scan's summary (counts, launchers, warnings); `null` until the first scan ends. */
  summary: api.ScanSummaryDto | null;
  /** Runs the scan and the sync again. */
  rescan: () => Promise<void>;
  /** The first-run guide has not been completed yet. */
  firstRun: boolean;
  /** The guide is done (finished or skipped): leaves the guide for the games page. */
  completeFirstRun: () => void;
  /** Opens the guide again. */
  rerunFirstRun: () => void;
  /** What "Update all" would update. */
  updateCounts: UpdateCounts;
  /** A game's name from its id (`undefined` while the list has not loaded). */
  titleOf: (game: string) => string | undefined;
}

const ShellContext = createContext<ShellValue | null>(null);

export const ShellProvider = ShellContext.Provider;

/** The app shell's state and actions, for the screens: scan state, rescan, first-run, update counts. */
export function useShell(): ShellValue {
  const value = useContext(ShellContext);
  if (!value) throw new Error("useShell() needs the app shell");
  return value;
}
