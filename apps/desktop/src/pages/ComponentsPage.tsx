import { PlaceholderPage } from "./PlaceholderPage";

/**
 * The components and updates tab (`#/updates`). The top bar's "Update all" button opens it as
 * `#/updates?action=update-all` (read it with `useRouter().params`). Placeholder; the screen task
 * replaces this file's body (keep the export).
 */
export function ComponentsPage() {
  return <PlaceholderPage name="page.updates" icon="download" />;
}
