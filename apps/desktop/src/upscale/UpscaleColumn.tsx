// The upscaling column of the expanded game card: the list of choices (`scaler.options`), the plan
// bar (`scaler.plan`) with Confirm / Cancel, the confirmation dialogs, progress and failure
// (`scaler.apply`), removal (`scaler.uninstall`), the status of what is installed, and what the
// running game has loaded. Nothing is applied by selecting; the plan bar says what will happen first.

import { useEffect, useRef, useState, type ReactNode } from "react";
import { Banner, Button, Checkbox, ConceptPanel, ConfirmDialog, EmptyState, PlanBar, RadioCardList, Spinner, progressText, useI18n, type api } from "@fgsa/ui";
import { useClient } from "../client";
import { useRuntime, type RpcState } from "../hooks";
import { useMessages } from "../messages";
import { ConfirmationDialog } from "../ConfirmationDialog";
import { useUpscaleError } from "./errors";
import { HxFrameGeneration } from "./HxFrameGeneration";
import { InstalledBlock } from "./InstalledBlock";
import { LiveBlock } from "./LiveBlock";
import { backendName, foreignName, NONE, reasonOf, vendorList } from "./names";
import { buildOptions } from "./options";
import { launchLinesOf, planLines, PlanSummary } from "./plan";
import { useOperation, type OpKind } from "./useOperation";
import { useShowUnavailable } from "../tools/useShowUnavailable";
import type { HxFgCarryOver, LaunchFailure } from "./types";

export interface UpscaleColumnProps {
  game: api.GameDto;
  /** `scaler.options` and `scaler.info` of the game (the panel fetches them once for both columns). */
  options: RpcState<"scaler.options">;
  info: RpcState<"scaler.info">;
  /** Something about the game changed: the games page fetches it again. */
  onChanged: () => void;
  /** Opens the components page (HelixSR build, downloads). */
  onOpenUpdates: () => void;
  /** Opens this card's log tab. */
  onViewLog: () => void;
}

/** The plan of the selected choice as the panel holds it. */
type PlanState =
  | { backend: string; status: "loading" }
  | { backend: string; status: "ready"; plan: api.ChoicePlan }
  | { backend: string; status: "error"; error: string };

/** What the last change did, for the note under the list. */
interface DoneNote {
  title: string;
  lines: string[];
}

const OP_LABELS: Record<OpKind, string> = {
  apply: "work.applying",
  uninstall: "work.removing",
  repair: "work.repairing",
  update: "work.updating",
};

const CARRY_OVER: Record<HxFgCarryOver["kind"], string> = {
  kept: "upscale.done.fg.kept",
  reapplied: "upscale.done.fg.reapplied",
  not_reapplied: "upscale.done.fg.not_reapplied",
  reapply_failed: "upscale.done.fg.reapply_failed",
};

const LAUNCH_FAILURES: Record<LaunchFailure["kind"], string> = {
  no_write_target: "error.no_write_target",
  steam_not_found: "error.steam_not_found",
  steam_must_close: "error.steam_must_close",
  steam_did_not_close: "error.steam_did_not_close",
  launcher_must_close: "error.launcher_must_close",
  dll_conflict: "error.dll_conflict",
  write_failed: "error.launch_write_failed",
};

/** The upscaling column. */
export function UpscaleColumn({ game, options, info, onChanged, onOpenUpdates, onViewLog }: UpscaleColumnProps) {
  const msg = useMessages();
  const i18n = useI18n();
  const client = useClient();
  const runtime = useRuntime();
  const errorText = useUpscaleError();
  const operation = useOperation();

  const [selection, setSelection] = useState<string | null>(null);
  const [plan, setPlan] = useState<PlanState | null>(null);
  const [removing, setRemoving] = useState(false);
  const [removeSettings, setRemoveSettings] = useState(false);
  const [done, setDone] = useState<DoneNote | null>(null);
  const lastAction = useRef<(() => void) | null>(null);
  const errorRef = useRef(errorText);
  errorRef.current = errorText;

  const running = game.running || runtime.isRunning(game.id);
  const busy = operation.op !== null;
  const [showUnavailable, setShowUnavailable] = useShowUnavailable();
  const lockedReason = running ? msg("reason.gameRunning") : busy ? msg("upscale.busy") : undefined;

  const model = options.data
    ? buildOptions({
        msg,
        options: options.data,
        gameApi: game.api,
        selectedId: selection,
        installedVersion: info.data?.version ?? null,
        onOpenUpdates,
        hideUnavailable: !showUnavailable,
      })
    : null;
  const currentId = model?.currentId ?? NONE;
  const selectedId = selection ?? currentId;

  // The plan of the selected choice; nothing is planned for "do not use" (it is a removal).
  useEffect(() => {
    if (!selection || selection === NONE) {
      setPlan(null);
      return undefined;
    }
    let alive = true;
    setPlan({ backend: selection, status: "loading" });
    client
      .call("scaler.plan", { id: game.id, backend: selection })
      .then((result) => {
        if (alive) setPlan({ backend: selection, status: "ready", plan: result });
      })
      .catch((failure: unknown) => {
        if (alive) setPlan({ backend: selection, status: "error", error: errorRef.current(failure) });
      });
    return () => {
      alive = false;
    };
  }, [selection, game.id, client]);

  // A different game or a change made elsewhere ends whatever was half chosen.
  useEffect(() => {
    setSelection(null);
    setDone(null);
  }, [game.id]);

  const refetchAll = async () => {
    await Promise.all([options.refetch(), info.refetch()]);
  };

  const finish = async (note: DoneNote) => {
    setSelection(null);
    setPlan(null);
    setDone(note);
    onChanged();
    await refetchAll();
  };

  function resultLines(result: api.ApplyResult): string[] {
    const lines: string[] = [];
    if (result.combo_warning === "two_frame_generators") lines.push(msg("upscale.combo.twoFrameGenerators"));
    if (result.frame_generation) lines.push(msg(CARRY_OVER[result.frame_generation.kind]));
    if (result.steam_restarted) lines.push(msg("upscale.done.steamRestarted"));
    return lines;
  }

  async function runApply(backend: string) {
    lastAction.current = () => void runApply(backend);
    setDone(null);
    const outcome = await operation.run("apply", (confirmations, onProgress) =>
      client.task("scaler.apply", { id: game.id, backend, confirmations }, onProgress),
    );
    if (outcome.status === "done") {
      await finish({ title: msg("upscale.done.applied", { name: backendName(msg, backend) }), lines: resultLines(outcome.value) });
    }
  }

  async function runUninstall() {
    lastAction.current = () => void runUninstall();
    setDone(null);
    const outcome = await operation.run("uninstall", (confirmations, onProgress) =>
      client.task("scaler.uninstall", { id: game.id, remove_settings: removeSettings, confirmations }, onProgress),
    );
    if (outcome.status === "done") {
      const lines = outcome.value.steam_restarted ? [msg("upscale.done.steamRestarted")] : [];
      await finish({ title: msg("upscale.done.removed", { name: backendName(msg, currentId) }), lines });
    }
  }

  async function runRepairOrUpdate(kind: "repair" | "update") {
    lastAction.current = () => void runRepairOrUpdate(kind);
    setDone(null);
    const outcome = await operation.run(kind, (confirmations, onProgress) =>
      kind === "repair"
        ? client.task("scaler.repair", { id: game.id, confirmations }, onProgress)
        : client.task("scaler.update", { id: game.id, confirmations }, onProgress),
    );
    if (outcome.status === "done") {
      const title = msg(kind === "repair" ? "upscale.done.repaired" : "upscale.done.updated", { name: backendName(msg, currentId) });
      await finish({ title, lines: resultLines(outcome.value) });
    }
  }

  function select(id: string) {
    if (!model) return;
    const resolved = model.resolve(id);
    setDone(null);
    operation.clear();
    setSelection(resolved === model.currentId ? null : resolved);
  }

  function cancelSelection() {
    operation.clear();
    setSelection(null);
  }

  const readyPlan = plan && plan.status === "ready" && plan.backend === selection ? plan.plan : null;

  // ---- the bar under the list ----
  let bar: ReactNode = null;
  const op = operation.op;
  if (op) {
    if (op.status === "error") {
      bar = (
        <>
          <PlanBar
            summary={null}
            primaryLabel=""
            onConfirm={() => undefined}
            onCancel={operation.clear}
            error={op.error ?? ""}
            onViewLog={onViewLog}
          />
          <div className="upscale-retry">
            <Button size="sm" variant="install" icon="refresh" onClick={() => lastAction.current?.()}>
              {msg("action.retry")}
            </Button>
          </div>
        </>
      );
    } else {
      // The step the backend reports ("Downloading OptiScaler…", "Repairing…"); before the first
      // event, what is being done.
      const label = op.textKey && i18n.has(op.textKey) ? progressText(i18n.td, i18n.has, { text_key: op.textKey, item: op.item }) : msg(OP_LABELS[op.kind]);
      bar = (
        <PlanBar summary={null} primaryLabel="" onConfirm={() => undefined} onCancel={() => undefined} progress={op.percent} progressLabel={label} />
      );
    }
  } else if (selection === NONE) {
    bar = (
      <PlanBar
        summary={<PlanSummary lines={[msg("upscale.plan.removeAll", { name: backendName(msg, currentId) }), msg("upscale.plan.removeLaunch")]} />}
        primaryLabel={msg("action.remove")}
        onConfirm={() => setRemoving(true)}
        onCancel={cancelSelection}
      />
    );
  } else if (selection && plan && plan.backend === selection) {
    if (plan.status === "loading") {
      bar = (
        <p className="upscale-loading" role="status">
          <Spinner size="sm" decorative />
          <span>{msg("upscale.plan.loading")}</span>
        </p>
      );
    } else if (plan.status === "error") {
      bar = <PlanBar summary={null} primaryLabel="" onConfirm={() => undefined} onCancel={cancelSelection} error={plan.error} onViewLog={onViewLog} />;
    } else {
      const value = plan.plan;
      const problem = value.block
        ? reasonOf(msg, value.block, game.api).text
        : value.launch_failure
          ? msg(LAUNCH_FAILURES[value.launch_failure.kind], launchParams(msg, value.launch_failure))
          : value.running
            ? msg("reason.gameRunning")
            : null;
      bar = problem ? (
        <PlanBar summary={null} primaryLabel="" onConfirm={() => undefined} onCancel={cancelSelection} error={problem} onViewLog={onViewLog} />
      ) : (
        <>
          {value.combo_warning === "two_frame_generators" ? (
            <Banner tone="warn" title={msg("upscale.combo.twoFrameGenerators")} data-testid="upscale-plan-combo" />
          ) : null}
          <PlanBar
            summary={<PlanSummary lines={planLines(msg, value)} />}
            primaryLabel={msg(value.kind === "switch" ? "action.switchTo" : "action.installName", { name: backendName(msg, selection) })}
            onConfirm={() => void runApply(selection)}
            onCancel={cancelSelection}
          />
        </>
      );
    }
  }

  // ---- what is above and below the list ----
  const foreign = game.upscaling.kind === "foreign" ? game.upscaling : null;
  const antiCheat = game.anti_cheat.length > 0 ? vendorList(msg, game.anti_cheat) : null;
  const optionList = model?.cards ?? [];

  return (
    <ConceptPanel concept="sr" className="upscale-col" data-testid="upscale-sr">
      <div className="upscale-stack">
        {running ? <Banner tone="info" title={msg("concept.disabledBecauseRunning")} data-testid="upscale-running" /> : null}
        {antiCheat ? <Banner tone="warn" icon="shield" title={msg("banner.antiCheat", { name: antiCheat })} data-testid="upscale-anticheat" /> : null}
        {foreign ? <Banner tone="info" icon="swap" title={msg("status.foreignInstall", { tool: foreignName(msg, foreign.tool) })} /> : null}
        <LiveBlock view={runtime.upscalerFor(game.id)} />

        {options.loading ? (
          <p className="upscale-loading" role="status">
            <Spinner size="sm" decorative />
            <span>{msg("common.loading")}</span>
          </p>
        ) : options.error && !model ? (
          <Banner
            tone="danger"
            title={errorText(options.error)}
            action={
              <Button size="sm" onClick={() => void options.refetch()}>
                {msg("action.retry")}
              </Button>
            }
          />
        ) : model && optionList.length > 1 ? (
          <RadioCardList
            label={msg("upscale.group")}
            options={optionList}
            value={selectedId}
            disabled={running || busy}
            onChange={select}
          />
        ) : (
          <EmptyState icon="sr" title={msg("upscale.sr.empty")} />
        )}
        {model && model.hidden > 0 ? (
          <p className="upscale-hidden" data-testid="upscale-hidden">
            <span>{msg("upscale.hidden", { count: model.hidden })}</span>
            <Button size="sm" variant="ghost" onClick={() => setShowUnavailable(true)}>
              {msg("upscale.hiddenShow")}
            </Button>
          </p>
        ) : null}

        {bar}
        {done && !op ? (
          <Banner tone="info" icon="check" title={done.title} body={done.lines.length > 0 ? done.lines.join(" ") : undefined} data-testid="upscale-done" dismissible onDismiss={() => setDone(null)} />
        ) : null}

        {info.data ? (
          <InstalledBlock
            game={game}
            info={info.data}
            lockedReason={lockedReason}
            onUpdate={() => void runRepairOrUpdate("update")}
            onRepair={() => void runRepairOrUpdate("repair")}
            onChanged={async () => {
              await refetchAll();
              onChanged();
            }}
            onOpenUpdates={onOpenUpdates}
          />
        ) : null}
        <HxFrameGeneration
          game={game}
          available={info.data?.frame_generation != null}
          lockedReason={lockedReason}
          onChanged={async () => {
            // MAKO's warning about a second frame generator depends on it, so the choices are read again too.
            await refetchAll();
            onChanged();
          }}
          onOpenUpdates={onOpenUpdates}
        />
      </div>

      {operation.closeDialog}
      <ConfirmationDialog
        confirmation={operation.pending}
        gameName={game.display_title}
        backend={selection ?? ""}
        launchLines={launchLinesOf(msg, readyPlan)}
        onAnswer={operation.answer}
        onUseExact={() => {
          operation.answer(false);
          if (model && model.byId.get("fsr4:exact")?.availability.kind !== "unavailable") select("fsr4:exact");
        }}
      />
      <ConfirmDialog
        open={removing}
        tone="danger"
        icon="trash"
        width="lg"
        title={msg("dialog.remove.title", { name: game.display_title })}
        onClose={() => setRemoving(false)}
        actions={[
          { label: msg("action.cancel"), default: true, onClick: () => setRemoving(false) },
          {
            label: msg("dialog.remove.confirm"),
            variant: "remove",
            onClick: () => {
              setRemoving(false);
              void runUninstall();
            },
          },
        ]}
      >
        <p>{msg("upscale.remove.body", { name: backendName(msg, currentId) })}</p>
        <Checkbox
          label={msg("upscale.remove.alsoSettings")}
          description={msg("upscale.remove.alsoSettingsHelp")}
          checked={removeSettings}
          onChange={setRemoveSettings}
        />
      </ConfirmDialog>
    </ConceptPanel>
  );
}

function launchParams(msg: ReturnType<typeof useMessages>, failure: LaunchFailure): Record<string, string> {
  if (failure.kind === "dll_conflict") return { dll: failure.dll };
  if (failure.kind === "launcher_must_close") return { launcher: msg(`launcher.${failure.launcher}`) };
  if (failure.kind === "write_failed") return { target: failure.detail };
  return {};
}
