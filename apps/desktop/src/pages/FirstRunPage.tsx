import { PlaceholderPage } from "./PlaceholderPage";

/**
 * The first-run guide (`#/first-run`, opened by the router while `useShell().firstRun` is set).
 * Placeholder; the screen task replaces this file's body (keep the export) and calls
 * `useShell().completeFirstRun()` on "Get started" or "Later".
 */
export function FirstRunPage() {
  return <PlaceholderPage name="page.firstRun" icon="star" />;
}
