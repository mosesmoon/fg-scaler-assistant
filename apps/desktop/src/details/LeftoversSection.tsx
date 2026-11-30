// Files other tools left in the game folder, and moving the safe ones to the trash.

import { useState } from "react";
import { api, Button, Checkbox, Panel, Tag } from "@fgsa/ui";
import { useClient } from "../client";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
import type { PanelProps } from "../panels/types";
import { gameTriggers, Help, Note, useDetailsError } from "./common";

type Removal = api.ResultOf<"tools.remove_leftovers">;

export function LeftoversSection({ game, onChanged }: PanelProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useDetailsError();
  const leftovers = useRpc("tools.leftovers", { id: game.id }, { refetchOn: gameTriggers(game.id) });
  /** Safe items are selected until the user clears them. */
  const [cleared, setCleared] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [removal, setRemoval] = useState<Removal | null>(null);

  const items = leftovers.data ?? [];
  if (items.length === 0 && removal === null && !leftovers.error) return null;

  const selected = items.filter((item) => item.safe_to_delete && !cleared.has(item.path)).map((item) => item.path);

  async function remove() {
    setBusy(true);
    setError(null);
    setRemoval(null);
    try {
      const outcome = await client.call("tools.remove_leftovers", { id: game.id, paths: selected });
      setRemoval(outcome);
      setCleared(new Set());
      await leftovers.refetch();
      onChanged();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel title={msg("details.section.leftovers")} icon="broom" data-testid="details-leftovers">
      {leftovers.error && items.length === 0 ? <Note tone="error">{errorText(leftovers.error)}</Note> : null}
      {items.length > 0 ? <Help>{msg("details.leftovers.help")}</Help> : null}
      <ul className="fgsa-det-leftovers">
        {items.map((item) => (
          <li key={item.path} className="fgsa-det-leftover">
            {item.safe_to_delete ? (
              <Checkbox
                label={<span className="fgsa-mono fgsa-det-path">{item.path}</span>}
                description={`${msg(`details.leftover.${item.kind}`)} · ${msg(`foreign.${item.tool}`)}`}
                checked={!cleared.has(item.path)}
                disabled={busy}
                onChange={(on) => {
                  const next = new Set(cleared);
                  if (on) next.delete(item.path);
                  else next.add(item.path);
                  setCleared(next);
                }}
              />
            ) : (
              <div className="fgsa-det-leftover__fixed">
                <span className="fgsa-mono fgsa-det-path">{item.path}</span>
                <span className="fgsa-det-muted">
                  {msg(`details.leftover.${item.kind}`)} · {msg(`foreign.${item.tool}`)}
                </span>
                <Tag kind="neutral" label={msg("details.leftovers.notSafe")} />
              </div>
            )}
          </li>
        ))}
      </ul>
      {items.length > 0 ? (
        <div className="fgsa-det-actions">
          <Button
            variant="remove"
            size="sm"
            icon="trash"
            loading={busy}
            disabled={selected.length === 0}
            disabledReason={selected.length === 0 ? msg("details.leftovers.nothingSelected") : undefined}
            onClick={() => void remove()}
          >
            {msg("details.leftovers.trash", { count: selected.length })}
          </Button>
        </div>
      ) : null}
      {error ? <Note tone="error">{error}</Note> : null}
      {removal ? (
        <div className="fgsa-det-report" data-testid="details-leftovers-result">
          <Note tone="ok">{msg("details.leftovers.removed", { count: removal.removed.length })}</Note>
          {removal.too_large.length > 0 ? (
            <div data-testid="details-leftovers-too-large">
              <Note tone="warn">{msg("details.leftovers.tooLarge", { count: removal.too_large.length })}</Note>
              <ul className="fgsa-det-plain-list fgsa-mono">
                {removal.too_large.map((path) => (
                  <li key={path}>{path}</li>
                ))}
              </ul>
            </div>
          ) : null}
          {removal.skipped.length > 0 ? <Note tone="info">{msg("details.leftovers.skipped", { count: removal.skipped.length })}</Note> : null}
        </div>
      ) : null}
    </Panel>
  );
}
