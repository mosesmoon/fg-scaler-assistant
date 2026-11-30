// The two transports of the typed client: Tauri (`invoke("rpc")` plus the `fgsa://event` event)
// and the dev transport used when the page runs outside Tauri.

import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "@fgsa/ui";
import { createDevTransport } from "./dev-fixture";
import { isTauri } from "./platform";

/** The Tauri event every backend event arrives as. */
export const EVENT_NAME = "fgsa://event";

/** A transport that must finish setting up (the event listener) before the first call. */
export interface AppTransport extends api.Transport {
  /** Resolves once events are being received; await it before the first call that emits events. */
  readonly ready: Promise<void>;
  /** Stops listening. */
  close(): void;
}

/** The parts of `@tauri-apps/api` the transport uses (replaceable in tests). */
export interface TauriApi {
  invoke(command: string, args: Record<string, unknown>): Promise<unknown>;
  listen(event: string, handler: (event: { payload: unknown }) => void): Promise<UnlistenFn>;
}

const realTauri: TauriApi = {
  invoke: (command, args) => tauriInvoke(command, args),
  listen: (event, handler) => tauriListen(event, handler),
};

/**
 * The transport inside Tauri. `call` is `invoke("rpc", { method, params })`; a rejection carries
 * the backend's `RpcError` JSON (or a string for a failure of Tauri itself) and is passed on as
 * an `RpcError` for the client to wrap in an `RpcCallError`. One listener on `fgsa://event`
 * serves every subscriber.
 */
export function createTauriTransport(tauri: TauriApi = realTauri): AppTransport {
  const handlers = new Set<(event: api.Event) => void>();
  let closed = false;
  let unlisten: UnlistenFn | undefined;
  const ready = tauri
    .listen(EVENT_NAME, (event) => {
      for (const handler of [...handlers]) handler(event.payload as api.Event);
    })
    .then((stop) => {
      if (closed) stop();
      else unlisten = stop;
    });
  return {
    ready,
    async call(method, params) {
      try {
        return await tauri.invoke("rpc", { method, params: params ?? {} });
      } catch (failure) {
        throw api.toRpcError(failure);
      }
    },
    subscribe(handler) {
      handlers.add(handler);
      return () => {
        handlers.delete(handler);
      };
    },
    close() {
      closed = true;
      unlisten?.();
      handlers.clear();
    },
  };
}

/** The dev transport as an `AppTransport` (always ready). */
export function devTransport(): AppTransport & api.MockTransport {
  const mock = createDevTransport();
  return Object.assign(mock, { ready: Promise.resolve(), close() {} });
}

/** The Tauri transport inside the desktop app, the dev transport anywhere else. */
export function selectTransport(): AppTransport {
  return isTauri() ? createTauriTransport() : devTransport();
}
