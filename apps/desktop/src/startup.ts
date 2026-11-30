// The start-up sequence: settings, then the scan (a task with progress), then `mako.sync`.
//
// `games.scan` must always be followed by `mako.sync` (it refreshes the executables of the games
// MAKO manages after the game list changed), so the "rescan" button runs the same pair.

import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@fgsa/ui";
import { useClient, useStores } from "./client";

/** Where start-up is. */
export type StartupPhase = "settings" | "scan" | "sync" | "ready" | "fatal";

/** What the sequence reports while it runs. */
export interface StartupHooks {
  onPhase?: (phase: StartupPhase) => void;
  onProgress?: (event: api.ProgressEvent) => void;
}

/** The outcome of a scan and the sync after it. */
export interface ScanOutcome {
  summary: api.ScanSummaryDto | null;
  /** The scan failed (the list stays as it was). */
  scanError: api.RpcCallError | null;
  /** The sync failed (the scan itself worked). */
  syncError: api.RpcCallError | null;
}

function callError(failure: unknown, method: string): api.RpcCallError {
  return failure instanceof api.RpcCallError ? failure : new api.RpcCallError(api.toRpcError(failure), method);
}

/** `games.scan` as a task with progress, then `mako.sync`. Never rejects: failures are in the outcome. */
export async function scanAndSync(client: api.Client, hooks: StartupHooks = {}): Promise<ScanOutcome> {
  hooks.onPhase?.("scan");
  let summary: api.ScanSummaryDto;
  try {
    summary = await client.task("games.scan", {}, hooks.onProgress);
  } catch (failure) {
    return { summary: null, scanError: callError(failure, "games.scan"), syncError: null };
  }
  hooks.onPhase?.("sync");
  try {
    await client.call("mako.sync");
  } catch (failure) {
    return { summary, scanError: null, syncError: callError(failure, "mako.sync") };
  }
  return { summary, scanError: null, syncError: null };
}

/** The whole sequence. Resolves with the outcome; the settings failing is the only fatal part. */
export async function runStartup(
  client: api.Client,
  loadSettings: () => Promise<api.SettingsDto | null>,
  hooks: StartupHooks = {},
): Promise<ScanOutcome & { settings: api.SettingsDto | null }> {
  hooks.onPhase?.("settings");
  const settings = await loadSettings();
  if (!settings) {
    hooks.onPhase?.("fatal");
    return { settings: null, summary: null, scanError: null, syncError: null };
  }
  const outcome = await scanAndSync(client, hooks);
  hooks.onPhase?.("ready");
  return { settings, ...outcome };
}

/** What `useStartup` reports. */
export interface StartupState extends ScanOutcome {
  phase: StartupPhase;
  /** The latest progress event of the scan. */
  progress: api.ProgressEvent | null;
  /** 0 to 100 while the scan reports a total. */
  percent: number | undefined;
  /** A scan or a rescan is running. */
  scanning: boolean;
  /** Runs the scan and the sync again (the rescan button). */
  rescan: () => Promise<void>;
  /** Runs the whole sequence again (after a fatal failure). */
  retry: () => Promise<void>;
}

/**
 * Runs the start-up sequence once when it is enabled and exposes its state; `rescan()` repeats
 * the scan and the sync later. While a scan runs `scanning` is true (the rescan button spins).
 */
export function useStartup(enabled = true): StartupState {
  const client = useClient();
  const { settings: settingsStore } = useStores();
  const [phase, setPhase] = useState<StartupPhase>("settings");
  const [progress, setProgress] = useState<api.ProgressEvent | null>(null);
  const [outcome, setOutcome] = useState<ScanOutcome>({ summary: null, scanError: null, syncError: null });
  const [scanning, setScanning] = useState(false);
  const alive = useRef(true);
  const started = useRef(false);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const hooks = useCallback(
    (): StartupHooks => ({
      onPhase: (next) => {
        if (!alive.current) return;
        setPhase(next);
        setScanning(next === "scan" || next === "sync");
        if (next === "scan") setProgress(null);
      },
      onProgress: (event) => {
        if (alive.current) setProgress(event);
      },
    }),
    [],
  );

  const retry = useCallback(async () => {
    const result = await runStartup(client, () => settingsStore.load(client), hooks());
    if (alive.current) setOutcome({ summary: result.summary, scanError: result.scanError, syncError: result.syncError });
  }, [client, settingsStore, hooks]);

  const rescan = useCallback(async () => {
    const result = await scanAndSync(client, hooks());
    if (!alive.current) return;
    setPhase("ready");
    setScanning(false);
    setOutcome((previous) => ({
      summary: result.summary ?? previous.summary,
      scanError: result.scanError,
      syncError: result.syncError,
    }));
  }, [client, hooks]);

  useEffect(() => {
    if (!enabled || started.current) return;
    started.current = true;
    void retry();
  }, [enabled, retry]);

  const percent =
    progress && progress.total > 0 ? Math.min(100, Math.max(0, Math.round((progress.done / progress.total) * 100))) : undefined;
  return { ...outcome, phase, progress, percent, scanning, rescan, retry };
}
