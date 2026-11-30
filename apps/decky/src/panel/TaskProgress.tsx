// The progress of a long task, drawn from the module-level task store (so it is the same after the
// panel was closed and opened again).

import { PanelSectionRow } from "@decky/ui";
import { ProgressBar, StatusChip } from "@fgsa/ui";
import { useErrorMessage, useMsg, type Msg } from "../i18n";
import { percentOf, useTask, type TaskKind, type TaskState } from "../store/tasks";
import { Note, barStyle } from "./common";

/** The words for a progress event: its `text_key`, with the component or HelixSR's own line as `item`. */
export function progressText(msg: Msg, task: TaskState): string {
  const progress = task.progress;
  if (!progress) return msg("progress.generic");
  const item = progress.item ?? "";
  // HelixSR's build reports its own status line (English text): shown as it is.
  if (progress.textKey.startsWith("progress.helixsr.") && item) return item;
  if (progress.textKey === "progress.download") {
    const name = msg.has(`decky.component.${item}`) ? msg(`decky.component.${item}`) : item;
    return msg("progress.download", { item: name });
  }
  return msg.has(progress.textKey) ? msg(progress.textKey, { item }) : msg("progress.generic");
}

/** A running task as a line of text and a bar (an indeterminate bar when the total is not known). */
export function TaskProgressRow({ kind }: { kind: TaskKind }) {
  const msg = useMsg();
  const task = useTask(kind);
  if (!task || task.status !== "running") return null;
  return (
    <PanelSectionRow>
      <div style={barStyle} role="status" data-testid={`task-${kind}`}>
        <div style={{ fontSize: "12px", lineHeight: "16px", overflowWrap: "anywhere" }}>{progressText(msg, task)}</div>
        <ProgressBar value={percentOf(task.progress)} label={progressText(msg, task)} />
      </div>
    </PanelSectionRow>
  );
}

/** The end of a task the panel was closed for: "built" or the error, until dismissed. */
export function TaskResultRow({ kind, doneText }: { kind: TaskKind; doneText: string }) {
  const task = useTask(kind);
  const message = useErrorMessage();
  const msg = useMsg();
  if (!task || task.status === "running") return null;
  const failed = task.status === "failed";
  return (
    <Note tone={failed ? "danger" : "ok"}>
        <StatusChip tone={failed ? "danger" : "ok"} icon={failed ? "warn" : "check"}>
          {failed ? msg("decky.task.failed") : doneText}
        </StatusChip>
        {failed ? ` ${task.error ? message(task.error) : ""}` : ""}
    </Note>
  );
}
