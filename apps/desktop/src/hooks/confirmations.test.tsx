import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { api } from "@fgsa/ui";
import { clientWrapper, testTransport } from "../test/helpers";
import { runWithConfirmations, useConfirmations, type Confirmation } from "./useConfirmations";

const download: Confirmation = { kind: "download", components: [], total_bytes: 9_000_000 };
const lossy: Confirmation = { kind: "one_time_warning", key: "lossy", text_source: null };
const closeSteam: Confirmation = { kind: "close_steam" };

/** An `apply` that wants the given confirmations, in order, before it succeeds. */
function needing(...required: Confirmation[]) {
  const seen: Confirmation[][] = [];
  const attempt = async (given: Confirmation[]) => {
    seen.push(given);
    const next = required.find((wanted) => !given.some((have) => JSON.stringify(have) === JSON.stringify(wanted)));
    if (next) throw api.makeRpcError("needs_confirmation", { next });
    return "installed";
  };
  return { attempt, seen };
}

describe("runWithConfirmations", () => {
  it("succeeds at once when nothing needs confirming", async () => {
    const { attempt, seen } = needing();
    const ask = vi.fn();
    const outcome = await runWithConfirmations(attempt, ask);
    expect(outcome).toEqual({ status: "done", value: "installed", confirmations: [] });
    expect(ask).not.toHaveBeenCalled();
    expect(seen).toEqual([[]]);
  });

  it("asks each question in the order the backend gives and sends the answers back", async () => {
    const { attempt, seen } = needing(download, lossy, closeSteam);
    const asked: Array<[string, number]> = [];
    const outcome = await runWithConfirmations(attempt, (next, given) => {
      asked.push([next.kind, given.length]);
      return true;
    });
    expect(asked).toEqual([
      ["download", 0],
      ["one_time_warning", 1],
      ["close_steam", 2],
    ]);
    expect(seen.map((given) => given.length)).toEqual([0, 1, 2, 3]);
    expect(outcome).toEqual({ status: "done", value: "installed", confirmations: [download, lossy, closeSteam] });
  });

  it("stops when the user declines and reports which question", async () => {
    const { attempt, seen } = needing(download, lossy);
    const outcome = await runWithConfirmations(attempt, (next) => next.kind !== "one_time_warning");
    expect(outcome).toEqual({ status: "declined", declined: lossy, confirmations: [download] });
    expect(seen).toHaveLength(2);
  });

  it("awaits an asynchronous answer", async () => {
    const { attempt } = needing(download);
    const outcome = await runWithConfirmations(attempt, () => new Promise<boolean>((resolve) => setTimeout(() => resolve(true), 5)));
    expect(outcome.status).toBe("done");
  });

  it("throws any other error", async () => {
    const attempt = async () => {
      throw api.makeRpcError("game_running", { game: "steam:1" });
    };
    await expect(runWithConfirmations(attempt, () => true)).rejects.toMatchObject({ code: "game_running" });
  });

  it("throws instead of looping when the backend repeats an answered question", async () => {
    const attempt = async () => {
      throw api.makeRpcError("needs_confirmation", { next: download });
    };
    const ask = vi.fn(() => true);
    await expect(runWithConfirmations(attempt, ask)).rejects.toMatchObject({ code: "needs_confirmation" });
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it("starts from answers it already has", async () => {
    const { attempt, seen } = needing(download, lossy);
    const ask = vi.fn(() => true);
    const outcome = await runWithConfirmations(attempt, ask, { initial: [download] });
    expect(ask).toHaveBeenCalledTimes(1);
    expect(seen[0]).toEqual([download]);
    expect(outcome.status).toBe("done");
  });

  it("works with the real client: a rejected call becomes the next question", async () => {
    const transport = testTransport();
    transport.handlers["scaler.apply"] = (params) => {
      if (!params.confirmations.some((c) => c.kind === "download")) throw api.makeRpcError("needs_confirmation", { next: download });
      return { game: params.id } as unknown as api.ResultOf<"scaler.apply">;
    };
    const client = api.createClient(transport);
    const outcome = await runWithConfirmations(
      (confirmations) => client.task("scaler.apply", { id: "steam:1", backend: "fsr3" as never, confirmations }),
      () => true,
    );
    expect(outcome.status).toBe("done");
    expect(transport.calls).toHaveLength(2);
  });
});

describe("useConfirmations", () => {
  it("holds the pending question until answered, then goes on", async () => {
    const { result } = renderHook(() => useConfirmations(), { wrapper: clientWrapper(testTransport()) });
    const { attempt } = needing(download, lossy);
    let outcome!: Promise<unknown>;
    act(() => {
      outcome = result.current.run(attempt);
    });
    await waitFor(() => expect(result.current.pending).toEqual(download));
    act(() => result.current.answer(true));
    await waitFor(() => expect(result.current.pending).toEqual(lossy));
    expect(result.current.given).toEqual([download]);
    act(() => result.current.answer(true));
    await act(async () => {
      await expect(outcome).resolves.toEqual({ status: "done", value: "installed", confirmations: [download, lossy] });
    });
    expect(result.current.pending).toBeNull();
  });

  it("reports a declined question", async () => {
    const { result } = renderHook(() => useConfirmations(), { wrapper: clientWrapper(testTransport()) });
    const { attempt } = needing(closeSteam);
    let outcome!: Promise<unknown>;
    act(() => {
      outcome = result.current.run(attempt);
    });
    await waitFor(() => expect(result.current.pending).toEqual(closeSteam));
    act(() => result.current.answer(false));
    await act(async () => {
      await expect(outcome).resolves.toMatchObject({ status: "declined", declined: closeSteam });
    });
    expect(result.current.pending).toBeNull();
  });

  it("counts a run still waiting at unmount as declined", async () => {
    const { result, unmount } = renderHook(() => useConfirmations(), { wrapper: clientWrapper(testTransport()) });
    const { attempt } = needing(download);
    let outcome!: Promise<unknown>;
    act(() => {
      outcome = result.current.run(attempt);
    });
    await waitFor(() => expect(result.current.pending).not.toBeNull());
    unmount();
    await expect(outcome).resolves.toMatchObject({ status: "declined" });
  });
});
