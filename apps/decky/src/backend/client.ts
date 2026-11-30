// The one backend client of the panel. The plugin's module-level code (the game-start toast, the task
// store) and the React tree share it, so it lives here and not in a React context. Tests replace it.

import { call } from "@decky/api";
import { api } from "@fgsa/ui";
import { createDeckyTransport } from "./transport";

let current: api.Client | null = null;

/** The client of the running plugin (created on first use). */
export function getClient(): api.Client {
  current ??= api.createClient(createDeckyTransport());
  return current;
}

/** Replaces the client (tests); `null` goes back to the Decky transport. */
export function setClient(client: api.Client | null): void {
  current = client;
}

/** What `main.py`'s `backend_info` answers. */
export type BackendInfo = { ok: true; version: string; running: boolean } | { ok: false; error: api.RpcError; running: boolean };

type PythonCall = (route: string, ...args: unknown[]) => Promise<unknown>;
let pythonCall: PythonCall = (route, ...args) => (call as PythonCall)(route, ...args);

/** Replaces the way plugin-side methods are called (tests). */
export function setPythonCall(replacement: PythonCall | null): void {
  pythonCall = replacement ?? ((route, ...args) => (call as PythonCall)(route, ...args));
}

/** The backend's version (`fgsa-backend --version`), asked of `main.py`. */
export async function backendInfo(): Promise<BackendInfo> {
  try {
    return (await pythonCall("backend_info")) as BackendInfo;
  } catch (failure) {
    return {
      ok: false,
      running: false,
      error: { code: "backend_unavailable", params: {}, message_key: "error.backend_unavailable", detail: String(failure) },
    };
  }
}

/** The text of an upstream `WARNING.txt` the backend named, read by `main.py` (`null` when it cannot be read). */
export async function readWarningText(path: string): Promise<string | null> {
  try {
    const reply = (await pythonCall("read_warning", path)) as { ok?: boolean; text?: string };
    return reply?.ok && typeof reply.text === "string" ? reply.text : null;
  } catch {
    return null;
  }
}
