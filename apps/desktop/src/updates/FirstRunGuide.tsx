import { useMemo, useRef, useState, type ReactNode } from "react";
import { api, Banner, Button, Checkbox, DownloadTable, EmptyState, Icon, PickRow, ProgressBar, Spinner, StatusChip, Switch, Tag, Wizard, WizardStep, type WizardStepInfo } from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useRpc, useSettings } from "../hooks";
import { useMessages } from "../messages";
import { useRouter } from "../router";
import { useScanText } from "../shell/scanText";
import { useShell } from "../shell/ShellContext";
import { totalText } from "./DownloadConsent";
import { consentRows, planItems, type ItemId, type PlanItem } from "./firstRunPlan";
import { formatSize } from "./format";
import { UnverifiedDialog } from "./UnverifiedDialog";
import type { UnverifiedFile } from "./useDownloads";
import "./updates.css";

const STEPS = ["welcome", "scan", "missing", "install", "done"] as const;
type StepId = (typeof STEPS)[number];

type EntryState = "waiting" | "running" | "done" | "failed" | "discarded";

interface Entry {
  state: EntryState;
  percent: number | undefined;
  error: unknown;
}

interface Run {
  status: "running" | "finished";
  order: ItemId[];
  entries: Partial<Record<ItemId, Entry>>;
  /** The items as they were when the run started (the plan no longer lists what got installed). */
  items: Partial<Record<ItemId, PlanItem>>;
}

const NAME_KEY: Record<ItemId, string> = {
  mako: "updates.comp.mako.name",
  fsr: "firstrun.item.fsr.name",
  "amd-lite": "updates.comp.amdLite.name",
  "anr-fg": "updates.comp.anr.name",
};
const DESC_KEY: Record<ItemId, string> = {
  mako: "firstrun.item.mako.desc",
  fsr: "firstrun.item.fsr.desc",
  "amd-lite": "firstrun.item.amdLite.desc",
  "anr-fg": "firstrun.item.anr.desc",
};

/** The first-run guide: welcome, scan result, what is missing, one consent and the installs, finish. */
export function FirstRunGuide() {
  const msg = useMessages();
  const message = useErrorMessage();
  const client = useClient();
  const shell = useShell();
  const { navigate } = useRouter();
  const { settings, patch } = useSettings();
  const mako = useRpc("mako.status", {});
  const components = useRpc("components.status", {});
  const gpu = useRpc("app.gpu", {});
  const migration = useRpc("app.migration", {});
  const games = useRpc("games.list", {});
  const lossless = useRpc("lossless.status", {});

  const [step, setStep] = useState<StepId>("welcome");
  const [overrides, setOverrides] = useState<Partial<Record<ItemId, boolean>>>({});
  const [run, setRun] = useState<Run | null>(null);
  const [licenseAccepted, setLicenseAccepted] = useState(false);
  const [unverified, setUnverified] = useState<UnverifiedFile | null>(null);
  const decision = useRef<((accepted: boolean) => void) | null>(null);

  const items = useMemo(() => planItems({ mako: mako.data, components: components.data, gpu: gpu.data, settings, msg }), [mako.data, components.data, gpu.data, settings, msg]);
  const selected = items.filter((item) => item.state === "todo" && (overrides[item.id] ?? item.preselected));
  const needsLicense = selected.some((item) => item.amdLicense);
  const stepInfos: WizardStepInfo[] = STEPS.map((id) => ({ id, label: msg(`firstrun.step.${id}`) }));
  const index = STEPS.indexOf(step);
  const running = run?.status === "running";

  const finish = () => {
    shell.completeFirstRun();
    navigate("games");
  };

  const patchEntry = (id: ItemId, change: Partial<Entry>) =>
    setRun((current) => (current ? { ...current, entries: { ...current.entries, [id]: { ...(current.entries[id] ?? { state: "waiting", percent: undefined, error: null }), ...change } } } : current));

  const askDecision = (file: UnverifiedFile) =>
    new Promise<boolean>((resolve) => {
      decision.current = resolve;
      setUnverified(file);
    });
  const decide = (accept: boolean) => {
    const file = unverified;
    setUnverified(null);
    const settle = decision.current;
    decision.current = null;
    if (!file) return;
    void client
      .call("components.decide_unverified", { key: file.key, sha256: file.sha256, accept })
      .then(() => settle?.(accept))
      .catch(() => settle?.(false));
  };

  const install = async () => {
    const todo = selected;
    setRun({
      status: "running",
      order: todo.map((item) => item.id),
      entries: Object.fromEntries(todo.map((item) => [item.id, { state: "waiting", percent: undefined, error: null } satisfies Entry])),
      items: Object.fromEntries(todo.map((item) => [item.id, item])),
    });
    // A failure does not stop the rest: it is listed with "retry later on the components page".
    for (const item of todo) {
      patchEntry(item.id, { state: "running", percent: 0 });
      const onProgress = (event: api.ProgressEvent) => {
        if (event.total > 0) patchEntry(item.id, { percent: Math.round((event.done / event.total) * 100) });
      };
      try {
        if (item.id === "mako") await client.task("mako.install", {}, onProgress);
        else await client.task("components.download", { keys: item.keys }, onProgress);
        patchEntry(item.id, { state: "done", percent: 100 });
      } catch (error) {
        if (api.isErrorCode(error, "needs_confirmation") && error.params.next.kind === "accept_unverified") {
          const next = error.params.next;
          const accepted = await askDecision({ key: next.key, sha256: next.sha256, size: next.size });
          patchEntry(item.id, { state: accepted ? "done" : "discarded", percent: undefined });
        } else {
          patchEntry(item.id, { state: "failed", error, percent: undefined });
        }
      }
    }
    setRun((current) => (current ? { ...current, status: "finished" } : current));
    await Promise.all([mako.refetch(), components.refetch()]);
  };

  const toggle = (id: ItemId, checked: boolean) => setOverrides((current) => ({ ...current, [id]: checked }));

  // ---- the main button and the Back / Later buttons per step ----
  const total = selected.length > 0 ? totalText(consentRows(selected, components.data ?? [], msg), msg) : null;
  let nextLabel = msg("action.next");
  let nextDisabled = false;
  let onNext: () => void = () => setStep(STEPS[Math.min(index + 1, STEPS.length - 1)] ?? "done");
  if (step === "missing" && components.loading) nextDisabled = true;
  if (step === "install") {
    if (run === null && selected.length > 0) {
      nextLabel = msg("action.downloadAndInstall", { size: total ?? "" });
      nextDisabled = needsLicense && !licenseAccepted;
      onNext = () => void install();
    }
  }
  if (step === "done") {
    nextLabel = msg("action.getStarted");
    onNext = finish;
  }
  const canGoBack = index > 0 && !running;

  return (
    <div className="upd-guide" data-testid="first-run-guide">
      <Wizard
        steps={stepInfos}
        current={step}
        title={msg("app.name")}
        onBack={canGoBack ? () => setStep(STEPS[index - 1] ?? "welcome") : undefined}
        onSkip={running ? undefined : finish}
        onNext={onNext}
        nextLabel={nextLabel}
        nextDisabled={nextDisabled}
        nextLoading={running}
      >
        {step === "welcome" ? <Welcome /> : null}
        {step === "scan" ? (
          <ScanResult
            summary={shell.summary}
            canUpscale={(games.data ?? []).filter((game) => game.can_upscale).length}
            gpuName={gpu.data?.main?.name ?? ""}
            migration={migration.data ?? null}
            onRescan={() => void shell.rescan()}
          />
        ) : null}
        {step === "missing" ? <Missing items={items} loading={components.loading || mako.loading} error={components.error ?? mako.error} overrides={overrides} onToggle={toggle} lossless={lossless.data} makoLossless={mako.data?.lossless_scaling ?? null} total={total} /> : null}
        {step === "install" ? (
          <Install
            items={selected}
            run={run}
            components={components.data ?? []}
            needsLicense={needsLicense}
            licenseAccepted={licenseAccepted}
            onLicense={setLicenseAccepted}
            message={message}
          />
        ) : null}
        {step === "done" ? <Done items={items} overlay={settings?.overlay ?? true} onOverlay={(overlay) => void patch({ overlay })} /> : null}
      </Wizard>
      <UnverifiedDialog file={unverified} onDecide={decide} />
    </div>
  );
}

function Welcome() {
  const msg = useMessages();
  return (
    <WizardStep title={msg("firstrun.welcome.title")} description={msg("firstrun.welcome.intro")}>
      <div className="upd-concepts">
        {(["fg", "sr"] as const).map((concept) => (
          <section key={concept} className="upd-card" aria-label={msg(concept === "fg" ? "slot.fgFull" : "slot.srFull")}>
            <StatusChip tone={concept} icon={concept}>
              {msg(concept === "fg" ? "slot.fgFull" : "slot.srFull")}
            </StatusChip>
            <h3>{msg(`concept.${concept}.tagline`)}</h3>
            <p>{msg(`concept.${concept}.where`)}</p>
          </section>
        ))}
      </div>
      <p className="upd-total">{msg("concept.both")}</p>
      <p className="upd-total">{msg("firstrun.welcome.safe")}</p>
    </WizardStep>
  );
}

interface ScanProps {
  summary: api.ScanSummaryDto | null;
  canUpscale: number;
  gpuName: string;
  migration: api.ResultOf<"app.migration">;
  onRescan: () => void;
}

function ScanResult({ summary, canUpscale, gpuName, migration, onRescan }: ScanProps) {
  const msg = useMessages();
  const shell = useShell();
  const step = useScanText(shell.startup);
  if (!summary) {
    return (
      <WizardStep title={msg("firstrun.scan.title")}>
        <p role="status" className="upd-total">
          <Spinner /> {shell.startup.scanning ? step : msg("firstrun.scan.waiting")}
        </p>
      </WizardStep>
    );
  }
  const found = summary.launchers.filter((launcher) => launcher.found);
  const importedGames = migration ? migration.imported.filter((entry) => entry.item.kind === "mako_game" || entry.item.kind === "launch_record").length : 0;
  const tools = migration ? [...new Set(migration.sources.map((source) => source.tool))] : [];
  return (
    <WizardStep title={msg("firstrun.scan.title")} description={msg("firstrun.scan.intro")}>
      {found.length === 0 ? (
        <EmptyState
          icon="search"
          title={msg("firstrun.scan.none")}
          body={msg("firstrun.scan.noneBody")}
          actions={
            <Button icon="refresh" onClick={onRescan}>
              {msg("action.rescan")}
            </Button>
          }
        />
      ) : (
        <Banner
          tone="info"
          icon="check-c"
          title={msg("firstrun.scan.found", { count: summary.counts.all })}
          body={
            <>
              {found.map((launcher) => `${msg(`launcher.${launcher.launcher}`)} ${launcher.games}`).join(" · ")}
              {gpuName ? ` · ${msg("firstrun.scan.gpu", { name: gpuName })}` : ""}
            </>
          }
        />
      )}
      <div className="upd-guide-facts">
        <div className="upd-card">
          <h3>{msg("firstrun.scan.canUpscale", { count: canUpscale })}</h3>
          <p>{msg("firstrun.scan.canUpscaleHelp")}</p>
        </div>
        <div className="upd-card" data-testid="scan-foreign">
          <h3>{msg("firstrun.scan.foreign", { count: summary.foreign_games })}</h3>
          <p>{msg("firstrun.scan.foreignHelp")}</p>
        </div>
        <div className="upd-card" data-testid="scan-migration">
          <h3>
            {migration === null
              ? msg("firstrun.scan.noImport")
              : migration.already_done
                ? msg("firstrun.scan.importedBefore")
                : msg("firstrun.scan.imported", { items: migration.imported.length, games: importedGames })}
          </h3>
          <p>
            {tools.length > 0 ? msg("firstrun.scan.importFrom", { tools: tools.map((tool) => msg(`firstrun.tool.${tool}`)).join(msg("common.listSeparator")) }) : msg("firstrun.scan.noImportHelp")}
            {migration && migration.skipped.length > 0 ? ` ${msg("firstrun.scan.skipped", { count: migration.skipped.length })}` : ""}
          </p>
        </div>
      </div>
    </WizardStep>
  );
}

interface MissingProps {
  items: PlanItem[];
  loading: boolean;
  error: unknown;
  overrides: Partial<Record<ItemId, boolean>>;
  onToggle: (id: ItemId, checked: boolean) => void;
  lossless: api.ResultOf<"lossless.status"> | undefined;
  makoLossless: string | null;
  total: string | null;
}

function Missing({ items, loading, error, overrides, onToggle, lossless, makoLossless, total }: MissingProps) {
  const msg = useMessages();
  const message = useErrorMessage();
  const lossFound = lossless ? lossless.found !== null : makoLossless !== null;
  const todo = items.filter((item) => item.state === "todo");
  const rest = items.filter((item) => item.state !== "todo");
  return (
    <WizardStep title={msg("firstrun.missing.title")} description={msg("firstrun.missing.intro")}>
      {loading ? (
        <p role="status" className="upd-total">
          <Spinner /> {msg("common.loading")}
        </p>
      ) : null}
      {error ? <Banner tone="danger" title={msg("updates.loadFailed")} body={message(error)} /> : null}
      <div className="upd-guide-list">
        {todo.map((item) => (
          <PickRow
            key={item.id}
            checked={overrides[item.id] ?? item.preselected}
            onChange={(checked) => onToggle(item.id, checked)}
            concept={item.concept}
            name={itemName(item, msg)}
            size={item.bytes > 0 ? (formatSize(item.bytes) ?? undefined) : msg("firstrun.sizeAfter")}
            tags={
              <>
                {item.recommended ? <Tag kind="recommended" /> : null}
                {item.experimental ? <Tag kind="experimental" /> : null}
              </>
            }
            description={<>{msg(DESC_KEY[item.id])}{item.mako === "update" ? ` ${msg("firstrun.mako.update")}` : ""}</>}
          />
        ))}
        {lossFound ? (
          <div className="upd-item upd-item--done" data-testid="lossless-found">
            <Icon name="check" size="sm" />
            <span className="upd-item__name">{msg("firstrun.lossless.name")}</span>
            <span className="fgsa-muted">{msg("firstrun.lossless.found")}</span>
          </div>
        ) : (
          <PickRow checked={false} onChange={() => undefined} name={msg("firstrun.lossless.name")} size={msg("firstrun.lossless.missingSize")} disabledReason={msg("firstrun.lossless.missing")} />
        )}
      </div>
      {rest.length > 0 ? (
        <ul className="upd-guide-list" aria-label={msg("firstrun.missing.already")}>
          {rest.map((item) => (
            <li key={item.id} className={`upd-item upd-item--${item.state === "done" ? "done" : "failed"}`} data-testid={`item-${item.id}`}>
              <Icon name={item.state === "done" ? "check" : "warn"} size="sm" />
              <span className="upd-item__name">{itemName(item, msg)}</span>
              <span className="upd-item__state">{item.noteKey ? msg(item.noteKey, noteParams(item, msg)) : null}</span>
            </li>
          ))}
        </ul>
      ) : null}
      {!todo.some((item) => item.recommended) && !loading ? <p className="upd-total">{msg("firstrun.missing.nothing")}</p> : null}
      <p className="upd-total">{total ? msg("firstrun.missing.total", { size: total }) : null} {msg("firstrun.missing.more")}</p>
    </WizardStep>
  );
}

function noteParams(item: PlanItem, msg: ReturnType<typeof useMessages>): Record<string, string> {
  const plugin = item.params.plugin;
  return plugin ? { ...item.params, plugin: msg(`updates.mako.plugin.${plugin}`) } : item.params;
}

function itemName(item: PlanItem, msg: ReturnType<typeof useMessages>): string {
  return msg(NAME_KEY[item.id], item.params).trim();
}

interface InstallProps {
  items: PlanItem[];
  run: Run | null;
  components: ReadonlyArray<api.ResultOf<"components.status">[number]>;
  needsLicense: boolean;
  licenseAccepted: boolean;
  onLicense: (accepted: boolean) => void;
  message: (error: unknown) => string;
}

function Install({ items, run, components, needsLicense, licenseAccepted, onLicense, message }: InstallProps) {
  const msg = useMessages();
  if (run === null) {
    if (items.length === 0) {
      return (
        <WizardStep title={msg("firstrun.install.title")}>
          <EmptyState icon="check-c" title={msg("firstrun.install.nothing")} body={msg("firstrun.install.nothingBody")} />
        </WizardStep>
      );
    }
    const rows = consentRows(items, components, msg);
    return (
      <WizardStep title={msg("firstrun.install.title")} description={msg("firstrun.install.consent")}>
        <DownloadTable
          label={msg("updates.consent.tableLabel")}
          items={rows.map((row) => ({ name: row.name, source: row.source, size: formatSize(row.bytes) ?? msg("updates.sizeUnknown") }))}
          total={totalText(rows, msg)}
        />
        {needsLicense ? <Checkbox checked={licenseAccepted} onChange={onLicense} label={msg("updates.consent.amdLicense")} description={msg("updates.consent.amdLicenseHelp")} /> : null}
        <p className="upd-total">{msg("updates.consent.noRemember")}</p>
      </WizardStep>
    );
  }
  const failed = run.order.filter((id) => run.entries[id]?.state === "failed").length;
  return (
    <WizardStep title={msg("firstrun.install.runningTitle")} description={msg(run.status === "running" ? "firstrun.install.running" : "firstrun.install.finished")}>
      <ul className="upd-guide-list" aria-label={msg("firstrun.install.listLabel")}>
        {run.order.map((id) => {
          const entry = run.entries[id];
          const state = entry?.state ?? "waiting";
          const item = run.items[id] ?? items.find((candidate) => candidate.id === id);
          return (
            <li key={id} className={`upd-item upd-item--${state}`} data-testid={`run-${id}`}>
              <Icon name={state === "done" ? "check" : state === "failed" ? "x" : state === "discarded" ? "trash" : state === "running" ? "download" : "clock"} size="sm" />
              <span className="upd-item__name">{item ? itemName(item, msg) : id}</span>
              <span className="upd-item__state">{msg(`firstrun.state.${state}`)}</span>
              {state === "running" ? <ProgressBar value={entry?.percent} label={msg("firstrun.install.progressOf", { name: item ? itemName(item, msg) : id })} showValue style={{ flexBasis: "100%" }} /> : null}
              {state === "failed" ? (
                <span className="fgsa-small" style={{ flexBasis: "100%" }}>
                  {message(entry?.error)} · {msg("firstrun.install.retryLater")}
                </span>
              ) : null}
            </li>
          );
        })}
      </ul>
      {run.status === "finished" ? (
        <Banner
          tone={failed > 0 ? "warn" : "info"}
          icon={failed > 0 ? "warn" : "check-c"}
          title={failed > 0 ? msg("firstrun.install.someFailed", { count: failed }) : msg("firstrun.install.allDone")}
        />
      ) : null}
    </WizardStep>
  );
}

function Done({ items, overlay, onOverlay }: { items: PlanItem[]; overlay: boolean; onOverlay: (value: boolean) => void }) {
  const msg = useMessages();
  const ready: ReactNode[] = [];
  const fg = items.find((item) => item.id === "mako");
  const sr = items.find((item) => item.id === "fsr");
  if (fg) ready.push(<StatusChip key="fg" tone="fg" icon={fg.state === "done" ? "check" : "fg"}>{msg("firstrun.done.fg", { state: msg(fg.state === "done" ? "firstrun.done.ready" : "firstrun.done.later") })}</StatusChip>);
  if (sr) ready.push(<StatusChip key="sr" tone="sr" icon={sr.state === "done" ? "check" : "sr"}>{msg("firstrun.done.sr", { state: msg(sr.state === "done" ? "firstrun.done.ready" : "firstrun.done.later") })}</StatusChip>);
  return (
    <WizardStep title={msg("firstrun.done.title")} description={msg("firstrun.done.intro")}>
      <div className="upd-actions-row">{ready}</div>
      <div className="upd-actions-row">
        <Switch checked={overlay} onChange={onOverlay} label={msg("firstrun.done.overlay")} />
        <span>{msg("firstrun.done.overlay")}</span>
      </div>
      <p className="upd-total">{msg("firstrun.done.hint")}</p>
    </WizardStep>
  );
}
