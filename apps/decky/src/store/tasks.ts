// Long tasks (update everything, install MAKO Renderer, build HelixSR, change a game's upscaler) keep
// running in the backend whether or not the panel is open. Their state lives here, in a module-level
// store, so a panel that is opened again shows where the task is: the store listens to the backend's
// `progress` and `task_finished` events from the moment the plugin loads. A task the plugin did not
// start in this session (the plugin was reloaded while it ran) is adopted from its first event.

import { api } from "@fgsa/ui";
import { getClient } from "../backend/client";
import { createStore, useStore } from "./createStore";

/** The tasks the panel tracks, by what they do (only one of each runs at a time). */
export type TaskKind = "update_all" | "mako_install" | "helixsr_build" | "game";

export interface TaskProgress {
  stage: string;
  done: number;
  total: number;
  textKey: string;
  item: string | null;
}

export interface TaskState {
  kind: TaskKind;
  /** The method it runs. */
  method: api.TaskMethodName;
  status: "running" | "done" | "failed";
  /** The game a `game` task is about. */
  game: api.GameId | null;
  progress: TaskProgress | null;
  /** The error of a failed task (a task adopted from events has none). */
  error: api.RpcError | null;
  /** The answer of a finished task. */
  result: unknown;
  /** Started by an earlier run of the plugin (seen only through events). */
  adopted: boolean;
  startedAt: number;
}

export const tasksStore = createStore<Readonly<Partial<Record<TaskKind, TaskState>>>>({});

const KIND_OF_METHOD: Partial<Record<string, TaskKind>> = {
  "scaler.update_all": "update_all",
  "mako.install": "mako_install",
  "helixsr.build": "helixsr_build",
  "scaler.apply": "game",
  "scaler.update": "game",
  "scaler.repair": "game",
  "scaler.uninstall": "game",
};

/** Methods whose tasks are adopted from events (the others need their game, which events do not carry). */
const ADOPTED_METHODS = new Set(["scaler.update_all", "mako.install", "helixsr.build"]);

function methodOfTaskId(taskId: string): string {
  return taskId.split("#")[0] ?? taskId;
}

function patch(kind: TaskKind, change: (state: TaskState) => TaskState): void {
  tasksStore.set((all) => {
    const current = all[kind];
    return current ? { ...all, [kind]: change(current) } : all;
  });
}

let unsubscribe: (() => void) | null = null;

/** Starts listening to the backend's events (once). The plugin calls it when it loads. */
export function ensureTaskEvents(): void {
  if (unsubscribe) return;
  unsubscribe = getClient().subscribe((event) => {
    if (event.type === "progress") {
      const method = methodOfTaskId(event.task_id);
      const kind = KIND_OF_METHOD[method];
      if (!kind) return;
      const progress: TaskProgress = {
        stage: event.stage,
        done: event.done,
        total: event.total,
        textKey: event.text_key,
        item: event.item ?? null,
      };
      const current = tasksStore.get()[kind];
      if (current?.status === "running") {
        patch(kind, (state) => ({ ...state, progress }));
      } else if (ADOPTED_METHODS.has(method)) {
        tasksStore.set((all) => ({
          ...all,
          [kind]: {
            kind,
            method: method as api.TaskMethodName,
            status: "running",
            game: null,
            progress,
            error: null,
            result: null,
            adopted: true,
            startedAt: Date.now(),
          },
        }));
      }
    } else if (event.type === "task_finished") {
      const kind = KIND_OF_METHOD[methodOfTaskId(event.task_id)];
      const current = kind ? tasksStore.get()[kind] : undefined;
      if (kind && current?.adopted && current.status === "running") {
        patch(kind, (state) => ({ ...state, status: event.ok ? "done" : "failed" }));
        notifyFinished(kind, event.ok, null);
      }
    }
  });
}

/** Stops listening (tests). */
export function stopTaskEvents(): void {
  unsubscribe?.();
  unsubscribe = null;
}

// ---- tell the user when a task ends while the panel is closed ----------------------------------------

type Notifier = (kind: TaskKind, ok: boolean, game: api.GameId | null) => void;
let notifier: Notifier | null = null;

/** The plugin sets this to show a Steam toast when a task ends (HelixSR's build takes minutes). */
export function setTaskNotifier(next: Notifier | null): void {
  notifier = next;
}

function notifyFinished(kind: TaskKind, ok: boolean, game: api.GameId | null): void {
  try {
    notifier?.(kind, ok, game);
  } catch {
    // a toast that fails must not fail the task
  }
}

// ---- running a task ----------------------------------------------------------------------------

/** Thrown by `runTask` when a task of this kind is already running. */
export class TaskBusyError extends Error {
  constructor(readonly kind: TaskKind) {
    super(`a ${kind} task is already running`);
    this.name = "TaskBusyError";
  }
}

export function isRunning(kind: TaskKind): boolean {
  return tasksStore.get()[kind]?.status === "running";
}

/**
 * Runs `work` (a `client.task(...)` call) as the task of `kind`. Its progress events and its end are
 * recorded in the store; the promise gives the result or the error as `work` does.
 */
export async function runTask<T>(
  kind: TaskKind,
  method: api.TaskMethodName,
  work: () => Promise<T>,
  options: { game?: api.GameId; notify?: boolean } = {},
): Promise<T> {
  ensureTaskEvents();
  if (isRunning(kind)) throw new TaskBusyError(kind);
  tasksStore.set((all) => ({
    ...all,
    [kind]: {
      kind,
      method,
      status: "running",
      game: options.game ?? null,
      progress: null,
      error: null,
      result: null,
      adopted: false,
      startedAt: Date.now(),
    },
  }));
  try {
    const result = await work();
    patch(kind, (state) => ({ ...state, status: "done", result }));
    if (options.notify) notifyFinished(kind, true, options.game ?? null);
    return result;
  } catch (failure) {
    const error = failure instanceof api.RpcCallError ? failure : api.toRpcError(failure);
    patch(kind, (state) => ({ ...state, status: "failed", error }));
    if (options.notify) notifyFinished(kind, false, options.game ?? null);
    throw failure;
  }
}

/** Forgets a finished task (the user dismissed its result). */
export function dismissTask(kind: TaskKind): void {
  tasksStore.set((all) => {
    if (!all[kind] || all[kind]?.status === "running") return all;
    const { [kind]: _removed, ...rest } = all;
    return rest;
  });
}

/** Forgets every task (tests). */
export function resetTasks(): void {
  tasksStore.set({});
}

/** The state of one task kind. */
export function useTask(kind: TaskKind): TaskState | undefined {
  return useStore(tasksStore)[kind];
}

/** The percent of a task's progress (0 to 100), or `undefined` when it is not measured. */
export function percentOf(progress: TaskProgress | null): number | undefined {
  if (!progress || progress.total <= 0) return undefined;
  return Math.min(100, Math.max(0, (progress.done / progress.total) * 100));
}
