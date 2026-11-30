// Other tools' installs found in this game, and "take over".

import { useState } from "react";
import { api, backendLabel, Button, ConfirmDialog, KeyValueList, Panel, useI18n } from "@fgsa/ui";
import { useClient } from "../client";
import { useMessages } from "../messages";
import type { PanelProps } from "../panels/types";
import { Help, Note, useDetailsError } from "./common";
import { useChangeFlow } from "../changeFlow";

type Result = api.ResultOf<"tools.takeover">;

export function ForeignSection({ game, onChanged }: PanelProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useDetailsError();
  const flow = useChangeFlow(game.display_title);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<Result | null>(null);

  if (game.foreign.length === 0 && result === null) return null;
  const tools = [...new Set(game.foreign.map((entry) => msg(`foreign.${entry.tool}`)))].join(msg("common.listSeparator"));

  async function takeOver() {
    setAsking(false);
    setBusy(true);
    setError(null);
    try {
      const outcome = await flow.guard(() => client.call("tools.takeover", { id: game.id }));
      if (outcome.status === "done") {
        setResult(outcome.value);
        onChanged();
      }
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel title={msg("details.section.foreign")} icon="swap" data-testid="details-foreign">
      {game.foreign.length > 0 ? (
        <>
          <ul className="fgsa-det-plain-list">
            {game.foreign.map((entry) => (
              <li key={`${entry.tool}:${entry.dir}`} className="fgsa-det-foreign">
                <strong>{msg(`foreign.${entry.tool}`)}</strong> · {msg(`details.foreignKind.${entry.install}`)}
                {entry.confidence === "low" ? <span className="fgsa-det-muted"> · {msg("details.foreign.lowConfidence")}</span> : null}
                {entry.proxy_dll ? <span className="fgsa-mono"> · {entry.proxy_dll}</span> : null}
                <div className="fgsa-mono fgsa-det-path">{entry.dir}</div>
              </li>
            ))}
          </ul>
          <Help>{msg("details.foreign.help")}</Help>
          <div className="fgsa-det-actions">
            <Button variant="switch" size="sm" loading={busy} onClick={() => setAsking(true)}>
              {msg("action.takeOver")}
            </Button>
          </div>
        </>
      ) : null}
      {error ? <Note tone="error">{error}</Note> : null}
      {result ? <TakeoverReport result={result} /> : null}
      <ConfirmDialog
        open={asking}
        tone="consent"
        title={msg("dialog.takeOver.title", { tool: tools })}
        onClose={() => setAsking(false)}
        actions={[
          { label: msg("dialog.takeOver.notNow"), onClick: () => setAsking(false) },
          { label: msg("dialog.takeOver.confirm"), variant: "switch", default: true, onClick: () => void takeOver() },
        ]}
      >
        <p>{msg("details.foreign.confirmBody")}</p>
      </ConfirmDialog>
      {flow.dialog}
    </Panel>
  );
}

function TakeoverReport({ result }: { result: Result }) {
  const msg = useMessages();
  const i18n = useI18n();
  return (
    <div className="fgsa-det-report" data-testid="details-takeover-result">
      <Note tone="ok">{msg("details.foreign.done", { tool: msg(`foreign.${result.tool}`) })}</Note>
      <ul className="fgsa-det-plain-list">
        <li>{msg("details.foreign.moved", { count: result.moved.length })}</li>
        {result.ini_restored.length > 0 ? <li>{msg("details.foreign.iniRestored", { keys: result.ini_restored.join(", ") })}</li> : null}
        {result.launch_removed.length > 0 ? <li>{msg("details.foreign.launchRemoved", { count: result.launch_removed.length })}</li> : null}
        {result.left_in_place.length > 0 ? (
          <li>
            {msg("details.foreign.leftInPlace", { count: result.left_in_place.length })}
            <ul className="fgsa-det-plain-list fgsa-mono">
              {result.left_in_place.map((path) => (
                <li key={path}>{path}</li>
              ))}
            </ul>
          </li>
        ) : null}
        {result.suggested ? <li>{msg("details.foreign.suggested", { backend: backendLabel(i18n.td, i18n.has, result.suggested) })}</li> : null}
      </ul>
      {result.manual_steps.length > 0 ? (
        <div data-testid="details-takeover-manual">
          <Note tone="warn">{msg("details.foreign.manualTitle")}</Note>
          <Help>{msg("details.foreign.manualBody")}</Help>
          <KeyValueList
            rows={result.manual_steps.map((step) => ({
              key: msg("details.foreign.manualRemove"),
              value: step.text,
              mono: true,
              copy: true,
            }))}
          />
        </div>
      ) : null}
    </div>
  );
}
