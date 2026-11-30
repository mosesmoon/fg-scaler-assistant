import { act, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { TaskProgressRow } from "../panel/TaskProgress";
import { installBackend } from "../test/fixtures";
import { dismissTask, ensureTaskEvents, runTask, setTaskNotifier, tasksStore, TaskBusyError } from "./tasks";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const progress = (taskId: string, done: number, total: number, textKey = "progress.helixsr.release", item?: string) => ({
  type: "progress" as const,
  task_id: taskId,
  stage: "release",
  done,
  total,
  text_key: textKey,
  ...(item ? { item } : {}),
});

describe("the task store", () => {
  it("records the progress events of a running task and its end", async () => {
    const transport = installBackend();
    const work = deferred<string>();
    const run = runTask("helixsr_build", "helixsr.build", () => work.promise);
    expect(tasksStore.get().helixsr_build?.status).toBe("running");
    act(() => transport.emit(progress("helixsr.build#1-abc", 30, 100)));
    expect(tasksStore.get().helixsr_build?.progress).toMatchObject({ done: 30, total: 100, textKey: "progress.helixsr.release" });
    work.resolve("built");
    expect(await run).toBe("built");
    expect(tasksStore.get().helixsr_build).toMatchObject({ status: "done", result: "built" });
  });

  it("records a failure with its error and rethrows", async () => {
    installBackend();
    const failure = { code: "download_failed", params: {}, message_key: "error.download_failed" };
    await expect(runTask("mako_install", "mako.install", () => Promise.reject(failure))).rejects.toBe(failure);
    expect(tasksStore.get().mako_install).toMatchObject({ status: "failed", error: { code: "download_failed" } });
  });

  it("refuses a second task of the same kind while one runs", async () => {
    installBackend();
    const work = deferred<void>();
    const first = runTask("update_all", "scaler.update_all", () => work.promise);
    await expect(runTask("update_all", "scaler.update_all", async () => undefined)).rejects.toBeInstanceOf(TaskBusyError);
    work.resolve();
    await first;
  });

  it("tells the notifier when a task that asked for it ends", async () => {
    installBackend();
    const notifier = vi.fn();
    setTaskNotifier(notifier);
    await runTask("helixsr_build", "helixsr.build", async () => 1, { notify: true });
    await runTask("mako_install", "mako.install", async () => 1);
    expect(notifier).toHaveBeenCalledTimes(1);
    expect(notifier).toHaveBeenCalledWith("helixsr_build", true, null);
  });

  it("forgets a finished task when dismissed, never a running one", async () => {
    installBackend();
    const work = deferred<void>();
    const run = runTask("helixsr_build", "helixsr.build", () => work.promise);
    dismissTask("helixsr_build");
    expect(tasksStore.get().helixsr_build).toBeDefined();
    work.resolve();
    await run;
    dismissTask("helixsr_build");
    expect(tasksStore.get().helixsr_build).toBeUndefined();
  });
});

describe("a task seen only through events (the plugin was reloaded while it ran)", () => {
  it("is adopted from its first progress event and ends with task_finished", () => {
    const transport = installBackend();
    ensureTaskEvents();
    act(() => transport.emit(progress("helixsr.build#7-zz", 10, 100)));
    expect(tasksStore.get().helixsr_build).toMatchObject({ status: "running", adopted: true, progress: { done: 10 } });
    const notifier = vi.fn();
    setTaskNotifier(notifier);
    act(() => transport.emit({ type: "task_finished", task_id: "helixsr.build#7-zz", ok: true }));
    expect(tasksStore.get().helixsr_build?.status).toBe("done");
    expect(notifier).toHaveBeenCalledWith("helixsr_build", true, null);
  });

  it("does not invent a task for a method the panel does not track", () => {
    const transport = installBackend();
    ensureTaskEvents();
    act(() => transport.emit(progress("games.scan#1-a", 1, 2)));
    expect(tasksStore.get()).toEqual({});
  });
});

describe("a panel that is closed and opened again", () => {
  function Probe() {
    return <TaskProgressRow kind="helixsr_build" />;
  }

  it("shows where a running task is, from the store and not from component state", async () => {
    const transport = installBackend();
    const work = deferred<void>();
    const run = runTask("helixsr_build", "helixsr.build", () => work.promise);

    const first = render(<Probe />);
    act(() => transport.emit(progress("helixsr.build#1-a", 20, 100, "progress.helixsr.build", "Compiling shaders 20%")));
    expect(screen.getByText("Compiling shaders 20%", { selector: "div" })).toBeInTheDocument();
    first.unmount(); // the Quick Access menu is closed

    act(() => transport.emit(progress("helixsr.build#1-a", 65, 100, "progress.helixsr.build", "Compiling shaders 65%"))); // while closed
    render(<Probe />); // opened again
    expect(screen.getAllByText("Compiling shaders 65%").length).toBeGreaterThan(0);
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "65");

    work.resolve();
    await act(async () => {
      await run;
    });
    expect(screen.queryByTestId("task-helixsr_build")).toBeNull();
  });

  it("shows a task that finished while the panel was closed", async () => {
    installBackend();
    await runTask("helixsr_build", "helixsr.build", async () => "ok");
    expect(tasksStore.get().helixsr_build?.status).toBe("done");
  });
});
