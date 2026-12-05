import { useState, type ReactNode } from "react";
import { api, Banner, Button, Checkbox, ComponentRow, ConfirmDialog, ProgressBar, StatusPill } from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useTask } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { useBusy } from "./busy";
import { DownloadConsent } from "./DownloadConsent";
import { FgShadersFact } from "./FgShaders";

type MakoStatus = api.ResultOf<"mako.status">;
type Plugin = Extract<MakoStatus["policy"], { plugin: unknown }>["plugin"];

/** The package name the design names for the system package of MAKO Renderer. */
export const MAKO_PACKAGE = "mako-renderer-bin";
const MAKO_SOURCE = "github.com/eugeniosegala/MAKO";

export type MakoAction = "install" | "update" | "none";

/** What the policy lets this tool do: the one button the row offers (before the "no installable build" case). */
export function makoAction(status: MakoStatus): MakoAction {
  const { policy, update } = status;
  if (policy.kind === "can_install") return "install";
  if (policy.kind === "can_update" && update.kind === "update_available") return "update";
  return "none";
}

/** The version in the "latest" column: the target of an update, else what is installed. */
export function makoLatest(status: MakoStatus): string {
  if (status.update.kind === "update_available") return status.update.target;
  return status.version ?? "";
}

function pluginName(plugin: Plugin, msg: MessageFunction): string {
  return msg(`updates.mako.plugin.${plugin}`);
}

export interface MakoBlockProps {
  status: MakoStatus;
  /** What `lossless.status` said; `undefined` when that method did not answer. */
  lossless: api.ResultOf<"lossless.status"> | undefined;
  /** The download size of the Renderer when the component list knows it (0: not known beforehand). */
  size: number;
  /** Reads the page's data again. */
  onChanged: () => void;
}

/** MAKO Renderer: what is installed and by whom, and the one action its policy allows. */
export function MakoBlock({ status, lossless, size, onChanged }: MakoBlockProps) {
  const msg = useMessages();
  const message = useErrorMessage();
  const client = useClient();
  const busy = useBusy();
  const install = useTask("mako.install");
  const uninstall = useTask("mako.uninstall");
  const [consent, setConsent] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [purge, setPurge] = useState(false);
  const [uninstalled, setUninstalled] = useState<api.ResultOf<"mako.uninstall"> | null>(null);
  const [lossFailure, setLossFailure] = useState<unknown>(null);
  const [lossDone, setLossDone] = useState<api.ResultOf<"lossless.configure"> | null>(null);

  const { policy, update } = status;
  const action = makoAction(status);
  const installing = install.status === "running";
  const removing = uninstall.status === "running";
  const otherBusy = busy.current !== null && !installing && !removing;
  const noBuild = policy.kind === "can_install" && update.kind === "not_installed" && !update.can_install;
  const owner = policy.kind === "managed_by_system_package" || policy.kind === "managed_by_decky" || policy.kind === "conflict" || policy.kind === "unknown_owner";
  const canUninstall = policy.kind === "can_update" && status.installed;
  // A Decky plugin that is installed without a Renderer of its own: it blocks nothing, but its own
  // install button would replace what this tool installs.
  const idlePlugin = policy.kind === "can_install" || policy.kind === "can_update" ? status.installs.find((found) => found.kind.startsWith("decky_") && !found.complete) : undefined;

  const runInstall = () => {
    setConsent(false);
    setUninstalled(null);
    void busy
      .run("mako-install", () => install.start({}))
      .catch(() => undefined)
      .finally(onChanged);
  };
  const runUninstall = () => {
    setConfirmRemove(false);
    install.reset();
    void busy
      .run("mako-uninstall", () => uninstall.start({ purge_configuration: purge }))
      .then(setUninstalled)
      .catch(() => undefined)
      .finally(() => {
        setPurge(false);
        onChanged();
      });
  };
  const configureLossless = () => {
    setLossFailure(null);
    void busy
      .run("lossless", () => client.call("lossless.configure", {}))
      .then(setLossDone)
      .catch(setLossFailure)
      .finally(onChanged);
  };

  const stage = install.progress?.stage ?? "download";
  let pill: ReactNode;
  if (installing) {
    pill =
      stage === "download" ? (
        <StatusPill status="downloading" percent={install.percent ?? 0} />
      ) : (
        <StatusPill status="working" operation={msg(`updates.mako.stage.${stage}`)} />
      );
  } else if (removing) pill = <StatusPill status="working" operation={msg("updates.mako.removing")} />;
  else if (policy.kind === "managed_by_system_package") pill = <StatusPill status="managedBySystem" />;
  else if (policy.kind === "managed_by_decky") pill = <StatusPill status="managedBySystem" label={msg("status.managedByDecky")} />;
  else if (policy.kind === "conflict" || policy.kind === "unknown_owner") pill = <StatusPill status="noProfile" label={msg(policy.kind === "conflict" ? "updates.mako.conflict" : "updates.mako.unknownOwner")} />;
  else if (!status.installed) pill = <StatusPill status="notDownloaded" />;
  else if (update.kind === "update_available") pill = <StatusPill status="updateAvailable" />;
  else pill = <StatusPill status="upToDate" />;

  const actions: ReactNode[] = [];
  if (action === "install" && !installing) {
    actions.push(
      <Button key="install" variant="install" size="sm" icon="download" disabled={otherBusy || noBuild} disabledReason={noBuild ? msg("updates.mako.noBuild") : otherBusy ? msg("updates.busy") : undefined} onClick={() => setConsent(true)}>
        {msg("action.install")}
      </Button>,
    );
  }
  if (action === "update" && !installing) {
    actions.push(
      <Button key="update" variant="update" size="sm" icon="up" disabled={otherBusy} disabledReason={otherBusy ? msg("updates.busy") : undefined} onClick={() => setConsent(true)}>
        {msg("action.update")}
      </Button>,
    );
  }
  if (canUninstall && !installing && !removing) {
    actions.push(
      <Button key="uninstall" variant="ghost" size="sm" icon="trash" disabled={otherBusy} disabledReason={otherBusy ? msg("updates.busy") : undefined} onClick={() => setConfirmRemove(true)}>
        {msg("updates.mako.uninstall")}
      </Button>,
    );
  }

  const owners =
    policy.kind === "managed_by_system_package"
      ? msg("updates.mako.bySystem", { package: MAKO_PACKAGE, version: policy.version ?? msg("updates.versionUnknown") })
      : policy.kind === "managed_by_decky"
        ? msg("updates.mako.byDecky", { plugin: pluginName(policy.plugin, msg) })
        : policy.kind === "unknown_owner"
          ? msg("updates.mako.unknownOwnerBody")
          : null;

  const lossFound = lossless ? lossless.found !== null : status.lossless_scaling !== null;
  const lossSet = lossless ? lossless.configured_in_mako : status.lossless_scaling !== null;

  const extra = (
    <div className="upd-extra" data-testid="mako-extra">
      {installing ? (
        <div className="upd-progress">
          <ProgressBar value={install.percent} label={msg("updates.mako.installProgress")} showValue />
          <span className="fgsa-muted fgsa-small">{msg(`updates.mako.stage.${stage}`)}</span>
        </div>
      ) : null}
      {owners ? (
        <p className="upd-note" data-testid="mako-owner">
          {owners}
        </p>
      ) : null}
      {idlePlugin ? (
        <p className="upd-note" data-testid="mako-idle-plugin">
          {msg("updates.mako.idlePlugin", { plugin: msg(`updates.mako.kind.${idlePlugin.kind}`) })}
        </p>
      ) : null}
      {policy.kind === "conflict" ? (
        <Banner tone="warn" title={msg("updates.mako.conflictTitle", { plugin: pluginName(policy.plugin, msg) })} body={msg("updates.mako.conflictBody")} />
      ) : null}
      <ul className="upd-facts">
        <li>
          {msg("updates.mako.found", {
            what:
              status.installs.length === 0
                ? msg("updates.mako.kind.none")
                : status.installs.map((found) => `${msg(`updates.mako.kind.${found.kind}`)}${found.version ? ` ${found.version}` : ""}${found.complete ? "" : ` (${msg(found.kind.startsWith("decky_") ? "updates.mako.pluginOnly" : "updates.mako.incomplete")})`}`).join(" · "),
          })}
        </li>
        {status.installed ? (
          <li>
            {msg("updates.mako.config", { state: msg(`updates.mako.config.${status.config}`) })}
            {status.config === "missing" && policy.kind === "can_update" ? (
              <>
                {" "}
                <Button size="sm" disabled={busy.current !== null} onClick={runInstall}>
                  {msg("updates.mako.createConfig")}
                </Button>
              </>
            ) : null}
          </li>
        ) : null}
        {api.fgShadersAvailable(status) ? <FgShadersFact disabled={busy.current !== null} /> : null}
        {update.kind === "newer_upstream" ? (
          <li data-testid="mako-upstream">
            <StatusPill status="upstreamNewer" version={update.latest} /> <span className="fgsa-muted">{msg("updates.upstreamInfo")}</span>
          </li>
        ) : null}
        {update.kind === "manifest_version_invalid" ? <li>{msg("updates.mako.manifestInvalid", { version: update.version })}</li> : null}
        <li data-testid="mako-lossless">
          {lossFound ? (
            <>
              {msg("updates.lossless.found")}
              {lossless?.found ? <span className="fgsa-mono"> {lossless.found}</span> : null}
              {lossSet ? ` · ${msg("updates.lossless.set")}` : null}
              {!lossSet ? (
                <>
                  {" "}
                  <Button size="sm" disabled={busy.current !== null} onClick={configureLossless}>
                    {msg("updates.lossless.configure")}
                  </Button>
                </>
              ) : null}
            </>
          ) : (
            <>
              {msg("updates.lossless.missing")} <span className="fgsa-muted">{msg("updates.lossless.neededFor")}</span>
            </>
          )}
        </li>
      </ul>
      {lossDone ? <Banner tone="info" icon="check" title={msg(lossDone.changed ? "updates.lossless.done" : "updates.lossless.alreadySet")} dismissible onDismiss={() => setLossDone(null)} /> : null}
      {lossFailure ? <Banner tone="danger" title={msg("updates.lossless.failed")} body={message(lossFailure)} dismissible onDismiss={() => setLossFailure(null)} /> : null}
      {install.status === "error" && install.error ? (
        <Banner
          tone="danger"
          title={msg("updates.mako.installFailed")}
          body={message(install.error)}
          action={
            <Button size="sm" onClick={() => setConsent(true)}>
              {msg("action.retry")}
            </Button>
          }
          dismissible
          onDismiss={install.reset}
        />
      ) : null}
      {install.status === "success" && install.result ? (
        <Banner
          tone={install.result.config.kind === "created" || install.result.config.kind === "already_exists" ? "info" : "warn"}
          icon="check"
          title={msg("updates.mako.installed", { version: install.result.to })}
          body={msg(`updates.mako.initial.${install.result.config.kind}`)}
          dismissible
          onDismiss={install.reset}
        />
      ) : null}
      {uninstall.status === "error" && uninstall.error ? (
        <Banner tone="danger" title={msg("updates.mako.uninstallFailed")} body={message(uninstall.error)} dismissible onDismiss={uninstall.reset} />
      ) : null}
      {uninstalled ? (
        <Banner
          tone={uninstalled.managed_games.length > 0 ? "warn" : "info"}
          icon="check"
          title={msg("updates.mako.uninstalled")}
          body={
            <>
              {uninstalled.configuration_kept ? msg("updates.mako.configKept") : msg("updates.mako.configRemoved")}
              {uninstalled.managed_games.length > 0 ? ` ${msg("updates.mako.managedGames", { count: uninstalled.managed_games.length })}` : ""}
            </>
          }
          dismissible
          onDismiss={() => setUninstalled(null)}
        />
      ) : null}
    </div>
  );

  return (
    <>
      <ComponentRow
        concept="fg"
        name={msg("updates.comp.mako.name")}
        description={msg("updates.comp.mako.desc")}
        installed={status.installed ? (status.version ?? msg("updates.versionUnknown")) : msg("updates.notInstalled")}
        latest={makoLatest(status)}
        hasUpdate={action === "update"}
        status={pill}
        actions={actions.length > 0 ? actions : undefined}
        extra={extra}
      />
      {consent ? (
        <DownloadConsent
          open
          items={[{ key: "mako-renderer", name: msg("updates.comp.mako.name"), source: MAKO_SOURCE, bytes: size }]}
          onCancel={() => setConsent(false)}
          onConfirm={runInstall}
        >
          <p className="fgsa-muted fgsa-small">{msg("updates.mako.consentNote")}</p>
        </DownloadConsent>
      ) : null}
      <ConfirmDialog
        open={confirmRemove}
        onClose={() => setConfirmRemove(false)}
        tone="warning"
        title={msg("updates.mako.uninstallTitle")}
        actions={[
          { label: msg("action.cancel"), default: true, onClick: () => setConfirmRemove(false) },
          { label: msg("updates.mako.uninstall"), variant: "remove", onClick: runUninstall },
        ]}
      >
        <p>{msg("updates.mako.uninstallBody")}</p>
        <Checkbox checked={purge} onChange={setPurge} label={msg("updates.mako.purge")} description={msg("updates.mako.purgeHelp")} />
      </ConfirmDialog>
    </>
  );
}
