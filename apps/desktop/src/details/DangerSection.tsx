// The danger zone: "remove all settings for this game" (UIUX 3.8). The user ticks what to remove, then
// one confirmed sequence runs: the upscaler is uninstalled first, then MAKO is switched off. It stops
// at the first failure and says what was and was not done.

import { useState } from "react";
import { Button, Checkbox, ConfirmDialog, Icon, Panel, ProgressBar, Spinner, type IconName } from "@fgsa/ui";
import { useClient } from "../client";
import { useMessages } from "../messages";
import type { PanelProps } from "../panels/types";
import { Help, Note, useDetailsError } from "./common";
import { useChangeFlow } from "../changeFlow";

type StepId = "upscaler" | "mako";
type StepState = "todo" | "running" | "done" | "failed" | "skipped";

interface StepView {
  id: StepId;
  state: StepState;
  note?: string;
}

export function DangerSection({ game, onChanged }: PanelProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useDetailsError();
  const flow = useChangeFlow(game.display_title);

  const upscalerPresent = game.upscaling.kind === "opti_scaler" || game.upscaling.kind === "helix_sr" || game.upscaling.kind === "anr_fg";
  const makoPresent = game.frame_generation.kind !== "off";
  const [asking, setAsking] = useState(false);
  const [wantUpscaler, setWantUpscaler] = useState(true);
  const [wantMako, setWantMako] = useState(true);
  const [removeProfile, setRemoveProfile] = useState(false);
  const [steps, setSteps] = useState<StepView[] | null>(null);
  const [running, setRunning] = useState(false);
  const [percent, setPercent] = useState<number | undefined>(undefined);
  const [failure, setFailure] = useState<string | null>(null);
  const [stopped, setStopped] = useState(false);

  const upscalerBlocked = game.running;
  const doUpscaler = upscalerPresent && wantUpscaler && !upscalerBlocked;
  const doMako = makoPresent && wantMako;
  const nothing = !upscalerPresent && !makoPresent;

  async function run() {
    setAsking(false);
    const plan: StepId[] = [...(doUpscaler ? (["upscaler"] as const) : []), ...(doMako ? (["mako"] as const) : [])];
    if (plan.length === 0) return;
    const view: StepView[] = plan.map((id) => ({ id, state: "todo" }));
    const update = (id: StepId, state: StepState, note?: string) => {
      const entry = view.find((step) => step.id === id);
      if (entry) {
        entry.state = state;
        entry.note = note;
      }
      setSteps(view.map((step) => ({ ...step })));
    };
    setSteps(view.map((step) => ({ ...step })));
    setRunning(true);
    setFailure(null);
    setStopped(false);
    let anyChange = false;
    try {
      for (const id of plan) {
        update(id, "running");
        setPercent(undefined);
        try {
          if (id === "upscaler") {
            const outcome = await flow.confirmed((confirmations) =>
              client.task("scaler.uninstall", { id: game.id, remove_settings: true, confirmations }, (progress) => {
                setPercent(progress.total > 0 ? Math.round((progress.done / progress.total) * 100) : undefined);
              }),
            );
            if (outcome.status === "stopped") {
              update(id, "skipped", msg("details.danger.cancelled"));
              setStopped(true);
              break;
            }
            anyChange = true;
            update(
              id,
              "done",
              msg("details.danger.upscalerDone", { restored: outcome.value.restored.length, left: outcome.value.left_in_place.length }),
            );
          } else {
            const outcome = await flow.guard(() => client.call("mako.disable", { id: game.id, remove_profile: removeProfile }));
            if (outcome.status === "stopped") {
              update(id, "skipped", msg("details.danger.cancelled"));
              setStopped(true);
              break;
            }
            anyChange = true;
            update(
              id,
              "done",
              outcome.value.profile_removed
                ? msg("details.danger.makoDoneProfile", { profile: outcome.value.profile_removed })
                : msg("details.danger.makoDone"),
            );
          }
        } catch (error) {
          const text = errorText(error);
          update(id, "failed", text);
          setFailure(text);
          break;
        }
      }
    } finally {
      setRunning(false);
      if (anyChange) onChanged();
    }
  }

  const finished = steps !== null && !running;
  const notDone = steps?.filter((step) => step.state === "todo" || step.state === "skipped" || step.state === "failed") ?? [];
  const done = steps?.filter((step) => step.state === "done") ?? [];
  const name = (id: StepId) => msg(id === "upscaler" ? "details.danger.stepUpscaler" : "details.danger.stepMako");

  return (
    <Panel title={msg("details.section.danger")} icon="warn" className="fgsa-det-danger" data-testid="details-danger">
      <Help>{msg("details.danger.help")}</Help>
      <div className="fgsa-det-actions">
        <Button
          variant="remove"
          icon="trash"
          size="sm"
          loading={running}
          disabled={nothing}
          disabledReason={nothing ? msg("details.danger.nothing") : undefined}
          onClick={() => {
            setWantUpscaler(true);
            setWantMako(true);
            setRemoveProfile(false);
            setAsking(true);
          }}
        >
          {msg("details.danger.button")}
        </Button>
      </div>
      {steps ? (
        <div className="fgsa-det-report" data-testid="details-danger-steps">
          <ol className="fgsa-det-steps" aria-label={msg("details.danger.stepsLabel")}>
            {steps.map((step) => (
              <li key={step.id} className={`fgsa-det-step fgsa-det-step--${step.state}`}>
                <span className="fgsa-det-step__mark" aria-hidden="true">
                  {step.state === "running" ? <Spinner size="sm" decorative /> : <Icon name={markOf(step.state)} size="sm" />}
                </span>
                <span>
                  {name(step.id)}
                  <span className="fgsa-sr-only">{`: ${msg(`details.danger.state.${step.state}`)}`}</span>
                  {step.note ? <span className="fgsa-det-step__note">{step.note}</span> : null}
                  {step.state === "running" && step.id === "upscaler" ? (
                    <ProgressBar value={percent} label={name(step.id)} />
                  ) : null}
                </span>
              </li>
            ))}
          </ol>
          {finished && failure === null && !stopped ? <Note tone="ok">{msg("details.danger.allDone")}</Note> : null}
          {finished && (failure !== null || stopped) ? (
            <Note tone="error" testId="details-danger-failed">
              {failure !== null ? msg("details.danger.failed") : msg("details.danger.stopped")}{" "}
              {done.length > 0 ? msg("details.danger.wasDone", { steps: done.map((step) => name(step.id)).join(msg("common.listSeparator")) }) : msg("details.danger.nothingDone")}{" "}
              {notDone.length > 0 ? msg("details.danger.notDone", { steps: notDone.map((step) => name(step.id)).join(msg("common.listSeparator")) }) : ""}
            </Note>
          ) : null}
        </div>
      ) : null}
      <ConfirmDialog
        open={asking}
        tone="danger"
        title={msg("dialog.remove.title", { name: game.display_title })}
        onClose={() => setAsking(false)}
        actions={[
          { label: msg("action.cancel"), default: true, onClick: () => setAsking(false) },
          {
            label: msg("dialog.remove.confirm"),
            variant: "danger",
            disabled: !doUpscaler && !doMako,
            onClick: () => void run(),
          },
        ]}
      >
        <p>{msg("details.danger.confirmBody")}</p>
        <div className="fgsa-det-checks">
          {upscalerPresent ? (
            <Checkbox
              label={msg("details.danger.checkUpscaler")}
              description={upscalerBlocked ? msg("details.danger.upscalerRunning") : msg("details.danger.checkUpscalerHelp")}
              checked={wantUpscaler && !upscalerBlocked}
              disabled={upscalerBlocked}
              onChange={setWantUpscaler}
            />
          ) : null}
          {makoPresent ? (
            <>
              <Checkbox
                label={msg("details.danger.checkMako")}
                description={msg("details.danger.checkMakoHelp")}
                checked={wantMako}
                onChange={setWantMako}
              />
              <Checkbox
                label={msg("details.danger.checkProfile")}
                description={msg("details.danger.checkProfileHelp")}
                checked={removeProfile && wantMako}
                disabled={!wantMako}
                onChange={setRemoveProfile}
              />
            </>
          ) : null}
        </div>
        <p>{msg("details.danger.undoNote")}</p>
      </ConfirmDialog>
      {flow.dialog}
    </Panel>
  );
}

function markOf(state: StepState): IconName {
  switch (state) {
    case "done":
      return "check";
    case "failed":
      return "warn";
    case "skipped":
      return "ban";
    default:
      return "circle";
  }
}
