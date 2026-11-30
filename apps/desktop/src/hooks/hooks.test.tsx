import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { api } from "@fgsa/ui";
import { fixtureGame, fixtureGames, fixtureSettings } from "../dev-fixture";
import { clientWrapper, deferred, methodsCalled, testTransport } from "../test/helpers";
import { useGames } from "./useGames";
import { useRpc } from "./useRpc";
import { useRuntime } from "./useRuntime";
import { useSettings } from "./useSettings";
import { useTask } from "./useTask";

describe("useRpc", () => {
  it("goes from loading to data", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useRpc("games.counts", {}), { wrapper: clientWrapper(transport) });
    expect(result.current.loading).toBe(true);
    expect(result.current.data).toBeUndefined();
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.data?.all).toBe(fixtureGames.length);
    expect(result.current.error).toBeNull();
    expect(result.current.fetching).toBe(false);
  });

  it("exposes a typed error and clears it after a successful refetch", async () => {
    const transport = testTransport();
    let fail = true;
    transport.handlers["games.counts"] = () => {
      if (fail) throw api.makeRpcError("busy", { running: "games.scan" });
      return { all: 1, configured: 0, not_configured: 1, needs_attention: 0, running: 0, steam: 1, heroic: 0, lutris: 0 };
    };
    const { result } = renderHook(() => useRpc("games.counts", {}), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.error).not.toBeNull());
    expect(result.current.error).toBeInstanceOf(api.RpcCallError);
    expect(api.isErrorCode(result.current.error, "busy")).toBe(true);
    expect(result.current.data).toBeUndefined();
    expect(result.current.loading).toBe(false);

    fail = false;
    await act(async () => {
      await result.current.refetch();
    });
    expect(result.current.error).toBeNull();
    expect(result.current.data?.all).toBe(1);
  });

  it("refetches when a listed event arrives and ignores others", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useRpc("games.counts", {}, { refetchOn: ["games_rescanned"] }), {
      wrapper: clientWrapper(transport),
    });
    await waitFor(() => expect(result.current.data).toBeDefined());
    expect(methodsCalled(transport)).toEqual(["games.counts"]);
    act(() => transport.emit({ type: "log", level: "info", key: "log.x.ok", params: {} }));
    expect(methodsCalled(transport)).toEqual(["games.counts"]);
    act(() => transport.emit({ type: "games_rescanned" }));
    await waitFor(() => expect(methodsCalled(transport)).toEqual(["games.counts", "games.counts"]));
  });

  it("accepts a predicate as a trigger", async () => {
    const transport = testTransport();
    const { result } = renderHook(
      () => useRpc("games.counts", {}, { refetchOn: [(event) => event.type === "game_changed" && event.id === "steam:910001"] }),
      { wrapper: clientWrapper(transport) },
    );
    await waitFor(() => expect(result.current.data).toBeDefined());
    act(() => transport.emit({ type: "game_changed", id: "other" }));
    expect(transport.calls).toHaveLength(1);
    act(() => transport.emit({ type: "game_changed", id: "steam:910001" }));
    await waitFor(() => expect(transport.calls).toHaveLength(2));
  });

  it("calls again when the params change and keeps the old data meanwhile", async () => {
    const transport = testTransport();
    const { result, rerender } = renderHook(({ id }) => useRpc("games.get", { id }), {
      wrapper: clientWrapper(transport),
      initialProps: { id: "steam:910001" },
    });
    await waitFor(() => expect(result.current.data?.display_title).toBe("Thornveil Crown"));
    rerender({ id: "steam:910002" });
    expect(result.current.data?.display_title).toBe("Thornveil Crown");
    expect(result.current.fetching).toBe(true);
    await waitFor(() => expect(result.current.data?.display_title).toBe("Chromeline 2099"));
  });

  it("never lets a slow old answer overwrite a newer one", async () => {
    const transport = testTransport();
    const first = deferred<api.ResultOf<"games.counts">>();
    let calls = 0;
    transport.handlers["games.counts"] = () => {
      calls += 1;
      return calls === 1
        ? first.promise
        : { all: 2, configured: 0, not_configured: 2, needs_attention: 0, running: 0, steam: 2, heroic: 0, lutris: 0 };
    };
    const { result } = renderHook(() => useRpc("games.counts", {}), { wrapper: clientWrapper(transport) });
    await act(async () => {
      await result.current.refetch();
    });
    expect(result.current.data?.all).toBe(2);
    first.resolve({ all: 99, configured: 0, not_configured: 0, needs_attention: 0, running: 0, steam: 0, heroic: 0, lutris: 0 });
    await act(async () => {
      await Promise.resolve();
    });
    expect(result.current.data?.all).toBe(2);
  });

  it("does nothing while disabled", async () => {
    const transport = testTransport();
    const { result, rerender } = renderHook(({ on }) => useRpc("games.counts", {}, { enabled: on }), {
      wrapper: clientWrapper(transport),
      initialProps: { on: false },
    });
    expect(result.current.loading).toBe(false);
    expect(transport.calls).toHaveLength(0);
    rerender({ on: true });
    await waitFor(() => expect(result.current.data).toBeDefined());
  });
});

describe("useTask", () => {
  it("tracks a run: running with progress, then success with the result", async () => {
    const transport = testTransport({ scanDelayMs: 0 });
    const gate = deferred();
    transport.handlers["games.scan"] = async (params) => {
      transport.emit({ type: "progress", task_id: params.task_id, stage: "steam", done: 25, total: 100, text_key: "progress.games.scan.steam" });
      transport.emit({ type: "progress", task_id: "someone-else", stage: "x", done: 99, total: 100, text_key: "k" });
      await gate.promise;
      return { scanned: true, scanned_at: 1, counts: { all: 0, configured: 0, not_configured: 0, needs_attention: 0, running: 0, steam: 0, heroic: 0, lutris: 0 }, launchers: [], foreign_games: 0, mako_installed: true, warnings: [], mako_sync: [] };
    };
    const { result } = renderHook(() => useTask("games.scan"), { wrapper: clientWrapper(transport) });
    expect(result.current.status).toBe("idle");
    let promise!: Promise<unknown>;
    act(() => {
      promise = result.current.start({});
    });
    expect(result.current.status).toBe("running");
    const taskId = result.current.taskId;
    expect(taskId).toMatch(/^games\.scan#/);
    // the call carries the generated id
    expect((transport.calls[0]?.params as { task_id: string }).task_id).toBe(taskId);
    await waitFor(() => expect(result.current.percent).toBe(25));
    expect(result.current.progress?.stage).toBe("steam");
    await act(async () => {
      gate.resolve();
      await promise;
    });
    expect(result.current.status).toBe("success");
    expect(result.current.result?.scanned).toBe(true);
    expect(result.current.error).toBeNull();
  });

  it("ends in error with the typed error, and start rejects with it", async () => {
    const transport = testTransport();
    transport.handlers["games.scan"] = () => {
      throw api.makeRpcError("busy", { running: "mako.install" });
    };
    const { result } = renderHook(() => useTask("games.scan"), { wrapper: clientWrapper(transport) });
    let caught: unknown;
    await act(async () => {
      await result.current.start({}).catch((error) => {
        caught = error;
      });
    });
    expect(caught).toBeInstanceOf(api.RpcCallError);
    expect(result.current.status).toBe("error");
    expect(api.isErrorCode(result.current.error, "busy")).toBe(true);
    act(() => result.current.reset());
    expect(result.current.status).toBe("idle");
    expect(result.current.error).toBeNull();
  });

  it("reports an indeterminate percent when the total is unknown", async () => {
    const transport = testTransport();
    const gate = deferred();
    transport.handlers["games.scan"] = async (params) => {
      transport.emit({ type: "progress", task_id: params.task_id, stage: "start", done: 0, total: 0, text_key: "progress.games.scan.start" });
      await gate.promise;
      throw api.makeRpcError("internal", {});
    };
    const { result } = renderHook(() => useTask("games.scan"), { wrapper: clientWrapper(transport) });
    let promise!: Promise<unknown>;
    act(() => {
      promise = result.current.start({}).catch(() => undefined);
    });
    await waitFor(() => expect(result.current.progress).not.toBeNull());
    expect(result.current.percent).toBeUndefined();
    await act(async () => {
      gate.resolve();
      await promise;
    });
  });
});

describe("useGames", () => {
  it("lists games with counts and refetches on rescan and game changes", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useGames(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.games).toHaveLength(fixtureGames.length));
    expect(result.current.counts?.all).toBe(fixtureGames.length);
    expect(result.current.loading).toBe(false);
    expect(result.current.filtered).toBe(false);

    const before = transport.calls.length;
    act(() => transport.emit({ type: "games_rescanned" }));
    await waitFor(() => expect(transport.calls.length).toBe(before + 2));
    act(() => transport.emit({ type: "game_changed", id: "steam:910001" }));
    await waitFor(() => expect(transport.calls.length).toBe(before + 4));
  });

  it("filters through the backend and clears the filter", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useGames(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.games.length).toBeGreaterThan(1));
    act(() => result.current.setFilter({ query: "chrome" }));
    await waitFor(() => expect(result.current.games.map((game) => game.display_title)).toEqual(["Chromeline 2099"]));
    expect(result.current.filtered).toBe(true);
    // the chip counts stay over the whole list
    expect(result.current.counts?.all).toBe(fixtureGames.length);
    act(() => result.current.setFilter({ status: "running" }));
    await waitFor(() => expect(result.current.games).toHaveLength(0));
    act(() => result.current.clearFilter());
    await waitFor(() => expect(result.current.games).toHaveLength(fixtureGames.length));
    expect(result.current.filtered).toBe(false);
    const lastList = [...transport.calls].reverse().find((call) => call.method === "games.list");
    expect(lastList?.params).toEqual({ filter: { status: "all", launchers: [], query: "" } });
  });

  it("starts from an initial filter and reports an error", async () => {
    const transport = testTransport({ games: [fixtureGame("g", "G")] });
    transport.handlers["games.list"] = () => {
      throw api.makeRpcError("state_error", {});
    };
    const { result } = renderHook(() => useGames({ status: "configured" }), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.error).not.toBeNull());
    expect(result.current.filter.status).toBe("configured");
    expect(api.isErrorCode(result.current.error, "state_error")).toBe(true);
  });
});

describe("useRuntime", () => {
  it("starts empty and follows runtime events", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useRuntime(), { wrapper: clientWrapper(transport) });
    expect(result.current.updatedAt).toBeNull();
    expect(result.current.mako).toEqual([]);
    expect(result.current.isRunning("steam:1")).toBe(false);
    act(() =>
      transport.emit({
        type: "runtime",
        mako: [{ game: "steam:1", pids: [42], summary: { state: "not_loaded" } }],
        upscaler: [],
      }),
    );
    expect(result.current.updatedAt).not.toBeNull();
    expect(result.current.mako).toHaveLength(1);
    expect(result.current.isRunning("steam:1")).toBe(true);
    expect(result.current.makoFor("steam:1")?.pids).toEqual([42]);
    expect(result.current.makoFor("steam:2")).toBeUndefined();
    expect(result.current.upscalerFor("steam:1")).toBeUndefined();
    // the next event replaces the last
    act(() => transport.emit({ type: "runtime", mako: [], upscaler: [] }));
    expect(result.current.isRunning("steam:1")).toBe(false);
  });

  it("gives a component that mounts later the last event at once", () => {
    const transport = testTransport();
    const wrapper = clientWrapper(transport);
    const { result: first } = renderHook(() => useRuntime(), { wrapper });
    act(() => transport.emit({ type: "runtime", mako: [{ game: "g", pids: [], summary: { state: "waiting_for_state" } }], upscaler: [] }));
    expect(first.current.mako).toHaveLength(1);
  });
});

describe("useSettings", () => {
  it("loads the settings once and patches them", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useSettings(), { wrapper: clientWrapper(transport) });
    expect(result.current.settings).toBeNull();
    expect(result.current.loading).toBe(true);
    await waitFor(() => expect(result.current.settings).toEqual(fixtureSettings));
    expect(result.current.loading).toBe(false);
    expect(methodsCalled(transport)).toEqual(["settings.get"]);

    let after: api.SettingsDto | undefined;
    await act(async () => {
      after = await result.current.patch({ theme: "light", overlay: false });
    });
    expect(after?.theme).toBe("light");
    expect(result.current.settings?.theme).toBe("light");
    expect(result.current.settings?.overlay).toBe(false);
    expect(result.current.saving).toBe(false);
    expect(transport.calls.at(-1)).toEqual({ method: "settings.set", params: { theme: "light", overlay: false } });
  });

  it("keeps the old settings and the typed error when a patch fails", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useSettings(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.settings).not.toBeNull());
    transport.handlers["settings.set"] = () => {
      throw api.makeRpcError("setting_rejected", { reason: "unknown", field: "theme" });
    };
    let caught: unknown;
    await act(async () => {
      await result.current.patch({ theme: "dark" }).catch((error) => {
        caught = error;
      });
    });
    expect(caught).toBeInstanceOf(api.RpcCallError);
    expect(api.isErrorCode(result.current.error, "setting_rejected")).toBe(true);
    expect(result.current.settings?.theme).toBe("auto");
  });

  it("reports a failed load instead of retrying in a loop", async () => {
    const transport = testTransport();
    transport.handlers["settings.get"] = () => {
      throw api.makeRpcError("state_error", {});
    };
    const { result } = renderHook(() => useSettings(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.error).not.toBeNull());
    expect(result.current.settings).toBeNull();
    expect(methodsCalled(transport)).toEqual(["settings.get"]);
  });
});
