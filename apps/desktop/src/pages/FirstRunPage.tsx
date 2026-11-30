import { FirstRunGuide } from "../updates/FirstRunGuide";

/**
 * The first-run guide (`#/first-run`, opened by the router while `useShell().firstRun` is set, or
 * again from the settings page). It calls `useShell().completeFirstRun()` on "Get started" and on
 * "Later" (see `updates/FirstRunGuide`).
 */
export function FirstRunPage() {
  return <FirstRunGuide />;
}
