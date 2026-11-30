import { useEffect, useRef, useState } from "react";
import { api, useI18n, type LogEntry, type Translator } from "@fgsa/ui";
import { useClient } from "../client";
import { errorMessage } from "../errors";
import { lookupMessage } from "../messages";

type LogEvent = api.EventOf<"log">;

/** How many entries the drawer keeps. */
export const MAX_LOG_ENTRIES = 200;

function pad(n: number): string {
  return n.toString().padStart(2, "0");
}

/** `12:04:31`. */
export function clockTime(date: Date): string {
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/** `log.games.scan.ok` -> `games.scan`. */
function methodOf(key: string): string {
  return key.replace(/^log\./, "").replace(/\.(ok|failed)$/, "");
}

/**
 * The drawer entry for a `log` event. The text is the translation of the event's key with its
 * params; keys the dictionaries do not have yet read "<method> done" / "<method> failed (<code>)".
 * `titleOf` turns a game id into its name.
 */
export function formatLogEntry(
  event: LogEvent,
  id: string,
  now: Date,
  i18n: Pick<Translator, "td" | "has" | "language">,
  titleOf: (game: string) => string | undefined = () => undefined,
): LogEntry {
  const game = typeof event.params.game === "string" ? event.params.game : undefined;
  const code = typeof event.params.code === "string" ? event.params.code : undefined;
  const failed = event.level === "error";
  const params = { ...event.params, game: game ? (titleOf(game) ?? game) : undefined };
  let message: string;
  if (i18n.has(event.key)) message = i18n.td(event.key, params as Record<string, string>);
  else {
    message =
      lookupMessage(i18n.language, failed ? "log.generic.failed" : "log.generic.ok", { method: methodOf(event.key), code: code ?? "" }) ??
      event.key;
  }
  return {
    id,
    time: clockTime(now),
    ...(game ? { game: titleOf(game) ?? game } : {}),
    message,
    ...(code ? { detail: code } : {}),
    level: failed ? "error" : "info",
  };
}

/** The entry for an error that is not a backend log event (a failed start-up step, for instance). */
export function errorLogEntry(error: unknown, id: string, now: Date, i18n: Pick<Translator, "td" | "has" | "language">): LogEntry {
  const rpc = error instanceof api.RpcCallError ? error : api.toRpcError(error);
  return {
    id,
    time: clockTime(now),
    message: errorMessage(error, i18n),
    ...(rpc.detail ? { detail: rpc.detail } : { detail: rpc.code }),
    level: "error",
  };
}

/** The activity log: every `log` event of the backend, newest last, at most [`MAX_LOG_ENTRIES`]. */
export function useActivityLog(titleOf?: (game: string) => string | undefined): LogEntry[] {
  const client = useClient();
  const i18n = useI18n();
  const [entries, setEntries] = useState<LogEntry[]>([]);
  const counter = useRef(0);
  const titleRef = useRef(titleOf);
  titleRef.current = titleOf;
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  useEffect(
    () =>
      client.on("log", (event) => {
        counter.current += 1;
        const entry = formatLogEntry(event, `log-${counter.current}`, new Date(), i18nRef.current, titleRef.current);
        setEntries((previous) => [...previous, entry].slice(-MAX_LOG_ENTRIES));
      }),
    [client],
  );
  return entries;
}
