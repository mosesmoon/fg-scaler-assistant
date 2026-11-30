import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@fgsa/ui";
import { useClient } from "../client";

/** An AMD Lite file whose hash the backend could not check against a published one. */
export interface UnverifiedFile {
  key: string;
  sha256: string;
  size: number;
}

/** Bytes of one component's download. */
export interface KeyProgress {
  done: number;
  total: number;
}

export interface DownloadsState {
  running: boolean;
  /** The keys of the run in progress or the last run. */
  keys: ReadonlyArray<string>;
  progress: Readonly<Record<string, KeyProgress>>;
  /** The error of the last run; `null` after a success or a decision. */
  error: api.RpcCallError | null;
  /** A downloaded file waits for the user's decision (accept or discard). */
  unverified: UnverifiedFile | null;
}

export interface UseDownloads extends DownloadsState {
  /** Downloads the keys (the caller has shown the consent); resolves with the report, or `null` when it failed or an unverified file waits. */
  start: (keys: ReadonlyArray<string>) => Promise<api.ResultOf<"components.download"> | null>;
  /** Forgets the error and the unverified file. */
  clear: () => void;
  /** Settles the unverified file: keep (true) or discard (false). Resolves `true` when the backend took the decision. */
  decide: (accept: boolean) => Promise<boolean>;
}

const IDLE: DownloadsState = { running: false, keys: [], progress: {}, error: null, unverified: null };

/**
 * `components.download` with per-key progress (the `progress` events carry the store key in `item`)
 * and the "unverified file" branch (`needs_confirmation` with `accept_unverified`), which is settled
 * with `components.decide_unverified`.
 */
export function useDownloads(onChanged?: () => void): UseDownloads {
  const client = useClient();
  const [state, setState] = useState<DownloadsState>(IDLE);
  const mounted = useRef(true);
  const changed = useRef(onChanged);
  changed.current = onChanged;
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const start = useCallback<UseDownloads["start"]>(
    async (keys) => {
      setState({ running: true, keys: [...keys], progress: {}, error: null, unverified: null });
      try {
        const report = await client.task("components.download", { keys: [...keys] }, (event) => {
          if (!mounted.current || !event.item) return;
          const item = event.item;
          setState((current) => ({ ...current, progress: { ...current.progress, [item]: { done: event.done, total: event.total } } }));
        });
        if (mounted.current) setState((current) => ({ ...current, running: false }));
        changed.current?.();
        return report;
      } catch (failure) {
        const error = failure instanceof api.RpcCallError ? failure : new api.RpcCallError(api.toRpcError(failure), "components.download");
        let unverified: UnverifiedFile | null = null;
        if (api.isErrorCode(error, "needs_confirmation") && error.params.next.kind === "accept_unverified") {
          const next = error.params.next;
          unverified = { key: next.key, sha256: next.sha256, size: next.size };
        }
        if (mounted.current) setState((current) => ({ ...current, running: false, error: unverified ? null : error, unverified }));
        changed.current?.();
        return null;
      }
    },
    [client],
  );

  const clear = useCallback(() => setState(IDLE), []);

  const decide = useCallback<UseDownloads["decide"]>(
    async (accept) => {
      const file = state.unverified;
      if (!file) return false;
      try {
        await client.call("components.decide_unverified", { key: file.key, sha256: file.sha256, accept });
        if (mounted.current) setState((current) => ({ ...current, unverified: null, error: null }));
        changed.current?.();
        return true;
      } catch (failure) {
        const error = failure instanceof api.RpcCallError ? failure : new api.RpcCallError(api.toRpcError(failure), "components.decide_unverified");
        if (mounted.current) setState((current) => ({ ...current, unverified: null, error }));
        changed.current?.();
        return false;
      }
    },
    [client, state.unverified],
  );

  return { ...state, start, clear, decide };
}

/** 0 to 100 of one key (`undefined` while no byte count is known). */
export function percentOf(progress: KeyProgress | undefined): number | undefined {
  if (!progress || progress.total <= 0) return undefined;
  return Math.min(100, Math.round((progress.done / progress.total) * 100));
}
