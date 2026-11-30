import { describe, expect, expectTypeOf, it, vi } from "vitest";
import {
  RpcCallError,
  createClient,
  isErrorCode,
  isRpcError,
  makeRpcError,
  mockTransport,
  toRpcError,
  type CallArgs,
  type Event,
  type ProgressEvent,
  type ResultOf,
  type TaskParamsOf,
} from "./client";
import { createLineTransport } from "./jsonrpc";
import { methodInfo, type Methods } from "./methods.generated";
import type { GameDto } from "../generated/GameDto";
import type { ScanSummaryDto } from "../generated/ScanSummaryDto";

const summary = { scanned: true } as unknown as ScanSummaryDto;

describe("typing helpers", () => {
  it("makes the parameters optional only when every field is optional", () => {
    expectTypeOf<CallArgs<"games.counts">>().toEqualTypeOf<[params?: Methods["games.counts"]["params"]]>();
    expectTypeOf<CallArgs<"games.list">>().toEqualTypeOf<[params?: Methods["games.list"]["params"]]>();
    expectTypeOf<CallArgs<"games.get">>().toEqualTypeOf<[params: Methods["games.get"]["params"]]>();
  });

  it("types results from the table", () => {
    expectTypeOf<ResultOf<"games.get">>().toEqualTypeOf<GameDto>();
    expectTypeOf<ResultOf<"games.scan">>().toEqualTypeOf<ScanSummaryDto>();
    expectTypeOf<ResultOf<"games.set_write_target">>().toEqualTypeOf<null>();
  });

  it("drops task_id from the parameters of a task", () => {
    expectTypeOf<TaskParamsOf<"games.scan">>().toEqualTypeOf<{}>();
    expectTypeOf<TaskParamsOf<"components.download">>().toEqualTypeOf<{ keys: Array<string> }>();
  });

  it("rejects wrong calls at compile time", () => {
    const api = createClient(mockTransport());
    // @ts-expect-error the id is required
    void api.call("games.get").catch(() => undefined);
    // @ts-expect-error not a method
    void api.call("games.nope", {}).catch(() => undefined);
    // @ts-expect-error not a task
    void api.task("games.list", {}).catch(() => undefined);
    // @ts-expect-error wrong parameter type
    void api.call("games.get", { id: 5 }).catch(() => undefined);
  });

  it("flags every task and every write in methodInfo", () => {
    expect(methodInfo["games.scan"]).toEqual({ mutates: true, longRunning: true });
    expect(methodInfo["games.list"]).toEqual({ mutates: false, longRunning: false });
    expect(methodInfo["mako.enable"]).toEqual({ mutates: true, longRunning: false });
    for (const info of Object.values(methodInfo)) {
      if (info.longRunning) expect(info.mutates).toBe(true);
    }
  });
});

describe("createClient with the mock transport", () => {
  it("passes parameters through and defaults them to an empty object", async () => {
    const transport = mockTransport({
      "games.counts": () => ({ all: 3 }) as Methods["games.counts"]["result"],
      "games.get": ({ id }) => ({ id }) as unknown as GameDto,
    });
    const api = createClient(transport);
    await expect(api.call("games.counts")).resolves.toMatchObject({ all: 3 });
    await expect(api.call("games.get", { id: "steam:7" })).resolves.toMatchObject({ id: "steam:7" });
    expect(transport.calls).toEqual([
      { method: "games.counts", params: {} },
      { method: "games.get", params: { id: "steam:7" } },
    ]);
  });

  it("rejects unknown methods with method_not_found", async () => {
    const api = createClient(mockTransport());
    const failure = await api.call("games.counts").catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(RpcCallError);
    expect(isErrorCode(failure, "method_not_found")).toBe(true);
    if (isErrorCode(failure, "method_not_found")) {
      expect(failure.params.method).toBe("games.counts");
    }
  });

  it("turns the error a handler throws into an RpcCallError with typed params", async () => {
    const api = createClient(
      mockTransport({
        "mako.enable": () => {
          throw makeRpcError("steam_must_close", {}, "Steam is running");
        },
        "scaler.apply": () => {
          throw makeRpcError("launcher_must_close", { launcher: "heroic" });
        },
      }),
    );
    const first = await api.call("mako.enable", { id: "steam:1" }).catch((error: unknown) => error);
    expect(first).toBeInstanceOf(RpcCallError);
    expect(first).toMatchObject({ code: "steam_must_close", message_key: "error.steam_must_close", detail: "Steam is running", method: "mako.enable" });
    const second = await api
      .task("scaler.apply", { id: "heroic:gog:1", backend: "optiscaler" as never, confirmations: [] })
      .catch((error: unknown) => error);
    if (isErrorCode(second, "launcher_must_close")) {
      expectTypeOf(second.params.launcher).toEqualTypeOf<"steam" | "heroic" | "lutris">();
      expect(second.params.launcher).toBe("heroic");
    } else {
      throw new Error("expected launcher_must_close");
    }
  });

  it("wraps a transport failure that is not an RpcError as internal", async () => {
    const api = createClient({
      call: () => Promise.reject(new Error("pipe closed")),
      subscribe: () => () => undefined,
    });
    const failure = await api.call("games.counts").catch((error: unknown) => error);
    expect(failure).toMatchObject({ code: "internal", detail: "pipe closed" });
  });

  it("runs a task under a fresh id and forwards only its progress", async () => {
    const transport = mockTransport({
      "components.download": (params) => {
        const taskId = params.task_id;
        transport.emit({ type: "progress", task_id: "someone-else", stage: "download", done: 1, total: 2, text_key: "x" });
        transport.emit({ type: "progress", task_id: taskId, stage: "download", done: 5, total: 10, text_key: "progress.download", item: "optiscaler" });
        transport.emit({ type: "task_finished", task_id: taskId, ok: true });
        return { downloaded: [], imported: [], ready: [], pruned: [] };
      },
    });
    const api = createClient(transport);
    const seen: ProgressEvent[] = [];
    const report = await api.task("components.download", { keys: ["optiscaler"] }, (event) => seen.push(event));
    expect(report.ready).toEqual([]);
    expect(seen).toHaveLength(1);
    expect(seen[0]).toMatchObject({ done: 5, total: 10, item: "optiscaler" });
    expect(String((transport.calls[0]?.params as { task_id: string }).task_id)).toMatch(/^components\.download#/);
    expect(transport.subscriberCount).toBe(0);
  });

  it("gives two tasks different ids", async () => {
    const transport = mockTransport({ "games.scan": () => summary });
    const api = createClient(transport);
    await api.task("games.scan", {});
    await api.task("games.scan", {});
    const ids = transport.calls.map((call) => (call.params as { task_id: string }).task_id);
    expect(new Set(ids).size).toBe(2);
  });

  it("filters events by type and unsubscribes", () => {
    const transport = mockTransport();
    const api = createClient(transport);
    const changed = vi.fn();
    const stop = api.on("game_changed", (event) => {
      expectTypeOf(event.id).toEqualTypeOf<string>();
      changed(event.id);
    });
    const all: Event[] = [];
    api.subscribe((event) => all.push(event));
    transport.emit({ type: "game_changed", id: "steam:1" });
    transport.emit({ type: "games_rescanned" });
    stop();
    transport.emit({ type: "game_changed", id: "steam:2" });
    expect(changed).toHaveBeenCalledTimes(1);
    expect(changed).toHaveBeenCalledWith("steam:1");
    expect(all.map((event) => event.type)).toEqual(["game_changed", "games_rescanned", "game_changed"]);
  });
});

describe("error helpers", () => {
  it("recognises the backend's error object", () => {
    expect(isRpcError({ code: "busy", params: { running: "mako.install" }, message_key: "error.busy" })).toBe(true);
    expect(isRpcError({ code: "busy" })).toBe(false);
    expect(isRpcError(null)).toBe(false);
  });

  it("extracts the RpcError from a JSON-RPC error object", () => {
    const data = { code: "not_found", params: { kind: "game", id: "x" }, message_key: "error.not_found" };
    expect(toRpcError({ code: -32000, message: "not_found", data })).toEqual(data);
    expect(toRpcError("boom")).toMatchObject({ code: "internal", detail: "boom" });
  });
});

describe("the JSON-RPC line transport", () => {
  it("round-trips a call, an error and an event", async () => {
    const sent: string[] = [];
    const transport = createLineTransport((line) => sent.push(line));
    const api = createClient(transport);
    const events: Event[] = [];
    api.subscribe((event) => events.push(event));

    const ok = api.call("games.counts");
    const request = JSON.parse(sent[0] ?? "{}") as { jsonrpc: string; id: number; method: string; params: unknown };
    expect(request).toMatchObject({ jsonrpc: "2.0", method: "games.counts", params: {} });
    transport.receive(JSON.stringify({ jsonrpc: "2.0", method: "event", params: { type: "games_rescanned" } }));
    transport.receive("not json");
    transport.receive(JSON.stringify({ jsonrpc: "2.0", id: request.id, result: { all: 1 } }));
    await expect(ok).resolves.toEqual({ all: 1 });
    expect(events).toEqual([{ type: "games_rescanned" }]);

    const failing = api.call("games.get", { id: "steam:1" });
    const second = JSON.parse(sent[1] ?? "{}") as { id: number };
    transport.receive(
      JSON.stringify({
        jsonrpc: "2.0",
        id: second.id,
        error: { code: -32000, message: "not_found", data: { code: "not_found", params: { kind: "game", id: "steam:1" }, message_key: "error.not_found" } },
      }),
    );
    await expect(failing).rejects.toMatchObject({ code: "not_found", params: { id: "steam:1" } });
  });

  it("fails the calls in flight when closed", async () => {
    const transport = createLineTransport(() => undefined);
    const api = createClient(transport);
    const pending = api.call("games.counts");
    transport.close("subprocess exited");
    await expect(pending).rejects.toMatchObject({ code: "internal", detail: "subprocess exited" });
  });
});
