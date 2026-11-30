// What the scan is doing right now, in words: the stage the backend reports
// (`progress.games.scan.*`: "Reading the Steam library…", "Checking the game folders…"), then
// "Updating MAKO profiles…" for the sync after it. Used by the shell's progress bar (start-up and
// rescan) and the first-run guide.

import { progressText, useI18n, type Translator } from "@fgsa/ui";
import { lookupMessage } from "../messages";
import type { StartupState } from "../startup";

/** The text for the scan's current step. */
export function scanStepText(startup: Pick<StartupState, "phase" | "progress">, i18n: Pick<Translator, "td" | "has" | "language">): string {
  if (startup.phase === "sync") return lookupMessage(i18n.language, "startup.sync") ?? "startup.sync";
  const key = startup.progress?.text_key;
  if (key && i18n.has(key)) return progressText(i18n.td, i18n.has, startup.progress);
  return lookupMessage(i18n.language, "startup.scan") ?? "startup.scan";
}

/** `scanStepText` for the current language. */
export function useScanText(startup: Pick<StartupState, "phase" | "progress">): string {
  return scanStepText(startup, useI18n());
}
