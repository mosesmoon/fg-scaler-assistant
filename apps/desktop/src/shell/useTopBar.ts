import { useMemo } from "react";
import type { LauncherState } from "@fgsa/ui";
import type { api } from "@fgsa/ui";
import { useRpc } from "../hooks/useRpc";
import type { GpuInfo } from "../platform";

type LauncherStatus = api.ResultOf<"launch.launchers">[number];
type ScanSummary = api.ScanSummaryDto;

const REFRESH = ["runtime", "games_rescanned", "game_changed", "task_finished"] as const;

/**
 * The launcher pills' data from `launch.launchers`: the launchers that are installed, whether each
 * runs now and how launch settings would be written right now (`must_close`: the launcher has to be
 * closed first).
 */
export function launcherStates(list: ReadonlyArray<LauncherStatus>): LauncherState[] {
  return list
    .filter((launcher) => launcher.found)
    .map((launcher) => {
      const writeMode: LauncherState["writeMode"] =
        launcher.write_mode === "must_close" ? "mustClose" : launcher.write_mode === "not_applicable" ? undefined : launcher.write_mode;
      return { id: launcher.launcher, running: launcher.running, ...(writeMode ? { writeMode } : {}) };
    });
}

/** The pills when `launch.launchers` is not available: the launchers the scan found, running state unknown. */
export function launchersFromSummary(summary: ScanSummary | null): LauncherState[] {
  return (summary?.launchers ?? []).filter((launcher) => launcher.found).map((launcher) => ({ id: launcher.launcher, running: false }));
}

/**
 * What the top bar reads from the backend: the launcher pills (`launch.launchers`, refreshed with the
 * runtime events and after a scan) and the GPU label (`app.gpu`). When a call fails the pills fall
 * back to the scan summary and the GPU to the Rust side's `app_status` answer.
 */
export function useTopBar(
  enabled: boolean,
  summary: ScanSummary | null,
  statusGpu: GpuInfo | null,
): { launchers: LauncherState[]; gpu: GpuInfo | null } {
  const launchersCall = useRpc("launch.launchers", {}, { refetchOn: REFRESH, enabled });
  const gpuCall = useRpc("app.gpu", {}, { enabled });
  const launchers = useMemo(
    () => (launchersCall.data ? launcherStates(launchersCall.data) : launchersFromSummary(summary)),
    [launchersCall.data, summary],
  );
  // The backend's answer wins once it is there (it may say "no GPU"); until then, and when the call
  // fails, the `app_status` answer stands.
  const gpu = gpuCall.data ? (gpuCall.data.main ?? null) : statusGpu;
  return { launchers, gpu };
}
