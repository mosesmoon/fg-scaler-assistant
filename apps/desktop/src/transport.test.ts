import { describe, expect, it, vi } from "vitest";
import { api } from "@fgsa/ui";
import { createTauriTransport, devTransport, EVENT_NAME, type TauriApi } from "./transport";

function fakeTauri() {
  let deliver: ((event: { payload: unknown }) => void) | undefined;
  const unlisten = vi.fn();
  const invoke = vi.fn<TauriApi["invoke"]>();
  const listen = vi.fn<TauriApi["listen"]>(async (event, handler) => {
    expect(event).toBe(EVENT_NAME);
    deliver = handler;
    return unlisten;
  });
  return { tauri: { invoke, listen } satisfies TauriApi, invoke, listen, unlisten, emit: (payload: unknown) => deliver?.({ payload }) };
}

describe("the Tauri transport", () => {
  it("calls the one rpc command with the method and its params", async () => {
    const fake = fakeTauri();
    fake.invoke.mockResolvedValue({ version: "1" });
    const transport = createTauriTransport(fake.tauri);
    await transport.ready;
    await expect(transport.call("app.info", {})).resolves.toEqual({ version: "1" });
    expect(fake.invoke).toHaveBeenCalledWith("rpc", { method: "app.info", params: {} });
  });

  it("maps a rejected invoke into the client's RpcCallError", async () => {
    const fake = fakeTauri();
    fake.invoke.mockRejectedValue({ code: "busy", params: { running: "games.scan" }, message_key: "error.busy" });
    const transport = createTauriTransport(fake.tauri);
    await transport.ready;
    const client = api.createClient(transport);
    const error = await client.call("steam.start").catch((failure: unknown) => failure);
    expect(error).toBeInstanceOf(api.RpcCallError);
    expect(error).toMatchObject({ code: "busy", params: { running: "games.scan" }, message_key: "error.busy", method: "steam.start" });
    expect(api.isErrorCode(error, "busy")).toBe(true);
  });

  it("turns a failure of Tauri itself (a string) into the internal error", async () => {
    const fake = fakeTauri();
    fake.invoke.mockRejectedValue("command rpc not allowed by ACL");
    const transport = createTauriTransport(fake.tauri);
    const client = api.createClient(transport);
    const error = await client.call("steam.start").catch((failure: unknown) => failure);
    expect(error).toMatchObject({ code: "internal", detail: "command rpc not allowed by ACL" });
  });

  it("carries the fatal start-up error the Rust side rejects every call with", async () => {
    const fake = fakeTauri();
    fake.invoke.mockRejectedValue({ code: "state_error", params: {}, message_key: "error.state_error", detail: "disk full" });
    const client = api.createClient(createTauriTransport(fake.tauri));
    await expect(client.call("games.summary")).rejects.toMatchObject({ code: "state_error", detail: "disk full" });
  });

  it("delivers fgsa://event payloads to every subscriber until they unsubscribe", async () => {
    const fake = fakeTauri();
    const transport = createTauriTransport(fake.tauri);
    await transport.ready;
    const a = vi.fn();
    const b = vi.fn();
    const stopA = transport.subscribe(a);
    transport.subscribe(b);
    fake.emit({ type: "games_rescanned" });
    expect(a).toHaveBeenCalledWith({ type: "games_rescanned" });
    expect(b).toHaveBeenCalledTimes(1);
    stopA();
    fake.emit({ type: "games_rescanned" });
    expect(a).toHaveBeenCalledTimes(1);
    expect(b).toHaveBeenCalledTimes(2);
    expect(fake.listen).toHaveBeenCalledTimes(1);
  });

  it("feeds the typed client's task progress", async () => {
    const fake = fakeTauri();
    fake.invoke.mockImplementation(async (_command, args) => {
      const { task_id } = (args.params as { task_id: string });
      fake.emit({ type: "progress", task_id, stage: "download", done: 1, total: 2, text_key: "progress.x" });
      fake.emit({ type: "progress", task_id: "other", stage: "download", done: 2, total: 2, text_key: "progress.x" });
      return true;
    });
    const transport = createTauriTransport(fake.tauri);
    await transport.ready;
    const seen: number[] = [];
    await api.createClient(transport).task("steam.shutdown", {}, (event) => seen.push(event.done));
    expect(seen).toEqual([1]);
  });

  it("stops listening when closed, even before the listener was installed", async () => {
    const fake = fakeTauri();
    const transport = createTauriTransport(fake.tauri);
    transport.close();
    await transport.ready;
    expect(fake.unlisten).toHaveBeenCalledTimes(1);
  });
});

describe("the dev transport", () => {
  it("answers from the fixture and emits the events of the real backend", async () => {
    const transport = devTransport();
    await transport.ready;
    const client = api.createClient(transport);
    const settings = await client.call("settings.get");
    expect(settings.theme).toBe("auto");
    const events: string[] = [];
    client.subscribe((event) => events.push(event.type));
    const summary = await client.task("games.scan", {});
    expect(summary.scanned).toBe(true);
    expect(events).toContain("progress");
    expect(events).toContain("games_rescanned");
    const games = await client.call("games.list", { filter: { status: "running", launchers: [], query: "" } });
    expect(games.map((game) => game.display_title)).toEqual(["Thornveil Crown"]);
    await expect(client.call("games.get", { id: "nope" })).rejects.toMatchObject({ code: "not_found" });
    // a method no screen area implements: the fake backend answers like the real one
    const unknown = client.call as unknown as (method: string, params: unknown) => Promise<unknown>;
    await expect(unknown("nothing.here", {})).rejects.toMatchObject({ code: "method_not_found" });
  });
});
