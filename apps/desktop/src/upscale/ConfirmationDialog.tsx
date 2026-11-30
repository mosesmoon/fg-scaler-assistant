// The dialogs of the confirmation sequence of an upscaler change (UIUX 4.11, mockup 06): download
// consent, the one-time Lossy warning, anti-cheat, experimental backend, third-party downloads,
// close Steam, close a launcher and an unverified file. The safe choice is the default focus
// (except "Close Steam and apply", which the design makes the default).

import { useEffect, useRef, useState } from "react";
import { Button, ConfirmDialog, DownloadTable, Spinner, type api } from "@fgsa/ui";
import { useClient } from "../client";
import { useMessages, type MessageFunction } from "../messages";
import { openPath } from "../platform";
import { formatSize, totalSize } from "./format";
import { backendName, vendorList } from "./names";
import type { HxDownloads, LauncherGroup } from "./types";

export interface ConfirmationDialogProps {
  /** The question to show; `null` shows nothing. */
  confirmation: api.Confirmation | null;
  game: api.GameDto;
  /** The backend the change is about (`""` when none: repair, update, remove). */
  backend: string;
  /** The launch changes of the plan, as text (the close-Steam dialog lists them). */
  launchLines: ReadonlyArray<string>;
  /** Yes (`true`) or no / Escape (`false`). */
  onAnswer: (accepted: boolean) => void;
  /** "Use Exact instead" of the Lossy warning. */
  onUseExact: () => void;
}

/** Which backend a one-time warning key is about. */
const WARNING_BACKENDS: Record<string, string> = {
  fsr4_lossy_r2: "fsr4:lossy",
  fsr4_lite_lossy: "fsr4:lite_lossy",
};

/** The third-party downloads of HelixSR's build, as text lines. */
export function downloadLines(msg: MessageFunction, downloads: HxDownloads | undefined): string[] {
  if (!downloads) return [];
  const lines: string[] = [];
  if (downloads.nvidia_dlss) lines.push(msg("upscale.confirm.third.nvidia_dlss"));
  if (downloads.nvidia_frame_generation) lines.push(msg("upscale.confirm.third.nvidia_frame_generation"));
  if (downloads.dxc_2607) lines.push(msg("upscale.confirm.third.dxc_2607"));
  if (downloads.dxc_2609) lines.push(msg("upscale.confirm.third.dxc_2609"));
  if (downloads.amd_driver) lines.push(msg("upscale.confirm.third.amd_driver"));
  if (downloads.dxc_2609_linux_vulkan) lines.push(msg("upscale.confirm.third.dxc_2609_linux_vulkan"));
  return lines;
}

/** Calls `onClosed` once the launcher is not running (checked every second). */
function useUntilClosed(launcher: LauncherGroup, active: boolean, onClosed: () => void) {
  const client = useClient();
  const done = useRef(onClosed);
  done.current = onClosed;
  useEffect(() => {
    if (!active) return undefined;
    let stopped = false;
    const check = async () => {
      try {
        const list = await client.call("launch.launchers", {});
        const entry = list.find((candidate) => candidate.launcher === launcher);
        if (!stopped && entry && !entry.running) {
          stopped = true;
          done.current();
        }
      } catch {
        // The next check tries again.
      }
    };
    void check();
    const timer = setInterval(() => void check(), 1000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [client, launcher, active]);
}

function Waiting({ text }: { text: string }) {
  return (
    <p className="upscale-waiting" role="status">
      <Spinner size="sm" decorative />
      <span>{text}</span>
    </p>
  );
}

function CloseSteamDialog(props: ConfirmationDialogProps) {
  const msg = useMessages();
  const [waiting, setWaiting] = useState(false);
  useUntilClosed("steam", waiting, () => props.onAnswer(true));
  return (
    <ConfirmDialog
      open
      tone="warning"
      icon="refresh"
      width="lg"
      title={msg("dialog.steamClose.title")}
      onClose={() => props.onAnswer(false)}
      secondaryLeft={waiting ? undefined : { label: msg("dialog.steamClose.closeMyself"), onClick: () => setWaiting(true) }}
      actions={[
        { label: msg("action.cancel"), onClick: () => props.onAnswer(false) },
        { label: msg("dialog.steamClose.confirm"), variant: "install", default: true, disabled: waiting, onClick: () => props.onAnswer(true) },
      ]}
    >
      <p>{msg("upscale.confirm.steam.body")}</p>
      {props.launchLines.length > 0 ? (
        <ul className="upscale-list" aria-label={msg("upscale.confirm.steam.pending")}>
          {props.launchLines.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      ) : null}
      {waiting ? <Waiting text={msg("dialog.steamClose.waiting")} /> : <p>{msg("upscale.confirm.steam.safe")}</p>}
    </ConfirmDialog>
  );
}

function CloseLauncherDialog(props: ConfirmationDialogProps & { launcher: LauncherGroup }) {
  const msg = useMessages();
  const launcher = msg(`launcher.${props.launcher}`);
  useUntilClosed(props.launcher, true, () => props.onAnswer(true));
  return (
    <ConfirmDialog
      open
      tone="warning"
      icon="clock"
      width="lg"
      title={msg("dialog.launcherClose.title", { launcher })}
      onClose={() => props.onAnswer(false)}
      actions={[{ label: msg("action.cancel"), default: true, onClick: () => props.onAnswer(false) }]}
    >
      <p>{msg("upscale.confirm.launcher.body", { launcher })}</p>
      <Waiting text={msg("dialog.launcherClose.waiting")} />
    </ConfirmDialog>
  );
}

/** The dialog for the confirmation the backend asks next. */
export function ConfirmationDialog(props: ConfirmationDialogProps) {
  const msg = useMessages();
  const { confirmation, game, backend, onAnswer } = props;
  if (!confirmation) return null;
  const cancel = { label: msg("action.cancel"), default: true, onClick: () => onAnswer(false) } as const;
  const common = { open: true, width: "lg" as const, onClose: () => onAnswer(false) };

  switch (confirmation.kind) {
    case "download": {
      const items = confirmation.components.map((component) => ({
        name: `${component.key} ${component.version}`,
        source: component.component,
        size: formatSize(component.size),
      }));
      return (
        <ConfirmDialog
          {...common}
          tone="consent"
          icon="download"
          title={msg("dialog.download.title", { count: confirmation.components.length })}
          actions={[
            cancel,
            { label: msg("dialog.download.confirm"), variant: "primary", onClick: () => onAnswer(true) },
          ]}
        >
          <p>{msg("upscale.confirm.download.intro", { game: game.display_title })}</p>
          <DownloadTable items={items} total={formatSize(confirmation.total_bytes || totalSize(confirmation.components))} label={msg("upscale.confirm.download.table")} />
          <p>{msg("upscale.confirm.download.note")}</p>
        </ConfirmDialog>
      );
    }
    case "one_time_warning": {
      const name = backendName(msg, WARNING_BACKENDS[confirmation.key] ?? backend);
      const source = confirmation.text_source;
      return (
        <ConfirmDialog
          {...common}
          tone="warning"
          title={msg("dialog.lossy.title", { name })}
          secondaryLeft={{ label: msg("dialog.lossy.useExact"), onClick: props.onUseExact }}
          actions={[cancel, { label: msg("dialog.lossy.confirm"), variant: "primary", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("upscale.confirm.lossy.intro", { name })}</p>
          {source ? (
            <div className="upscale-source">
              <p>{msg("upscale.confirm.lossy.source")}</p>
              <p className="upscale-source__row">
                <code className="upscale-path">{source}</code>
                <Button size="sm" onClick={() => void openPath(source, true)}>
                  {msg("upscale.confirm.openFile")}
                </Button>
              </p>
            </div>
          ) : (
            <p>{msg("upscale.confirm.lossy.notYet")}</p>
          )}
          <p>{msg("upscale.confirm.lossy.once")}</p>
        </ConfirmDialog>
      );
    }
    case "anti_cheat":
      return (
        <ConfirmDialog
          {...common}
          tone="danger"
          icon="shield"
          title={msg("dialog.antiCheat.title", { name: game.display_title, anticheat: vendorList(msg, confirmation.vendors) })}
          actions={[
            cancel,
            { label: msg("dialog.antiCheat.confirm"), variant: "danger", onClick: () => onAnswer(true) },
          ]}
        >
          <p>{msg("upscale.confirm.antiCheat.body")}</p>
          <p>{msg("upscale.confirm.antiCheat.advice")}</p>
        </ConfirmDialog>
      );
    case "experimental": {
      const name = backendName(msg, confirmation.backend);
      return (
        <ConfirmDialog
          {...common}
          tone="experimental"
          icon="flask"
          title={msg("dialog.experimental.title", { name })}
          actions={[cancel, { label: msg("dialog.experimental.confirm", { name }), variant: "switch", onClick: () => onAnswer(true) }]}
        >
          <ul className="upscale-list">
            <li>{msg("upscale.confirm.experimental.closed")}</li>
            <li>{msg("upscale.confirm.experimental.replaces")}</li>
            <li>{msg("upscale.confirm.experimental.installer")}</li>
            <li>{msg("upscale.confirm.experimental.enable")}</li>
          </ul>
        </ConfirmDialog>
      );
    }
    case "third_party_downloads": {
      const lines = downloadLines(msg, confirmation.downloads);
      return (
        <ConfirmDialog
          {...common}
          tone="consent"
          icon="download"
          title={msg("upscale.confirm.third.title")}
          actions={[cancel, { label: msg("dialog.download.confirm"), variant: "primary", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("upscale.confirm.third.intro")}</p>
          {lines.length > 0 ? (
            <ul className="upscale-list">
              {lines.map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
          ) : null}
          <p>{msg("upscale.confirm.third.note")}</p>
        </ConfirmDialog>
      );
    }
    case "close_steam":
      return <CloseSteamDialog {...props} />;
    case "close_launcher":
      return <CloseLauncherDialog {...props} launcher={confirmation.launcher} />;
    case "accept_unverified":
      return (
        <ConfirmDialog
          {...common}
          tone="warning"
          title={msg("upscale.confirm.unverified.title")}
          actions={[cancel, { label: msg("upscale.confirm.unverified.confirm"), variant: "primary", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("upscale.confirm.unverified.body")}</p>
          <dl className="upscale-facts">
            <dt>{msg("upscale.confirm.unverified.key")}</dt>
            <dd>{confirmation.key}</dd>
            <dt>{msg("upscale.confirm.unverified.size")}</dt>
            <dd>{formatSize(confirmation.size)}</dd>
            <dt>SHA-256</dt>
            <dd className="upscale-path">{confirmation.sha256}</dd>
          </dl>
        </ConfirmDialog>
      );
  }
}
