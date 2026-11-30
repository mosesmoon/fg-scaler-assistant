import { ComponentsScreen } from "../updates/ComponentsScreen";

/**
 * The components and updates tab (`#/updates`). The top bar's "Update all" button opens it as
 * `#/updates?action=update-all`, which starts the batch's consent (see `updates/ComponentsScreen`).
 */
export function ComponentsPage() {
  return <ComponentsScreen />;
}
