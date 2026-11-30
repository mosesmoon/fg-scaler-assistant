// HelixSR's settings form (`helixsr.ini`): each setting by kind; "default" means the line is omitted.

import { useMemo, useState } from "react";
import { Button, Checkbox, Field, PendingBar, Panel, Select, Slider, type SelectOption } from "@fgsa/ui";
import { useClient } from "../client";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
import type { PanelProps } from "../panels/types";
import { gameTriggers, Help, Note, useDetailsError, useHas } from "./common";
import { summarizeHelixLog } from "./format";

const DEFAULT = "default";
const RDNA3_UP = new Set(["rdna3", "rdna35", "rdna4"]);

type HxField = { section: string; key: string; fraction: boolean; values: string[]; value: string | null; available: boolean };

const fullKey = (field: Pick<HxField, "section" | "key">) => `${field.section}.${field.key}`;

export function HelixSettingsSection({ game, onChanged }: PanelProps) {
  const msg = useMessages();
  const has = useHas();
  const client = useClient();
  const errorText = useDetailsError();
  const settings = useRpc("scaler.hx_settings", { id: game.id }, { refetchOn: gameTriggers(game.id) });
  const info = useRpc("scaler.info", { id: game.id }, { refetchOn: gameTriggers(game.id) });
  const log = useRpc("scaler.log", { id: game.id, which: "helix_sr" }, { refetchOn: gameTriggers(game.id) });
  const gpu = useRpc("app.gpu", {});
  /** Changed values by `Section.Key`; `null` is "default" (no line). */
  const [draft, setDraft] = useState<Record<string, string | null>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  const fields: HxField[] = settings.data?.fields ?? [];
  const current = (field: HxField): string | null => (fullKey(field) in draft ? (draft[fullKey(field)] ?? null) : field.value);
  const changed = useMemo(
    () => fields.filter((field) => fullKey(field) in draft && (draft[fullKey(field)] ?? null) !== field.value),
    [fields, draft],
  );
  const unverified = info.data?.unverified === true;

  const wave32 = useMemo(() => (log.data ? summarizeHelixLog(log.data.text).wave === 32 : false), [log.data]);
  const family = gpu.data?.main?.family ?? null;
  const waveField = fields.find((field) => field.key === "WaveSize");
  const suggestWave = wave32 && family !== null && RDNA3_UP.has(family) && waveField !== undefined && current(waveField) !== "64";

  async function write(values: Record<string, string | null>) {
    setBusy(true);
    setError(null);
    setSaved(false);
    try {
      await client.call("scaler.hx_set_settings", { id: game.id, values });
      await settings.refetch();
      setDraft({});
      setSaved(true);
      onChanged();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }

  if (settings.error && !settings.data) {
    return (
      <Panel title={msg("details.section.helix")} icon="sliders" data-testid="details-helix">
        <Note tone="error">{errorText(settings.error)}</Note>
        <Button size="sm" icon="refresh" onClick={() => void settings.refetch()}>
          {msg("action.retry")}
        </Button>
      </Panel>
    );
  }

  const labelOf = (field: HxField) => {
    const key = `details.hx.${field.section}.${field.key}`;
    return has(key) ? msg(key) : fullKey(field);
  };
  const helpOf = (field: HxField) => {
    const key = `details.hx.${field.section}.${field.key}.help`;
    return has(key) ? msg(key) : undefined;
  };
  const valueLabel = (value: string) => {
    if (value === DEFAULT) return msg("details.default");
    if (value === "true") return msg("common.yes");
    if (value === "false") return msg("common.no");
    const key = `details.hx.value.${value}`;
    return has(key) ? msg(key) : value;
  };

  return (
    <Panel title={msg("details.section.helix")} icon="sliders" data-testid="details-helix">
      {unverified ? (
        <Note tone="warn" icon="flask" testId="details-helix-unverified">
          <strong>{msg("details.hx.unverifiedTag")}</strong> {msg("details.hx.unverified")}
        </Note>
      ) : null}
      <Help>{msg("details.hx.help")}</Help>
      {suggestWave ? (
        <Note tone="info" testId="details-helix-wave">
          {msg("details.hx.wave32")}{" "}
          <Button size="sm" variant="install" loading={busy} onClick={() => void write({ "Compatibility.WaveSize": "64" })}>
            {msg("details.hx.setWave64")}
          </Button>
        </Note>
      ) : null}
      {settings.loading ? <p className="fgsa-det-muted">{msg("common.loading")}</p> : null}
      <div className="fgsa-det-fields">
        {fields.map((field) => {
          const value = current(field);
          const modified = fullKey(field) in draft && (draft[fullKey(field)] ?? null) !== field.value;
          const reason = field.available ? undefined : msg("details.hx.notRead");
          const control = field.fraction ? (
            <div className="fgsa-det-fraction">
              <Checkbox
                label={msg("details.default")}
                checked={value === null}
                disabled={!field.available || busy}
                onChange={(on) => setDraft({ ...draft, [fullKey(field)]: on ? null : "0.50" })}
              />
              <Slider
                min={0}
                max={1}
                step={0.01}
                value={value === null ? 0.5 : Number(value)}
                label={labelOf(field)}
                format={(v) => v.toFixed(2)}
                disabled={value === null || !field.available || busy}
                onChange={(v) => setDraft({ ...draft, [fullKey(field)]: v.toFixed(2) })}
              />
            </div>
          ) : (
            <Select
              options={[DEFAULT, ...field.values].map<SelectOption>((option) => ({ value: option, label: valueLabel(option) }))}
              value={value ?? DEFAULT}
              label={labelOf(field)}
              disabled={!field.available || busy}
              onChange={(next) => setDraft({ ...draft, [fullKey(field)]: next === DEFAULT ? null : next })}
            />
          );
          return (
            <Field
              key={fullKey(field)}
              label={labelOf(field)}
              help={reason ?? helpOf(field)}
              modified={modified}
              layout={field.fraction ? "stacked" : "inline"}
            >
              {control}
            </Field>
          );
        })}
      </div>
      <PendingBar
        count={changed.length}
        target="helixsr.ini"
        applying={busy}
        onDiscard={() => setDraft({})}
        onApply={() =>
          void write(Object.fromEntries(changed.map((field) => [fullKey(field), (draft[fullKey(field)] ?? null) as string | null])))
        }
      />
      {error ? <Note tone="error">{error}</Note> : null}
      {saved ? <Note tone="ok">{msg("details.hx.saved")}</Note> : null}
    </Panel>
  );
}
