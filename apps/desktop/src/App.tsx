import { useCallback, useMemo, useState, useSyncExternalStore } from "react";
import type { api } from "@fgsa/ui";
import { ClientProvider, useStores } from "./client";
import { isFirstRun, markFirstRunDone, resetFirstRun } from "./first-run";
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
    <Providers theme={settings?.theme ?? "auto"} language={settings?.language}>
      {status.fatal ? <FatalScreen error={status.fatal} /> : <Started status={status} />}
    </Providers>
  );
}

/** Runs the start-up sequence and provides the shell state to the router and the screens. */
function Started({ status }: { status: AppStatus }) {
  const [firstRun, setFirstRun] = useState(isFirstRun);
  const startup = useStartup();
  const { updateCounts, titleOf } = useShellData(startup.phase === "ready");
  const { settings: store } = useStores();
  const { error } = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);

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
    markFirstRunDone();
    setFirstRun(false);
    navigate("games");
  }, [navigate, setFirstRun]);
  const rerunFirstRun = useCallback(() => {
    resetFirstRun();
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
