// The standard flow around a change of a game, shared by the games page, the upscaling panel and
// the details panel: the backend's confirmation questions, and the "Steam / the launcher must close"
// refusals (UIUX 3.9, 4.11). `useChangeFlow` gives two runners and one `dialog` node to render:
//
//   const flow = useChangeFlow(game.display_title);
//   const outcome = await flow.guard(() => client.call("games.change_write_target", {...}));
//   const outcome = await flow.confirmed((confirmations) => client.task("scaler.set_opti_name", {...}));
//   ...  {flow.dialog}
//
// Both resolve `{ status: "done", value }` or `{ status: "stopped" }` (the user cancelled); every
// other failure is thrown as the `RpcCallError` for the caller to show. A screen that renders the
// question dialog itself (with more context) uses `pending` / `answer` and renders `closeDialog`.
//
// Steam refusal: "Close Steam and apply" shuts Steam down (`steam.shutdown`), runs the change again
// and starts Steam afterwards; "Close Steam myself" waits until it is closed. When the backend says
// Steam cannot be closed from here (`can_close: false`, the mode the Decky plugin and Game Mode
// use), closing is never offered: the refusal is thrown and reads as "use the desktop app in
// Desktop Mode". A launcher (Heroic, Lutris) is never closed for the user: the dialog waits.

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { api, ConfirmDialog } from "@fgsa/ui";
import { useClient } from "./client";
import { ConfirmationDialog, Waiting, type ConfirmationDialogProps } from "./ConfirmationDialog";
import { useConfirmations, type Confirmation } from "./hooks";
import { useMessages } from "./messages";

/** How often the flow looks whether a launcher has been closed (tests lower it). */
export const flowTiming = { pollMs: 1500 };

type LauncherName = "steam" | "heroic" | "lutris";

/** How a guarded or confirmed call ended. */
export type Guarded<T> = { status: "done"; value: T } | { status: "stopped" };

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** True for a `steam_must_close` refusal (also as the cause of a `rolled_back`) that says Steam cannot be closed here. */
export function steamCannotClose(error: unknown): boolean {
  if (!(error instanceof api.RpcCallError) && (typeof error !== "object" || error === null)) return false;
  const rpc = error instanceof api.RpcCallError ? error : api.toRpcError(error);
  if (rpc.code === "steam_must_close") return (rpc.params as { can_close?: boolean }).can_close === false;
  if (rpc.code === "rolled_back") return steamCannotClose((rpc.params as { cause?: unknown }).cause);
  return false;
}

/** Waits until the launcher is not running; `false` when `signal.stopped` was set meanwhile. */
async function waitUntilClosed(client: api.Client, launcher: LauncherName, signal: { stopped: boolean }): Promise<boolean> {
  for (;;) {
    if (signal.stopped) return false;
    const launchers = await client.call("launch.launchers", {});
    if (signal.stopped) return false;
    if (!launchers.find((entry) => entry.launcher === launcher)?.running) return true;
    await sleep(flowTiming.pollMs);
  }
}

function SteamCloseDialog(props: { waiting: boolean; onClose(): void; onMyself(): void; onCancel(): void }) {
  const msg = useMessages();
  return (
    <ConfirmDialog
      open
      tone="warning"
      icon="refresh"
      width="lg"
      title={msg("dialog.steamClose.title")}
      busy={props.waiting}
      onClose={props.onCancel}
      secondaryLeft={props.waiting ? undefined : { label: msg("dialog.steamClose.closeMyself"), onClick: props.onMyself }}
      actions={[
        { label: msg("action.cancel"), default: props.waiting, onClick: props.onCancel },
        ...(props.waiting ? [] : [{ label: msg("dialog.steamClose.confirm"), variant: "install" as const, default: true, onClick: props.onClose }]),
      ]}
    >
      <p>{props.waiting ? msg("confirm.steam.myselfBody") : msg("confirm.steam.mustClose")}</p>
      {props.waiting ? <Waiting text={msg("dialog.steamClose.waiting")} /> : <p>{msg("confirm.steam.safe")}</p>}
    </ConfirmDialog>
  );
}

function LauncherCloseDialog(props: { launcher: LauncherName; onCancel(): void }) {
  const msg = useMessages();
  const launcher = msg(`launcher.${props.launcher}`);
  return (
    <ConfirmDialog
      open
      tone="warning"
      icon="clock"
      width="lg"
      title={msg("dialog.launcherClose.title", { launcher })}
      onClose={props.onCancel}
      actions={[{ label: msg("action.cancel"), default: true, onClick: props.onCancel }]}
    >
      <p>{msg("confirm.launcher.body", { launcher })}</p>
      <Waiting text={msg("dialog.launcherClose.waiting")} />
    </ConfirmDialog>
  );
}

type Prompt = { kind: "steam"; waiting: boolean; choose(choice: "close" | "myself" | "cancel"): void } | { kind: "launcher"; launcher: LauncherName; cancel(): void };

/** What the screens use to change a game: the refusal flow, the confirmation loop and their dialogs. */
export interface ChangeFlow {
  /** Runs a call; when it is refused because Steam or a launcher is running, asks the user and tries again. */
  guard<T>(attempt: () => Promise<T>): Promise<Guarded<T>>;
  /** Runs a call through the `needs_confirmation` loop (and the refusal flow). */
  confirmed<T>(attempt: (confirmations: Confirmation[]) => Promise<T>): Promise<Guarded<T>>;
  /** The question waiting for an answer (for a screen that renders `ConfirmationDialog` itself). */
  pending: Confirmation | null;
  /** Answers `pending`. */
  answer(accepted: boolean): void;
  /** The "Steam / launcher must close" dialog of a refusal, when one is open. */
  closeDialog: ReactNode;
  /** Every dialog of the flow (`closeDialog` and the question); render it once. */
  dialog: ReactNode;
}

/** The dialog extras `dialog` passes to the shared `ConfirmationDialog`. */
export type FlowDialogProps = Pick<ConfirmationDialogProps, "backend" | "launchLines" | "onUseExact">;

export function useChangeFlow(gameName: string, dialogProps: FlowDialogProps = {}): ChangeFlow {
  const client = useClient();
  const confirmations = useConfirmations();
  const [prompt, setPrompt] = useState<Prompt | null>(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  /** Asks the user to close `launcher`; resolves how it got closed. */
  const ensureClosed = useCallback(
    (launcher: LauncherName): Promise<"cancelled" | "closed" | "shutdown"> =>
      new Promise((resolve) => {
        const signal = { stopped: false };
        const finish = (result: "cancelled" | "closed" | "shutdown") => {
          signal.stopped = true;
          if (mounted.current) setPrompt(null);
          resolve(result);
        };
        const waitThenFinish = () =>
          void waitUntilClosed(client, launcher, signal).then(
            (closed) => {
              if (closed) finish("closed");
            },
            () => finish("cancelled"),
          );
        if (launcher !== "steam") {
          setPrompt({ kind: "launcher", launcher, cancel: () => finish("cancelled") });
          waitThenFinish();
          return;
        }
        const ask = (waiting: boolean) =>
          setPrompt({
            kind: "steam",
            waiting,
            choose: (choice) => {
              if (choice === "cancel") return finish("cancelled");
              if (choice === "myself") {
                ask(true);
                return waitThenFinish();
              }
              // "Close Steam and apply": we shut it down and start it again afterwards.
              setPrompt({ kind: "steam", waiting: true, choose: () => finish("cancelled") });
              void client.task("steam.shutdown", {}).then(
                (closed) => (closed ? finish("shutdown") : finish("cancelled")),
                () => finish("cancelled"),
              );
            },
          });
        ask(false);
      }),
    [client],
  );

  const guard = useCallback(
    async <T,>(attempt: () => Promise<T>): Promise<Guarded<T>> => {
      let restartSteam = false;
      const restart = async () => {
        if (restartSteam) await client.call("steam.start", {}).catch(() => undefined);
      };
      for (let round = 0; ; round += 1) {
        try {
          const value = await attempt();
          await restart();
          return { status: "done", value };
        } catch (failure) {
          const steam = api.isErrorCode(failure, "steam_must_close") && !steamCannotClose(failure);
          const launcher = api.isErrorCode(failure, "launcher_must_close") ? failure.params.launcher : null;
          if ((!steam && !launcher) || round >= 3) {
            await restart();
            throw failure;
          }
          const result = await ensureClosed(steam ? "steam" : (launcher as LauncherName));
          if (result === "cancelled") return { status: "stopped" };
          if (result === "shutdown") restartSteam = true;
        }
      }
    },
    [client, ensureClosed],
  );

  const confirmed = useCallback(
    async <T,>(attempt: (given: Confirmation[]) => Promise<T>): Promise<Guarded<T>> => {
      const outcome = await confirmations.run((given) => guard(() => attempt(given)));
      return outcome.status === "declined" ? { status: "stopped" } : outcome.value;
    },
    [confirmations, guard],
  );

  const closeDialog = (
    <>
      {prompt?.kind === "steam" ? (
        <SteamCloseDialog
          waiting={prompt.waiting}
          onClose={() => prompt.choose("close")}
          onMyself={() => prompt.choose("myself")}
          onCancel={() => prompt.choose("cancel")}
        />
      ) : null}
      {prompt?.kind === "launcher" ? <LauncherCloseDialog launcher={prompt.launcher} onCancel={prompt.cancel} /> : null}
    </>
  );
  const dialog = (
    <>
      {closeDialog}
      <ConfirmationDialog
        key={confirmations.pending ? JSON.stringify(confirmations.pending) : "none"}
        confirmation={confirmations.pending}
        gameName={gameName}
        onAnswer={confirmations.answer}
        {...dialogProps}
      />
    </>
  );
  return { guard, confirmed, pending: confirmations.pending, answer: confirmations.answer, closeDialog, dialog };
}
