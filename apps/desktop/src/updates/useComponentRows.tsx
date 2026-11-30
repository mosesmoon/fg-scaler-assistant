import { useCallback, useState, type ReactNode } from "react";
import { Banner, Button, ComponentRow, ConfirmDialog, ProgressBar, StatusPill, Tag } from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useMessages, type MessageFunction } from "../messages";
import { useBusy } from "./busy";
import { chosenPack, metaOf, packNameKey, packOfKey, type ComponentDto } from "./catalog";
import { DownloadConsent, type ConsentItem } from "./DownloadConsent";
import { UnverifiedDialog } from "./UnverifiedDialog";
import { formatSize, versionsLine } from "./format";
import { percentOf, useDownloads } from "./useDownloads";
import type { api } from "@fgsa/ui";

const AMD_LITE = "amd-fsr4-lite";

/** The display name of a component (an unknown key is shown as it is). */
export function componentName(component: Pick<ComponentDto, "key">, msg: MessageFunction): string {
  const meta = metaOf(component.key);
  const pack = packOfKey(component.key);
  if (pack) return msg(meta.name, { pack: msg(packNameKey(pack)) });
  return meta.desc === "" ? component.key : msg(meta.name);
}

/** What a consent dialog lists for a component. */
export function consentItem(component: ComponentDto, msg: MessageFunction): ConsentItem {
  return { key: component.key, name: componentName(component, msg), source: metaOf(component.key).source, bytes: component.size };
}

export interface RowContext {
  settings: api.SettingsDto | null;
  gpu: api.ResultOf<"app.gpu"> | undefined;
  /** Reads the page's data again. */
  onChanged: () => void;
}

/**
 * The rows of the downloadable components (`components.status`) and everything they open: the
 * download consent, the "unverified file" decision, the remove confirmation and the error banner.
 * The page puts `row(component)` where each row belongs and `dialogs` once anywhere.
 */
export function useComponentRows({ settings, gpu, onChanged }: RowContext) {
  const msg = useMessages();
  const message = useErrorMessage();
  const client = useClient();
  const busy = useBusy();
  const downloads = useDownloads(onChanged);
  const [consent, setConsent] = useState<ComponentDto | null>(null);
  const [removing, setRemoving] = useState<ComponentDto | null>(null);
  const [removeError, setRemoveError] = useState<unknown>(null);
  const pack = chosenPack(settings, gpu);
  const otherBusy = busy.current !== null;

  const download = useCallback(
    (component: ComponentDto) => {
      setConsent(null);
      void busy.run("download", () => downloads.start([component.key]));
    },
    [busy, downloads],
  );

  const remove = useCallback(
    (component: ComponentDto) => {
      setRemoving(null);
      setRemoveError(null);
      void busy.run("remove", async () => {
        try {
          await client.call("components.remove", { keys: [component.key] });
        } catch (failure) {
          setRemoveError(failure);
        }
        onChanged();
      });
    },
    [busy, client, onChanged],
  );

  const row = (component: ComponentDto): ReactNode => {
    const meta = metaOf(component.key);
    const name = componentName(component, msg);
    const packKey = packOfKey(component.key);
    const forThisPc = packKey !== null && packKey === pack.pack;
    const downloading = downloads.running && downloads.keys.includes(component.key);
    const percent = percentOf(downloads.progress[component.key]);
    const size = formatSize(component.size);
    const installed = versionsLine(component.installed);
    const needsDownload = component.state === "not_installed" || component.state === "update_available";
    const unverified = component.state === "unverified";
    const disabledReason = otherBusy && !downloading ? msg("updates.busy") : undefined;

    let status: ReactNode;
    if (downloading) status = <StatusPill status="downloading" percent={percent ?? 0} />;
    else if (unverified) status = <StatusPill status="noProfile" label={msg("updates.status.unverified")} />;
    else if (component.state === "not_installed") status = <StatusPill status="notDownloaded" />;
    else if (component.state === "update_available") status = <StatusPill status="updateAvailable" />;
    else status = <StatusPill status="upToDate" />;

    const actions: ReactNode[] = [];
    if (unverified) {
      actions.push(
        <Button key="review" variant="update" size="sm" icon="shield" disabled={otherBusy} disabledReason={disabledReason} onClick={() => setConsent(component)}>
          {msg("updates.action.review")}
        </Button>,
      );
    } else if (needsDownload && !downloading) {
      actions.push(
        <Button
          key="get"
          variant={component.state === "update_available" ? "update" : "neutral"}
          size="sm"
          icon={component.state === "update_available" ? "up" : "download"}
          disabled={otherBusy}
          disabledReason={disabledReason}
          aria-label={msg(component.state === "update_available" ? "updates.action.updateName" : "updates.action.downloadName", { name })}
          onClick={() => setConsent(component)}
        >
          {msg(component.state === "update_available" ? "action.update" : "action.download")}
        </Button>,
      );
    }
    if (component.installed.length > 0 && !downloading) {
      actions.push(
        <Button key="remove" variant="ghost" size="sm" icon="trash" disabled={otherBusy} disabledReason={disabledReason} aria-label={msg("updates.action.removeName", { name })} onClick={() => setRemoving(component)}>
          {msg("updates.action.removeDownload")}
        </Button>,
      );
    }

    return (
      <ComponentRow
        key={component.key}
        concept={meta.group}
        name={name}
        tags={
          <>
            {component.experimental ? <Tag kind="experimental" /> : null}
            {forThisPc ? <Tag kind="neutral" label={msg("tag.autoByGpu")} /> : null}
            {meta.hint ? <Tag kind="neutral" label={msg(meta.hint)} /> : null}
          </>
        }
        description={
          <>
            {meta.desc ? msg(meta.desc) : null}
            {forThisPc ? ` ${msg(pack.reason === "settings" ? "updates.pack.becauseSettings" : "updates.pack.becauseGpu", { gpu: gpu?.main?.name || msg("updates.pack.yourGpu") })}` : null}
            {component.state !== "ready" && size ? ` ${msg("updates.size", { size })}` : null}
            {component.state === "update_available" && installed ? ` ${msg("updates.keepsCopies")}` : null}
          </>
        }
        usedBy={component.used_by > 0 ? msg("updates.usedBy", { count: component.used_by }) : undefined}
        installed={installed ?? msg("updates.notInstalled")}
        latest={component.manifest_version ?? ""}
        hasUpdate={component.state === "update_available"}
        status={status}
        actions={actions.length > 0 ? actions : undefined}
        extra={
          downloading ? (
            <div className="upd-progress">
              <ProgressBar value={percent} label={msg("updates.progress.download", { name })} showValue />
              <span className="fgsa-muted fgsa-small">{progressText(downloads.progress[component.key], msg)}</span>
            </div>
          ) : undefined
        }
      />
    );
  };

  const dialogs = (
    <>
      {consent ? (
        <DownloadConsent
          open
          items={[consentItem(consent, msg)]}
          amdLicense={consent.key === AMD_LITE}
          onCancel={() => setConsent(null)}
          onConfirm={() => download(consent)}
        />
      ) : null}
      <ConfirmDialog
        open={removing !== null}
        onClose={() => setRemoving(null)}
        tone="warning"
        title={msg("updates.remove.title", { name: removing ? componentName(removing, msg) : "" })}
        actions={[
          { label: msg("action.cancel"), default: true, onClick: () => setRemoving(null) },
          { label: msg("action.remove"), variant: "remove", onClick: () => removing && remove(removing) },
        ]}
      >
        <p>{msg("updates.remove.body")}</p>
      </ConfirmDialog>
      <UnverifiedDialog file={downloads.running ? null : downloads.unverified} onDecide={(accept) => void downloads.decide(accept)} />
    </>
  );

  const errors = (
    <>
      {downloads.error ? (
        <Banner
          tone="danger"
          title={msg("updates.download.failed")}
          body={message(downloads.error)}
          dismissible
          onDismiss={downloads.clear}
        />
      ) : null}
      {removeError ? (
        <Banner tone="danger" title={msg("updates.remove.failed")} body={message(removeError)} dismissible onDismiss={() => setRemoveError(null)} />
      ) : null}
    </>
  );

  return { row, dialogs, errors, downloads };
}

function progressText(progress: { done: number; total: number } | undefined, msg: MessageFunction): string {
  if (!progress || progress.total <= 0) return msg("updates.progress.waiting");
  return msg("updates.progress.bytes", { done: formatSize(progress.done) ?? "0 MB", total: formatSize(progress.total) ?? "" });
}
