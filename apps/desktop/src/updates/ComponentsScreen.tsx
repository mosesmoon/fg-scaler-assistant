import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Banner, Button, ComponentRow, EmptyState, Icon, type IconName } from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useRpc, useSettings } from "../hooks";
import { useMessages } from "../messages";
import { useRouter } from "../router";
import { BusyProvider, useBusy } from "./busy";
import { metaOf, sorted } from "./catalog";
import { HelixSrBlock } from "./HelixSrBlock";
import { ManifestBar } from "./ManifestBar";
import { MakoBlock, makoAction } from "./MakoBlock";
import { useComponentRows } from "./useComponentRows";
import { useUpdateAll } from "./useUpdateAll";
import "./updates.css";

const REFRESH = ["games_rescanned", "game_changed", "task_finished"] as const;

/** The components and updates page. */
export function ComponentsScreen() {
  return (
    <BusyProvider>
      <Content />
    </BusyProvider>
  );
}

function Group({ icon, title, hint, children }: { icon: IconName; title: string; hint?: string; children: ReactNode }) {
  return (
    <section className="upd-group" aria-label={title}>
      <h3 className="upd-group__title">
        <Icon name={icon} />
        <span>{title}</span>
        {hint ? <span className="upd-group__hint">{hint}</span> : null}
      </h3>
      <div className="upd-list">{children}</div>
    </section>
  );
}

function Content() {
  const msg = useMessages();
  const message = useErrorMessage();
  const client = useClient();
  const busy = useBusy();
  const { params, navigate } = useRouter();
  const { settings } = useSettings();
  const manifest = useRpc("components.manifest_status", {}, { refetchOn: REFRESH });
  const components = useRpc("components.status", {}, { refetchOn: REFRESH });
  const mako = useRpc("mako.status", {}, { refetchOn: REFRESH });
  const helix = useRpc("helixsr.status", {}, { refetchOn: REFRESH });
  const lossless = useRpc("lossless.status", {}, { refetchOn: REFRESH });
  const gpu = useRpc("app.gpu", {});
  const games = useRpc("games.list", {}, { refetchOn: REFRESH });

  const refetchAll = useCallback(() => {
    void Promise.all([manifest.refetch(), components.refetch(), mako.refetch(), helix.refetch(), lossless.refetch(), games.refetch()]);
  }, [manifest, components, mako, helix, lossless, games]);
  const changedRef = useRef(refetchAll);
  changedRef.current = refetchAll;
  const onChanged = useCallback(() => changedRef.current(), []);

  const rows = useComponentRows({ settings, gpu: gpu.data, onChanged });
  // MAKO Renderer has its own block (its policy decides); a listing of it here would be a second row.
  const list = sorted(components.data ?? []).filter((component) => component.key !== "mako-renderer");
  const outdated = (games.data ?? []).filter((game) => game.status.kind === "update_available");
  const titles = new Map((games.data ?? []).map((game) => [game.id, game.display_title]));
  const updateAll = useUpdateAll({
    components: list,
    makoUpdate: mako.data ? makoAction(mako.data) === "update" : false,
    games: outdated.map((game) => ({ id: game.id, title: game.display_title })),
    titleOf: (id) => titles.get(id) ?? id,
    onChanged,
  });

  // `#/updates?action=update-all` (the top bar's button): open the batch's consent once the lists are
  // known, and drop the parameter when the dialog closes so the next click on the button opens it again.
  const phase = useRef<"idle" | "asked" | "shown">("idle");
  const action = params.get("action");
  const ready = components.data !== undefined && games.data !== undefined && (mako.data !== undefined || mako.error !== null);
  useEffect(() => {
    if (action !== "update-all") {
      phase.current = "idle";
      return;
    }
    if (phase.current === "idle") {
      if (!ready) return;
      phase.current = "asked";
      updateAll.start();
    } else if (phase.current === "asked" && updateAll.open) {
      phase.current = "shown";
    } else if (phase.current === "shown" && !updateAll.open) {
      phase.current = "idle";
      navigate("updates");
    }
  }, [action, ready, updateAll, navigate]);

  const [pruned, setPruned] = useState<string[] | null>(null);
  const [pruneError, setPruneError] = useState<unknown>(null);
  const prune = () => {
    setPruneError(null);
    void busy
      .run("prune", () => client.call("components.prune", {}))
      .then(setPruned)
      .catch(setPruneError)
      .finally(onChanged);
  };

  // The Renderer's download size: what `mako.status` says (the native asset of the manifest), else the store row.
  const makoSize = mako.data?.download_size ?? (components.data ?? []).find((component) => component.key === "mako-renderer")?.size ?? 0;
  const fgRows = list.filter((component) => metaOf(component.key).group === "fg");
  const srRows = list.filter((component) => metaOf(component.key).group === "sr");
  const legacyIndex = srRows.findIndex((component) => component.key === "helixsr-legacy");
  const beforeHelix = legacyIndex >= 0 ? srRows.slice(0, legacyIndex) : srRows;
  const afterHelix = legacyIndex >= 0 ? srRows.slice(legacyIndex) : [];
  const otherBusy = busy.current !== null;

  return (
    <div className="upd" data-testid="page-page.updates">
      <header className="upd-header">
        <h2 className="upd-title">{msg("updates.title")}</h2>
        <ManifestBar status={manifest.data} onRefreshed={refetchAll} />
        <span className="upd-spacer" />
        {updateAll.button}
      </header>
      <p className="upd-intro">{msg("updates.intro")}</p>
      {updateAll.panel}
      {rows.errors}
      {components.error ? (
        <Banner
          tone="danger"
          title={msg("updates.loadFailed")}
          body={message(components.error)}
          action={
            <Button size="sm" onClick={refetchAll}>
              {msg("action.retry")}
            </Button>
          }
        />
      ) : null}
      {components.loading ? (
        <p className="fgsa-muted" role="status">
          {msg("common.loading")}
        </p>
      ) : null}

      {components.data ? (
        <>
          <div className="upd-cols" aria-hidden="true">
            <span>{msg("updates.col.component")}</span>
            <span>{msg("updates.col.installed")}</span>
            <span>{msg("updates.col.latest")}</span>
            <span>{msg("updates.col.status")}</span>
          </div>

          <Group icon="fg" title={msg("updates.group.fg")} hint={msg("updates.group.fgHint")}>
            {mako.data ? <MakoBlock status={mako.data} lossless={lossless.data} size={makoSize} onChanged={onChanged} /> : null}
            {mako.error ? <Banner tone="danger" title={msg("updates.mako.loadFailed")} body={message(mako.error)} /> : null}
            {fgRows.map((component) => rows.row(component))}
          </Group>

          <Group icon="sr" title={msg("updates.group.sr")} hint={msg("updates.group.srHint")}>
            {beforeHelix.map((component) => rows.row(component))}
            {helix.data ? <HelixSrBlock status={helix.data} onChanged={onChanged} /> : null}
            {helix.error ? <Banner tone="danger" title={msg("updates.helix.loadFailed")} body={message(helix.error)} /> : null}
            {afterHelix.map((component) => rows.row(component))}
          </Group>

          <Group icon="gamepad" title={msg("updates.group.legacy")} hint={msg("updates.group.legacyHint")}>
            {outdated.length > 0 ? (
              <ComponentRow
                name={msg("updates.legacy.title", { count: outdated.length })}
                description={outdated
                  .slice(0, 4)
                  .map((game) => game.display_title)
                  .join(msg("common.listSeparator"))}
                actions={
                  <Button variant="update" size="sm" icon="up" disabled={otherBusy} disabledReason={otherBusy ? msg("updates.busy") : undefined} onClick={updateAll.start}>
                    {msg("updates.updateTheseGames", { count: outdated.length })}
                  </Button>
                }
              />
            ) : (
              <EmptyState icon="check" title={msg("updates.legacy.none")} />
            )}
          </Group>

          <Group icon="broom" title={msg("updates.group.housekeeping")}>
            <div className="upd-house">
              <p className="fgsa-muted">{msg("updates.prune.help")}</p>
              <Button icon="broom" disabled={otherBusy} disabledReason={otherBusy ? msg("updates.busy") : undefined} onClick={prune}>
                {msg("updates.prune.action")}
              </Button>
              {pruned ? (
                <Banner
                  tone="info"
                  icon="check"
                  title={pruned.length === 0 ? msg("updates.prune.nothing") : msg("updates.prune.removed", { count: pruned.length })}
                  body={
                    pruned.length > 0 ? (
                      <ul className="upd-pruned" aria-label={msg("updates.prune.list")}>
                        {pruned.map((path) => (
                          <li key={path} className="fgsa-mono">
                            {path}
                          </li>
                        ))}
                      </ul>
                    ) : undefined
                  }
                  dismissible
                  onDismiss={() => setPruned(null)}
                />
              ) : null}
              {pruneError ? <Banner tone="danger" title={msg("updates.prune.failed")} body={message(pruneError)} dismissible onDismiss={() => setPruneError(null)} /> : null}
            </div>
          </Group>
        </>
      ) : null}
      {rows.dialogs}
      {updateAll.dialogs}
    </div>
  );
}
