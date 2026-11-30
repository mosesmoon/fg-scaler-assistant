import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@fgsa/ui";
import { useClient } from "../client";

/** The methods that are plain calls (a task method is started with `useTask`). */
export type CallMethodName = Exclude<api.MethodName, api.TaskMethodName>;

/** What makes `useRpc` fetch again: an event type, or a test of an event. */
export type RefetchTrigger = api.Event["type"] | ((event: api.Event) => boolean);

export interface UseRpcOptions {
  /** Set to `false` to hold the call back (default `true`). */
  enabled?: boolean;
  /** Fetch again when one of these events arrives, e.g. `["games_rescanned", "game_changed"]`. */
  refetchOn?: ReadonlyArray<RefetchTrigger>;
}

/** The state of a `useRpc` call. */
export interface RpcState<M extends CallMethodName> {
  /** The latest result; kept while a refetch runs. */
  data: api.ResultOf<M> | undefined;
  /** The error of the latest attempt; `null` after a success. */
  error: api.RpcCallError | null;
  /** No result yet and a call is running. */
  loading: boolean;
  /** A call is running (the first one or a refetch). */
  fetching: boolean;
  /** Fetches again; resolves when it is done (it never rejects: look at `error`). */
  refetch: () => Promise<void>;
}

function toCallError(failure: unknown, method: string): api.RpcCallError {
  return failure instanceof api.RpcCallError ? failure : new api.RpcCallError(api.toRpcError(failure), method);
}

/**
 * Calls a method when the component mounts and whenever `params` change, keeps `data`, a typed
 * `error` and the loading flags, and fetches again on `refetch()` or on the events in
 * `options.refetchOn`. A slow answer to an old call never overwrites a newer one.
 *
 *     const { data, error, loading, refetch } = useRpc("games.list", { filter }, { refetchOn: ["games_rescanned"] });
 */
export function useRpc<M extends CallMethodName>(
  method: M,
  params?: api.ParamsOf<M>,
  options: UseRpcOptions = {},
): RpcState<M> {
  const client = useClient();
  const { enabled = true, refetchOn } = options;
  const [state, setState] = useState<{ data: api.ResultOf<M> | undefined; error: api.RpcCallError | null; fetching: boolean }>({
    data: undefined,
    error: null,
    fetching: enabled,
  });
  const latest = useRef(0);
  const mounted = useRef(true);
  const paramsKey = JSON.stringify(params ?? null);
  const paramsRef = useRef(params);
  paramsRef.current = params;

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const run = useCallback(async () => {
    const attempt = ++latest.current;
    setState((current) => ({ ...current, fetching: true }));
    try {
      const args = (paramsRef.current === undefined ? [] : [paramsRef.current]) as api.CallArgs<M>;
      const data = await client.call(method, ...args);
      if (mounted.current && attempt === latest.current) setState({ data, error: null, fetching: false });
    } catch (failure) {
      if (mounted.current && attempt === latest.current) {
        setState((current) => ({ ...current, error: toCallError(failure, method), fetching: false }));
      }
    }
  }, [client, method]);

  useEffect(() => {
    if (enabled) void run();
    // The key stands for the params; `run` reads the current ones.
  }, [run, enabled, paramsKey]);

  const triggersRef = useRef(refetchOn);
  triggersRef.current = refetchOn;
  const watching = Boolean(refetchOn && refetchOn.length > 0);
  useEffect(() => {
    if (!enabled || !watching) return undefined;
    return client.subscribe((event) => {
      const hit = (triggersRef.current ?? []).some((trigger) =>
        typeof trigger === "function" ? trigger(event) : trigger === event.type,
      );
      if (hit) void run();
    });
  }, [client, run, enabled, watching]);

  return {
    data: state.data,
    error: state.error,
    loading: state.data === undefined && state.fetching,
    fetching: state.fetching,
    refetch: run,
  };
}
