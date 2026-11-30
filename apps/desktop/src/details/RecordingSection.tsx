// MAKO's frame recording toggle in the game's launch options (Steam apps and shortcuts only).

import { useState } from "react";
import { api, Panel, Segmented } from "@fgsa/ui";
import { useClient } from "../client";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
import type { PanelProps } from "../panels/types";
import { gameTriggers, Help, Note, useDetailsError } from "./common";
import { useChangeFlow } from "../changeFlow";

type Mode = "off" | "burst" | "ring";

export function RecordingSection({ game, onChanged }: PanelProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useDetailsError();
  const flow = useChangeFlow(game.display_title);
  const recording = useRpc("recording.get", { id: game.id }, { enabled: game.write_target !== null, refetchOn: gameTriggers(game.id) });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (game.write_target === null) return null;

  if (recording.error && api.isErrorCode(recording.error, "unsupported")) {
    return (
      <Panel title={msg("details.section.recording")} icon="stream" disabled={msg("details.recording.unsupported")} data-testid="details-recording">
        <Help>{msg("details.recording.help")}</Help>
      </Panel>
    );
  }

  const mode: Mode = recording.data ?? "off";

  async function choose(next: Mode) {
    setBusy(true);
    setError(null);
    try {
      const outcome = await flow.guard(() => client.call("recording.set", { id: game.id, mode: next === "off" ? null : next }));
      if (outcome.status === "done") {
        await recording.refetch();
        onChanged();
      }
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel title={msg("details.section.recording")} icon="stream" data-testid="details-recording">
      <Help>{msg("details.recording.help")}</Help>
      {recording.error && !recording.data ? (
        <Note tone="error">{errorText(recording.error)}</Note>
      ) : (
        <Segmented<Mode>
          label={msg("details.section.recording")}
          value={mode}
          disabled={busy || recording.loading}
          onChange={(next) => void choose(next)}
          options={[
            { value: "off", label: msg("details.recording.off") },
            { value: "burst", label: msg("details.recording.burst") },
            { value: "ring", label: msg("details.recording.ring") },
          ]}
        />
      )}
      <Help>{msg(`details.recording.${mode}Help`)}</Help>
      {error ? <Note tone="error">{error}</Note> : null}
      {flow.dialog}
    </Panel>
  );
}
