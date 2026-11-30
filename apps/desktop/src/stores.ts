// Two small shared stores that live as long as the client: the latest runtime event and the
// global settings. They are plain subscribe/getSnapshot objects (for `useSyncExternalStore`) so
// a component that mounts later still sees the current value, and the app shell and the settings
// page see the same settings.

import { api } from "@fgsa/ui";

/** A value that components can subscribe to. */
export interface Store<T> {
  getSnapshot(): T;
  subscribe(listener: () => void): () => void;
}

function createStore<T>(initial: T) {
  let value = initial;
  const listeners = new Set<() => void>();
  return {
    getSnapshot: () => value,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    set(next: T) {
      value = next;
      for (const listener of [...listeners]) listener();
    },
  };
}

// ---- runtime -----------------------------------------------------------------------------------

/** What the last `runtime` event said about the running games. */
export interface RuntimeSnapshot {
  /** MAKO in running games. */
  mako: ReadonlyArray<api.EventOf<"runtime">["mako"][number]>;
  /** Upscalers in running games. */
  upscaler: ReadonlyArray<api.EventOf<"runtime">["upscaler"][number]>;
  /** When it arrived (`Date.now()`); `null` before the first event. */
  updatedAt: number | null;
}

const EMPTY_RUNTIME: RuntimeSnapshot = { mako: [], upscaler: [], updatedAt: null };

/** The latest `runtime` event; filled while the client is subscribed. */
export interface RuntimeStore extends Store<RuntimeSnapshot> {
  /** Starts following the client's events; returns the function that stops it. */
  attach(client: api.Client): () => void;
}

/** A runtime store. */
export function createRuntimeStore(): RuntimeStore {
  const store = createStore<RuntimeSnapshot>(EMPTY_RUNTIME);
  return {
    getSnapshot: store.getSnapshot,
    subscribe: store.subscribe,
    attach(client) {
      return client.on("runtime", (event) => {
        store.set({ mako: event.mako, upscaler: event.upscaler, updatedAt: Date.now() });
      });
    },
  };
}

// ---- settings ----------------------------------------------------------------------------------

/** The settings and where they are in loading. */
export interface SettingsSnapshot {
  /** Loaded settings; `null` until the first load succeeds. */
  settings: api.SettingsDto | null;
  /** A load is running. */
  loading: boolean;
  /** A patch is running. */
  saving: boolean;
  /** The last failure of a load or a patch; `null` after a success. */
  error: api.RpcCallError | null;
}

/** The global settings (`settings.get` / `settings.set`). */
export interface SettingsStore extends Store<SettingsSnapshot> {
  /** Reads the settings from the backend. */
  load(client: api.Client): Promise<api.SettingsDto | null>;
  /** Changes the settings in the patch; resolves with the settings after. Rejects with the call's error. */
  patch(client: api.Client, patch: api.ParamsOf<"settings.set">): Promise<api.SettingsDto>;
}

function asCallError(failure: unknown, method: string): api.RpcCallError {
  return failure instanceof api.RpcCallError ? failure : new api.RpcCallError(api.toRpcError(failure), method);
}

/** A settings store. */
export function createSettingsStore(): SettingsStore {
  const store = createStore<SettingsSnapshot>({ settings: null, loading: false, saving: false, error: null });
  const update = (partial: Partial<SettingsSnapshot>) => store.set({ ...store.getSnapshot(), ...partial });
  // Two components that ask at the same time share one call.
  let loading: Promise<api.SettingsDto | null> | null = null;
  return {
    getSnapshot: store.getSnapshot,
    subscribe: store.subscribe,
    load(client) {
      if (loading) return loading;
      update({ loading: true });
      loading = (async () => {
        try {
          const settings = await client.call("settings.get");
          update({ settings, loading: false, error: null });
          return settings;
        } catch (failure) {
          update({ loading: false, error: asCallError(failure, "settings.get") });
          return null;
        } finally {
          loading = null;
        }
      })();
      return loading;
    },
    async patch(client, patch) {
      update({ saving: true });
      try {
        const settings = await client.call("settings.set", patch);
        update({ settings, saving: false, error: null });
        return settings;
      } catch (failure) {
        const error = asCallError(failure, "settings.set");
        update({ saving: false, error });
        throw error;
      }
    },
  };
}
