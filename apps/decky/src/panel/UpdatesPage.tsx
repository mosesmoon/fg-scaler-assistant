// Page 3: "update all", the components with their state, MAKO Renderer, and "download and build
// HelixSR". Long tasks keep running when the panel is closed; their progress comes from the task store.

import { ButtonItem, PanelSection, PanelSectionRow } from "@decky/ui";
import { StatusChip, StatusPill, Tag, type StatusKind } from "@fgsa/ui";
import { useEffect } from "react";
import { getClient } from "../backend/client";
import { buildHelixSr, installMakoRenderer, outdatedComponents, updateAll, updateCount } from "../flows/actions";
import { showError } from "../flows/confirmations";
import { useRpc } from "../hooks/useRpc";
import { useMsg, type Msg } from "../i18n";
import { dismissTask, useTask } from "../store/tasks";
import type { ComponentDto, GameDto, HelixSrStatus, MakoStatus } from "../types";
import { ErrorNote, Note, useAction } from "./common";
import { TaskProgressRow, TaskResultRow } from "./TaskProgress";

/** The components shown in the list, in order; the others (7-Zip, shader compilers, Python, ...) are tools of other steps. */
const LISTED: ReadonlyArray<string> = ["anr-fg", "optiscaler", "optiscaler-nightly", "fsr4-dll", "fsr4-valve-deck"];

export interface ComponentSummary {
  component: string;
  installed: string[];
  latest: string | null;
  state: ComponentDto["state"];
  experimental: boolean;
  usedBy: number;
}

/** One row per component (the library has one entry per downloadable file; a row shows the worst state of its files). */
export function summarizeComponents(components: ReadonlyArray<ComponentDto>): ComponentSummary[] {
  const rank: Record<ComponentDto["state"], number> = { update_available: 3, unverified: 2, not_installed: 1, ready: 0 };
  const rows = new Map<string, ComponentSummary>();
  for (const entry of components) {
    if (!LISTED.includes(entry.component)) continue;
    const existing = rows.get(entry.component);
    if (!existing) {
      rows.set(entry.component, {
        component: entry.component,
        installed: [...entry.installed],
        latest: entry.manifest_version,
        state: entry.state,
        experimental: entry.experimental,
        usedBy: entry.used_by,
      });
    } else {
      if (rank[entry.state] > rank[existing.state]) existing.state = entry.state;
      for (const version of entry.installed) if (!existing.installed.includes(version)) existing.installed.push(version);
      existing.usedBy += entry.used_by;
    }
  }
  return LISTED.map((name) => rows.get(name)).filter((row): row is ComponentSummary => row !== undefined);
}

function statusKindOf(state: ComponentDto["state"]): StatusKind {
  switch (state) {
    case "ready":
      return "upToDate";
    case "update_available":
      return "updateAvailable";
    case "unverified":
      return "verifyFailed";
    case "not_installed":
      return "notDownloaded";
  }
}

function versionText(row: ComponentSummary): string {
  const installed = row.installed[0];
  if (row.state === "update_available" && installed && row.latest) return `${installed} → ${row.latest}`;
  return installed ?? row.latest ?? "";
}

/** A line of the list: name and version on the left, the state chip on the right. */
function ListRow({ name, version, tag, status }: { name: string; version: string; tag?: React.ReactNode; status: React.ReactNode }) {
  return (
    <PanelSectionRow>
      <div role="group" aria-label={name} style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px", width: "100%" }}>
        <div style={{ minWidth: 0 }}>
          <div style={{ display: "flex", gap: "6px", alignItems: "center", flexWrap: "wrap", overflowWrap: "anywhere" }}>
            {name}
            {tag}
          </div>
          {version ? <div style={{ fontSize: "12px", opacity: 0.7, overflowWrap: "anywhere" }}>{version}</div> : null}
        </div>
        <div style={{ flex: "none" }}>{status}</div>
      </div>
    </PanelSectionRow>
  );
}

function makoRow(status: MakoStatus, msg: Msg): { version: string; pill: React.ReactNode } {
  const update = status.update;
  const installed = status.version ?? "";
  switch (update.kind) {
    case "update_available":
      return { version: `${update.installed ?? installed} → ${update.target}`, pill: <StatusPill status="updateAvailable" /> };
    case "up_to_date":
      return { version: installed, pill: <StatusPill status="upToDate" /> };
    case "not_installed":
      return { version: "", pill: <StatusPill status="notDownloaded" /> };
    case "managed_elsewhere":
      return { version: installed, pill: update.by.kind === "decky" ? <StatusPill status="managedBySystem" label={msg("status.managedByDecky")} /> : <StatusPill status="managedBySystem" /> };
    case "blocked":
      return { version: installed, pill: <StatusPill status="managedBySystem" /> };
    case "newer_upstream":
      return { version: installed, pill: <StatusPill status="upstreamNewer" version={update.latest} /> };
    case "manifest_version_invalid":
      return { version: installed, pill: <StatusPill status="verifyFailed" /> };
    default:
      return { version: installed, pill: <StatusPill status={status.installed ? "ready" : "notDownloaded"} /> };
  }
}

function helixRow(msg: Msg, status: HelixSrStatus): { version: string; pill: React.ReactNode } {
  if (!status.folder) return { version: "", pill: <StatusPill status="notDownloaded" /> };
  const version = [status.version, status.ready ? msg("decky.helixsr.built") : msg("decky.helixsr.notBuilt")].filter(Boolean).join(" · ");
  return { version, pill: <StatusPill status={status.ready ? "ready" : "building"} label={status.ready ? undefined : msg("decky.helixsr.notBuilt")} /> };
}

export function UpdatesPage({ games }: { games: ReadonlyArray<GameDto> }) {
  const msg = useMsg();
  const { busy, run } = useAction();
  const components = useRpc("components.status", {}, { refetchOn: ["task_finished", "games_rescanned"] });
  const mako = useRpc("mako.status", {}, { refetchOn: ["task_finished"] });
  const helix = useRpc("helixsr.status", {}, { refetchOn: ["task_finished"] });
  const manifest = useRpc("components.manifest_status", {}, { refetchOn: ["task_finished"] });
  const updateTask = useTask("update_all");
  const makoTask = useTask("mako_install");
  const helixTask = useTask("helixsr_build");

  // A finished task is shown once, when the page is opened; it is forgotten when the page is left.
  useEffect(
    () => () => {
      dismissTask("helixsr_build");
      dismissTask("mako_install");
      dismissTask("update_all");
    },
    [],
  );

  const list = components.data ?? [];
  const makoUpdate = mako.data?.update.kind === "update_available";
  const count = updateCount(list, games, makoUpdate);
  const offline = manifest.data?.manifest === "bundled";
  const anyRunning = updateTask?.status === "running" || makoTask?.status === "running" || helixTask?.status === "running";
  const refreshAll = () => {
    void components.refetch();
    void mako.refetch();
    void helix.refetch();
  };

  const makoInfo = mako.data ? makoRow(mako.data, msg) : null;
  const makoUpdate2 = mako.data?.update;
  const canInstallMako = makoUpdate2?.kind === "update_available" || (makoUpdate2?.kind === "not_installed" && makoUpdate2.can_install);

  return (
    <>
      <PanelSection>
        <PanelSectionRow>
          <ButtonItem
            layout="below"
            disabled={busy || anyRunning || count === 0 || offline}
            onClick={() =>
              void run(async () => {
                await updateAll(list, games, makoUpdate);
                refreshAll();
              })
            }
          >
            {msg("topbar.updateAll", { count })}
          </ButtonItem>
        </PanelSectionRow>
        {manifest.data ? (
          <Note>
            {offline
              ? msg("decky.updates.offline", { date: manifest.data.generated })
              : `${msg("topbar.versionList")} ${manifest.data.generated} · ${msg("decky.updates.online")}`}
          </Note>
        ) : manifest.error ? (
          <ErrorNote error={manifest.error} onRetry={() => void manifest.refetch()} />
        ) : null}
        <PanelSectionRow>
          <ButtonItem
            layout="below"
            disabled={busy || anyRunning}
            onClick={() =>
              void run(async () => {
                try {
                  await getClient().task("components.refresh_manifests", {});
                } catch (error) {
                  await showError(error);
                }
                refreshAll();
                void manifest.refetch();
              })
            }
          >
            {msg("action.checkUpdates")}
          </ButtonItem>
        </PanelSectionRow>
        <TaskProgressRow kind="update_all" />
        <TaskResultRow kind="update_all" doneText={msg("decky.updates.updated")} />
        {count > 0 ? <Note>{msg("decky.updates.countNote", { components: outdatedComponents(list).length, games: games.filter((game) => game.status.kind === "update_available").length })}</Note> : null}
      </PanelSection>

      <PanelSection title={msg("decky.updates.components")}>
        {components.error && !components.data ? <ErrorNote error={components.error} onRetry={() => void components.refetch()} /> : null}
        {makoInfo ? <ListRow name={msg("component.mako-renderer")} version={makoInfo.version} status={makoInfo.pill} /> : null}
        {summarizeComponents(list).map((row) => (
          <ListRow
            key={row.component}
            name={msg(`component.${row.component}`)}
            version={versionText(row)}
            tag={row.experimental ? <Tag kind="experimental" /> : undefined}
            status={<StatusPill status={statusKindOf(row.state)} />}
          />
        ))}
        {helix.data ? <ListRow name={msg("component.helixsr")} version={helixRow(msg, helix.data).version} status={helixRow(msg, helix.data).pill} /> : null}
        {canInstallMako ? (
          <PanelSectionRow>
            <ButtonItem
              layout="below"
              disabled={busy || anyRunning}
              onClick={() =>
                void run(async () => {
                  await installMakoRenderer();
                  refreshAll();
                })
              }
            >
              {makoUpdate2?.kind === "update_available" ? msg("decky.updates.updateMako") : msg("decky.updates.installMako")}
            </ButtonItem>
          </PanelSectionRow>
        ) : null}
        {mako.data?.update.kind === "managed_elsewhere" ? <Note>{msg("decky.updates.makoManaged")}</Note> : null}
        <TaskProgressRow kind="mako_install" />
        <TaskResultRow kind="mako_install" doneText={msg("decky.updates.makoDone")} />
      </PanelSection>

      <PanelSection title={msg("updates.group.build")}>
        <PanelSectionRow>
          <ButtonItem
            layout="below"
            disabled={busy || helixTask?.status === "running"}
            onClick={() =>
              void run(async () => {
                await buildHelixSr();
                refreshAll();
              })
            }
          >
            {msg("updates.buildHelixSr")}
          </ButtonItem>
        </PanelSectionRow>
        <TaskProgressRow kind="helixsr_build" />
        <TaskResultRow kind="helixsr_build" doneText={msg("decky.updates.helixsrDone")} />
        <Note>
          {msg("decky.updates.buildMinutes")} {msg("updates.buildKeepOpen")}
        </Note>
        {helix.data?.unverified ? (
          <Note>
            <StatusChip tone="warn" icon="flask">
              {msg("decky.helixsr.unverified")}
            </StatusChip>
          </Note>
        ) : null}
      </PanelSection>
    </>
  );
}
