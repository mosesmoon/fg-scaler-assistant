import { useCallback, useRef, useState, type ReactNode } from "react";
import { api, Banner, Button, ConfirmDialog, progressText, useI18n, useT } from "@fgsa/ui";
import { useChangeFlow } from "../changeFlow";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useTask } from "../hooks";
import { useMessages } from "../messages";
import type { Busy } from "./cardModel";

type Game = api.GameDto;
type ScalerKind = "repair" | "update";

/** What the page tells the user after an action (shown above the list). */
export interface Notice {
  tone: "info" | "warn" | "danger";
  title: string;
  body?: string;
  /** The game the notice is about (its actions point at it). */
  game?: string;
  /** Buttons: expand the game on a tab. */
  actions?: ReadonlyArray<{ label: string; tab: "upscale" | "details" }>;
}

export interface GameActions {
  /** The game the page is working on, and what it is doing. */
  active: { id: string; busy: Busy } | null;
  /** The game being started. */
  launching: string | null;
  notice: Notice | null;
  dismissNotice: () => void;
  launch: (id: string) => void;
  repair: (id: string) => void;
  update: (id: string) => void;
  /** Opens the take-over confirmation (UIUX dialog 7). */
  takeOver: (id: string) => void;
  /** "Import settings" (a launch entry without a MAKO profile) and "Re-enable" (a kept profile). */
  makoImport: (id: string) => void;
  makoEnable: (id: string) => void;
  /** The dialogs of every flow; render once on the page. */
  dialogs: ReactNode;
}

interface Options {
  /** The game with this id, as the list has it now. */
  gameOf: (id: string) => Game | undefined;
  /** A game changed: fetch it again. */
  onChanged: (id: string) => void;
}

/**
 * Everything the cards do: launch, repair, update and take over. Task methods go through
 * `useTask`; the backend's questions and the "Steam / launcher must close" flow of UIUX 3.9 go
 * through the shared `useChangeFlow` (its dialogs are part of `dialogs`). One action runs at a
 * time (the backend serialises changes anyway).
 */
export function useGameActions({ gameOf, onChanged }: Options): GameActions {
  const t = useT();
  const msg = useMessages();
  const i18n = useI18n();
  const message = useErrorMessage();
  const client = useClient();
  const repairTask = useTask("scaler.repair");
  const updateTask = useTask("scaler.update");
  const [active, setActive] = useState<{ id: string; kind: ScalerKind | "takeover" | "mako"; step?: string } | null>(null);
  const [launching, setLaunching] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [takeoverFor, setTakeoverFor] = useState<string | null>(null);

  const titleOf = (id: string) => gameOf(id)?.display_title ?? id;
  const flow = useChangeFlow(active ? titleOf(active.id) : "");

  // The functions below are rebuilt on every render; the stable callbacks handed out call the latest.
  const latest = useRef<Record<string, (id: string) => unknown>>({});
  // A run that ends after a newer one started (answering "try again") must not clear the newer one.
  const runs = useRef(0);

  function afterFailure(error: unknown, id: string) {
    setNotice({ tone: "danger", game: id, title: msg("games.notice.failed", { title: titleOf(id) }), body: message(error) });
  }

  async function runScaler(id: string, kind: ScalerKind): Promise<void> {
    const task = kind === "repair" ? repairTask : updateTask;
    const run = ++runs.current;
    setActive({ id, kind });
    setNotice(null);
    try {
      const outcome = await flow.confirmed((confirmations) => task.start({ id, confirmations }));
      if (outcome.status === "done") onChanged(id);
    } catch (error) {
      afterFailure(error, id);
    } finally {
      if (runs.current === run) setActive(null);
    }
  }

  async function runTakeover(id: string): Promise<void> {
    const run = ++runs.current;
    setActive({ id, kind: "takeover", step: "progress.tools.takeover.start" });
    setNotice(null);
    try {
      const outcome = await flow.guard(() => client.call("tools.takeover", { id }));
      if (outcome.status === "stopped") return;
      const result = outcome.value;
      onChanged(id);
      setNotice({
        tone: result.manual_steps.length > 0 ? "warn" : "info",
        game: id,
        title: msg("games.notice.tookOver", { tool: msg(`foreign.${result.tool}`), title: titleOf(id), count: result.moved.length }),
        ...(result.manual_steps.length > 0 ? { body: msg("games.notice.manualSteps", { count: result.manual_steps.length }) } : {}),
        actions: result.manual_steps.length > 0 ? [{ label: msg("games.notice.details"), tab: "details" }] : [{ label: msg("games.notice.setUp"), tab: "upscale" }],
      });
    } catch (error) {
      afterFailure(error, id);
    } finally {
      if (runs.current === run) setActive(null);
    }
  }

  async function runMako(id: string, method: "mako.import" | "mako.enable"): Promise<void> {
    const run = ++runs.current;
    setActive({ id, kind: "mako", step: `progress.${method}.start` });
    setNotice(null);
    try {
      const outcome = await flow.guard(() => client.call(method, { id }));
      if (outcome.status === "done") onChanged(id);
    } catch (error) {
      afterFailure(error, id);
    } finally {
      if (runs.current === run) setActive(null);
    }
  }

  async function runLaunch(id: string): Promise<void> {
    setLaunching(id);
    setNotice(null);
    try {
      await client.call("launch.start", { id });
    } catch (error) {
      setNotice({ tone: "danger", game: id, title: msg("games.notice.launchFailed", { title: titleOf(id) }), body: message(error) });
    } finally {
      setLaunching((current) => (current === id ? null : current));
    }
  }

  latest.current = {
    launch: runLaunch,
    repair: (id) => runScaler(id, "repair"),
    update: (id) => runScaler(id, "update"),
    takeOver: (id) => setTakeoverFor(id),
    makoImport: (id) => runMako(id, "mako.import"),
    makoEnable: (id) => runMako(id, "mako.enable"),
  };
  const launch = useCallback((id: string) => void latest.current.launch?.(id), []);
  const repair = useCallback((id: string) => void latest.current.repair?.(id), []);
  const update = useCallback((id: string) => void latest.current.update?.(id), []);
  const takeOver = useCallback((id: string) => void latest.current.takeOver?.(id), []);
  const makoImport = useCallback((id: string) => void latest.current.makoImport?.(id), []);
  const makoEnable = useCallback((id: string) => void latest.current.makoEnable?.(id), []);

  // What the card shows while an action of this page runs.
  let activeView: GameActions["active"] = null;
  if (active) {
    const task = active.kind === "repair" ? repairTask : active.kind === "update" ? updateTask : null;
    // The step the backend reports ("Downloading OptiScaler…", "Repairing…").
    // A write has no task: the card names its step (`progress.<method>.start`) from the call.
    const text = task?.progress?.text_key && i18n.has(task.progress.text_key)
      ? progressText(i18n.td, i18n.has, task.progress)
      : active.step && i18n.has(active.step)
        ? progressText(i18n.td, i18n.has, { text_key: active.step })
        : undefined;
    activeView = {
      id: active.id,
      busy: {
        operation: active.kind === "repair" ? "repairing" : active.kind === "update" ? "updating" : active.kind === "mako" ? "applying" : "taking_over",
        progress: task?.percent ?? null,
        ...(text ? { text } : {}),
      },
    };
  }

  const takeoverGame = takeoverFor ? gameOf(takeoverFor) : undefined;
  const takeoverTool = takeoverGame?.status.kind === "foreign_install" ? takeoverGame.status.tool : takeoverGame?.foreign[0]?.tool;

  const dialogs = (
    <>
      {flow.dialog}
      {takeoverGame && takeoverTool ? (
        <ConfirmDialog
          open
          title={t("dialog.takeOver.title", { tool: msg(`foreign.${takeoverTool}`) })}
          icon="swap"
          onClose={() => setTakeoverFor(null)}
          actions={[
            { label: t("dialog.takeOver.notNow"), onClick: () => setTakeoverFor(null) },
            {
              label: t("dialog.takeOver.confirm"),
              variant: "switch",
              default: true,
              onClick: () => {
                const id = takeoverGame.id;
                setTakeoverFor(null);
                void runTakeover(id);
              },
            },
          ]}
        >
          <p>{msg("games.takeover.body", { tool: msg(`foreign.${takeoverTool}`), title: takeoverGame.display_title })}</p>
        </ConfirmDialog>
      ) : null}
    </>
  );

  return { active: activeView, launching, notice, dismissNotice: () => setNotice(null), launch, repair, update, takeOver, makoImport, makoEnable, dialogs };
}

/** Renders a `Notice` as a banner; the actions expand the game on a tab. */
export function NoticeBanner({
  notice,
  onDismiss,
  onOpen,
}: {
  notice: Notice;
  onDismiss: () => void;
  onOpen: (game: string, tab: "upscale" | "details") => void;
}) {
  const game = notice.game;
  return (
    <Banner
      tone={notice.tone}
      title={notice.title}
      {...(notice.body ? { body: notice.body } : {})}
      dismissible
      onDismiss={onDismiss}
      action={
        game && notice.actions
          ? notice.actions.map((action) => (
              <Button key={action.tab} size="sm" onClick={() => onOpen(game, action.tab)}>
                {action.label}
              </Button>
            ))
          : undefined
      }
    />
  );
}
