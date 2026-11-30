import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { api, Banner, Button, ConfirmDialog, Icon, ProgressBar } from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useConfirmations } from "../hooks";
import { useMessages } from "../messages";
import { useBusy } from "./busy";
import { updatable, type ComponentDto } from "./catalog";
import { DownloadConsent, type ConsentItem } from "./DownloadConsent";
import { formatSize, sumBytes } from "./format";
import { consentItem } from "./useComponentRows";

type GameUpdate = api.ResultOf<"scaler.update_all">[number];
type ScalerError = Extract<GameUpdate["outcome"], { error: unknown }>["error"];

/** What "Update all" collects. */
export interface UpdateAllInput {
  components: ReadonlyArray<ComponentDto>;
  /** MAKO Renderer has an update this tool may install. */
  makoUpdate: boolean;
  /** The games whose install is older than the manifest. */
  games: ReadonlyArray<{ id: string; title: string }>;
  /** The name of a game id (also for games that were not in `games`). */
  titleOf: (id: string) => string;
  /** Reads the page's data again. */
  onChanged: () => void;
}

interface Failure {
  name: string;
  error: unknown;
}

type Phase = "components" | "mako" | "games";

interface Live {
  phase: Phase;
  name: string | null;
  percent: number | undefined;
  changed: string[];
}

/** The message key for why a game was skipped or failed (`ScalerError.kind`). */
export function reasonKey(error: ScalerError): string {
  const known = ["game_running", "needs_confirmation", "game_unavailable", "unknown_game", "needs_download", "rolled_back", "launch", "engine", "download", "state", "unavailable"];
  return known.includes(error.kind) ? `updates.all.reason.${error.kind}` : "updates.all.reason.other";
}

/**
 * The "Update all" flow: ONE consent for the whole batch (the components to download with their
 * sizes, the games to update), then the downloads, MAKO Renderer and `scaler.update_all` run in
 * sequence, a failure does not stop the rest, and the per-game results are listed as they come.
 * The page puts `button` in its header, `panel` under it and `dialogs` anywhere; `start()` opens the
 * consent (the `action=update-all` deep link).
 */
export function useUpdateAll({ components, makoUpdate, games, titleOf, onChanged }: UpdateAllInput) {
  const msg = useMessages();
  const message = useErrorMessage();
  const client = useClient();
  const busy = useBusy();
  const flow = useConfirmations();
  const [open, setOpen] = useState(false);
  const [live, setLive] = useState<Live | null>(null);
  const [results, setResults] = useState<GameUpdate[] | null>(null);
  const [failures, setFailures] = useState<Failure[]>([]);
  const [haltedBy, setHaltedBy] = useState<unknown>(null);
  const [declined, setDeclined] = useState(false);
  const consentedKeys = useRef<Set<string>>(new Set());

  const toDownload = updatable(components);
  const count = toDownload.length + (makoUpdate ? 1 : 0);
  const items: ConsentItem[] = [
    ...(makoUpdate ? [{ key: "mako-renderer", name: msg("updates.comp.mako.name"), source: "github.com/eugeniosegala/MAKO", bytes: 0 }] : []),
    ...toDownload.map((component) => consentItem(component, msg)),
  ];
  const nothing = count + games.length === 0;
  const running = live !== null;
  const otherBusy = busy.current !== null && !running;

  const start = useCallback(() => {
    if (nothing) return;
    setOpen(true);
  }, [nothing]);

  const run = () => {
    setOpen(false);
    setResults(null);
    setFailures([]);
    setHaltedBy(null);
    setDeclined(false);
    consentedKeys.current = new Set(toDownload.map((component) => component.key));
    const collected: Failure[] = [];
    void busy.run("update-all", async () => {
      try {
        setLive({ phase: "components", name: null, percent: undefined, changed: [] });
        for (const component of toDownload) {
          const name = consentItem(component, msg).name;
          setLive({ phase: "components", name, percent: 0, changed: [] });
          try {
            await client.task("components.download", { keys: [component.key] }, (event) => {
              if (event.item === component.key && event.total > 0) setLive((current) => (current ? { ...current, percent: Math.round((event.done / event.total) * 100) } : current));
            });
          } catch (error) {
            // A file waiting for the user's decision is not a failure of the batch: the row on the page asks.
            if (!(api.isErrorCode(error, "needs_confirmation") && error.params.next.kind === "accept_unverified")) collected.push({ name, error });
          }
        }
        if (makoUpdate) {
          const name = msg("updates.comp.mako.name");
          setLive({ phase: "mako", name, percent: 0, changed: [] });
          try {
            await client.task("mako.install", {}, (event) => {
              if (event.total > 0) setLive((current) => (current ? { ...current, percent: Math.round((event.done / event.total) * 100) } : current));
            });
          } catch (error) {
            collected.push({ name, error });
          }
        }
        setFailures(collected);
        if (games.length > 0) {
          setLive({ phase: "games", name: null, percent: undefined, changed: [] });
          const stop = client.on("game_changed", (event) => setLive((current) => (current && !current.changed.includes(event.id) ? { ...current, changed: [...current.changed, event.id] } : current)));
          try {
            const outcome = await flow.run((confirmations) => client.task("scaler.update_all", { confirmations }));
            if (outcome.status === "done") setResults(outcome.value);
            else setDeclined(true);
          } catch (error) {
            setHaltedBy(error);
          } finally {
            stop();
          }
        } else {
          setResults([]);
        }
      } finally {
        setLive(null);
        onChanged();
      }
    });
  };

  // A question of the games step: a download the user has just agreed to goes through; Steam asks once for the batch.
  const pending = flow.pending;
  useEffect(() => {
    if (!pending) return;
    if (pending.kind === "download" && pending.components.every((component) => consentedKeys.current.has(component.key))) flow.answer(true);
    else if (pending.kind !== "download" && pending.kind !== "close_steam") flow.answer(false);
  }, [pending, flow.answer]);

  const button = (
    <Button
      variant="update"
      icon="download"
      loading={running}
      disabled={nothing || otherBusy}
      disabledReason={nothing ? msg("updates.all.nothing") : otherBusy ? msg("updates.busy") : undefined}
      onClick={start}
    >
      {msg("updates.updateAll", { components: count, games: games.length })}
    </Button>
  );

  const panel = (
    <UpdateAllPanel
      live={live}
      results={results}
      failures={failures}
      haltedBy={haltedBy}
      declined={declined}
      titleOf={titleOf}
      message={message}
      onRetry={start}
      onDismiss={() => {
        setResults(null);
        setFailures([]);
        setHaltedBy(null);
        setDeclined(false);
      }}
    />
  );

  const names = games.map((game) => game.title);
  const dialogs: ReactNode = (
    <>
      {open ? (
        <DownloadConsent
          open
          title={msg("updates.all.title")}
          intro={msg("updates.all.intro")}
          confirmLabel={msg("updates.all.confirm")}
          items={items}
          amdLicense={false}
          onCancel={() => setOpen(false)}
          onConfirm={run}
        >
          {games.length > 0 ? (
            <div data-testid="update-all-games">
              <p>
                <strong>{msg("updates.all.games", { count: games.length })}</strong>
              </p>
              <p className="fgsa-muted fgsa-small">
                {names.slice(0, 6).join(msg("common.listSeparator"))}
                {names.length > 6 ? msg("updates.all.more", { count: names.length - 6 }) : ""}
              </p>
            </div>
          ) : null}
          <p className="fgsa-muted fgsa-small">{msg("updates.all.steamNote")}</p>
          {items.length === 0 ? <p className="fgsa-muted fgsa-small">{msg("updates.all.noDownloads")}</p> : null}
          <p className="fgsa-muted fgsa-small">{msg("updates.all.total", { size: formatSize(sumBytes(items.map((item) => item.bytes))) ?? "—" })}</p>
        </DownloadConsent>
      ) : null}
      <ConfirmDialog
        open={pending?.kind === "close_steam"}
        onClose={() => flow.answer(false)}
        tone="warning"
        title={msg("dialog.steamClose.title")}
        actions={[
          { label: msg("action.cancel"), onClick: () => flow.answer(false) },
          { label: msg("dialog.steamClose.confirm"), variant: "primary", default: true, onClick: () => flow.answer(true) },
        ]}
      >
        <p>{msg("updates.all.steamBody")}</p>
      </ConfirmDialog>
      <DownloadConsent
        open={pending?.kind === "download" && !pending.components.every((component) => consentedKeys.current.has(component.key))}
        items={pending?.kind === "download" ? pending.components.map((need) => ({ key: need.key, name: need.key, source: "", bytes: need.size })) : []}
        onCancel={() => flow.answer(false)}
        onConfirm={() => flow.answer(true)}
      />
    </>
  );

  return { button, panel, dialogs, start, running, open };
}

interface PanelProps {
  live: Live | null;
  results: GameUpdate[] | null;
  failures: Failure[];
  haltedBy: unknown;
  declined: boolean;
  titleOf: (id: string) => string;
  message: (error: unknown) => string;
  onRetry: () => void;
  onDismiss: () => void;
}

function UpdateAllPanel({ live, results, failures, haltedBy, declined, titleOf, message, onRetry, onDismiss }: PanelProps) {
  const msg = useMessages();
  if (live) {
    return (
      <section className="upd-run" aria-label={msg("updates.all.runningLabel")} data-testid="update-all-running">
        <h3 className="upd-run__title">{msg(`updates.all.phase.${live.phase}`)}</h3>
        {live.name ? <p className="fgsa-small">{live.name}</p> : null}
        <ProgressBar value={live.percent} label={msg("updates.all.runningLabel")} showValue={live.percent !== undefined} />
        {live.changed.length > 0 ? (
          <ul className="upd-changed" aria-label={msg("updates.all.changedLabel")}>
            {live.changed.map((id) => (
              <li key={id}>
                <Icon name="check" size="sm" /> {titleOf(id)}
              </li>
            ))}
          </ul>
        ) : null}
      </section>
    );
  }
  if (!results && failures.length === 0 && !haltedBy && !declined) return null;
  const updated = (results ?? []).filter((entry) => entry.outcome.kind === "updated");
  const skipped = (results ?? []).filter((entry) => entry.outcome.kind === "skipped");
  const failed = (results ?? []).filter((entry) => entry.outcome.kind === "failed");
  const bad = failed.length + failures.length;
  return (
    <section className="upd-run upd-summary" aria-label={msg("updates.all.summaryLabel")} data-testid="update-all-summary">
      {declined ? <Banner tone="info" title={msg("updates.all.declined")} body={msg("updates.all.declinedBody")} /> : null}
      {haltedBy ? <Banner tone="danger" title={msg("updates.all.halted")} body={message(haltedBy)} /> : null}
      {results ? (
        <Banner
          tone={bad > 0 || skipped.length > 0 ? "warn" : "info"}
          icon={bad > 0 ? "warn" : "check"}
          title={msg("updates.all.summary", { updated: updated.length, skipped: skipped.length, failed: bad })}
          dismissible
          onDismiss={onDismiss}
          action={
            bad > 0 || skipped.length > 0 ? (
              <Button size="sm" onClick={onRetry}>
                {msg("action.retry")}
              </Button>
            ) : undefined
          }
        />
      ) : null}
      {failures.length > 0 ? (
        <ul className="upd-results" aria-label={msg("updates.all.failedComponents")}>
          {failures.map((failure) => (
            <li key={failure.name} className="upd-result upd-result--failed">
              <Icon name="x" size="sm" /> <strong>{failure.name}</strong> <span className="fgsa-muted">{message(failure.error)}</span>
            </li>
          ))}
        </ul>
      ) : null}
      {results && results.length > 0 ? (
        <ul className="upd-results" aria-label={msg("updates.all.gamesLabel")}>
          {results.map((entry) => (
            <li key={entry.game} className={`upd-result upd-result--${entry.outcome.kind}`}>
              <Icon name={entry.outcome.kind === "updated" ? "check" : entry.outcome.kind === "skipped" ? "clock" : "x"} size="sm" />{" "}
              <strong>{titleOf(entry.game)}</strong>{" "}
              <span className="fgsa-muted">
                {entry.outcome.kind === "updated"
                  ? msg("updates.all.updated")
                  : msg("common.valueOf", { label: msg(entry.outcome.kind === "skipped" ? "updates.all.skipped" : "updates.all.failed"), value: msg(reasonKey(entry.outcome.error)) })}
              </span>
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}
