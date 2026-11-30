// The transport of the typed backend client over Decky's bridge to `main.py`.
//
//   panel  --call("rpc", method, params)-->  main.py  --JSON-RPC line-->  fgsa-backend
//   panel  <--addEventListener("fgsa_event")--  main.py  <--"event" notification--  fgsa-backend
//
// `main.py` answers every call with `{ ok: true, result }` or `{ ok: false, error }` where `error` is
// the backend's `RpcError` object unchanged (plus the adapter's own `backend_unavailable` and
// `invalid_params`). A call that fails inside Decky itself (the plugin's Python side is not loaded)
// is reported as `backend_unavailable` too.

import { addEventListener, call, removeEventListener } from "@decky/api";
import { api } from "@fgsa/ui";

/** The answer of `main.py`'s `rpc` method. */
export type RpcReply = { ok: true; result: unknown } | { ok: false; error: api.RpcError };

/** What the transport needs from `@decky/api` (replaced in tests). */
export interface DeckyBridge {
  call(route: string, ...args: unknown[]): Promise<unknown>;
  addEventListener(event: string, listener: (payload: unknown) => void): unknown;
  removeEventListener(event: string, listener: unknown): void;
}

/** The event name `main.py` emits the backend's notifications under. */
export const EVENT_NAME = "fgsa_event";

const realBridge: DeckyBridge = {
  call: (route, ...args) => (call as (route: string, ...args: unknown[]) => Promise<unknown>)(route, ...args),
  addEventListener: (event, listener) => (addEventListener as (event: string, listener: (payload: unknown) => void) => unknown)(event, listener),
  removeEventListener: (event, listener) => (removeEventListener as (event: string, listener: unknown) => void)(event, listener),
};

/** An error object for a backend that cannot be reached. */
export function unavailableError(detail?: string): api.RpcError {
  return { code: "backend_unavailable", params: {}, message_key: "error.backend_unavailable", ...(detail ? { detail } : {}) };
}

function isReply(value: unknown): value is RpcReply {
  return typeof value === "object" && value !== null && typeof (value as { ok?: unknown }).ok === "boolean";
}

function isEvent(value: unknown): value is api.Event {
  return typeof value === "object" && value !== null && typeof (value as { type?: unknown }).type === "string";
}

/** A transport for `api.createClient` that goes through Decky's `call("rpc", ...)`. */
export function createDeckyTransport(bridge: DeckyBridge = realBridge): api.Transport {
  const subscribers = new Set<(event: api.Event) => void>();
  let registered: unknown = null;

  const deliver = (payload: unknown) => {
    if (!isEvent(payload)) return;
    for (const handler of [...subscribers]) handler(payload);
  };

  return {
    async call(method, params) {
      let reply: unknown;
      try {
        reply = await bridge.call("rpc", method, params ?? {});
      } catch (failure) {
        throw unavailableError(failure instanceof Error ? failure.message : String(failure));
      }
      if (!isReply(reply)) throw unavailableError("unexpected answer from the plugin backend");
      if (reply.ok) return reply.result;
      // The client turns an `RpcError` object into an `RpcCallError`.
      throw reply.error;
    },
    subscribe(handler) {
      subscribers.add(handler);
      if (registered === null) registered = bridge.addEventListener(EVENT_NAME, deliver) ?? deliver;
      return () => {
        subscribers.delete(handler);
        if (subscribers.size === 0 && registered !== null) {
          bridge.removeEventListener(EVENT_NAME, registered);
          registered = null;
        }
      };
    },
  };
}
