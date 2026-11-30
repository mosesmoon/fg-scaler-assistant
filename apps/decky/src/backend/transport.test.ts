import { api } from "@fgsa/ui";
import { describe, expect, it, vi } from "vitest";
import { createDeckyTransport, EVENT_NAME, type DeckyBridge } from "./transport";

function bridge(answer: (route: string, ...args: unknown[]) => unknown) {
  const listeners: Array<(payload: unknown) => void> = [];
  const fake: DeckyBridge & { listeners: typeof listeners; calls: unknown[][] } = {
    listeners,
    calls: [],
    async call(route, ...args) {
      fake.calls.push([route, ...args]);
      return answer(route, ...args);
    },
    addEventListener: vi.fn((_event: string, listener: (payload: unknown) => void) => {
      listeners.push(listener);
      return listener;
    }),
    removeEventListener: vi.fn(),
  };
  return fake;
}

describe("the Decky transport", () => {
  it("sends a call as call(\"rpc\", method, params) and returns the result", async () => {
    const fake = bridge(() => ({ ok: true, result: [{ id: "steam:1" }] }));
    const client = api.createClient(createDeckyTransport(fake));
    expect(await client.call("games.list", { filter: undefined })).toEqual([{ id: "steam:1" }]);
    expect(fake.calls[0]).toEqual(["rpc", "games.list", {}]);
  });

  it("turns the backend's error object into an RpcCallError with its code and params", async () => {
    const error = { code: "game_running", params: { game: "steam:1" }, message_key: "error.game_running" };
    const client = api.createClient(createDeckyTransport(bridge(() => ({ ok: false, error }))));
    const failure = await client.call("games.get", { id: "steam:1" }).catch((e: unknown) => e);
    expect(failure).toBeInstanceOf(api.RpcCallError);
    expect(api.isErrorCode(failure, "game_running")).toBe(true);
    expect((failure as api.RpcCallError).params).toEqual({ game: "steam:1" });
    expect((failure as api.RpcCallError).message_key).toBe("error.game_running");
  });

  it("reports a failure inside Decky (the plugin's Python side is gone) as backend_unavailable", async () => {
    const client = api.createClient(createDeckyTransport(bridge(() => { throw new Error("plugin not loaded"); })));
    const failure = await client.call("app.info").catch((e: unknown) => e);
    expect((failure as api.RpcCallError).code).toBe("backend_unavailable");
    expect((failure as api.RpcCallError).message_key).toBe("error.backend_unavailable");
    expect((failure as api.RpcCallError).detail).toContain("plugin not loaded");
  });

  it("reports an answer of an unexpected shape as backend_unavailable", async () => {
    const client = api.createClient(createDeckyTransport(bridge(() => "nonsense")));
    expect(await client.call("app.info").catch((e: unknown) => (e as api.RpcCallError).code)).toBe("backend_unavailable");
  });

  it("passes the backend's backend_unavailable error (a crash) through", async () => {
    const error = { code: "backend_unavailable", params: {}, message_key: "error.backend_unavailable", detail: "exited" };
    const client = api.createClient(createDeckyTransport(bridge(() => ({ ok: false, error }))));
    const failure = (await client.call("app.info").catch((e: unknown) => e)) as api.RpcCallError;
    expect(failure.code).toBe("backend_unavailable");
    expect(failure.detail).toBe("exited");
  });

  it("delivers fgsa_event notifications to subscribers, through one Decky listener", () => {
    const fake = bridge(() => ({ ok: true, result: null }));
    const transport = createDeckyTransport(fake);
    const first: api.Event[] = [];
    const second: api.Event[] = [];
    const stopFirst = transport.subscribe((event) => first.push(event));
    const stopSecond = transport.subscribe((event) => second.push(event));
    expect(fake.addEventListener).toHaveBeenCalledTimes(1);
    expect(fake.addEventListener).toHaveBeenCalledWith(EVENT_NAME, expect.any(Function));
    fake.listeners[0]?.({ type: "games_rescanned" });
    fake.listeners[0]?.("not an event");
    expect(first).toEqual([{ type: "games_rescanned" }]);
    expect(second).toEqual([{ type: "games_rescanned" }]);
    stopFirst();
    fake.listeners[0]?.({ type: "games_rescanned" });
    expect(first).toHaveLength(1);
    expect(second).toHaveLength(2);
    expect(fake.removeEventListener).not.toHaveBeenCalled();
    stopSecond();
    expect(fake.removeEventListener).toHaveBeenCalledTimes(1);
  });

  it("gives a task's progress events to its call", async () => {
    let deliver: (payload: unknown) => void = () => undefined;
    const fake = bridge((_route, method, params) => {
      const taskId = (params as { task_id: string }).task_id;
      expect(method).toBe("games.scan");
      deliver({ type: "progress", task_id: taskId, stage: "scan", done: 1, total: 2, text_key: "progress.games.scan.start" });
      return { ok: true, result: { games: 0 } };
    });
    const transport = createDeckyTransport(fake);
    deliver = (payload) => fake.listeners[0]?.(payload);
    const client = api.createClient(transport);
    const seen: number[] = [];
    await client.task("games.scan", {}, (event) => seen.push(event.done));
    expect(seen).toEqual([1]);
  });
});
