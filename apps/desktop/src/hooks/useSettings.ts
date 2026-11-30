import { useCallback, useEffect, useSyncExternalStore } from "react";
import { api } from "@fgsa/ui";
import { useClient, useStores } from "../client";

/** What `useSettings` returns. */
export interface UseSettings {
  /** The global settings; `null` until they are loaded. */
  settings: api.SettingsDto | null;
  /** The first load is running. */
  loading: boolean;
  /** A patch is running. */
  saving: boolean;
  /** The last failure of a load or a patch; `null` after a success. */
  error: api.RpcCallError | null;
  /** Changes the settings in the patch; resolves with the settings after, rejects with the `RpcCallError`. */
  patch: (patch: api.ParamsOf<"settings.set">) => Promise<api.SettingsDto>;
  /** Reads the settings again. */
  refetch: () => Promise<void>;
}

/**
 * The global settings (`settings.get`, `settings.set`). One copy is shared by the whole app: a
 * change made on the settings page reaches the theme and language of the shell at once. The
 * first component that asks loads them (the start-up sequence usually has, already).
 */
export function useSettings(): UseSettings {
  const client = useClient();
  const { settings: store } = useStores();
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
  const needsLoad = snapshot.settings === null && !snapshot.loading && snapshot.error === null;
  useEffect(() => {
    if (needsLoad) void store.load(client);
  }, [needsLoad, store, client]);
  const patch = useCallback((change: api.ParamsOf<"settings.set">) => store.patch(client, change), [store, client]);
  const refetch = useCallback(async () => {
    await store.load(client);
  }, [store, client]);
  return {
    settings: snapshot.settings,
    loading: snapshot.loading || needsLoad,
    saving: snapshot.saving,
    error: snapshot.error,
    patch,
    refetch,
  };
}
