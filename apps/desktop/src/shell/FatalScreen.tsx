import { Button, EmptyState, useT } from "@fgsa/ui";
import type { api } from "@fgsa/ui";
import { useErrorMessage } from "../errors";
import { useMessages } from "../messages";

/**
 * Shown instead of the app when the backend could not be opened (the Rust side reports the typed
 * error) or the settings cannot be read at start-up. Nothing has been changed.
 */
export function FatalScreen({ error, onRetry }: { error: api.RpcError | null; onRetry?: () => void }) {
  const t = useT();
  const msg = useMessages();
  const message = useErrorMessage();
  return (
    <div className="fgsa-desktop-fatal">
      <EmptyState
        role="alert"
        icon="warn"
        title={msg("fatal.title")}
        body={
          <>
            {msg("fatal.body")}
            {error ? (
              <>
                <br />
                {message(error)}
                {error.detail ? (
                  <>
                    <br />
                    <code className="fgsa-mono" aria-label={msg("fatal.detail")}>
                      {error.detail}
                    </code>
                  </>
                ) : null}
              </>
            ) : null}
          </>
        }
        actions={onRetry ? <Button onClick={onRetry}>{msg("startup.retry")}</Button> : undefined}
      />
      <span className="fgsa-sr-only">{t("banner.error")}</span>
    </div>
  );
}
