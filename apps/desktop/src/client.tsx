import { createContext, useContext, useEffect, useMemo, type ReactNode } from "react";
import { api } from "@fgsa/ui";
import { createRuntimeStore, createSettingsStore, type RuntimeStore, type SettingsStore } from "./stores";

interface ClientContextValue {
  client: api.Client;
  runtime: RuntimeStore;
  settings: SettingsStore;
}

const ClientContext = createContext<ClientContextValue | null>(null);

export interface ClientProviderProps {
  /** The transport to talk to the backend over (`selectTransport()` in the app, a mock in tests). */
  transport: api.Transport;
  children: ReactNode;
}

/**
 * Provides the typed backend client and the stores that live as long as it (the latest runtime
 * event, the settings). Everything below reaches them through `useClient()`, `useRuntime()` and
 * `useSettings()`.
 */
export function ClientProvider({ transport, children }: ClientProviderProps) {
  const value = useMemo<ClientContextValue>(
    () => ({ client: api.createClient(transport), runtime: createRuntimeStore(), settings: createSettingsStore() }),
    [transport],
  );
  useEffect(() => value.runtime.attach(value.client), [value]);
  return <ClientContext.Provider value={value}>{children}</ClientContext.Provider>;
}

function useContextValue(): ClientContextValue {
  const value = useContext(ClientContext);
  if (!value) throw new Error("useClient() needs a <ClientProvider>");
  return value;
}

/** The typed backend client: `client.call("games.list", {...})`, `client.task(...)`, `client.on(...)`. */
export function useClient(): api.Client {
  return useContextValue().client;
}

/** The shared stores (used by the hooks; screens use `useRuntime()` and `useSettings()`). */
export function useStores(): { runtime: RuntimeStore; settings: SettingsStore } {
  const { runtime, settings } = useContextValue();
  return { runtime, settings };
}
