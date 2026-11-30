import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import type { api } from "@fgsa/ui";
import { ClientProvider, useClient, useStores } from "./client";
import { clearLegacyFirstRun, guideDue, legacyFirstRunDone } from "./first-run";
import type { AppStatus } from "./platform";
import { Providers } from "./providers";
import { RouterProvider, useRouter } from "./router";
import { FatalScreen } from "./shell/FatalScreen";
import { Shell } from "./shell/Shell";
import { ShellProvider, type ShellValue } from "./shell/ShellContext";
import { useShellData } from "./shell/useShellData";
import { useStartup } from "./startup";

export interface AppProps {
  /** How to reach the backend: `selectTransport()` in the app, a mock transport in tests. */
  transport: api.Transport;
  /** What the Rust side reported at start. */
  status: AppStatus;
}

/**
 * The app: client, theme and language from the saved settings, the start-up sequence, the router
 * and the shell. It contains no page logic.
 */
export function App({ transport, status }: AppProps) {
  return (
    <ClientProvider transport={transport}>
      <SettingsProviders status={status} />
    </ClientProvider>
  );
}

/** Theme and language follow the shared settings store, so a change on the settings page applies at once. */
function SettingsProviders({ status }: { status: AppStatus }) {
  const { settings: store } = useStores();
  const { settings } = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
  return (
    <Providers theme={settings?.theme ?? "auto"} language={settings?.language} systemLocale={status.locale}>
      {status.fatal ? <FatalScreen error={status.fatal} /> : <Started status={status} />}
    </Providers>
  );
}

/**
 * The first-run guide's state: due while the settings say `first_run_done` is false. The old flag
 * in `localStorage` (earlier builds) is moved into the settings once and then removed. `set(true)`
 * opens the guide again, `set(false)` finishes it; both write the settings.
 */
function useFirstRun(settings: api.SettingsDto | null): [boolean, (value: boolean) => void] {
  const client = useClient();
  const { settings: store } = useStores();
  const [override, setOverride] = useState<boolean | null>(null);
  const migrated = useRef(false);

  useEffect(() => {
    if (migrated.current || !settings || settings.first_run_done || !legacyFirstRunDone()) return;
    migrated.current = true;
    store.patch(client, { first_run_done: true }).then(clearLegacyFirstRun, () => undefined);
  }, [settings, store, client]);

  const set = useCallback(
    (value: boolean) => {
      // Optimistic: a failed write only means the guide is offered again next time.
      setOverride(value);
      store.patch(client, { first_run_done: !value }).then(clearLegacyFirstRun, () => undefined);
    },
    [store, client],
  );
  return [override ?? guideDue(settings), set];
}

/** Runs the start-up sequence and provides the shell state to the router and the screens. */
function Started({ status }: { status: AppStatus }) {
  const startup = useStartup();
  const { updateCounts, titleOf } = useShellData(startup.phase === "ready");
  const { settings: store } = useStores();
  const { settings, error } = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
  const [firstRun, setFirstRun] = useFirstRun(settings);

  // The settings could not be read: the backend is not usable.
  if (startup.phase === "fatal") return <FatalScreen error={error} onRetry={() => void startup.retry()} />;

  return (
    <RouterProvider firstRun={firstRun}>
      <ShellState status={status} startup={startup} firstRun={firstRun} setFirstRun={setFirstRun} updateCounts={updateCounts} titleOf={titleOf} />
    </RouterProvider>
  );
}

function ShellState({
  status,
  startup,
  firstRun,
  setFirstRun,
  updateCounts,
  titleOf,
}: {
  status: AppStatus;
  startup: ReturnType<typeof useStartup>;
  firstRun: boolean;
  setFirstRun: (value: boolean) => void;
  updateCounts: ShellValue["updateCounts"];
  titleOf: ShellValue["titleOf"];
}) {
  const { navigate } = useRouter();
  const completeFirstRun = useCallback(() => {
    setFirstRun(false);
    navigate("games");
  }, [navigate, setFirstRun]);
  const rerunFirstRun = useCallback(() => {
    setFirstRun(true);
    navigate("first-run");
  }, [navigate, setFirstRun]);
  const value = useMemo<ShellValue>(
    () => ({
      status,
      startup,
      summary: startup.summary,
      rescan: startup.rescan,
      firstRun,
      completeFirstRun,
      rerunFirstRun,
      updateCounts,
      titleOf,
    }),
    [status, startup, firstRun, completeFirstRun, rerunFirstRun, updateCounts, titleOf],
  );
  return (
    <ShellProvider value={value}>
      <Shell />
    </ShellProvider>
  );
}
