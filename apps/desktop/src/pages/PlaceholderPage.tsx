import { EmptyState, type IconName } from "@fgsa/ui";
import { useMessages, type MessageKey } from "../messages";

/**
 * What every page is until its screen task replaces it: an empty state that names the page.
 * Not exported from `pages/index.ts`; the pages import it and later tasks delete the import.
 */
export function PlaceholderPage({ name, icon }: { name: MessageKey; icon: IconName }) {
  const msg = useMessages();
  return (
    <EmptyState
      data-testid={`page-${name}`}
      icon={icon}
      title={msg("page.empty", { page: msg(name) })}
      body={msg("page.emptyBody")}
    />
  );
}
