import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@fgsa/ui";

/** A question the user answers before a change is made (the backend's `Confirmation`). */
export type Confirmation = api.Confirmation;

/** Asks the user one question; resolves `true` to go on, `false` to stop. */
export type AskConfirmation = (next: Confirmation, given: ReadonlyArray<Confirmation>) => Promise<boolean> | boolean;

/** How a confirmation loop ended. */
export type ConfirmedOutcome<T> =
  | { status: "done"; value: T; confirmations: Confirmation[] }
  | { status: "declined"; declined: Confirmation; confirmations: Confirmation[] };

export interface ConfirmationOptions {
  /** Answers already known (from an earlier run). */
  initial?: ReadonlyArray<Confirmation>;
  /** Most questions in one run before giving up (default 12; the backend asks fewer than 8). */
  maxRounds?: number;
}

const same = (a: Confirmation, b: Confirmation) => JSON.stringify(a) === JSON.stringify(b);

/**
 * The loop behind the upscaler's confirmations (`docs/design/UIUX.md` 3.3): call, and when the
 * backend answers `needs_confirmation` with the next question, ask it, add the confirmed question
 * to the list and call again, until the call succeeds, the user says no, or another error comes
 * (which is thrown). `attempt` receives the confirmations given so far and must send them with
 * the call (`confirmations` of `scaler.apply`, `scaler.update`, ...).
 *
 *     const outcome = await runWithConfirmations(
 *       (confirmations) => client.task("scaler.apply", { id, backend, confirmations }),
 *       (next) => showDialog(next),
 *     );
 */
export async function runWithConfirmations<T>(
  attempt: (confirmations: Confirmation[]) => Promise<T>,
  ask: AskConfirmation,
  options: ConfirmationOptions = {},
): Promise<ConfirmedOutcome<T>> {
  const confirmations: Confirmation[] = [...(options.initial ?? [])];
  const rounds = options.maxRounds ?? 12;
  for (let round = 0; round <= rounds; round += 1) {
    try {
      const value = await attempt([...confirmations]);
      return { status: "done", value, confirmations };
    } catch (failure) {
      if (!api.isErrorCode(failure, "needs_confirmation")) throw failure;
      const next = failure.params.next;
      // A question asked again after it was answered would loop for ever.
      if (confirmations.some((given) => same(given, next)) || round === rounds) throw failure;
      if (!(await ask(next, [...confirmations]))) return { status: "declined", declined: next, confirmations };
      confirmations.push(next);
    }
  }
  // Unreachable: the last round either returns or throws.
  throw new Error("confirmation loop ended without an outcome");
}

/** What `useConfirmations` returns. */
export interface UseConfirmations {
  /** The question waiting for an answer (render your dialog for it); `null` when none. */
  pending: Confirmation | null;
  /** The answers collected by the run in progress. */
  given: ReadonlyArray<Confirmation>;
  /** Answers the pending question: `true` goes on, `false` stops the run. */
  answer: (accepted: boolean) => void;
  /** Runs `attempt` through the loop, asking each question through `pending` and `answer`. */
  run: <T>(
    attempt: (confirmations: Confirmation[]) => Promise<T>,
    options?: ConfirmationOptions,
  ) => Promise<ConfirmedOutcome<T>>;
}

/**
 * [`runWithConfirmations`] for a component: it has no UI of its own, it only holds the question
 * that is waiting. Render a dialog while `pending` is set and call `answer(true | false)` from its
 * buttons. A run that is still waiting when the component unmounts counts as declined.
 */
export function useConfirmations(): UseConfirmations {
  const [pending, setPending] = useState<Confirmation | null>(null);
  const [given, setGiven] = useState<ReadonlyArray<Confirmation>>([]);
  const resolver = useRef<((accepted: boolean) => void) | null>(null);
  const mounted = useRef(true);

  const answer = useCallback((accepted: boolean) => {
    const resolve = resolver.current;
    resolver.current = null;
    setPending(null);
    resolve?.(accepted);
  }, []);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      resolver.current?.(false);
      resolver.current = null;
    };
  }, []);

  const run = useCallback(
    <T,>(attempt: (confirmations: Confirmation[]) => Promise<T>, options?: ConfirmationOptions) => {
      setGiven([...(options?.initial ?? [])]);
      const ask: AskConfirmation = (next, collected) =>
        new Promise<boolean>((resolve) => {
          resolver.current = resolve;
          setGiven([...collected]);
          setPending(next);
        });
      return runWithConfirmations(attempt, ask, options).finally(() => {
        if (mounted.current) setPending(null);
      });
    },
    [],
  );

  return { pending, given, answer, run };
}
