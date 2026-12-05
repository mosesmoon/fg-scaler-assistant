// A game's MAKO settings with changes applied at once (on Decky there is no "Apply" step, UIUX 7.4): a
// change is shown immediately, written with `mako.apply_settings` one write at a time, and the real
// values are read back afterwards.

import { useCallback, useEffect, useRef, useState } from "react";
import { getClient } from "../backend/client";
import { showError } from "../flows/confirmations";
import type { GameId, MakoSettingValue, MakoSettingsView, MakoValues, PowerSet } from "../types";
import { useRpc } from "./useRpc";

/** A slider sends many changes while it is dragged: only the last one is written. */
export const WRITE_DELAY_MS = 350;

export interface MakoSettingsState {
  view: MakoSettingsView | undefined;
  /** The values on screen: the backend's, with the changes that are being written on top. */
  values: MakoValues;
  error: unknown;
  loading: boolean;
  /** A write is queued or running. */
  writing: boolean;
  /** Some written setting only takes effect at the next game start. */
  needsRestart: boolean;
  /** Changes one setting and applies it. */
  change: (key: string, value: MakoSettingValue) => void;
  /**
   * Puts the game's profile back to the defaults: changes that are waiting are dropped, the ones being
   * written finish first, then the profile is reset and read again. `true` when it was reset (a failure
   * is shown in a dialog).
   */
  reset: () => Promise<boolean>;
  refetch: () => Promise<void>;
}

export function useMakoSettings(gameId: GameId | null, powerSet: PowerSet | null): MakoSettingsState {
  const params = gameId === null ? null : powerSet ? { id: gameId, power_set: powerSet } : { id: gameId };
  const read = useRpc("mako.settings", params, {
    refetchOn: ["game_changed"],
    match: (event) => event.type === "game_changed" && event.id === gameId,
  });
  const [pending, setPending] = useState<MakoValues>({});
  const [writing, setWriting] = useState(false);
  const [needsRestart, setNeedsRestart] = useState(false);
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const queue = useRef<Promise<void>>(Promise.resolve());
  const live = useRef(true);
  const viewRef = useRef(read.data);
  viewRef.current = read.data;
  const refetchRef = useRef(read.refetch);
  refetchRef.current = read.refetch;
  const outstanding = useRef(0);

  useEffect(() => {
    live.current = true;
    const pendingTimers = timers.current;
    return () => {
      live.current = false;
      for (const timer of pendingTimers.values()) clearTimeout(timer);
      pendingTimers.clear();
    };
  }, []);

  // A game or set change forgets what was waiting for the old one.
  useEffect(() => {
    setPending({});
    setNeedsRestart(false);
  }, [gameId, powerSet]);

  const write = useCallback(
    (key: string, value: MakoSettingValue) => {
      outstanding.current += 1;
      setWriting(true);
      queue.current = queue.current.then(async () => {
        const view = viewRef.current;
        let failure: unknown;
        try {
          if (!view) return;
          const applied = await getClient().call("mako.apply_settings", { id: view.game, power_set: view.power_set, values: { [key]: value } });
          if (live.current && applied.needs_restart) setNeedsRestart(true);
        } catch (error) {
          failure = error;
        } finally {
          await refetchRef.current();
          outstanding.current -= 1;
          if (live.current) {
            setPending((previous) => {
              const { [key]: _done, ...rest } = previous;
              return rest;
            });
            if (outstanding.current === 0) setWriting(false);
          }
          // The real value is back on screen; the dialog does not hold up the next write.
          if (failure !== undefined) void showError(failure);
        }
      });
    },
    [],
  );

  const change = useCallback(
    (key: string, value: MakoSettingValue) => {
      setPending((previous) => ({ ...previous, [key]: value }));
      const old = timers.current.get(key);
      if (old) clearTimeout(old);
      timers.current.set(
        key,
        setTimeout(() => {
          timers.current.delete(key);
          write(key, value);
        }, typeof value === "number" ? WRITE_DELAY_MS : 0),
      );
    },
    [write],
  );

  const reset = useCallback(async (): Promise<boolean> => {
    for (const timer of timers.current.values()) clearTimeout(timer);
    timers.current.clear();
    setPending({});
    outstanding.current += 1;
    setWriting(true);
    let reset = false;
    let failure: unknown;
    try {
      await queue.current;
      const view = viewRef.current;
      if (view) {
        const result = await getClient().call("mako.reset_settings", { id: view.game });
        reset = true;
        if (live.current && result.needs_restart) setNeedsRestart(true);
      }
    } catch (error) {
      failure = error;
    } finally {
      await refetchRef.current();
      outstanding.current -= 1;
      if (live.current && outstanding.current === 0) setWriting(false);
    }
    if (failure !== undefined) void showError(failure);
    return reset;
  }, []);

  return {
    view: read.data,
    values: { ...(read.data?.values ?? {}), ...pending },
    error: read.error,
    loading: read.loading,
    writing,
    needsRestart,
    change,
    reset,
    refetch: read.refetch,
  };
}
