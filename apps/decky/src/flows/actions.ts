// The things the panel does to a game or to the installation. Each one is the whole story: checks,
// the dialogs of UIUX 4.11, the backend call(s), and the dialog for an error. It returns how it ended;
// the caller only has to refresh what it shows (the backend's `game_changed` events do that too).

import { api } from "@fgsa/ui";
import { getClient } from "../backend/client";
import { makeMsg, translate } from "../i18n";
import { backendName, blockReason, familyOf, planStepText } from "../labels";
import { dismissTask, runTask } from "../store/tasks";
import type { BackendId, ComponentDto, ComponentNeed, GameDto } from "../types";
import { askConfirmation, runConfirmed, showError, openUseDesktop, type AskContext, type Answer } from "./confirmations";
import { openAlert, openDialog } from "../ui/dialogs";

/** How an action ended. Dialogs for problems were shown already. */
export type ActionStatus = "done" | "cancelled" | "blocked" | "failed";

const t = (key: string, params?: Record<string, string | number | boolean>) => translate(key, params);

function context(game: GameDto | null): AskContext {
  return { gameName: game?.display_title ?? "" };
}

/** The safer variant a one-time warning offers instead ("Use Exact instead"). */
export function saferAlternative(backend: BackendId): BackendId | null {
  if (backend === "fsr4:lossy") return "fsr4:exact";
  if (backend === "fsr4:lite_lossy") return "fsr4:lite";
  return null;
}

// ---- upscaling -----------------------------------------------------------------------------------

/** Choose an upscaler: the plan, the confirmations, then `scaler.apply`. */
export async function chooseUpscaler(game: GameDto, backend: BackendId): Promise<ActionStatus> {
  const client = getClient();
  const msg = makeMsg();
  const name = backendName(msg, backend);
  let plan: api.ChoicePlan;
  try {
    plan = await client.call("scaler.plan", { id: game.id, backend });
  } catch (error) {
    await showError(error);
    return "failed";
  }
  if (plan.running) {
    await openAlert(t("decky.running.title"), t("concept.disabledBecauseRunning"));
    return "blocked";
  }
  if (plan.block) {
    await openAlert(name, blockReason(msg, plan.block));
    return "blocked";
  }
  const failure = plan.launch_failure?.kind;
  if (plan.steps.some((step) => step.kind === "close_steam") || failure === "steam_must_close" || failure === "steam_did_not_close") {
    await openUseDesktop();
    return "blocked";
  }
  if (failure === "no_write_target" || failure === "steam_not_found" || failure === "dll_conflict" || failure === "write_failed") {
    await openAlert(name, t(`decky.launchFailure.${failure}`));
    return "blocked";
  }

  const lines = plan.steps.map((step) => planStepText(msg, step)).filter((line): line is string => line !== null);
  if (plan.combo_warning === "two_frame_generators") lines.push(t("decky.combo.twoFrameGenerators"));
  const choice = await openDialog({
    title: t(`decky.plan.title.${plan.kind}`, { name }),
    body: lines.map((line) => `• ${line}`).join("\n"),
    okText: t(`decky.plan.ok.${plan.kind}`, { name }),
  });
  if (choice !== "ok") return "cancelled";

  try {
    const outcome = await runTask(
      "game",
      "scaler.apply",
      () => runConfirmed((confirmations) => client.task("scaler.apply", { id: game.id, backend, confirmations }), context(game)),
      { game: game.id },
    );
    if (outcome.status === "done") return "done";
    if (outcome.status === "alternative") {
      const other = saferAlternative(backend);
      return other ? await chooseUpscaler(game, other) : "cancelled";
    }
    return outcome.status === "desktop" ? "blocked" : "cancelled";
  } catch (error) {
    await showError(error);
    return "failed";
  } finally {
    dismissTask("game");
  }
}

/** Repair a damaged install, or update an outdated one (no extra question; downloads are asked). */
export async function fixGame(game: GameDto, method: "scaler.repair" | "scaler.update"): Promise<ActionStatus> {
  const client = getClient();
  try {
    const outcome = await runTask(
      "game",
      method,
      () =>
        runConfirmed(
          (confirmations) => client.task(method, { id: game.id, confirmations }),
          context(game),
        ),
      { game: game.id },
    );
    if (outcome.status === "done") return "done";
    return outcome.status === "desktop" ? "blocked" : "cancelled";
  } catch (error) {
    await showError(error);
    return "failed";
  } finally {
    dismissTask("game");
  }
}

/** Take the upscaler out of the game and restore its files (UIUX 4.11 6). */
export async function removeUpscaler(game: GameDto, currentName: string): Promise<ActionStatus> {
  const client = getClient();
  const choice = await openDialog({
    title: t("dialog.remove.title", { name: currentName }),
    body: t("decky.remove.body", { name: currentName }),
    okText: t("dialog.remove.confirm"),
    safeDefault: true,
  });
  if (choice !== "ok") return "cancelled";
  try {
    const outcome = await runTask(
      "game",
      "scaler.uninstall",
      () =>
        runConfirmed(
          (confirmations) => client.task("scaler.uninstall", { id: game.id, remove_settings: false, confirmations }),
          context(game),
        ),
      { game: game.id },
    );
    if (outcome.status === "done") return "done";
    return outcome.status === "desktop" ? "blocked" : "cancelled";
  } catch (error) {
    await showError(error);
    return "failed";
  } finally {
    dismissTask("game");
  }
}

// ---- MAKO ----------------------------------------------------------------------------------------

/** What the one confirmation for MAKO Renderer's download lists (from the component list). */
function makoRendererNeeds(components: ReadonlyArray<ComponentDto>): ComponentNeed[] {
  const all = components.filter((entry) => entry.component === "mako-renderer");
  const main = all.filter((entry) => !entry.key.includes("flatpak"));
  return (main.length ? main : all).map((entry) => ({
    key: entry.key,
    component: entry.component,
    version: entry.manifest_version ?? "",
    size: entry.size,
  }));
}

/** Install or update MAKO Renderer: one download consent, then `mako.install`. `true` when it is installed. */
export async function installMakoRenderer(options: { consent?: boolean } = {}): Promise<boolean> {
  const client = getClient();
  if (options.consent !== false) {
    let needs: ComponentNeed[] = [];
    try {
      needs = makoRendererNeeds(await client.call("components.status"));
    } catch {
      // the list is only for showing sizes
    }
    const answer = await askConfirmation(
      { kind: "download", components: needs, total_bytes: needs.reduce((sum, need) => sum + need.size, 0) },
      context(null),
    );
    if (answer !== "yes") return false;
  }
  try {
    await runTask("mako_install", "mako.install", () => client.task("mako.install", {}), { notify: true });
    return true;
  } catch (error) {
    await showError(error);
    return false;
  }
}

/** "Use MAKO" on: install MAKO Renderer first when it is missing, then `mako.enable`. */
export async function enableMako(game: GameDto): Promise<ActionStatus> {
  const client = getClient();
  try {
    const status = await client.call("mako.status");
    if (!status.installed) {
      if (status.update.kind !== "not_installed" || !status.update.can_install) {
        await openAlert(t("decky.mako.title"), t("decky.mako.cannotInstall"));
        return "blocked";
      }
      if (!(await installMakoRenderer())) return "cancelled";
    }
    const report = await client.call("mako.enable", { id: game.id });
    for (const warning of report.warnings) {
      if (warning.kind === "no_executable") await openAlert(t("decky.mako.title"), t("decky.mako.noExecutable"));
    }
    if (report.combo_warning === "two_frame_generators") await openAlert(t("decky.mako.title"), t("decky.combo.twoFrameGenerators"));
    return "done";
  } catch (error) {
    await showError(error);
    return "failed";
  }
}

/** Rewrites Steam options that name `%command%` more than once with a single one. */
export async function fixLaunchCommand(game: GameDto): Promise<ActionStatus> {
  try {
    await getClient().call("launch.fix_command", { id: game.id });
    return "done";
  } catch (error) {
    await showError(error);
    return "failed";
  }
}

/** "Use MAKO" off. The profile stays (turning it on again brings the settings back). */
export async function disableMako(game: GameDto): Promise<ActionStatus> {
  try {
    await getClient().call("mako.disable", { id: game.id, remove_profile: false });
    return "done";
  } catch (error) {
    await showError(error);
    return "failed";
  }
}

// ---- updates -------------------------------------------------------------------------------------

/** The components that have a newer version and are updated by "update all" (MAKO and HelixSR have their own flows). */
export function outdatedComponents(components: ReadonlyArray<ComponentDto>): ComponentDto[] {
  return components.filter(
    (entry) => entry.state === "update_available" && entry.installed.length > 0 && entry.component !== "mako-renderer" && !entry.component.startsWith("helixsr"),
  );
}

/** How many things "update all" would update: components with a newer version plus games on an older one. */
export function updateCount(components: ReadonlyArray<ComponentDto>, games: ReadonlyArray<GameDto>, makoUpdate: boolean): number {
  const outdatedGames = games.filter((game) => game.status.kind === "update_available").length;
  return outdatedComponents(components).length + outdatedGames + (makoUpdate ? 1 : 0);
}

/** "Update all": one consent for the batch, then components, games and MAKO Renderer. */
export async function updateAll(components: ReadonlyArray<ComponentDto>, games: ReadonlyArray<GameDto>, makoUpdate: boolean): Promise<ActionStatus> {
  const client = getClient();
  const outdated = outdatedComponents(components);
  const outdatedGames = games.filter((game) => game.status.kind === "update_available");
  const size = outdated.reduce((sum, entry) => sum + entry.size, 0);
  const lines = [
    ...outdated.map((entry) => `• ${t(`component.${entry.component}`) === `component.${entry.component}` ? entry.component : t(`component.${entry.component}`)} ${entry.manifest_version ?? ""}`.trimEnd()),
    ...(makoUpdate ? [`• ${t("component.mako-renderer")}`] : []),
    ...(outdatedGames.length ? [t("decky.updateAll.games", { count: outdatedGames.length })] : []),
  ];
  const choice = await openDialog({
    title: t("decky.updateAll.title"),
    body: [t("decky.updateAll.intro"), ...lines, ...(size > 0 ? ["", `${t("dialog.download.total")}: ${t("decky.updateAll.approx", { size: Math.max(1, Math.round(size / 1024 / 1024)) })}`] : [])].join("\n"),
    okText: t("decky.updateAll.confirm"),
    safeDefault: true,
  });
  if (choice !== "ok") return "cancelled";

  // The dialog above is the one consent for the batch: the download question is answered by it.
  const ask = (next: Parameters<typeof askConfirmation>[0], ctx: AskContext): Promise<Answer> =>
    next.kind === "download" ? Promise.resolve("yes") : askConfirmation(next, ctx);

  try {
    const updates = await runTask(
      "update_all",
      "scaler.update_all",
      async () => {
        if (outdated.length > 0) await client.task("components.download", { keys: outdated.map((entry) => entry.key) });
        return runConfirmed((confirmations) => client.task("scaler.update_all", { confirmations }), context(null), ask);
      },
      { notify: true },
    );
    if (updates.status === "desktop") return "blocked";
    if (updates.status !== "done") return "cancelled";
    const done = updates.value.filter((entry) => entry.outcome.kind === "updated").length;
    const skipped = updates.value.filter((entry) => entry.outcome.kind === "skipped").length;
    const failed = updates.value.filter((entry) => entry.outcome.kind === "failed").length;
    if (updates.value.length > 0) {
      await openAlert(t("decky.updateAll.resultTitle"), t("decky.updateAll.result", { done, skipped, failed }));
    }
    if (makoUpdate) await installMakoRenderer({ consent: false });
    return failed > 0 ? "failed" : "done";
  } catch (error) {
    await showError(error);
    return "failed";
  } finally {
    dismissTask("update_all");
  }
}

/** "Download and build HelixSR": the third-party download consent, then `helixsr.build`; it takes minutes. */
export async function buildHelixSr(): Promise<ActionStatus> {
  const client = getClient();
  try {
    const outcome = await runTask(
      "helixsr_build",
      "helixsr.build",
      () =>
        runConfirmed(
          (confirmations) => client.task("helixsr.build", { request: { version: null, preset_k: false, vulkan: false }, confirmations }),
          context(null),
        ),
      { notify: true },
    );
    if (outcome.status === "done") return "done";
    return outcome.status === "desktop" ? "blocked" : "cancelled";
  } catch (error) {
    await showError(error);
    return "failed";
  }
}

/** The family name for the method dropdown ("FSR 4.1"). */
export function familyName(family: string): string {
  const key = `decky.family.${family}`;
  return t(key) === key ? family : t(key);
}

export { familyOf };
