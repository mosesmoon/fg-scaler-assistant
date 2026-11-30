import { useCallback, useEffect, useRef, useState } from "react";
import type { api } from "@fgsa/ui";

/** The state of one button's call. */
export interface ActionState<T> {
  busy: boolean;
  error: api.RpcCallError | null;
  result: T | undefined;
  /** Runs the call; resolves with its result, or `undefined` after a failure (the state carries the error). */
  run: (call: () => Promise<T>) => Promise<T | undefined>;
  /** Forgets the result and the error. */
  clear: () => void;
}

/** Runs one call at a time and keeps its busy flag, result and typed error for the screen. */
export function useAction<T>(): ActionState<T> {
  const [state, setState] = useState<{ busy: boolean; error: api.RpcCallError | null; result: T | undefined }>({
    busy: false,
    error: null,
    result: undefined,
  });
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const run = useCallback(async (call: () => Promise<T>) => {
    setState({ busy: true, error: null, result: undefined });
    try {
      const result = await call();
      if (mounted.current) setState({ busy: false, error: null, result });
      return result;
    } catch (failure) {
      const error = failure as api.RpcCallError;
      if (mounted.current) setState({ busy: false, error, result: undefined });
      return undefined;
    }
  }, []);
  const clear = useCallback(() => setState({ busy: false, error: null, result: undefined }), []);
  return { ...state, run, clear };
}
