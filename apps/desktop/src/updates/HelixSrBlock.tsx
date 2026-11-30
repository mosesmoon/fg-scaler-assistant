import { useMemo, useState, type ReactNode } from "react";
import { Banner, Button, Checkbox, ComponentRow, ConfirmDialog, KeyValueList, Select, StatusPill, StepList, Tag, type api, type Step } from "@fgsa/ui";
import { useClient } from "../client";
import { useErrorMessage } from "../errors";
import { useConfirmations } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { canPickFolder, openPath, pickFolder as pickSystemFolder } from "../platform";
import { useBusy } from "./busy";
import { formatSize } from "./format";

type Status = api.ResultOf<"helixsr.status">;
type Downloads = NonNullable<Extract<api.Confirmation, { kind: "third_party_downloads" }>["downloads"]>;
type BuildResult = api.ResultOf<"helixsr.build">;

/** The third-party downloads a HelixSR build makes, as (key, source) pairs in display order. */
export const THIRD_PARTY: ReadonlyArray<{ flag: keyof Downloads; key: string; source: string }> = [
  { flag: "nvidia_dlss", key: "updates.helix.dl.nvidiaDlss", source: "NVIDIA" },
  { flag: "nvidia_frame_generation", key: "updates.helix.dl.nvidiaFg", source: "NVIDIA" },
  { flag: "dxc_2607", key: "updates.helix.dl.dxc2607", source: "Microsoft" },
  { flag: "dxc_2609", key: "updates.helix.dl.dxc2609", source: "Microsoft" },
  { flag: "amd_driver", key: "updates.helix.dl.amdDriver", source: "AMD" },
  { flag: "dxc_2609_linux_vulkan", key: "updates.helix.dl.dxcVulkan", source: "Microsoft" },
];

/** The names of the downloads a confirmation lists (the flags that are set). */
export function thirdPartyNames(downloads: Downloads | undefined, msg: MessageFunction): Array<{ name: string; source: string }> {
  if (!downloads) return [];
  return THIRD_PARTY.filter((item) => downloads[item.flag]).map((item) => ({ name: msg(item.key), source: item.source }));
}

type Phase = "release" | "consent" | "files" | "build";

interface BuildProgress {
  phase: Phase;
  /** HelixSR's own status line, verbatim (it is English). */
  line: string | null;
  percent: number | undefined;
}

export interface HelixSrBlockProps {
  status: Status;
  onChanged: () => void;
}

const FG_KIND_KEY = { none: "updates.helix.fg.none", dlssg: "updates.helix.fg.dlssg", custom: "updates.helix.fg.custom" } as const;

/** The HelixSR block: the folder in use, what is built, the releases and the download-and-build flow. */
export function HelixSrBlock({ status, onChanged }: HelixSrBlockProps) {
  const msg = useMessages();
  const message = useErrorMessage();
  const client = useClient();
  const busy = useBusy();
  const flow = useConfirmations();
  const defaultVersion = useMemo(() => {
    const recommended = status.releases.find((release) => release.version === status.recommended_version);
    return (recommended ?? status.releases[0])?.version ?? "";
  }, [status.releases, status.recommended_version]);
  const [version, setVersion] = useState<string | null>(null);
  const chosen = version ?? defaultVersion;
  const release = status.releases.find((candidate) => candidate.version === chosen);
  const [presetK, setPresetK] = useState(false);
  const [vulkan, setVulkan] = useState(false);
  const [progress, setProgress] = useState<BuildProgress | null>(null);
  const [result, setResult] = useState<BuildResult | null>(null);
  const [declined, setDeclined] = useState(false);
  const [failure, setFailure] = useState<unknown>(null);
  const [pickOpen, setPickOpen] = useState(false);
  const [path, setPath] = useState("");
  const [pickFailure, setPickFailure] = useState<unknown>(null);

  const building = progress !== null;
  const otherBusy = busy.current !== null && !building;

  const startBuild = () => {
    setResult(null);
    setDeclined(false);
    setFailure(null);
    setProgress({ phase: "release", line: null, percent: undefined });
    void busy.run("helixsr-build", async () => {
      try {
        const request = { version: chosen === "" ? null : chosen, preset_k: presetK && !!release?.preset_k, vulkan: vulkan && !!release?.vulkan };
        const outcome = await flow.run((confirmations) =>
          client.task("helixsr.build", { request, confirmations }, (event) => {
            setProgress((current) => {
              if (!current) return current;
              const percent = event.total > 0 ? Math.min(100, Math.round((event.done / event.total) * 100)) : undefined;
              if (event.stage === "build") return { phase: "build", line: event.item ?? current.line, percent };
              return { phase: current.phase === "build" ? "build" : current.phase === "consent" ? "files" : current.phase, line: current.line, percent };
            });
          }),
        );
        if (outcome.status === "done") setResult(outcome.value);
        else setDeclined(true);
      } catch (error) {
        setFailure(error);
      } finally {
        setProgress(null);
        onChanged();
      }
    });
  };

  const pending = flow.pending;
  // A consent question moves the steps on: the release is downloaded, the third-party files wait for the answer.
  const shown: BuildProgress | null = progress && pending ? { ...progress, phase: "consent" } : progress;

  const answerConsent = (accepted: boolean) => {
    if (accepted) setProgress((current) => (current ? { ...current, phase: "files" } : current));
    flow.answer(accepted);
  };

  const steps = (phase: Phase): Step[] => {
    const order: Phase[] = ["release", "consent", "files", "build"];
    const index = order.indexOf(phase);
    const state = (own: number, asks = false): Step["state"] => (index > own ? "done" : index === own ? (asks ? "ask" : "now") : "todo");
    return [
      { label: msg("updates.helix.step.release", { version: chosen || msg("updates.helix.newest") }), state: state(0) },
      { label: msg("updates.helix.step.consent"), state: index === 1 ? "ask" : index > 1 ? "done" : "todo" },
      { label: msg("updates.helix.step.files"), state: state(2) },
      { label: msg("updates.helix.step.build"), state: state(3), ...(index === 3 && shown?.percent !== undefined ? { progress: shown.percent } : {}) },
    ];
  };

  const applyFolder = async (typed: string = path) => {
    setPickFailure(null);
    try {
      await busy.run("helixsr-folder", () => client.call("helixsr.set_folder", { path: typed.trim() }));
      setPickOpen(false);
      setPath("");
      onChanged();
    } catch (error) {
      setPickFailure(error);
    }
  };

  // The system's folder picker; the dialog's typed field stays for pasting and outside the shell.
  const browse = async () => {
    const picked = await pickSystemFolder({ title: msg("updates.helix.pickTitle"), startPath: path.trim() || status.folder });
    if (picked === null) return;
    setPath(picked);
    await applyFolder(picked);
  };

  const choose = () => {
    setPickFailure(null);
    setPickOpen(true);
    if (canPickFolder()) void browse();
  };

  const parts: Array<{ key: string; built: boolean; available: boolean }> = [
    { key: "updates.helix.part.network", built: status.network_built, available: true },
    { key: "updates.helix.part.hlx", built: status.hlx_built, available: true },
    { key: "updates.helix.part.fg", built: status.fg_built, available: status.frame_gen !== "none" },
    { key: "updates.helix.part.presetK", built: status.preset_k_built, available: status.preset_k_available },
    { key: "updates.helix.part.vulkan", built: status.vulkan_built, available: status.vulkan_available },
  ];

  let pill: ReactNode;
  if (building) pill = <StatusPill status="building" />;
  else if (!status.folder) pill = <StatusPill status="notDownloaded" />;
  else if (status.problem) pill = <StatusPill status="noProfile" label={msg(`updates.helix.problem.${status.problem}`)} />;
  else if (status.unverified) pill = <StatusPill status="upstreamNewer" label={msg("updates.helix.unverifiedPill")} />;
  else pill = <StatusPill status="ready" />;

  const hasUpdate = !status.unverified && !!status.version && !!status.recommended_version && status.version !== status.recommended_version;
  const options = [
    ...status.releases.map((candidate) => ({
      value: candidate.version,
      label: [candidate.version, formatSize(candidate.size), candidate.unverified ? msg("updates.unverified") : null].filter(Boolean).join(" · "),
    })),
  ];
  const consentItems = pending?.kind === "third_party_downloads" ? thirdPartyNames(pending.downloads, msg) : [];

  const extra = (
    <div className="upd-extra" data-testid="helixsr-extra">
      {status.problem ? <Banner tone="warn" title={msg(`updates.helix.problem.${status.problem}`)} body={msg(`updates.helix.problemBody.${status.problem}`)} /> : null}
      {status.unverified ? <Banner tone="info" title={msg("updates.helix.unverifiedTitle")} body={msg("updates.helix.unverifiedBody")} /> : null}
      <KeyValueList
        rows={[
          { key: msg("updates.helix.folder"), value: status.folder ?? msg("updates.helix.noFolder"), mono: status.folder !== null, copy: status.folder !== null },
          ...(status.folder
            ? [
                { key: msg("updates.helix.version"), value: [status.version ?? msg("updates.versionUnknown"), status.layout ? msg(`updates.helix.layout.${status.layout}`) : null].filter(Boolean).join(" · ") },
                { key: msg("updates.helix.frameGen"), value: msg(FG_KIND_KEY[status.frame_gen]) },
                { key: msg("updates.helix.built"), value: parts.filter((part) => part.available).map((part) => `${msg(part.key)} ${part.built ? "✓" : "✗"}`).join("  ") },
                ...(status.managed ? [{ key: msg("updates.helix.managed"), value: msg("updates.helix.managedValue") }] : []),
              ]
            : []),
        ]}
      />
      <div className="upd-actions-row">
        <Button size="sm" icon="folder" disabled={otherBusy} onClick={choose}>
          {msg("updates.helix.chooseFolder")}
        </Button>
        {status.folder ? (
          <Button size="sm" variant="ghost" onClick={() => void openPath(status.folder ?? "")}>
            {msg("updates.helix.openFolder")}
          </Button>
        ) : null}
      </div>

      <section className="upd-build" aria-label={msg("updates.helix.buildTitle")}>
        <h4 className="upd-build__title">{msg("updates.helix.buildTitle")}</h4>
        {status.releases_unavailable ? <Banner tone="info" icon="globe" title={msg("updates.helix.releasesUnavailable")} body={msg("updates.helix.releasesUnavailableBody")} /> : null}
        {options.length > 0 ? (
          <div className="upd-release">
            <span className="fgsa-small">{msg("updates.helix.release")}</span>
            <Select label={msg("updates.helix.release")} options={options} value={chosen} onChange={setVersion} disabled={building} />
            {release?.unverified ? <Tag kind="neutral" label={msg("updates.unverified")} data-testid="release-unverified" /> : null}
          </div>
        ) : null}
        {release?.unverified ? <p className="upd-note">{msg("updates.helix.releaseUnverifiedNote")}</p> : null}
        <div className="upd-options">
          <Checkbox
            checked={presetK && !!release?.preset_k}
            onChange={setPresetK}
            disabled={building || !release?.preset_k}
            label={msg("updates.helix.opt.presetK")}
            description={release?.preset_k ? msg("updates.helix.opt.cost") : msg("updates.helix.opt.presetKNeeds")}
          />
          <Checkbox
            checked={vulkan && !!release?.vulkan}
            onChange={setVulkan}
            disabled={building || !release?.vulkan}
            label={msg("updates.helix.opt.vulkan")}
            description={release?.vulkan ? msg("updates.helix.opt.cost") : msg("updates.helix.opt.vulkanNeeds")}
          />
        </div>
        <p className="upd-note">{msg("updates.buildKeepOpen")}</p>
        {!building ? (
          <div className="upd-actions-row">
            <Button variant="install" icon="download" disabled={otherBusy} disabledReason={otherBusy ? msg("updates.busy") : undefined} onClick={startBuild}>
              {msg("updates.buildHelixSr")}
            </Button>
          </div>
        ) : null}
        {shown ? (
          <div data-testid="helixsr-progress">
            <StepList label={msg("updates.helix.stepsLabel")} steps={steps(shown.phase)} />
            {shown.line ? (
              <div className="upd-line">
                <span className="fgsa-muted fgsa-small">{msg("updates.helix.lineLabel")}</span>
                <code className="fgsa-mono" data-testid="helixsr-line" lang="en">
                  {shown.line}
                </code>
              </div>
            ) : null}
          </div>
        ) : null}
        {failure ? <Banner tone="danger" title={msg("updates.helix.buildFailed")} body={message(failure)} dismissible onDismiss={() => setFailure(null)} action={<Button size="sm" onClick={startBuild}>{msg("action.retry")}</Button>} /> : null}
        {declined ? <Banner tone="info" title={msg("updates.helix.declined")} body={msg("updates.helix.declinedBody")} dismissible onDismiss={() => setDeclined(false)} /> : null}
        {result ? <BuildOutcome result={result} onDismiss={() => setResult(null)} /> : null}
      </section>
    </div>
  );

  return (
    <>
      <ComponentRow
        concept="sr"
        name={msg("updates.comp.helixsr.name")}
        tags={status.unverified ? <Tag kind="neutral" label={msg("updates.unverified")} /> : undefined}
        description={msg("updates.comp.helixsr.desc")}
        installed={status.folder ? (status.version ?? msg("updates.versionUnknown")) : msg("updates.notInstalled")}
        latest={status.recommended_version ?? ""}
        hasUpdate={hasUpdate}
        status={pill}
        extra={extra}
      />
      <ConfirmDialog
        open={pending?.kind === "third_party_downloads"}
        onClose={() => answerConsent(false)}
        width="lg"
        icon="download"
        title={msg("updates.helix.consentTitle")}
        actions={[
          { label: msg("action.cancel"), default: true, onClick: () => answerConsent(false) },
          { label: msg("dialog.download.confirm"), variant: "primary", onClick: () => answerConsent(true) },
        ]}
      >
        <p>{msg("updates.helix.consentIntro")}</p>
        {consentItems.length > 0 ? (
          <ul className="upd-consent-list" aria-label={msg("updates.helix.consentList")}>
            {consentItems.map((item) => (
              <li key={item.name}>
                <strong>{item.name}</strong> <span className="fgsa-muted">{item.source}</span>
              </li>
            ))}
          </ul>
        ) : null}
        <p className="fgsa-muted fgsa-small">{msg("updates.helix.consentLicense")}</p>
        <p className="fgsa-muted fgsa-small">{msg("updates.consent.noRemember")}</p>
      </ConfirmDialog>
      <ConfirmDialog
        open={pickOpen}
        onClose={() => setPickOpen(false)}
        title={msg("updates.helix.pickTitle")}
        actions={[
          { label: msg("action.cancel"), default: true, onClick: () => setPickOpen(false) },
          { label: msg("updates.helix.pickUse"), variant: "primary", disabled: path.trim() === "", onClick: () => void applyFolder() },
        ]}
      >
        <p>{msg("updates.helix.pickBody")}</p>
        <label className="upd-input-label">
          <span className="fgsa-small">{msg("updates.helix.pickLabel")}</span>
          <input className="upd-input" type="text" value={path} placeholder="/home/…/HelixSR-3.3.0" onChange={(event) => setPath(event.target.value)} spellCheck={false} />
        </label>
        <div>
          <Button size="sm" icon="folder" onClick={() => void browse()}>
            {msg("action.browse")}
          </Button>
        </div>
        {pickFailure ? <Banner tone="danger" title={msg("updates.helix.pickFailed")} body={message(pickFailure)} /> : null}
      </ConfirmDialog>
    </>
  );
}

const OUTCOME_TONE: Record<BuildResult["outcome"], "info" | "warn"> = {
  built: "info",
  up_to_date: "info",
  hlx_not_built: "warn",
  preset_k_not_built: "warn",
  incomplete: "warn",
};

/** How a build ended: "built", "already up to date" or "built except ...". */
function BuildOutcome({ result, onDismiss }: { result: BuildResult; onDismiss: () => void }) {
  const msg = useMessages();
  return (
    <Banner
      tone={OUTCOME_TONE[result.outcome]}
      icon={OUTCOME_TONE[result.outcome] === "info" ? "check" : "warn"}
      title={msg(`updates.helix.outcome.${result.outcome}`, { version: result.version })}
      body={
        <>
          <span className="fgsa-mono">{result.folder}</span>
          {result.lines.length > 0 ? (
            <pre className="upd-log fgsa-mono" lang="en" aria-label={msg("updates.helix.lineLabel")}>
              {result.lines.slice(-6).join("\n")}
            </pre>
          ) : null}
        </>
      }
      dismissible
      onDismiss={onDismiss}
    />
  );
}
