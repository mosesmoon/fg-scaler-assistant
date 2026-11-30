// Reading from the backend in a component: a call that runs when the component mounts or its
// parameters change, runs again when one of the named backend events arrives (or on a timer), and
// keeps the last answer on screen while it does.

import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@fgsa/ui";
import { getClient } from "../backend/client";

export interface RpcOptions {
  /** Events that make the call run again. */
  refetchOn?: ReadonlyArray<api.Event["type"]>;
  /** Further condition on such an event (`game_changed` of another game is no reason to refetch). */
  match?: (event: api.Event) => boolean;
  /** Run again every this many milliseconds. */
  pollMs?: number;
}

export interface RpcState<T> {
  data: T | undefined;
  error: unknown;
  loading: boolean;
  refetch: () => Promise<void>;
}

/**
 * `useRpc("games.list", {})`. Pass `null` as the parameters to leave the call out (for example
 * until a game is known).
 */
export function useRpc<M extends api.MethodName>(
  method: M,
  params: api.ParamsOf<M> | null,
  options: RpcOptions = {},
): RpcState<api.ResultOf<M>> {
  const [state, setState] = useState<{ data: api.ResultOf<M> | undefined; error: unknown; loading: boolean }>({
    data: undefined,
    error: undefined,
    loading: params !== null,
  });
  const key = params === null ? null : JSON.stringify(params);
  const latest = useRef(0);
  const live = useRef(true);
  const matchRef = useRef(options.match);
  matchRef.current = options.match;

  const run = useCallback(async () => {
    if (key === null) return;
    const ticket = ++latest.current;
    try {
      const data = await getClient().call(method, ...([JSON.parse(key)] as never));
      if (live.current && ticket === latest.current) setState({ data, error: undefined, loading: false });
    } catch (error) {
      if (live.current && ticket === latest.current) setState((previous) => ({ data: previous.data, error, loading: false }));
    }
  }, [method, key]);

  useEffect(() => {
    live.current = true;
    if (key === null) {
      setState({ data: undefined, error: undefined, loading: false });
      return () => {
        live.current = false;
      };
    }
    setState((previous) => ({ ...previous, loading: true }));
    void run();
    return () => {
      live.current = false;
    };
  }, [key, run]);

  const eventKey = options.refetchOn?.join(",") ?? "";
  useEffect(() => {
    if (key === null || eventKey === "") return undefined;
    const types = eventKey.split(",");
    return getClient().subscribe((event) => {
      if (!types.includes(event.type)) return;
      if (matchRef.current && !matchRef.current(event)) return;
      void run();
    });
  }, [key, eventKey, run]);

  const pollMs = options.pollMs;
  useEffect(() => {
    if (key === null || !pollMs) return undefined;
    const timer = setInterval(() => void run(), pollMs);
    return () => clearInterval(timer);
  }, [key, pollMs, run]);

  return { ...state, refetch: run };
}

/** Events that mean the list of games or one game changed. */
export const GAME_EVENTS: ReadonlyArray<api.Event["type"]> = ["games_rescanned", "game_changed", "task_finished"];
