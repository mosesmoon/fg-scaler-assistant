import { Banner, Button, Pill, type api } from "@fgsa/ui";
import { useErrorMessage } from "../errors";
import { useMessages } from "../messages";
import { useBusy } from "./busy";
import { useTask } from "../hooks";

type Manifest = api.ResultOf<"components.manifest_status">;

const SOURCE_KEY: Record<Manifest["manifest"], string> = {
  remote: "updates.manifest.remote",
  cache: "updates.manifest.cache",
  bundled: "updates.manifest.bundled",
};

/** True when the manifest in use did not come from the network this session (the list may be old). */
export function isOffline(status: Manifest | undefined): boolean {
  return status !== undefined && status.manifest !== "remote";
}

export interface ManifestBarProps {
  status: Manifest | undefined;
  /** Called after the manifests were fetched again (the page reads everything again). */
  onRefreshed: () => void;
}

/** The manifest line (source and date), the "Check for updates" button and what it found. */
export function ManifestBar({ status, onRefreshed }: ManifestBarProps) {
  const msg = useMessages();
  const message = useErrorMessage();
  const busy = useBusy();
  const refresh = useTask("components.refresh_manifests");
  const checking = refresh.status === "running";

  const check = () =>
    void busy
      .run("refresh", () => refresh.start({}))
      .catch(() => undefined)
      .finally(onRefreshed);

  return (
    <>
      <div className="upd-manifest">
        {status ? (
          <Pill icon="globe" dot={status.manifest === "remote" ? "ok" : "warn"} data-testid="manifest-pill">
            {msg("updates.manifest.line", { source: msg(SOURCE_KEY[status.manifest]), date: status.generated })}
          </Pill>
        ) : null}
        <Button
          icon="refresh"
          loading={checking}
          disabled={busy.current !== null && !checking}
          disabledReason={busy.current !== null && !checking ? msg("updates.busy") : undefined}
          onClick={check}
        >
          {msg("action.checkUpdates")}
        </Button>
      </div>
      {refresh.status === "error" && refresh.error ? (
        <Banner
          tone="warn"
          title={msg("updates.manifest.checkFailed")}
          body={message(refresh.error)}
          dismissible
          onDismiss={refresh.reset}
          action={
            <Button size="sm" onClick={check}>
              {msg("action.retry")}
            </Button>
          }
        />
      ) : null}
      {isOffline(status) && status ? (
        <Banner
          tone="info"
          icon="globe"
          title={msg("updates.offline.title")}
          body={msg(status.manifest === "cache" ? "updates.offline.bodyCache" : "updates.offline.bodyBundled", { date: status.generated })}
        />
      ) : null}
    </>
  );
}
