// One running change of the game's upscaler (apply, remove, repair, update): the confirmation
// loop, the progress and the failure, in one place. The panel renders `pending` as a dialog and
// `op` in the plan bar.

import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@fgsa/ui";
import { useConfirmations, type Confirmation } from "../hooks";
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
export type RunOutcome<T> =
  | { status: "done"; value: T }
  | { status: "declined"; declined: Confirmation }
  | { status: "failed"; error: unknown };

/** What `useOperation` returns. */
export interface UseOperation {
  op: OpState | null;
  /** The question waiting for an answer (render a dialog for it). */
  pending: Confirmation | null;
  /** Answers the pending question. */
  answer: (accepted: boolean) => void;
  /** Runs one change through the confirmation loop; `attempt` must send the confirmations it is given. */
  run: <T>(
    kind: OpKind,
    attempt: (confirmations: Confirmation[], onProgress: (event: api.ProgressEvent) => void) => Promise<T>,
  ) => Promise<RunOutcome<T>>;
  /** Forgets a failure (or anything else shown). */
  clear: () => void;
}

/** Most times one run is tried again after the user closed Steam or a launcher. */
const MAX_RETRIES = 3;

/**
 * Runs the changes of one game. A `needs_confirmation` answer becomes `pending`; an error that
 * says Steam or a launcher has to close (thrown instead of asked) becomes the same kind of
 * question, and the run is tried again once it is answered.
 */
export function useOperation(): UseOperation {
  const flow = useConfirmations();
  const errorText = useUpscaleError();
  const [op, setOp] = useState<OpState | null>(null);
  const [extra, setExtra] = useState<Confirmation | null>(null);
  const extraResolver = useRef<((accepted: boolean) => void) | null>(null);
  const textRef = useRef(errorText);
  textRef.current = errorText;

  useEffect(
    () => () => {
      extraResolver.current?.(false);
      extraResolver.current = null;
    },
    [],
  );

  const askExtra = useCallback(
    (question: Confirmation) =>
      new Promise<boolean>((resolve) => {
        extraResolver.current = resolve;
        setExtra(question);
      }),
    [],
  );

  const answer = useCallback(
    (accepted: boolean) => {
      if (extraResolver.current) {
        const resolve = extraResolver.current;
        extraResolver.current = null;
        setExtra(null);
        resolve(accepted);
        return;
      }
      flow.answer(accepted);
    },
    [flow],
  );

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
      let initial: Confirmation[] = [];
      // The answers the last attempt was sent with: kept when a thrown error ends the run, so the
      // retry after "close Steam" does not ask the earlier questions again.
      let sent: Confirmation[] = [];
      const same = (a: Confirmation, b: Confirmation) => JSON.stringify(a) === JSON.stringify(b);
      const withAnswer = (answer: Confirmation) => [...sent.filter((given) => !same(given, answer)), answer];
      try {
        for (let round = 0; round <= MAX_RETRIES; round += 1) {
          try {
            const outcome = await flow.run(
              (confirmations) => {
                sent = confirmations;
                return attempt(confirmations, onProgress);
              },
              { initial },
            );
            setOp(null);
            if (outcome.status === "declined") return { status: "declined", declined: outcome.declined };
            return { status: "done", value: outcome.value };
          } catch (failure) {
            if (round === MAX_RETRIES) throw failure;
            if (api.isErrorCode(failure, "steam_must_close")) {
              if (!(await askExtra({ kind: "close_steam" }))) {
                setOp(null);
                return { status: "declined", declined: { kind: "close_steam" } };
              }
              initial = withAnswer({ kind: "close_steam" });
              continue;
            }
            if (api.isErrorCode(failure, "launcher_must_close")) {
              const question: Confirmation = { kind: "close_launcher", launcher: failure.params.launcher };
              if (!(await askExtra(question))) {
                setOp(null);
                return { status: "declined", declined: question };
              }
              initial = sent;
              continue;
            }
            throw failure;
          }
        }
        throw new Error("unreachable");
      } catch (failure) {
        setOp({ kind, status: "error", percent: null, stage: null, item: null, textKey: null, error: textRef.current(failure) });
        return { status: "failed", error: failure };
      }
    },
    [flow, askExtra],
  );

  const clear = useCallback(() => setOp(null), []);

  return { op, pending: flow.pending ?? extra, answer, run, clear };
}
