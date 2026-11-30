// A `Transport` over the backend's JSON-RPC 2.0 line protocol (what `fgsa-backend` speaks on
// stdin/stdout). The app supplies the two ends of the pipe: `send` writes one line to the
// subprocess, and every line the subprocess prints goes to `receive`. No Decky or Tauri here.

import type { Event } from "./methods.generated";
import { toRpcError, type Transport } from "./client";

/** A transport that also takes the lines coming back from the backend. */
export interface LineTransport extends Transport {
  /** Handles one line from the backend (an answer or an `event` notification). Lines that are not JSON-RPC are ignored. */
  receive(line: string): void;
  /** Fails every call still waiting (the subprocess went away). */
  close(reason?: string): void;
}

interface Pending {
  resolve(value: unknown): void;
  reject(reason: unknown): void;
}

/** Builds a line transport; `send` gets one JSON-RPC request line (without the newline). */
export function createLineTransport(send: (line: string) => void): LineTransport {
  let nextId = 0;
  const pending = new Map<number, Pending>();
  const subscribers = new Set<(event: Event) => void>();

  return {
    call(method, params) {
      nextId += 1;
      const id = nextId;
      return new Promise<unknown>((resolve, reject) => {
        pending.set(id, { resolve, reject });
        try {
          send(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
        } catch (failure) {
          pending.delete(id);
          reject(failure);
        }
      });
    },
    subscribe(handler) {
      subscribers.add(handler);
      return () => {
        subscribers.delete(handler);
      };
    },
    receive(line) {
      let message: unknown;
      try {
        message = JSON.parse(line);
      } catch {
        return;
      }
      if (typeof message !== "object" || message === null) return;
      const body = message as { id?: unknown; result?: unknown; error?: unknown; method?: unknown; params?: unknown };
      if (body.method === "event" && body.id === undefined) {
        for (const handler of [...subscribers]) handler(body.params as Event);
        return;
      }
      if (typeof body.id !== "number") return;
      const entry = pending.get(body.id);
      if (!entry) return;
      pending.delete(body.id);
      if ("error" in body && body.error !== undefined) entry.reject(toRpcError(body.error));
      else entry.resolve(body.result);
    },
    close(reason = "the backend closed") {
      const error = toRpcError(new Error(reason));
      for (const entry of pending.values()) entry.reject(error);
      pending.clear();
    },
  };
}
