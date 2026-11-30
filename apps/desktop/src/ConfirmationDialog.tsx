// The dialogs of the backend's confirmation questions (UIUX 4.11, mockup 06), one implementation
// for every screen that runs a change through the `needs_confirmation` loop (the games page, the
// upscaling panel, the details panel): download consent, the one-time Lossy warning with the
// upstream WARNING.txt, anti-cheat, an experimental backend, third-party downloads, close Steam,
// close a launcher and an unverified file. The safe choice is the default focus (except "Close
// Steam and apply", which the design makes the default); Escape means no.

import { useEffect, useRef, useState } from "react";
import { Button, ConfirmDialog, DownloadTable, Spinner, WarningText, componentLabel, useI18n, type api } from "@fgsa/ui";
import { useClient } from "./client";
import { useRpc } from "./hooks";
import { useMessages, type MessageFunction } from "./messages";
import { openPath } from "./platform";
import { backendName, vendorList } from "./upscale/names";
import "./confirmation.css";

type Confirmation = api.Confirmation;
type LauncherGroup = Extract<Confirmation, { kind: "close_launcher" }>["launcher"];
type HxDownloads = NonNullable<Extract<Confirmation, { kind: "third_party_downloads" }>["downloads"]>;

export interface ConfirmationDialogProps {
  /** The question to show; `null` shows nothing. */
  confirmation: Confirmation | null;
  /** The game's name, for the questions that name it. */
  gameName: string;
  /** The backend the change is about (`""` when none: repair, update, remove). */
  backend?: string;
  /** The launch changes of the plan, as text (the close-Steam dialog lists them). */
  launchLines?: ReadonlyArray<string>;
  /** Yes (`true`) or no / Escape (`false`). */
  onAnswer: (accepted: boolean) => void;
  /** "Use Exact instead" of the Lossy warning (offered only when given). */
  onUseExact?: () => void;
}

/** Which backend a one-time warning key is about. */
const WARNING_BACKENDS: Record<string, string> = {
  fsr4_lossy_r2: "fsr4:lossy",
  fsr4_lite_lossy: "fsr4:lite_lossy",
};

/** How often a close dialog looks whether the launcher has been closed (tests lower it). */
export const closeTiming = { pollMs: 1000 };

/** A download size as the design shows it: "9 MB", "113 MB", "1.7 GB". */
export function formatSize(bytes: number): string {
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`;
  if (bytes >= 1_000_000) return `${Math.round(bytes / 1_000_000)} MB`;
  if (bytes > 0) return `${Math.max(1, Math.round(bytes / 1000))} KB`;
  return "0 MB";
}

/** The third-party downloads of HelixSR's build, as text lines. */
export function downloadLines(msg: MessageFunction, downloads: HxDownloads | undefined): string[] {
  if (!downloads) return [];
  const lines: string[] = [];
  if (downloads.nvidia_dlss) lines.push(msg("confirm.third.nvidia_dlss"));
  if (downloads.nvidia_frame_generation) lines.push(msg("confirm.third.nvidia_frame_generation"));
  if (downloads.dxc_2607) lines.push(msg("confirm.third.dxc_2607"));
  if (downloads.dxc_2609) lines.push(msg("confirm.third.dxc_2609"));
  if (downloads.amd_driver) lines.push(msg("confirm.third.amd_driver"));
  if (downloads.dxc_2609_linux_vulkan) lines.push(msg("confirm.third.dxc_2609_linux_vulkan"));
  return lines;
}

/** Calls `onClosed` once the launcher is not running (checked every `closeTiming.pollMs`). */
export function useUntilClosed(launcher: LauncherGroup, active: boolean, onClosed: () => void) {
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
    const timer = setInterval(() => void check(), closeTiming.pollMs);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [client, launcher, active]);
}

/** A line with a spinner: "Waiting for Steam to close…". */
export function Waiting({ text }: { text: string }) {
  return (
    <p className="fgsa-confirm-waiting" role="status">
      <Spinner size="sm" decorative />
      <span>{text}</span>
    </p>
  );
}

function CloseSteamDialog(props: ConfirmationDialogProps) {
  const msg = useMessages();
  const [waiting, setWaiting] = useState(false);
  useUntilClosed("steam", waiting, () => props.onAnswer(true));
  const lines = props.launchLines ?? [];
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
      <p>{msg("confirm.steam.body")}</p>
      {lines.length > 0 ? (
        <ul className="fgsa-confirm-list" aria-label={msg("confirm.steam.pending")}>
          {lines.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      ) : null}
      {waiting ? <Waiting text={msg("dialog.steamClose.waiting")} /> : <p>{msg("confirm.steam.safe")}</p>}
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
      <p>{msg("confirm.launcher.body", { launcher })}</p>
      <Waiting text={msg("dialog.launcherClose.waiting")} />
    </ConfirmDialog>
  );
}

/**
 * The one-time warning of a Lossy build: the upstream WARNING.txt itself (`scaler.warning_text`),
 * scrollable, with the file it came from as secondary information; the summary alone while the
 * text is not available (the component is not downloaded yet).
 */
function LossyWarningDialog(props: ConfirmationDialogProps & { confirmation: Extract<Confirmation, { kind: "one_time_warning" }> }) {
  const msg = useMessages();
  const { confirmation, onAnswer } = props;
  const upstream = useRpc("scaler.warning_text", { key: confirmation.key });
  const name = backendName(msg, WARNING_BACKENDS[confirmation.key] ?? props.backend ?? "");
  const text = upstream.data?.text ?? null;
  const source = upstream.data?.source ?? confirmation.text_source;
  const cancel = { label: msg("action.cancel"), default: true, onClick: () => onAnswer(false) } as const;
  return (
    <ConfirmDialog
      open
      width="lg"
      tone="warning"
      title={msg("dialog.lossy.title", { name })}
      onClose={() => onAnswer(false)}
      {...(props.onUseExact ? { secondaryLeft: { label: msg("dialog.lossy.useExact"), onClick: props.onUseExact } } : {})}
      actions={[cancel, { label: msg("dialog.lossy.confirm"), variant: "primary", onClick: () => onAnswer(true) }]}
    >
      <p>{msg("confirm.lossy.intro", { name })}</p>
      {upstream.loading && !upstream.data ? <Waiting text={msg("confirm.lossy.loading")} /> : null}
      {text !== null ? (
        <>
          <WarningText text={text} label={msg("confirm.lossy.textLabel")} data-testid="warning-text" />
          {source ? (
            <p className="fgsa-confirm-source">
              <span className="fgsa-confirm-path">{msg("confirm.lossy.from", { path: source })}</span>
              <Button size="sm" onClick={() => void openPath(source, true)}>
                {msg("confirm.openFile")}
              </Button>
            </p>
          ) : null}
        </>
      ) : !upstream.loading || upstream.data ? (
        source ? (
          <div className="fgsa-confirm-source fgsa-confirm-source--column">
            <p>{msg("confirm.lossy.source")}</p>
            <p className="fgsa-confirm-source">
              <code className="fgsa-confirm-path">{source}</code>
              <Button size="sm" onClick={() => void openPath(source, true)}>
                {msg("confirm.openFile")}
              </Button>
            </p>
          </div>
        ) : (
          <p>{msg("confirm.lossy.notYet")}</p>
        )
      ) : null}
      <p>{msg("confirm.lossy.once")}</p>
    </ConfirmDialog>
  );
}

/** The dialog for the confirmation the backend asks next. */
export function ConfirmationDialog(props: ConfirmationDialogProps) {
  const msg = useMessages();
  const i18n = useI18n();
  const { confirmation, gameName, onAnswer } = props;
  if (!confirmation) return null;
  const cancel = { label: msg("action.cancel"), default: true, onClick: () => onAnswer(false) } as const;
  const common = { open: true, width: "lg" as const, onClose: () => onAnswer(false) };

  switch (confirmation.kind) {
    case "download": {
      const items = confirmation.components.map((component) => ({
        name: `${i18n.has(`component.${component.key}`) ? componentLabel(i18n.td, i18n.has, component.key) : componentLabel(i18n.td, i18n.has, component.component)} ${component.version}`,
        source: component.component,
        size: formatSize(component.size),
      }));
      const total = confirmation.total_bytes || confirmation.components.reduce((sum, component) => sum + component.size, 0);
      return (
        <ConfirmDialog
          {...common}
          tone="consent"
          icon="download"
          title={msg("dialog.download.title", { count: confirmation.components.length })}
          actions={[cancel, { label: msg("dialog.download.confirm"), variant: "primary", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("confirm.download.intro", { game: gameName })}</p>
          <DownloadTable items={items} total={formatSize(total)} label={msg("confirm.download.table")} />
          <p>{msg("confirm.download.note")}</p>
        </ConfirmDialog>
      );
    }
    case "one_time_warning":
      return <LossyWarningDialog {...props} confirmation={confirmation} />;
    case "anti_cheat":
      return (
        <ConfirmDialog
          {...common}
          tone="danger"
          icon="shield"
          title={msg("dialog.antiCheat.title", { name: gameName, anticheat: vendorList(msg, confirmation.vendors) })}
          actions={[cancel, { label: msg("dialog.antiCheat.confirm"), variant: "danger", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("confirm.antiCheat.body")}</p>
          <p>{msg("confirm.antiCheat.advice")}</p>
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
          <ul className="fgsa-confirm-list">
            <li>{msg("confirm.experimental.closed")}</li>
            <li>{msg("confirm.experimental.replaces")}</li>
            <li>{msg("confirm.experimental.installer")}</li>
            <li>{msg("confirm.experimental.enable")}</li>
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
          title={msg("confirm.third.title")}
          actions={[cancel, { label: msg("dialog.download.confirm"), variant: "primary", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("confirm.third.intro")}</p>
          {lines.length > 0 ? (
            <ul className="fgsa-confirm-list">
              {lines.map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
          ) : null}
          <p>{msg("confirm.third.note")}</p>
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
          title={msg("confirm.unverified.title")}
          actions={[cancel, { label: msg("confirm.unverified.confirm"), variant: "primary", onClick: () => onAnswer(true) }]}
        >
          <p>{msg("confirm.unverified.body")}</p>
          <dl className="fgsa-confirm-facts">
            <dt>{msg("confirm.unverified.key")}</dt>
            <dd>{confirmation.key}</dd>
            <dt>{msg("confirm.unverified.size")}</dt>
            <dd>{formatSize(confirmation.size)}</dd>
            <dt>SHA-256</dt>
            <dd className="fgsa-confirm-path">{confirmation.sha256}</dd>
          </dl>
        </ConfirmDialog>
      );
  }
}
