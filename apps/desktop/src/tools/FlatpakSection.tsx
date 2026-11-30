import { useMemo, useState } from "react";
import { Banner, Button, ProgressBar, StatusChip, api, type ChipTone } from "@fgsa/ui";
import { useClient, useRpc, useTask } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { useShell } from "../shell/ShellContext";
import { ErrorBanner, Loading, SwitchRow, ToolSection } from "./parts";
import { useToolError } from "./toolErrors";
import { useAction } from "./useAction";
import type { FlatpakAppDto, FlatpakUndoReport } from "./types";

type App = FlatpakAppDto;

/** The extension state as a chip: text, tone. */
export function extensionChip(state: App["extension"], msg: MessageFunction): { text: string; tone: ChipTone } {
  switch (state.kind) {
    case "installed":
      return { text: msg("tools.flatpak.ext.installed", { version: state.version }), tone: "ok" };
    case "mismatch":
      return { text: msg("tools.flatpak.ext.mismatch", { installed: state.installed.join(", "), needed: state.needed }), tone: "warn" };
    case "not_installed":
      return { text: msg("tools.flatpak.ext.notInstalled"), tone: "idle" };
    case "unsupported":
      return { text: msg("tools.flatpak.ext.unsupported"), tone: "idle" };
    default:
      return { text: msg("tools.flatpak.ext.unknown"), tone: "idle" };
  }
}

/** The override state as a chip: text, tone. */
export function overrideChip(state: App["overrides"], msg: MessageFunction): { text: string; tone: ChipTone } {
  switch (state.kind) {
    case "complete":
      return { text: msg("tools.flatpak.over.complete"), tone: "ok" };
    case "partial":
      return { text: msg("tools.flatpak.over.partial", { present: state.present, missing: state.missing }), tone: "warn" };
    case "absent":
      return { text: msg("tools.flatpak.over.absent"), tone: "idle" };
    default:
      return { text: msg("tools.flatpak.over.unknown"), tone: "idle" };
  }
}

function AppRow({ app, onChanged }: { app: App; onChanged: () => void }) {
  const msg = useMessages();
  const errorText = useToolError();
  const client = useClient();
  const setup = useTask("flatpak.setup");
  const undo = useAction<FlatpakUndoReport>();
  const ext = extensionChip(app.extension, msg);
  const over = overrideChip(app.overrides, msg);
  const complete = app.extension.kind === "installed" && app.overrides.kind === "complete";
  const canSetUp = app.extension.kind !== "unsupported";
  const running = setup.status === "running";
  const setupResult = setup.status === "success" ? setup.result : undefined;
  const undoResult = undo.result;

  const runSetup = async () => {
    undo.clear();
    try {
      await setup.start({ app_id: app.app_id });
      onChanged();
    } catch {
      // the task state carries the error
    }
  };
  const runUndo = async () => {
    setup.reset();
    const done = await undo.run(() => client.call("flatpak.undo", { app_id: app.app_id }));
    if (done) onChanged();
  };

  const stage = setup.progress?.stage;
  const stageText =
    stage === "download"
      ? msg("tools.flatpak.stage.download")
      : stage === "install_extension"
        ? msg("tools.flatpak.stage.extension")
        : stage === "apply_overrides"
          ? msg("tools.flatpak.stage.overrides")
          : msg("tools.flatpak.stage.start");

  return (
    <li className="fgsa-tools-row" data-testid={`flatpak-app-${app.app_id}`}>
      <div className="fgsa-tools-row__main">
        <span className="fgsa-tools-row__name">{app.name}</span>
        <span className="fgsa-tools-small fgsa-tools-mono">{app.app_id}</span>
        <div className="fgsa-tools-row__chips">
          <StatusChip tone={ext.tone} dashed={ext.tone === "idle"}>{msg("tools.flatpak.extension", { state: ext.text })}</StatusChip>
          <StatusChip tone={over.tone} dashed={over.tone === "idle"}>{msg("tools.flatpak.overrides", { state: over.text })}</StatusChip>
        </div>
      </div>
      <div className="fgsa-tools-row__actions">
        <Button
          size="sm"
          variant={complete ? "neutral" : "install"}
          loading={running}
          disabled={undo.busy}
          disabledReason={canSetUp ? undefined : msg("tools.flatpak.unsupportedApp")}
          onClick={() => void runSetup()}
        >
          {complete ? msg("tools.flatpak.setUpAgain") : msg("tools.flatpak.setUp")}
        </Button>
        {app.applied_by_us ? (
          <Button size="sm" variant="remove" loading={undo.busy} disabled={running} onClick={() => void runUndo()}>
            {msg("tools.flatpak.undo")}
          </Button>
        ) : null}
      </div>
      {running ? (
        <div className="fgsa-tools-row__extra">
          <ProgressBar value={setup.percent} label={stageText} />
          <p className="fgsa-tools-small" role="status">{stageText}</p>
        </div>
      ) : null}
      {setup.status === "error" && setup.error ? (
        <div className="fgsa-tools-row__extra">
          <Banner tone="danger" title={errorText(setup.error)} />
        </div>
      ) : null}
      {undo.error ? (
        <div className="fgsa-tools-row__extra">
          <Banner tone="danger" title={errorText(undo.error)} />
        </div>
      ) : null}
      {setupResult ? (
        <div className="fgsa-tools-row__extra">
          <Banner
            tone="info"
            icon="check"
            title={msg("tools.flatpak.setupDone", { branch: setupResult.branch })}
            body={msg("tools.flatpak.setupDoneBody", {
              files: setupResult.filesystem_added,
              env: setupResult.environment_added,
            }) + (setupResult.extension_reinstalled ? " " + msg("tools.flatpak.setupReinstalled") : "")}
          />
        </div>
      ) : null}
      {undoResult ? (
        <div className="fgsa-tools-row__extra">
          <Banner
            tone="info"
            icon="check"
            title={msg("tools.flatpak.undoDone", { count: undoResult.filesystem_removed + undoResult.environment_removed })}
            body={undoResult.extension_left_installed ? msg("tools.flatpak.undoExtensionStays") : undefined}
          />
        </div>
      ) : null}
    </li>
  );
}

/** Flatpak apps: MAKO for Flatpak launchers and emulators. */
export function FlatpakSection() {
  const msg = useMessages();
  const { summary } = useShell();
  const status = useRpc("flatpak.status", {});
  const components = useRpc("components.status", {});
  const [showAll, setShowAll] = useState(false);

  const apps = useMemo(() => {
    const all = status.data?.apps ?? [];
    return [...all].sort((a, b) => Number(b.relevant) - Number(a.relevant) || a.name.localeCompare(b.name));
  }, [status.data]);
  const shown = showAll ? apps : apps.filter((app) => app.relevant);
  const hidden = apps.length - apps.filter((app) => app.relevant).length;
  const makoVersion = components.data?.find((component) => component.component === "mako-renderer")?.installed[0];
  const makoMissing = summary ? !summary.mako_installed : makoVersion === undefined && components.data !== undefined;
  const notApplicable = status.data !== undefined && !status.data.flatpak_available;

  return (
    <ToolSection
      id="flatpak"
      title={msg("tools.flatpak.title")}
      summary={notApplicable ? msg("tools.flatpak.summaryNone") : undefined}
      description={msg("tools.flatpak.desc")}
    >
      {status.loading ? <Loading /> : null}
      {status.error && !status.data ? <ErrorBanner error={status.error} onRetry={() => void status.refetch()} /> : null}
      {notApplicable ? <p className="fgsa-tools-quiet">{msg("tools.flatpak.notApplicable")}</p> : null}
      {status.data?.flatpak_available ? (
        <>
          {makoMissing ? (
            <Banner tone="warn" title={msg("tools.flatpak.needMako")} body={msg("tools.flatpak.needMakoBody")} />
          ) : (
            <p className="fgsa-tools-small">
              {makoVersion ? msg("tools.flatpak.makoVersion", { version: makoVersion }) : msg("tools.flatpak.bundleNote")}
            </p>
          )}
          <div className="fgsa-tools-toolbar">
            <SwitchRow label={msg("tools.flatpak.showAll")} checked={showAll} onChange={setShowAll} />
            {!showAll && hidden > 0 ? <span className="fgsa-tools-small">{msg("tools.flatpak.hiddenCount", { count: hidden })}</span> : null}
          </div>
          {shown.length === 0 ? (
            <p className="fgsa-tools-quiet">{msg("tools.flatpak.noApps")}</p>
          ) : (
            <ul className="fgsa-tools-list" aria-label={msg("tools.flatpak.listLabel")}>
              {shown.map((app) => (
                <AppRow key={app.app_id} app={app} onChanged={() => void status.refetch()} />
              ))}
            </ul>
          )}
        </>
      ) : null}
    </ToolSection>
  );
}
