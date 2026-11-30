// OptiScaler's file name (the proxy DLL it goes in as): why it was chosen, the other names, and
// changing it (which re-applies the install through the confirmations).

import { useEffect, useState } from "react";
import { Button, CollapsibleSection, KeyValueList, Panel, ProgressBar, Select, type SelectOption } from "@fgsa/ui";
import { useClient } from "../client";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
import type { PanelProps } from "../panels/types";
import { gameTriggers, Help, Note, useDetailsError, useHas } from "./common";
import { useChangeFlow } from "../changeFlow";
import { proxyKey } from "./format";

const AUTO = "";

export function OptiNameSection({ game, onChanged }: PanelProps) {
  const msg = useMessages();
  const has = useHas();
  const client = useClient();
  const errorText = useDetailsError();
  const flow = useChangeFlow(game.display_title);
  const names = useRpc("scaler.opti_names", { id: game.id }, { refetchOn: gameTriggers(game.id) });
  const [draft, setDraft] = useState<string>(AUTO);
  const [busy, setBusy] = useState(false);
  const [percent, setPercent] = useState<number | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<{ name: string | null; installed: boolean } | null>(null);

  const data = names.data;
  useEffect(() => {
    if (data) setDraft(data.chosen ?? AUTO);
  }, [data?.chosen]); // eslint-disable-line react-hooks/exhaustive-deps

  if (names.error && !data) {
    return (
      <Panel title={msg("details.section.optiName")} icon="cube" data-testid="details-opti-name">
        <Note tone="error">{errorText(names.error)}</Note>
        <Button size="sm" icon="refresh" onClick={() => void names.refetch()}>
          {msg("action.retry")}
        </Button>
      </Panel>
    );
  }
  if (!data) {
    return (
      <Panel title={msg("details.section.optiName")} icon="cube" data-testid="details-opti-name">
        <p className="fgsa-det-muted">{msg("common.loading")}</p>
      </Panel>
    );
  }

  const options: SelectOption[] = [
    { value: AUTO, label: msg("details.opti.automatic", { name: data.auto.name }) },
    ...data.options.map((name) => ({ value: name, label: name })),
  ];
  const unchanged = draft === (data.chosen ?? AUTO);

  async function change() {
    setBusy(true);
    setError(null);
    setDone(null);
    setPercent(undefined);
    try {
      const wanted = draft === AUTO ? null : draft;
      const outcome = await flow.confirmed((confirmations) =>
        client.task("scaler.set_opti_name", { id: game.id, name: wanted, confirmations }, (progress) => {
          setPercent(progress.total > 0 ? Math.round((progress.done / progress.total) * 100) : undefined);
        }),
      );
      if (outcome.status === "done") {
        setDone({ name: outcome.value?.optiscaler_name ?? wanted, installed: outcome.value !== null });
        await names.refetch();
        onChanged();
      }
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }

  const reasonKey = `details.opti.reason.${data.auto.reason}`;
  const why =
    data.chosen !== null
      ? msg("details.opti.reason.user", { name: data.chosen })
      : msg(has(reasonKey) ? reasonKey : "details.opti.reason.default", { name: data.auto.name });

  return (
    <Panel title={msg("details.section.optiName")} icon="cube" data-testid="details-opti-name">
      <KeyValueList
        rows={[
          { key: msg("details.opti.current"), value: data.current ?? msg("details.opti.notInstalled"), mono: data.current !== null, copy: data.current !== null },
          { key: msg("details.opti.why"), value: why },
        ]}
      />
      <div className="fgsa-det-row">
        <Select options={options} value={draft} onChange={setDraft} label={msg("details.optiscalerName")} disabled={busy} />
        <Button
          variant="switch"
          size="sm"
          loading={busy}
          disabled={unchanged}
          disabledReason={unchanged ? msg("details.opti.sameName") : undefined}
          onClick={() => void change()}
        >
          {msg("details.opti.apply")}
        </Button>
      </div>
      {busy ? <ProgressBar value={percent} label={msg("details.opti.working")} /> : null}
      <Help>{data.current !== null ? msg("details.opti.reinstallNote") : msg("details.opti.nextInstallNote")}</Help>
      {error ? <Note tone="error">{error}</Note> : null}
      {done ? (
        <Note tone="ok" testId="details-opti-done">
          {done.installed
            ? msg("details.opti.doneInstalled", { name: done.name ?? data.auto.name })
            : done.name === null
              ? msg("details.opti.doneAuto")
              : msg("details.opti.doneSaved", { name: done.name })}
        </Note>
      ) : null}
      <CollapsibleSection title={msg("details.opti.guideTitle")}>
        <Help>{msg("details.opti.guideIntro")}</Help>
        <dl className="fgsa-det-guide">
          {data.options.map((name) => {
            const key = `details.opti.hint.${proxyKey(name)}`;
            return has(key) ? (
              <div key={name} className="fgsa-det-guide__row">
                <dt className="fgsa-mono">{name}</dt>
                <dd>{msg(key)}</dd>
              </div>
            ) : null;
          })}
        </dl>
        <Help>{msg("details.opti.guideOrder")}</Help>
        <Help>{msg("details.opti.guideVulkan")}</Help>
      </CollapsibleSection>
      {flow.dialog}
    </Panel>
  );
}
