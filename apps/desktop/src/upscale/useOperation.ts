// One running change of the game's upscaler (apply, remove, repair, update): the confirmation
// loop, the "Steam / launcher must close" flow (the shared `useChangeFlow`), the progress and the
// failure, in one place. The panel renders `pending` with the shared `ConfirmationDialog`,
// `closeDialog` as it is, and `op` in the plan bar.

import { useCallback, useRef, useState, type ReactNode } from "react";
import { api } from "@fgsa/ui";
import { useChangeFlow } from "../changeFlow";
import type { Confirmation } from "../hooks";
import { useUpscaleError } from "./errors";

/** Which change is running. */
export type OpKind = "apply" | "uninstall" | "repair" | "update";

/** What the plan bar shows while a change runs or after it failed. */
export interface OpState {
  kind: OpKind;
  status: "running" | "error";
  /** 0 to 100, or `null` when the task does not say. */
  percent: number | null;
  /** The stage of the latest progress event (`start`, `download`, ...). */
  stage: string | null;
  /** What the stage is about (a component key). */
  item: string | null;
  /** The `text_key` of the latest progress event. */
  textKey: string | null;
  /** The failure, as text (`status` is `error`). */
  error: string | null;
}

/** How a run ended. */
export type RunOutcome<T> = { status: "done"; value: T } | { status: "declined" } | { status: "failed"; error: unknown };

/** What `useOperation` returns. */
export interface UseOperation {
  op: OpState | null;
  /** The question waiting for an answer (render a dialog for it). */
  pending: Confirmation | null;
  /** Answers the pending question. */
  answer: (accepted: boolean) => void;
  /** The dialog of a "Steam / launcher must close" refusal, when one is open. */
  closeDialog: ReactNode;
  /** Runs one change through the confirmation loop; `attempt` must send the confirmations it is given. */
  run: <T>(
    kind: OpKind,
    attempt: (confirmations: Confirmation[], onProgress: (event: api.ProgressEvent) => void) => Promise<T>,
  ) => Promise<RunOutcome<T>>;
  /** Forgets a failure (or anything else shown). */
  clear: () => void;
}

/**
 * Runs the changes of one game. A `needs_confirmation` answer becomes `pending`; a refusal because
 * Steam or a launcher has to close goes through the shared flow (close it, then the same attempt
 * runs again with the answers already given).
 */
export function useOperation(): UseOperation {
  const flow = useChangeFlow("");
  const confirmed = flow.confirmed;
  const errorText = useUpscaleError();
  const [op, setOp] = useState<OpState | null>(null);
  const textRef = useRef(errorText);
  textRef.current = errorText;

  const run = useCallback(
    async <T,>(
      kind: OpKind,
      attempt: (confirmations: Confirmation[], onProgress: (event: api.ProgressEvent) => void) => Promise<T>,
    ): Promise<RunOutcome<T>> => {
      setOp({ kind, status: "running", percent: null, stage: null, item: null, textKey: null, error: null });
      const onProgress = (event: api.ProgressEvent) => {
        setOp((current) =>
          current && current.status === "running"
            ? { ...current, percent: event.total > 0 ? Math.min(100, (event.done / event.total) * 100) : null, stage: event.stage, item: event.item ?? null, textKey: event.text_key }
            : current,
        );
      };
      try {
        const outcome = await confirmed((confirmations) => attempt(confirmations, onProgress));
        setOp(null);
        return outcome.status === "stopped" ? { status: "declined" } : { status: "done", value: outcome.value };
      } catch (failure) {
        setOp({ kind, status: "error", percent: null, stage: null, item: null, textKey: null, error: textRef.current(failure) });
        return { status: "failed", error: failure };
      }
    },
    [confirmed],
  );

  const clear = useCallback(() => setOp(null), []);

  return { op, pending: flow.pending, answer: flow.answer, closeDialog: flow.closeDialog, run, clear };
}
