// The typed steps of `scaler.plan` as sentences for the plan bar (UIUX 3.3 step 3: what is removed,
// what is downloaded and how much, what is placed, the OptiScaler file name and why, and whether
// the launch options change).

import type { api } from "@fgsa/ui";
import type { MessageFunction } from "../messages";
import { formatSize } from "./format";
import { backendName } from "./names";
import type { OptiNameReason, PlanStep } from "./types";

const NAME_REASONS: Record<OptiNameReason, string> = {
  user: "upscale.plan.nameReason.user",
  installed: "upscale.plan.nameReason.installed",
  listed: "upscale.plan.nameReason.listed",
  vulkan: "upscale.plan.nameReason.vulkan",
  taken: "upscale.plan.nameReason.taken",
  default: "upscale.plan.nameReason.default",
};

/** One step as a sentence. */
export function stepText(msg: MessageFunction, step: PlanStep): string {
  switch (step.kind) {
    case "close_steam":
      return msg("upscale.plan.closeSteam");
    case "close_launcher":
      return msg("upscale.plan.closeLauncher", { launcher: msg(`launcher.${step.launcher}`) });
    case "download":
      return msg("upscale.plan.download", {
        count: step.components.length,
        size: formatSize(step.total_bytes),
        list: step.components
          .map((component) => `${component.key} ${component.version}${step.components.length > 1 ? ` (${formatSize(component.size)})` : ""}`)
          .join(", "),
      });
    case "build_helix_sr":
      return msg("upscale.plan.buildHelix");
    case "remove_backend":
      return msg("upscale.plan.remove", { name: backendName(msg, step.backend) });
    case "place_files":
      return msg("upscale.plan.place", { name: backendName(msg, step.backend) });
    case "opti_scaler_name":
      return msg("upscale.plan.optiName", { name: step.name.name, reason: msg(NAME_REASONS[step.name.reason]) });
    case "add_launch_override":
      return msg("upscale.plan.addOverride", { dll: step.dll });
    case "remove_launch_override":
      return msg("upscale.plan.removeOverride", { dll: step.dll });
  }
}

/** True when a step changes the launch options. */
function changesLaunch(step: PlanStep): boolean {
  return step.kind === "add_launch_override" || step.kind === "remove_launch_override";
}

/** The sentences of a plan, in order, ending with whether the launch options change. */
export function planLines(msg: MessageFunction, plan: api.ChoicePlan): string[] {
  const lines = plan.steps.map((step) => stepText(msg, step));
  if (!plan.steps.some(changesLaunch)) lines.push(msg("upscale.plan.noLaunchChange"));
  return lines;
}

/** The launch-option sentences only (the close-Steam dialog lists them). */
export function launchLinesOf(msg: MessageFunction, plan: api.ChoicePlan | null): string[] {
  return plan ? plan.steps.filter(changesLaunch).map((step) => stepText(msg, step)) : [];
}

/** The steps as a list for the plan bar. */
export function PlanSummary({ lines }: { lines: ReadonlyArray<string> }) {
  return (
    <ul className="upscale-plan-list">
      {lines.map((line, index) => (
        <li key={`${index}-${line}`}>{line}</li>
      ))}
    </ul>
  );
}
