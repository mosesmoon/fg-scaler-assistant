// The logs tab: the end of OptiScaler.log and helixsr.log, with a refresh that runs by itself
// while the game runs and the tab is in view.

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, Button, EmptyState, Icon, Panel, Segmented, Spinner, Tag } from "@fgsa/ui";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
import { openPath } from "../platform";
import type { PanelProps } from "../panels/types";
import { gameTriggers, Note, useDetailsError } from "./common";
import { baseName, logLines, textKiB } from "./format";
import "./details.css";

type Which = "opti_scaler" | "helix_sr";

/** How often a running game's log is read again (tests lower it). */
export const logTiming = { refreshMs: 4000 };

const FILE: Record<Which, string> = { opti_scaler: "OptiScaler.log", helix_sr: "helixsr.log" };

/** True while the page is visible and no ancestor of `element` is hidden (a tab that is not shown). */
function inView(element: HTMLElement | null): boolean {
  return document.visibilityState !== "hidden" && !element?.closest("[hidden]");
}

export function LogView({ game }: PanelProps) {
  const msg = useMessages();
  const errorText = useDetailsError();
  const root = useRef<HTMLDivElement>(null);
  const triggers = gameTriggers(game.id);
  const opti = useRpc("scaler.log", { id: game.id, which: "opti_scaler" }, { refetchOn: triggers });
  const helix = useRpc("scaler.log", { id: game.id, which: "helix_sr" }, { refetchOn: triggers });
  const [chosen, setChosen] = useState<Which | null>(null);
  const [copied, setCopied] = useState(false);

  const logs: Array<{ which: Which; text: api.ResultOf<"scaler.log"> }> = [];
  if (opti.data) logs.push({ which: "opti_scaler", text: opti.data });
  if (helix.data) logs.push({ which: "helix_sr", text: helix.data });
  const preferred: Which = game.upscaling.kind === "helix_sr" ? "helix_sr" : "opti_scaler";
  const selected = logs.find((log) => log.which === chosen) ?? logs.find((log) => log.which === preferred) ?? logs[0];

  const refetchBoth = useCallback(async () => {
    await Promise.all([opti.refetch(), helix.refetch()]);
  }, [opti.refetch, helix.refetch]); // eslint-disable-line react-hooks/exhaustive-deps

  // A running game keeps writing: read again every few seconds while this tab is in view.
  useEffect(() => {
    if (!game.running) return undefined;
    const timer = setInterval(() => {
      if (inView(root.current)) void refetchBoth();
    }, logTiming.refreshMs);
    return () => clearInterval(timer);
  }, [game.running, refetchBoth]);

  const loading = (opti.loading || helix.loading) && logs.length === 0;
  const failed = opti.error && helix.error && logs.length === 0 ? opti.error : null;
  const refreshing = opti.fetching || helix.fetching;

  return (
    <div ref={root} className="fgsa-logs" data-testid="panel-logs" data-game={game.id} role="region" aria-label={msg("logs.panel.name")}>
      {loading ? (
        <p className="fgsa-det-muted fgsa-det-waiting">
          <Spinner size="sm" decorative /> {msg("common.loading")}
        </p>
      ) : failed ? (
        <Note tone="error">{errorText(failed)}</Note>
      ) : !selected ? (
        <EmptyState
          icon="list"
          title={msg("logs.empty.title")}
          body={msg("logs.empty.body")}
          data-testid="logs-empty"
          actions={
            <Button size="sm" icon="refresh" loading={refreshing} onClick={() => void refetchBoth()}>
              {msg("logs.refresh")}
            </Button>
          }
        />
      ) : (
        <Panel>
          <div className="fgsa-logs__head">
            {logs.length > 1 ? (
              <Segmented<Which>
                variant="crystal"
                label={msg("logs.which")}
                value={selected.which}
                onChange={setChosen}
                options={logs.map((log) => ({ value: log.which, label: FILE[log.which] }))}
              />
            ) : (
              <h4 className="fgsa-logs__title fgsa-mono">{FILE[selected.which]}</h4>
            )}
            <div className="fgsa-det-actions fgsa-logs__buttons">
              <Button size="sm" icon="refresh" loading={refreshing} onClick={() => void refetchBoth()}>
                {msg("logs.refresh")}
              </Button>
              <Button
                size="sm"
                icon={copied ? "check" : "copy"}
                onClick={() => {
                  void navigator.clipboard?.writeText(selected.text?.text ?? "").then(
                    () => {
                      setCopied(true);
                      setTimeout(() => setCopied(false), 1500);
                    },
                    () => undefined,
                  );
                }}
              >
                {copied ? msg("action.copied") : msg("action.copy")}
              </Button>
              <Button size="sm" icon="folder" onClick={() => selected.text && void openPath(selected.text.path, true)}>
                {msg("logs.openLocation")}
              </Button>
            </div>
          </div>
          {selected.text ? <LogBody which={selected.which} text={selected.text} running={game.running} /> : null}
        </Panel>
      )}
    </div>
  );
}

function LogBody(props: { which: Which; text: NonNullable<api.ResultOf<"scaler.log">>; running: boolean }) {
  const msg = useMessages();
  const { text, which } = props;
  // `helixsr.log` comes with the backend's typed summary; its problem lines are the ones marked.
  const summary = which === "helix_sr" ? (text.summary ?? null) : null;
  const lines = useMemo(() => logLines(text.text, summary ? summary.problems.map((problem) => problem.line) : undefined), [text.text, summary]);
  const scroller = useRef<HTMLPreElement>(null);
  const stick = useRef(true);

  // Keep the end of the log in view while it grows, unless the user scrolled up.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [text.text]);

  return (
    <>
      <p className="fgsa-det-path fgsa-mono" data-testid="logs-path">
        {text.path}
      </p>
      {text.truncated ? (
        <p className="fgsa-det-help" data-testid="logs-truncated">
          <Icon name="info" size="sm" /> {msg("logs.truncated", { kib: textKiB(text.text) })}
        </p>
      ) : null}
      {summary ? (
        <div className="fgsa-logs__summary" data-testid="logs-summary">
          <div className="fgsa-logs__chips">
            {summary.version ? <Tag kind="neutral" label={msg("logs.summary.version", { version: summary.version })} /> : null}
            {summary.wave_size ? <Tag kind="neutral" label={msg("logs.summary.wave", { lanes: summary.wave_size })} /> : null}
            <Tag
              kind="neutral"
              label={summary.problems.length === 0 ? msg("logs.summary.noProblems") : msg("logs.summary.problems", { count: summary.problems.length })}
            />
          </div>
          {summary.problems.length > 0 ? (
            <ul className="fgsa-logs__problems" aria-label={msg("logs.summary.problemsLabel")}>
              {summary.problems.map((problem) => (
                <li key={problem.line}>
                  <Icon name="warn" size="sm" />
                  <span className="fgsa-mono">{problem.line}</span>
                </li>
              ))}
            </ul>
          ) : null}
        </div>
      ) : null}
      <pre
        ref={scroller}
        className="fgsa-logs__text fgsa-mono"
        tabIndex={0}
        aria-label={msg("logs.textLabel", { file: baseName(text.path) })}
        onScroll={(event) => {
          const el = event.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
      >
        {lines.map((line, index) => (
          <span key={index} className={line.problem ? "fgsa-logs__line is-problem" : "fgsa-logs__line"}>
            {line.problem ? <span className="fgsa-sr-only">{msg("logs.problemMarker")} </span> : null}
            {line.text}
          </span>
        ))}
      </pre>
      {props.running ? <p className="fgsa-det-help">{msg("logs.autoRefresh")}</p> : null}
    </>
  );
}
