import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { api, Banner, Button, ConfirmDialog, ProgressBar, progressText, useI18n, useT } from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useConfirmations, useTask } from "../hooks";
import { useMessages } from "../messages";
import type { Busy } from "./cardModel";
import { ConfirmationDialog } from "./ConfirmationDialog";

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

/** The "must close" dialog: Steam or a launcher has to be closed before the change can be written. */
interface MustClose {
  game: string;
  retry: () => Promise<void>;
  /** The launch change `launch.close_steam_and_retry` can write, when the failed action has one. */
  change?: api.ParamsOf<"launch.close_steam_and_retry">["change"];
  launcher: "steam" | "heroic" | "lutris";
  /** Waiting for the user to close Steam (`Close Steam myself`). */
  waiting?: boolean;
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
 * `useTask`, the backend's questions through `useConfirmations` (rendered by `dialogs`), and the
 * "Steam / launcher must close" flows of UIUX 3.9 have their own dialogs. One action runs at a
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
  const closeTask = useTask("launch.close_steam_and_retry");
  const flow = useConfirmations();
  const [active, setActive] = useState<{ id: string; kind: ScalerKind | "takeover" | "mako" } | null>(null);
  const [launching, setLaunching] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [takeoverFor, setTakeoverFor] = useState<string | null>(null);
  const [mustClose, setMustClose] = useState<MustClose | null>(null);

  const titleOf = (id: string) => gameOf(id)?.display_title ?? id;

  // The functions below are rebuilt on every render; the stable callbacks handed out call the latest.
  const latest = useRef<Record<string, (id: string) => unknown>>({});
  // A run that ends after a newer one started (answering "try again") must not clear the newer one.
  const runs = useRef(0);

  async function afterFailure(error: unknown, id: string, retry: () => Promise<void>, change: MustClose["change"]) {
    if (api.isErrorCode(error, "steam_must_close")) {
      setMustClose({ game: id, retry, ...(change ? { change } : {}), launcher: "steam" });
    } else if (api.isErrorCode(error, "launcher_must_close")) {
      setMustClose({ game: id, retry, launcher: error.params.launcher });
    } else {
      setNotice({ tone: "danger", game: id, title: msg("games.notice.failed", { title: titleOf(id) }), body: message(error) });
    }
  }

  /** The launch change that closing Steam first would let the action skip. */
  function changeFor(id: string, kind: ScalerKind | "takeover" | "mako"): MustClose["change"] {
    const game = gameOf(id);
    if (!game) return undefined;
    if (kind === "takeover") {
      const dll = game.foreign.find((entry) => entry.proxy_dll)?.proxy_dll;
      return dll ? { kind: "remove_dll_override", dll } : undefined;
    }
    const slot = game.upscaling;
    if (slot.kind === "opti_scaler" || slot.kind === "anr_fg") return { kind: "add_dll_override", dll: slot.proxy_dll };
    return undefined;
  }

  async function runScaler(id: string, kind: ScalerKind): Promise<void> {
    const task = kind === "repair" ? repairTask : updateTask;
    const run = ++runs.current;
    setActive({ id, kind });
    setNotice(null);
    try {
      const outcome = await flow.run((confirmations) => task.start({ id, confirmations }));
      if (outcome.status === "done") onChanged(id);
    } catch (error) {
      await afterFailure(error, id, () => runScaler(id, kind), changeFor(id, kind));
    } finally {
      if (runs.current === run) setActive(null);
    }
  }

  async function runTakeover(id: string): Promise<void> {
    const run = ++runs.current;
    setActive({ id, kind: "takeover" });
    setNotice(null);
    try {
      const result = await client.call("tools.takeover", { id });
      onChanged(id);
      setNotice({
        tone: result.manual_steps.length > 0 ? "warn" : "info",
        game: id,
        title: msg("games.notice.tookOver", { tool: msg(`foreign.${result.tool}`), title: titleOf(id), count: result.moved.length }),
        ...(result.manual_steps.length > 0 ? { body: msg("games.notice.manualSteps", { count: result.manual_steps.length }) } : {}),
        actions: result.manual_steps.length > 0 ? [{ label: msg("games.notice.details"), tab: "details" }] : [{ label: msg("games.notice.setUp"), tab: "upscale" }],
      });
    } catch (error) {
      await afterFailure(error, id, () => runTakeover(id), changeFor(id, "takeover"));
    } finally {
      if (runs.current === run) setActive(null);
    }
  }

  async function runMako(id: string, method: "mako.import" | "mako.enable"): Promise<void> {
    const run = ++runs.current;
    setActive({ id, kind: "mako" });
    setNotice(null);
    try {
      await client.call(method, { id });
      onChanged(id);
    } catch (error) {
      await afterFailure(error, id, () => runMako(id, method), undefined);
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

  // "Close Steam myself": poll the launchers until Steam is closed, then run the action again.
  const waiting = mustClose?.waiting ? mustClose : null;
  useEffect(() => {
    if (!waiting) return undefined;
    let stopped = false;
    const timer = setInterval(() => {
      void client.call("launch.launchers").then((launchers) => {
        if (stopped) return;
        const steam = launchers.find((entry) => entry.launcher === "steam");
        if (steam && !steam.running) {
          stopped = true;
          setMustClose(null);
          void waiting.retry();
        }
      }, () => undefined);
    }, 1000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [client, waiting]);

  // What the card shows while an action of this page runs.
  let activeView: GameActions["active"] = null;
  if (active) {
    const task = active.kind === "repair" ? repairTask : active.kind === "update" ? updateTask : null;
    // The step the backend reports ("Downloading OptiScaler…", "Repairing…").
    const text = task?.progress?.text_key && i18n.has(task.progress.text_key) ? progressText(i18n.td, i18n.has, task.progress) : undefined;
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
      <ConfirmationDialog
        question={flow.pending}
        title={active ? titleOf(active.id) : ""}
        onAnswer={flow.answer}
        onCloseSteamMyself={() => {
          const current = active;
          flow.answer(false);
          if (current && (current.kind === "repair" || current.kind === "update")) {
            setMustClose({ game: current.id, launcher: "steam", waiting: true, retry: () => runScaler(current.id, current.kind as ScalerKind) });
          }
        }}
        onTryAgain={() => {
          const current = active;
          flow.answer(false);
          if (current && (current.kind === "repair" || current.kind === "update")) void runScaler(current.id, current.kind);
        }}
      />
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
      {mustClose ? (
        mustClose.launcher === "steam" ? (
          <ConfirmDialog
            open
            title={t("dialog.steamClose.title")}
            onClose={() => setMustClose(null)}
            busy={closeTask.status === "running"}
            actions={
              mustClose.waiting
                ? [{ label: t("action.cancel"), default: true, onClick: () => setMustClose(null) }]
                : [
                    { label: t("action.cancel"), onClick: () => setMustClose(null) },
                    mustClose.change
                      ? {
                          label: msg("games.confirm.steam.closeRetry"),
                          variant: "install",
                          default: true,
                          loading: closeTask.status === "running",
                          onClick: () => {
                            const current = mustClose;
                            if (!current.change) return;
                            void closeTask
                              .start({ id: current.game, change: current.change })
                              .then(
                                () => {
                                  setMustClose(null);
                                  return current.retry();
                                },
                                (error: unknown) => {
                                  setMustClose(null);
                                  setNotice({ tone: "danger", game: current.game, title: msg("games.notice.failed", { title: titleOf(current.game) }), body: message(error) });
                                },
                              );
                          },
                        }
                      : {
                          label: msg("games.confirm.steam.retry"),
                          variant: "install",
                          default: true,
                          onClick: () => {
                            const current = mustClose;
                            setMustClose(null);
                            void current.retry();
                          },
                        },
                  ]
            }
            secondaryLeft={
              mustClose.waiting || !mustClose.change
                ? undefined
                : { label: t("dialog.steamClose.closeMyself"), onClick: () => setMustClose({ ...mustClose, waiting: true }) }
            }
          >
            <p>{mustClose.waiting ? msg("games.confirm.steam.waiting") : msg("games.confirm.steam.retryBody")}</p>
            {mustClose.waiting || closeTask.status === "running" ? <ProgressBar label={t("dialog.steamClose.waiting")} /> : null}
          </ConfirmDialog>
        ) : (
          <ConfirmDialog
            open
            title={t("dialog.launcherClose.title", { launcher: t(`launcher.${mustClose.launcher}`) })}
            onClose={() => setMustClose(null)}
            actions={[
              { label: t("action.cancel"), default: true, onClick: () => setMustClose(null) },
              {
                label: msg("games.confirm.launcher.retry"),
                variant: "install",
                onClick: () => {
                  const current = mustClose;
                  setMustClose(null);
                  void current.retry();
                },
              },
            ]}
          >
            <p>{msg("games.confirm.launcher.body", { launcher: t(`launcher.${mustClose.launcher}`) })}</p>
          </ConfirmDialog>
        )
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
