// The confirmations of UIUX 4.11 as Decky modals, and the loop that asks them: call, and when the
// backend answers `needs_confirmation` with the next question, ask it, add it to the answers and call
// again. The questions and their order are the backend's; this file only gives them a face.
//
// On Decky Steam can never be closed (Game Mode), so the question "close Steam" is never asked: the
// flow stops with a dialog that points to the desktop app instead.

import { DialogButton, ModalRoot } from "@decky/ui";
import { useEffect, useState } from "react";
import { api } from "@fgsa/ui";
import { readWarningText, getClient } from "../backend/client";
import { errorText, makeMsg, translate } from "../i18n";
import { backendName, formatBytes } from "../labels";
import type { BackendId, ComponentNeed, Confirmation, HxDownloads } from "../types";
import { openAlert, openCustom, openDialog } from "../ui/dialogs";

/** The answer to one question: go on, stop, or (a one-time warning) do the safer alternative instead. */
export type Answer = "yes" | "no" | "alternative";

export interface AskContext {
  /** The game's name, for "<game> uses anti-cheat". */
  gameName: string;
}

const t = (key: string, params?: Record<string, string | number | boolean>) => translate(key, params);

/** The name of a downloaded component for the list ("OptiScaler 0.9.4"). */
export function componentName(need: ComponentNeed): string {
  const key = `decky.component.${need.component}`;
  const name = translate(key) === key ? need.component : translate(key);
  return `${name} ${need.version}`;
}

function downloadLines(components: ReadonlyArray<ComponentNeed>, total: number): string {
  const lines = components.map((need) => `• ${componentName(need)} (${formatBytes(need.size)})`);
  return [...lines, "", `${t("dialog.download.total")}: ${formatBytes(total)}`].join("\n");
}

/** What a HelixSR build downloads from third parties, one line each. */
export function thirdPartyLines(downloads: HxDownloads | undefined): string[] {
  if (!downloads) return [t("decky.thirdParty.unknown")];
  const lines: string[] = [];
  if (downloads.nvidia_dlss) lines.push(t("decky.thirdParty.nvidia_dlss"));
  if (downloads.nvidia_frame_generation) lines.push(t("decky.thirdParty.nvidia_frame_generation"));
  if (downloads.dxc_2607) lines.push(t("decky.thirdParty.dxc_2607"));
  if (downloads.dxc_2609) lines.push(t("decky.thirdParty.dxc_2609"));
  if (downloads.amd_driver) lines.push(t("decky.thirdParty.amd_driver"));
  if (downloads.dxc_2609_linux_vulkan) lines.push(t("decky.thirdParty.dxc_2609_linux_vulkan"));
  return lines.length ? lines : [t("decky.thirdParty.unknown")];
}

/** The one-time warning's variant ("Lossy", "Lite Lossy") from its key. */
function warningName(key: string): string {
  const text = translate(`decky.warning.${key}.name`);
  return text === `decky.warning.${key}.name` ? key : text;
}

/** The dialog that sends the user to the desktop app (anything that needs Steam closed). */
export async function openUseDesktop(): Promise<void> {
  await openAlert(t("dialog.steamClose.title"), t("decky.steamClose.useDesktop"));
}

/** Waits for a launcher (Heroic, Lutris) to close (UIUX 4.11 5-b); `true` once it has, `false` when cancelled. */
function waitForLauncher(launcher: api.ResultOf<"launch.launchers">[number]["launcher"]): Promise<boolean> {
  return new Promise((resolve) => {
    let settled = false;
    const settle = (value: boolean, close?: () => void) => {
      if (settled) return;
      settled = true;
      resolve(value);
      close?.();
    };
    void openCustom((close) => (
      <ModalRoot closeModal={close}>
        <LauncherWait launcher={launcher} onClosed={() => settle(true, close)} onCancel={() => settle(false, close)} />
      </ModalRoot>
    )).then(() => settle(false));
  });
}

function LauncherWait({ launcher, onClosed, onCancel }: { launcher: string; onClosed: () => void; onCancel: () => void }) {
  const [, setTick] = useState(0);
  useEffect(() => {
    let alive = true;
    const check = async () => {
      try {
        const all = await getClient().call("launch.launchers");
        const found = all.find((entry) => entry.launcher === launcher);
        if (alive && (!found || !found.running)) onClosed();
      } catch {
        // try again on the next tick
      }
      if (alive) setTick((n) => n + 1);
    };
    const timer = setInterval(() => void check(), 2000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [launcher]);
  const name = t(`launcher.${launcher}`);
  return (
    <div style={{ padding: "16px" }}>
      <div style={{ fontWeight: 600, marginBottom: "8px" }}>{t("dialog.launcherClose.title", { launcher: name })}</div>
      <div style={{ marginBottom: "12px" }}>{t("dialog.launcherClose.waiting")}</div>
      <DialogButton onClick={onCancel}>{t("action.cancel")}</DialogButton>
    </div>
  );
}

/** Asks one question of the backend's confirmation list. */
export async function askConfirmation(next: Confirmation, context: AskContext): Promise<Answer> {
  switch (next.kind) {
    case "download": {
      const choice = await openDialog({
        title: t("dialog.download.title", { count: next.components.length }),
        body: downloadLines(next.components, next.total_bytes),
        okText: t("dialog.download.confirm"),
        safeDefault: true,
      });
      return choice === "ok" ? "yes" : "no";
    }
    case "one_time_warning": {
      const name = warningName(next.key);
      const upstream = next.text_source ? await readWarningText(next.text_source) : null;
      const choice = await openDialog({
        title: t("dialog.lossy.title", { name }),
        body: upstream ?? t("decky.warning.generic"),
        okText: t("dialog.lossy.confirm"),
        middleText: t("dialog.lossy.useExact"),
        safeDefault: true,
      });
      return choice === "ok" ? "yes" : choice === "middle" ? "alternative" : "no";
    }
    case "anti_cheat": {
      const vendors = next.vendors.map((vendor) => t(`decky.anticheat.${vendor}`)).join(", ");
      const choice = await openDialog({
        title: t("dialog.antiCheat.title", { name: context.gameName, anticheat: vendors }),
        body: t("banner.antiCheat", { name: vendors }),
        okText: t("dialog.antiCheat.confirm"),
        safeDefault: true,
      });
      return choice === "ok" ? "yes" : "no";
    }
    case "experimental": {
      const name = backendName(makeMsg(), next.backend);
      const choice = await openDialog({
        title: t("dialog.experimental.title", { name }),
        body: t("decky.experimental.body", { name }),
        okText: t("dialog.experimental.confirm", { name }),
        safeDefault: true,
      });
      return choice === "ok" ? "yes" : "no";
    }
    case "third_party_downloads": {
      const choice = await openDialog({
        title: t("decky.thirdParty.title"),
        body: [t("decky.thirdParty.intro"), ...thirdPartyLines(next.downloads).map((line) => `• ${line}`)].join("\n"),
        okText: t("decky.thirdParty.confirm"),
        safeDefault: true,
      });
      return choice === "ok" ? "yes" : "no";
    }
    case "close_steam":
      // Never offered in Game Mode: Steam cannot be closed there.
      await openUseDesktop();
      return "no";
    case "close_launcher":
      return (await waitForLauncher(next.launcher)) ? "yes" : "no";
    case "accept_unverified": {
      const choice = await openDialog({
        title: t("decky.unverified.title"),
        body: t("decky.unverified.body", { key: next.key, sha256: next.sha256, size: formatBytes(next.size) }),
        okText: t("decky.unverified.confirm"),
        safeDefault: true,
      });
      return choice === "ok" ? "yes" : "no";
    }
  }
}

// ---- the loop ----------------------------------------------------------------------------------

/** Two confirmations are the same question (`downloads` is only in the question, never in an answer). */
export function sameConfirmation(a: Confirmation, b: Confirmation): boolean {
  if (a.kind !== b.kind) return false;
  const strip = (value: Confirmation) => {
    const { downloads: _downloads, ...rest } = value as Confirmation & { downloads?: unknown };
    return JSON.stringify(rest);
  };
  return strip(a) === strip(b);
}

/** What goes into the answers for a confirmed question. */
function answerFor(next: Confirmation): Confirmation {
  if (next.kind === "third_party_downloads") return { kind: "third_party_downloads" };
  return next;
}

export type ConfirmedOutcome<T> =
  | { status: "done"; value: T }
  | { status: "declined"; declined: Confirmation }
  | { status: "alternative"; question: Confirmation }
  | { status: "desktop" };

/**
 * Runs `attempt` with the confirmations given so far. A `needs_confirmation` error is a question: it
 * is asked, a yes is added to the answers and the call is made again. Any other error is thrown.
 */
export async function runConfirmed<T>(
  attempt: (confirmations: Confirmation[]) => Promise<T>,
  context: AskContext,
  ask: (next: Confirmation, context: AskContext) => Promise<Answer> = askConfirmation,
  maxRounds = 12,
): Promise<ConfirmedOutcome<T>> {
  const answers: Confirmation[] = [];
  for (let round = 0; round <= maxRounds; round += 1) {
    try {
      return { status: "done", value: await attempt([...answers]) };
    } catch (failure) {
      if (api.isErrorCode(failure, "steam_must_close") || api.isErrorCode(failure, "steam_did_not_close")) {
        await openUseDesktop();
        return { status: "desktop" };
      }
      if (!api.isErrorCode(failure, "needs_confirmation")) throw failure;
      const next = failure.params.next;
      if (next.kind === "close_steam") {
        await openUseDesktop();
        return { status: "desktop" };
      }
      if (answers.some((given) => sameConfirmation(given, next)) || round === maxRounds) throw failure;
      const answer = await ask(next, context);
      if (answer === "no") return { status: "declined", declined: next };
      if (answer === "alternative") return { status: "alternative", question: next };
      answers.push(answerFor(next));
    }
  }
  throw new Error("confirmation loop ended without an outcome");
}

/** Shows an error in a dialog (a steam_must_close error becomes the "use the desktop app" dialog). */
export async function showError(error: unknown): Promise<void> {
  if (api.isErrorCode(error, "steam_must_close") || api.isErrorCode(error, "steam_did_not_close")) {
    await openUseDesktop();
    return;
  }
  const rpc = error instanceof api.RpcCallError ? error : api.toRpcError(error);
  const text = errorText(error);
  await openAlert(t("decky.error.title"), rpc.detail && rpc.code === "internal" ? `${text}\n${rpc.detail}` : text);
}

export type { BackendId };
