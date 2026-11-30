// The typed client of the backend RPC. Each app supplies its own `Transport` (Tauri `invoke` and
// events, or the Decky plugin's bridge); nothing here imports Tauri or Decky.
//
//   const api = createClient(transport);
//   const games = await api.call("games.list", { filter: { status: "all", launchers: [], query: "" } });
//   const summary = await api.task("games.scan", {}, (progress) => setProgress(progress));
//   api.on("game_changed", (event) => refetch(event.id));

import {
  methodInfo,
  type ErrorCode,
  type ErrorParams,
  type Event,
  type MethodName,
  type Methods,
  type RpcError,
  type TaskMethodName,
  type TypedRpcError,
} from "./methods.generated";

export type { ErrorCode, ErrorParams, Event, MethodName, Methods, RpcError, TaskMethodName, TypedRpcError };

/** The parameters of a method. */
export type ParamsOf<M extends MethodName> = Methods[M]["params"];
/** The result of a method. */
export type ResultOf<M extends MethodName> = Methods[M]["result"];

/** The arguments after the method name: the parameters may be left out when all of them are optional. */
export type CallArgs<M extends MethodName> = Record<never, never> extends ParamsOf<M>
  ? [params?: ParamsOf<M>]
  : [params: ParamsOf<M>];

/** The parameters of a task method without the `task_id` the client adds. */
export type TaskParamsOf<M extends TaskMethodName> = Omit<ParamsOf<M>, "task_id">;

/** One kind of event, by its `type` tag. */
export type EventOf<T extends Event["type"]> = Extract<Event, { type: T }>;

/** A `progress` event. */
export type ProgressEvent = EventOf<"progress">;

/** How the client reaches the backend. */
export interface Transport {
  /** Sends a call and resolves with its result; rejects with an `RpcError` (or anything else for a transport failure). */
  call(method: string, params: unknown): Promise<unknown>;
  /** Registers an event handler; returns the function that removes it. */
  subscribe(handler: (event: Event) => void): () => void;
}

/** The typed client. */
export interface Client {
  /** Calls a method and resolves with its typed result; rejects with an `RpcCallError`. */
  call<M extends MethodName>(method: M, ...args: CallArgs<M>): Promise<ResultOf<M>>;
  /**
   * Calls a long-running method under a fresh task id and passes the `progress` events of that
   * task to `onProgress` until the call ends.
   */
  task<M extends TaskMethodName>(
    method: M,
    params: TaskParamsOf<M>,
    onProgress?: (event: ProgressEvent) => void,
  ): Promise<ResultOf<M>>;
  /** Subscribes to one kind of event; returns the function that removes the handler. */
  on<T extends Event["type"]>(type: T, handler: (event: EventOf<T>) => void): () => void;
  /** Subscribes to every event; returns the function that removes the handler. */
  subscribe(handler: (event: Event) => void): () => void;
}

// ---- errors ------------------------------------------------------------------------------------

/** True for the error object the backend sends (`RpcError`). */
export function isRpcError(value: unknown): value is RpcError {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.code === "string" &&
    typeof candidate.message_key === "string" &&
    typeof candidate.params === "object" &&
    candidate.params !== null
  );
}

/** Builds an `RpcError` (for mocks and tests). */
export function makeRpcError<C extends ErrorCode>(code: C, params: ErrorParams[C], detail?: string): TypedRpcError {
  const error = { code, params, message_key: `error.${code}`, ...(detail === undefined ? {} : { detail }) };
  return error as TypedRpcError;
}

/** True when the error has this code; narrows `params` to the code's shape. */
export function isErrorCode<C extends ErrorCode>(
  error: unknown,
  code: C,
): error is { code: C; params: ErrorParams[C]; message_key: string; detail?: string } {
  return (isRpcError(error) || error instanceof RpcCallError) && error.code === code;
}

/** What a rejected call throws. It carries the backend's error. */
export class RpcCallError extends Error implements RpcError {
  readonly code: string;
  readonly params: Record<string, unknown>;
  readonly message_key: string;
  readonly detail?: string;
  /** The method that failed. */
  readonly method: string;

  constructor(error: RpcError, method: string) {
    super(`${method}: ${error.code}${error.detail ? ` (${error.detail})` : ""}`);
    this.name = "RpcCallError";
    this.code = error.code;
    this.params = error.params;
    this.message_key = error.message_key;
    if (error.detail !== undefined) this.detail = error.detail;
    this.method = method;
  }
}

/** Turns whatever a transport rejected with into an `RpcError`: the backend's own, a JSON-RPC error carrying one in `data`, or `internal`. */
export function toRpcError(failure: unknown): RpcError {
  if (isRpcError(failure)) return failure;
  if (typeof failure === "object" && failure !== null) {
    const data = (failure as { data?: unknown }).data;
    if (isRpcError(data)) return data;
  }
  const detail = failure instanceof Error ? failure.message : String(failure);
  return { code: "internal", params: {}, message_key: "error.internal", detail };
}

// ---- the client --------------------------------------------------------------------------------

let taskCounter = 0;

/** A task id that is unique in this page. */
export function newTaskId(method: string): string {
  taskCounter += 1;
  return `${method}#${taskCounter}-${Date.now().toString(36)}`;
}

/** Wraps a transport in the typed client. */
export function createClient(transport: Transport): Client {
  async function call<M extends MethodName>(method: M, ...args: CallArgs<M>): Promise<ResultOf<M>> {
    try {
      const result = await transport.call(method, args[0] ?? {});
      return result as ResultOf<M>;
    } catch (failure) {
      throw new RpcCallError(toRpcError(failure), method);
    }
  }

  const subscribe = (handler: (event: Event) => void) => transport.subscribe(handler);

  return {
    call,
    subscribe,
    on(type, handler) {
      return subscribe((event) => {
        if (event.type === type) handler(event as EventOf<typeof type>);
      });
    },
    async task(method, params, onProgress) {
      if (!methodInfo[method].longRunning) {
        throw new RpcCallError(
          { code: "invalid_params", params: { field: "method" }, message_key: "error.invalid_params", detail: `${method} is not a task` },
          method,
        );
      }
      const taskId = newTaskId(method);
      const stop = onProgress
        ? subscribe((event) => {
            if (event.type === "progress" && event.task_id === taskId) onProgress(event);
          })
        : undefined;
      try {
        const withId = { ...params, task_id: taskId } as ParamsOf<typeof method>;
        return await (call as (m: MethodName, p: unknown) => Promise<ResultOf<typeof method>>)(method, withId);
      } finally {
        stop?.();
      }
    },
  };
}

// ---- a transport for tests ---------------------------------------------------------------------

/** What a mock answers per method. A handler may throw (or reject with) an `RpcError`. */
export type MockHandlers = {
  [M in MethodName]?: (params: ParamsOf<M>) => ResultOf<M> | Promise<ResultOf<M>>;
};

/** A transport that answers from handlers and records the calls. */
export interface MockTransport extends Transport {
  /** Every call made, in order. */
  readonly calls: ReadonlyArray<{ method: string; params: unknown }>;
  /** Handlers by method name; replace or add them while a test runs. */
  handlers: MockHandlers;
  /** Delivers an event to the subscribers. */
  emit(event: Event): void;
  /** Number of event handlers subscribed now. */
  readonly subscriberCount: number;
}

/** A transport for UI tests: unknown methods fail with `method_not_found`. */
export function mockTransport(handlers: MockHandlers = {}): MockTransport {
  const calls: Array<{ method: string; params: unknown }> = [];
  const subscribers = new Set<(event: Event) => void>();
  const transport: MockTransport = {
    calls,
    handlers,
    get subscriberCount() {
      return subscribers.size;
    },
    async call(method, params) {
      calls.push({ method, params });
      const handler = (transport.handlers as Record<string, ((params: unknown) => unknown) | undefined>)[method];
      if (!handler) {
        throw makeRpcError("method_not_found", { method });
      }
      return await handler(params);
    },
    subscribe(handler) {
      subscribers.add(handler);
      return () => {
        subscribers.delete(handler);
      };
    },
    emit(event) {
      for (const handler of [...subscribers]) handler(event);
    },
  };
  return transport;
}
