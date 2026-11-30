// For a game found in two launchers: where launch settings are written, and a way to change it.

import { useEffect, useState } from "react";
import { api, Button, ExplainBox, Panel, Select, type SelectOption } from "@fgsa/ui";
import { useClient } from "../client";
import { useMessages } from "../messages";
import type { PanelProps } from "../panels/types";
import { Note, useDetailsError } from "./common";
import { useChangeFlow } from "../changeFlow";

type Change = api.ResultOf<"games.change_write_target">;

export function WriteTargetSection({ game, onChanged }: PanelProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useDetailsError();
  const flow = useChangeFlow(game.display_title);
  const target = game.write_target;
  const [choice, setChoice] = useState<string>(target?.source ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<Change | null>(null);

  useEffect(() => {
    if (target) setChoice(target.source);
  }, [target?.source]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!target || target.choices.length < 2) return null;

  const labelOf = (source: string) => {
    const badge = game.badges.find((entry) => entry.source === source);
    const kind = badge ? msg(`launcher.badge.${badge.kind}`) : source;
    return `${kind} · ${source}`;
  };
  const options: SelectOption[] = target.choices.map((source) => ({
    value: source,
    label: source === target.default_source ? `${labelOf(source)} (${msg("details.writeTarget.automatic")})` : labelOf(source),
  }));

  async function change() {
    if (!target) return;
    setBusy(true);
    setError(null);
    setResult(null);
    try {
      const outcome = await flow.guard(() => client.call("games.change_write_target", { id: game.id, target: choice }));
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

  const moved = result
    ? [
        ...(result.migration.mako_wrapper ? [msg("details.writeTarget.movedWrapper")] : []),
        ...(result.migration.dll_overrides.length > 0
          ? [msg("details.writeTarget.movedOverrides", { names: result.migration.dll_overrides.join(", ") })]
          : []),
      ]
    : [];

  return (
    <Panel title={msg("details.section.writeTarget")} icon="swap" data-testid="details-write-target">
      <ExplainBox icon="info">{msg("details.writeTarget.explain")}</ExplainBox>
      <p className="fgsa-det-line">
        {msg("common.valueOf", { label: msg("details.writeTarget.now"), value: "" })}
        <strong>{labelOf(target.source)}</strong>{" "}
        <span className="fgsa-det-muted">
          {target.user_chosen ? msg("details.writeTarget.chosenByYou") : msg("details.writeTarget.chosenAutomatically")}
        </span>
      </p>
      <div className="fgsa-det-row">
        <Select options={options} value={choice} onChange={setChoice} label={msg("details.writeTarget.label")} disabled={busy} />
        <Button
          variant="switch"
          size="sm"
          loading={busy}
          disabled={choice === target.source}
          disabledReason={choice === target.source ? msg("details.writeTarget.sameTarget") : undefined}
          onClick={() => void change()}
        >
          {msg("details.writeTarget.apply")}
        </Button>
      </div>
      {error ? <Note tone="error">{error}</Note> : null}
      {result ? (
        <Note tone="ok" testId="details-write-target-result">
          {msg("details.writeTarget.done", { target: labelOf(result.new) })}{" "}
          {moved.length > 0 ? moved.join(" ") : msg("details.writeTarget.movedNothing")}
        </Note>
      ) : null}
      {flow.dialog}
    </Panel>
  );
}
