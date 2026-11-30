// The standard flows around a change of a game: the confirmation questions of the upscaler calls,
// and the "Steam / the launcher must close" refusals (UIUX 3.9, 4.11). `useChangeFlow` gives the
// panels two runners and one `dialog` node to render:
//
//   const flow = useChangeFlow(game.display_title);
//   const outcome = await flow.guard(() => client.call("games.change_write_target", {...}));
//   const outcome = await flow.confirmed((confirmations) => client.task("scaler.set_opti_name", {...}));
//   ...  {flow.dialog}
//
// Both resolve `{ status: "done", value }` or `{ status: "stopped" }` (the user cancelled); every
// other failure is thrown as the `RpcCallError` for the caller to show.

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { api, ConfirmDialog, Dialog, Spinner } from "@fgsa/ui";
import { useClient } from "../client";
import { useConfirmations, type Confirmation } from "../hooks";
import { useMessages } from "../messages";
import { formatSize } from "./format";

/** How often the flows look whether a launcher has been closed (tests lower it). */
export const flowTiming = { pollMs: 1500 };

type LauncherName = "steam" | "heroic" | "lutris";

/** How a guarded or confirmed call ended. */
export type Guarded<T> = { status: "done"; value: T } | { status: "stopped" };

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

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
      title={msg("dialog.steamClose.title")}
      busy={props.waiting}
      onClose={props.onCancel}
      secondaryLeft={props.waiting ? undefined : { label: msg("dialog.steamClose.closeMyself"), onClick: props.onMyself }}
      actions={[
        { label: msg("action.cancel"), onClick: props.onCancel },
        ...(props.waiting
          ? []
          : [{ label: msg("dialog.steamClose.confirm"), variant: "primary" as const, default: true, onClick: props.onClose }]),
      ]}
    >
      {props.waiting ? (
        <p className="fgsa-det-waiting">
          <Spinner size="sm" decorative /> {msg("dialog.steamClose.waiting")}
        </p>
      ) : (
        <p>{msg("details.flow.steamBody")}</p>
      )}
    </ConfirmDialog>
  );
}

function LauncherCloseDialog(props: { launcher: LauncherName; onCancel(): void }) {
  const msg = useMessages();
  return (
    <ConfirmDialog
      open
      tone="warning"
      title={msg("dialog.launcherClose.title", { launcher: msg(`launcher.${props.launcher}`) })}
      onClose={props.onCancel}
      actions={[{ label: msg("action.cancel"), default: true, onClick: props.onCancel }]}
    >
      <p className="fgsa-det-waiting">
        <Spinner size="sm" decorative /> {msg("dialog.launcherClose.waiting")}
      </p>
    </ConfirmDialog>
  );
}

/** A `close_steam` / `close_launcher` question: the backend closes Steam itself, or we wait for the user. */
function CloseQuestion(props: { question: Extract<Confirmation, { kind: "close_steam" | "close_launcher" }>; answer(accepted: boolean): void }) {
  const client = useClient();
  const { question, answer } = props;
  const launcher: LauncherName = question.kind === "close_launcher" ? question.launcher : "steam";
  const [waiting, setWaiting] = useState(question.kind === "close_launcher");
  const signal = useRef({ stopped: false });
  const answered = useRef(false);

  useEffect(() => {
    const own = signal.current;
    if (!waiting) return undefined;
    void waitUntilClosed(client, launcher, own).then(
      (closed) => {
        if (closed && !answered.current) {
          answered.current = true;
          answer(true);
        }
      },
      () => undefined,
    );
    return () => {
      own.stopped = true;
    };
  }, [waiting, client, launcher, answer]);

  const cancel = () => {
    signal.current.stopped = true;
    if (!answered.current) {
      answered.current = true;
      answer(false);
    }
  };
  if (question.kind === "close_launcher") return <LauncherCloseDialog launcher={launcher} onCancel={cancel} />;
  return (
    <SteamCloseDialog
      waiting={waiting}
      onClose={() => {
        answered.current = true;
        answer(true);
      }}
      onMyself={() => setWaiting(true)}
      onCancel={cancel}
    />
  );
}

/** The question of any other kind as a dialog (Escape or Cancel says no). */
function QuestionDialog(props: { question: Confirmation; gameName: string; answer(accepted: boolean): void }) {
  const msg = useMessages();
  const { question, answer } = props;
  const no = () => answer(false);
  const yes = () => answer(true);
  const cancel = { label: msg("action.cancel"), default: true, onClick: no };
  switch (question.kind) {
    case "download":
      return (
        <ConfirmDialog
          open
          tone="consent"
          title={msg("dialog.download.title", { count: question.components.length })}
          onClose={no}
          actions={[cancel, { label: msg("dialog.download.confirm"), variant: "install", onClick: yes }]}
        >
          <ul className="fgsa-det-plain-list">
            {question.components.map((component) => (
              <li key={component.key}>
                <span className="fgsa-mono">{component.key}</span> {component.version} · {formatSize(component.size)}
              </li>
            ))}
          </ul>
          <p>
            {msg("dialog.download.total")}: {formatSize(question.total_bytes)}
          </p>
        </ConfirmDialog>
      );
    case "anti_cheat":
      return (
        <ConfirmDialog
          open
          tone="danger"
          title={msg("dialog.antiCheat.title", {
            name: props.gameName,
            anticheat: question.vendors.map((vendor) => msg(`details.anticheat.${vendor}`)).join(", "),
          })}
          onClose={no}
          actions={[cancel, { label: msg("details.flow.antiCheatConfirm"), variant: "danger", onClick: yes }]}
        >
          <p>{msg("details.flow.antiCheatBody")}</p>
        </ConfirmDialog>
      );
    case "experimental":
      return (
        <ConfirmDialog
          open
          tone="experimental"
          title={msg("dialog.experimental.title", { name: question.backend })}
          onClose={no}
          actions={[cancel, { label: msg("dialog.experimental.confirm", { name: question.backend }), onClick: yes }]}
        >
          <p>{msg("details.flow.experimentalBody")}</p>
        </ConfirmDialog>
      );
    case "one_time_warning":
      return (
        <ConfirmDialog
          open
          tone="warning"
          title={msg("details.flow.warningTitle")}
          onClose={no}
          actions={[cancel, { label: msg("details.flow.warningConfirm"), onClick: yes }]}
        >
          <p>{msg("details.flow.warningBody", { key: question.key })}</p>
        </ConfirmDialog>
      );
    case "third_party_downloads":
      return (
        <ConfirmDialog
          open
          tone="warning"
          title={msg("details.flow.thirdPartyTitle")}
          onClose={no}
          actions={[cancel, { label: msg("details.flow.thirdPartyConfirm"), onClick: yes }]}
        >
          <p>{msg("details.flow.thirdPartyBody")}</p>
        </ConfirmDialog>
      );
    case "accept_unverified":
      return (
        <ConfirmDialog
          open
          tone="warning"
          title={msg("details.flow.unverifiedTitle")}
          onClose={no}
          actions={[cancel, { label: msg("details.flow.unverifiedConfirm"), onClick: yes }]}
        >
          <p>{msg("details.flow.unverifiedBody", { key: question.key, size: formatSize(question.size) })}</p>
          <p className="fgsa-mono fgsa-det-hash">{question.sha256}</p>
        </ConfirmDialog>
      );
    default:
      return (
        <Dialog open onClose={no} title={msg("details.flow.warningTitle")}>
          <p>{msg("details.flow.unknownQuestion")}</p>
        </Dialog>
      );
  }
}

type Prompt = { kind: "steam"; waiting: boolean; choose(choice: "close" | "myself" | "cancel"): void } | { kind: "launcher"; launcher: LauncherName; cancel(): void };

/** What the panels use to change a game: the refusal flows, the confirmation loop and their dialogs. */
export interface ChangeFlow {
  /** Runs a call; when it is refused because Steam or a launcher is running, asks the user and tries again. */
  guard<T>(attempt: () => Promise<T>): Promise<Guarded<T>>;
  /** Runs a call through the `needs_confirmation` loop (and the refusal flows). */
  confirmed<T>(attempt: (confirmations: Confirmation[]) => Promise<T>): Promise<Guarded<T>>;
  /** The dialog for whatever question is open; render it once. */
  dialog: ReactNode;
}

export function useChangeFlow(gameName: string): ChangeFlow {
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
          const steam = api.isErrorCode(failure, "steam_must_close");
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

  const dialog = (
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
      {confirmations.pending ? (
        confirmations.pending.kind === "close_steam" || confirmations.pending.kind === "close_launcher" ? (
          <CloseQuestion
            key={JSON.stringify(confirmations.pending)}
            question={confirmations.pending}
            answer={confirmations.answer}
          />
        ) : (
          <QuestionDialog question={confirmations.pending} gameName={gameName} answer={confirmations.answer} />
        )
      ) : null}
    </>
  );
  return { guard, confirmed, dialog };
}
