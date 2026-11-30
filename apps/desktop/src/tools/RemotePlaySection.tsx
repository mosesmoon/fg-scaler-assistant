import { Banner, Button, StatusChip, api } from "@fgsa/ui";
import { useClient, useRpc } from "../hooks";
import { useMessages } from "../messages";
import { ErrorBanner, Loading, ToolSection } from "./parts";
import { useToolError } from "./toolErrors";
import { useAction } from "./useAction";
import type { RemotePlayEnabled, RemotePlayDisabled } from "./types";

/** Steam Remote Play: the MAKO wrapper for Steam's streaming client. */
export function RemotePlaySection() {
  const msg = useMessages();
  const errorText = useToolError();
  const client = useClient();
  const status = useRpc("remote_play.status", {});
  const enable = useAction<RemotePlayEnabled>();
  const disable = useAction<RemotePlayDisabled>();
  const data = status.data;
  const streaming = (data?.running.length ?? 0) > 0;

  const run = async (kind: "enable" | "disable") => {
    if (kind === "enable") {
      disable.clear();
      await enable.run(() => client.call("remote_play.enable", {}));
    } else {
      enable.clear();
      await disable.run(() => client.call("remote_play.disable", {}));
    }
    await status.refetch();
  };

  const unsupportedText = data?.unsupported ? msg(`tools.remotePlay.unsupported.${data.unsupported}`) : undefined;
  const summary = !data
    ? undefined
    : data.unsupported
      ? msg("tools.remotePlay.chip.unsupported")
      : data.installed
        ? msg("tools.remotePlay.chip.enabled")
        : msg("tools.remotePlay.chip.off");
  const enableBlocked = unsupportedText ?? (streaming ? msg("tools.remotePlay.blockedStream", { count: data?.running.length ?? 0 }) : undefined);
  const canDisable = Boolean(data && (data.installed || data.managed || data.conflict));

  return (
    <ToolSection id="remote-play" title={msg("tools.remotePlay.title")} summary={summary} description={msg("tools.remotePlay.desc")}>
      {status.loading ? <Loading /> : null}
      {status.error && !data ? <ErrorBanner error={status.error} onRetry={() => void status.refetch()} /> : null}
      {data ? (
        <>
          <div className="fgsa-tools-row__chips">
            {data.unsupported ? (
              <StatusChip tone="idle" dashed>{msg("tools.remotePlay.chip.unsupported")}</StatusChip>
            ) : data.conflict ? (
              <StatusChip tone="warn" icon="warn">{msg("tools.remotePlay.chip.conflict")}</StatusChip>
            ) : data.installed ? (
              <StatusChip tone="ok" icon="check">{msg("tools.remotePlay.chip.enabled")}</StatusChip>
            ) : (
              <StatusChip tone="idle" dashed>{msg("tools.remotePlay.chip.off")}</StatusChip>
            )}
            {streaming ? (
              <StatusChip tone="info" live>{msg("tools.remotePlay.streams", { count: data.running.length })}</StatusChip>
            ) : null}
          </div>
          {unsupportedText ? <p className="fgsa-tools-quiet">{unsupportedText}</p> : null}
          {data.conflict ? <Banner tone="warn" title={msg("tools.remotePlay.conflict")} body={msg("tools.remotePlay.conflictBody")} /> : null}
          {data.installed ? (
            <dl className="fgsa-tools-kv">
              {data.profile_name ? (
                <>
                  <dt>{msg("tools.remotePlay.profile")}</dt>
                  <dd>{data.profile_name}</dd>
                </>
              ) : null}
              {data.launcher ? (
                <>
                  <dt>{msg("tools.remotePlay.launcher")}</dt>
                  <dd className="fgsa-tools-mono">{data.launcher}</dd>
                </>
              ) : null}
              {data.configuration ? (
                <>
                  <dt>{msg("tools.remotePlay.configuration")}</dt>
                  <dd className="fgsa-tools-mono">{data.configuration}</dd>
                </>
              ) : null}
            </dl>
          ) : null}
          {data.installed && !data.recorded ? <p className="fgsa-tools-small">{msg("tools.remotePlay.notRecorded")}</p> : null}
          <div className="fgsa-tools-toolbar">
            {!data.installed ? (
              <Button
                variant="install"
                loading={enable.busy}
                disabled={Boolean(enableBlocked) || !data.available}
                disabledReason={enableBlocked ?? (data.available ? undefined : msg("tools.remotePlay.notAvailable"))}
                onClick={() => void run("enable")}
              >
                {msg("tools.remotePlay.enable")}
              </Button>
            ) : null}
            {canDisable ? (
              <Button
                variant="remove"
                loading={disable.busy}
                disabledReason={streaming ? msg("tools.remotePlay.blockedStream", { count: data.running.length }) : undefined}
                disabled={streaming}
                onClick={() => void run("disable")}
              >
                {msg("tools.remotePlay.disable")}
              </Button>
            ) : null}
          </div>
        </>
      ) : null}
      {enable.error ? <Banner tone="danger" title={errorText(enable.error)} /> : null}
      {disable.error ? <Banner tone="danger" title={errorText(disable.error)} /> : null}
      {enable.result ? <Banner tone="info" icon="check" title={msg("tools.remotePlay.enabledDone")} body={msg("tools.remotePlay.enabledDoneBody", { client: enable.result.client })} /> : null}
      {disable.result ? (
        <Banner
          tone={disable.result === "steam_replaced_client" ? "warn" : "info"}
          icon={disable.result === "steam_replaced_client" ? "warn" : "check"}
          title={msg(`tools.remotePlay.disabled.${disable.result}`)}
          body={disable.result === "steam_replaced_client" ? msg("tools.remotePlay.disabled.steam_replaced_clientBody") : undefined}
        />
      ) : null}
    </ToolSection>
  );
}
