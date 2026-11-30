import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@fgsa/ui";
import { useClient } from "../client";

/** Where a task is. */
export type TaskStatus = "idle" | "running" | "success" | "error";

/** The state of a `useTask`. */
export interface TaskState<M extends api.TaskMethodName> {
  status: TaskStatus;
  /** The id this run was started under (the progress events carry it); `null` before the first start. */
  taskId: string | null;
  /** The latest `progress` event of the run. */
  progress: api.ProgressEvent | null;
  /** 0 to 100 when the task reports a total, else `undefined` (show an indeterminate bar). */
  percent: number | undefined;
  /** The result of the last successful run. */
  result: api.ResultOf<M> | undefined;
  /** The error of the last run; `null` while running and after a success. */
  error: api.RpcCallError | null;
}

/** What `useTask` returns. */
export interface UseTask<M extends api.TaskMethodName> extends TaskState<M> {
  /**
   * Starts the task under a fresh `task_id` and resolves with its result, or rejects with the
   * `RpcCallError` (the state carries it too, so callers that only render may ignore the promise).
   */
  start: (params: api.TaskParamsOf<M>) => Promise<api.ResultOf<M>>;
  /** Back to `idle` (after the user has seen the result or error). */
  reset: () => void;
}

function percentOf(progress: api.ProgressEvent | null): number | undefined {
  if (!progress || progress.total <= 0) return undefined;
  return Math.min(100, Math.max(0, Math.round((progress.done / progress.total) * 100)));
}

/**
 * Runs one task method (`games.scan`, `scaler.apply`, `components.download`, ...): generates the
 * `task_id`, follows the `progress` events of exactly that task and exposes the state.
 * Progress arrives as events while the call is open; its final result comes back from the same
 * call.
 *
 *     const scan = useTask("games.scan");
 *     await scan.start({});          // scan.progress / scan.percent update meanwhile
 */
export function useTask<M extends api.TaskMethodName>(method: M): UseTask<M> {
  const client = useClient();
  const [state, setState] = useState<TaskState<M>>({
    status: "idle",
    taskId: null,
    progress: null,
    percent: undefined,
    result: undefined,
    error: null,
  });
  const current = useRef<string | null>(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const start = useCallback(
    async (params: api.TaskParamsOf<M>): Promise<api.ResultOf<M>> => {
      const taskId = api.newTaskId(method);
      current.current = taskId;
      const live = () => mounted.current && current.current === taskId;
      setState({ status: "running", taskId, progress: null, percent: undefined, result: undefined, error: null });
      const stop = client.on("progress", (event) => {
        if (event.task_id === taskId && live()) {
          setState((previous) => ({ ...previous, progress: event, percent: percentOf(event) }));
        }
      });
      try {
        const call = client.call as (name: api.MethodName, params: unknown) => Promise<unknown>;
        const result = (await call(method, { ...params, task_id: taskId })) as api.ResultOf<M>;
        if (live()) setState((previous) => ({ ...previous, status: "success", result, error: null }));
        return result;
      } catch (failure) {
        const error = failure instanceof api.RpcCallError ? failure : new api.RpcCallError(api.toRpcError(failure), method);
        if (live()) setState((previous) => ({ ...previous, status: "error", error }));
        throw error;
      } finally {
        stop();
      }
    },
    [client, method],
  );

  const reset = useCallback(() => {
    current.current = null;
    setState({ status: "idle", taskId: null, progress: null, percent: undefined, result: undefined, error: null });
  }, []);

  return { ...state, start, reset };
}
