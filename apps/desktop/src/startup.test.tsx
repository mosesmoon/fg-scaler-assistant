import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { api } from "@fgsa/ui";
import { scanAndSync, useStartup } from "./startup";
import { clientWrapper, deferred, methodsCalled, testTransport } from "./test/helpers";

describe("the start-up sequence", () => {
  it("reads the settings, then scans (a task), then syncs MAKO, in that order", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useStartup(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.phase).toBe("ready"));
    expect(methodsCalled(transport)).toEqual(["settings.get", "games.scan", "mako.sync"]);
    // the scan is a task: it carries a task id
    expect(transport.calls[1]?.params).toMatchObject({ task_id: expect.stringMatching(/^games\.scan#/) });
    expect(result.current.summary?.scanned).toBe(true);
    expect(result.current.scanError).toBeNull();
    expect(result.current.scanning).toBe(false);
  });

  it("walks through the phases and exposes the scan's progress", async () => {
    const transport = testTransport();
    const gate = deferred();
    const syncGate = deferred();
    const phases: string[] = [];
    transport.handlers["mako.sync"] = async () => {
      await syncGate.promise;
      return [];
    };
    transport.handlers["games.scan"] = async (params) => {
      transport.emit({ type: "progress", task_id: params.task_id, stage: "steam", done: 40, total: 100, text_key: "progress.games.scan.steam" });
      await gate.promise;
      return { scanned: true, scanned_at: 1, counts: { all: 0, configured: 0, not_configured: 0, needs_attention: 0, running: 0, steam: 0, heroic: 0, lutris: 0 }, launchers: [], foreign_games: 0, mako_installed: true, warnings: [], mako_sync: [] };
    };
    const { result } = renderHook(
      () => {
        const startup = useStartup();
        if (phases.at(-1) !== startup.phase) phases.push(startup.phase);
        return startup;
      },
      { wrapper: clientWrapper(transport) },
    );
    await waitFor(() => expect(result.current.percent).toBe(40));
    expect(result.current.phase).toBe("scan");
    expect(result.current.scanning).toBe(true);
    await act(async () => {
      gate.resolve();
    });
    await waitFor(() => expect(result.current.phase).toBe("sync"));
    expect(result.current.scanning).toBe(true);
    await act(async () => {
      syncGate.resolve();
    });
    await waitFor(() => expect(result.current.phase).toBe("ready"));
    expect(phases).toEqual(["settings", "scan", "sync", "ready"]);
  });

  it("does not scan when the settings cannot be read, and can try again", async () => {
    const transport = testTransport();
    let broken = true;
    const original = transport.handlers["settings.get"];
    transport.handlers["settings.get"] = (params) => {
      if (broken) throw api.makeRpcError("state_error", {});
      return original?.(params) as api.ResultOf<"settings.get">;
    };
    const { result } = renderHook(() => useStartup(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.phase).toBe("fatal"));
    expect(methodsCalled(transport)).toEqual(["settings.get"]);
    broken = false;
    await act(async () => {
      await result.current.retry();
    });
    expect(result.current.phase).toBe("ready");
    expect(methodsCalled(transport)).toEqual(["settings.get", "settings.get", "games.scan", "mako.sync"]);
  });

  it("goes on to the app when the scan fails, and reports it", async () => {
    const transport = testTransport();
    transport.handlers["games.scan"] = () => {
      throw api.makeRpcError("steam_not_found", {});
    };
    const { result } = renderHook(() => useStartup(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.phase).toBe("ready"));
    expect(api.isErrorCode(result.current.scanError, "steam_not_found")).toBe(true);
    expect(result.current.summary).toBeNull();
    // no MAKO sync after a scan that did not happen
    expect(methodsCalled(transport)).toEqual(["settings.get", "games.scan"]);
  });

  it("keeps the scan's summary when only the sync fails", async () => {
    const transport = testTransport();
    transport.handlers["mako.sync"] = () => {
      throw api.makeRpcError("mako_config_invalid", { reason: "x" });
    };
    const { result } = renderHook(() => useStartup(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.phase).toBe("ready"));
    expect(result.current.summary?.scanned).toBe(true);
    expect(result.current.scanError).toBeNull();
    expect(api.isErrorCode(result.current.syncError, "mako_config_invalid")).toBe(true);
  });

  it("rescan runs the scan and the sync again and keeps the old summary if the scan fails", async () => {
    const transport = testTransport();
    const { result } = renderHook(() => useStartup(), { wrapper: clientWrapper(transport) });
    await waitFor(() => expect(result.current.phase).toBe("ready"));
    await act(async () => {
      await result.current.rescan();
    });
    expect(methodsCalled(transport)).toEqual(["settings.get", "games.scan", "mako.sync", "games.scan", "mako.sync"]);
    transport.handlers["games.scan"] = () => {
      throw api.makeRpcError("busy", { running: "mako.install" });
    };
    await act(async () => {
      await result.current.rescan();
    });
    expect(api.isErrorCode(result.current.scanError, "busy")).toBe(true);
    expect(result.current.summary?.scanned).toBe(true);
  });

  it("does nothing while disabled", async () => {
    const transport = testTransport();
    renderHook(() => useStartup(false), { wrapper: clientWrapper(transport) });
    await act(async () => {
      await Promise.resolve();
    });
    expect(transport.calls).toHaveLength(0);
  });
});

describe("scanAndSync", () => {
  it("never rejects and says which part failed", async () => {
    const transport = testTransport();
    transport.handlers["games.scan"] = () => {
      throw api.makeRpcError("internal", {});
    };
    const outcome = await scanAndSync(api.createClient(transport));
    expect(outcome.scanError?.code).toBe("internal");
    expect(outcome.summary).toBeNull();
  });
});
