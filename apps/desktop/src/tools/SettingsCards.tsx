// The first group of settings cards: appearance, the game-start overlay, FSR 4, the HelixSR folder
// and "show unavailable options".

import { useState, type ReactNode } from "react";
import { Banner, Button, Field, RadioCardList, Segmented, api, type RadioCardOption } from "@fgsa/ui";
import { useClient, useRpc, useSettings } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { overlayTest, pickFolder, type OverlayTestResult } from "../platform";
import { useRouter } from "../router";
import { useShell } from "../shell/ShellContext";
import { SwitchRow } from "./parts";
import type { GpuView } from "./types";
import { useAction } from "./useAction";
import { useToolError } from "./toolErrors";
import { useShowUnavailable } from "./useShowUnavailable";

/** A titled card of the settings page. */
export function Card({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section className="fgsa-settings-card" aria-label={title} data-testid={`settings-${id}`}>
      <h3>{title}</h3>
      {children}
    </section>
  );
}

/** Runs a settings patch; the failure shows under the card. */
function usePatcher() {
  const { patch } = useSettings();
  const action = useAction<api.SettingsDto>();
  return { run: (change: api.ParamsOf<"settings.set">) => action.run(() => patch(change)), busy: action.busy, error: action.error };
}

function PatchError({ error }: { error: unknown }) {
  const text = useToolError();
  return error ? <Banner tone="danger" title={text(error)} /> : null;
}

// ---- language and theme --------------------------------------------------------------------------

export function AppearanceCard() {
  const msg = useMessages();
  const { settings } = useSettings();
  const patcher = usePatcher();
  const language = settings?.language === "zh-TW" || settings?.language === "en" ? settings.language : "";
  return (
    <Card id="appearance" title={msg("settings.card.appearance")}>
      <Field label={msg("settings.language")} help={msg("settings.language.help")} layout="stacked">
        <Segmented
          label={msg("settings.language")}
          value={language}
          disabled={!settings}
          onChange={(value) => void patcher.run({ language: value })}
          options={[
            { value: "", label: msg("settings.language.system") },
            { value: "zh-TW", label: msg("settings.languageZhTW") },
            { value: "en", label: msg("settings.languageEn") },
          ]}
        />
      </Field>
      <Field label={msg("settings.theme")} layout="stacked">
        <Segmented
          label={msg("settings.theme")}
          value={settings?.theme ?? "auto"}
          disabled={!settings}
          onChange={(value) => void patcher.run({ theme: value })}
          options={[
            { value: "auto", label: msg("theme.auto") },
            { value: "dark", label: msg("theme.dark") },
            { value: "light", label: msg("theme.light") },
          ]}
        />
      </Field>
      <PatchError error={patcher.error} />
    </Card>
  );
}

// ---- overlay -------------------------------------------------------------------------------------

export function OverlayCard() {
  const msg = useMessages();
  const { settings } = useSettings();
  const { status } = useShell();
  const patcher = usePatcher();
  const [test, setTest] = useState<{ busy: boolean; result: OverlayTestResult | null }>({ busy: false, result: null });
  const unsupported = status.overlay.state === "unsupported" ? status.overlay.reason : !status.overlay_supported ? "no_display" : null;
  const reason = unsupported ? msg(`settings.overlay.unsupported.${unsupported}`) : undefined;

  const showTest = async () => {
    setTest({ busy: true, result: null });
    try {
      setTest({ busy: false, result: await overlayTest() });
    } catch (failure) {
      setTest({ busy: false, result: { shown: false, reason: failure instanceof Error ? failure.message : String(failure) } });
    }
  };

  return (
    <Card id="overlay" title={msg("settings.card.overlay")}>
      <SwitchRow
        label={msg("settings.showToast")}
        checked={Boolean(settings?.overlay) && !unsupported}
        disabled={!settings || Boolean(unsupported)}
        onChange={(value) => void patcher.run({ overlay: value })}
      />
      <p className="fgsa-tools-small">{msg("settings.overlay.help")}</p>
      {reason ? <Banner tone="info" title={msg("settings.overlay.unavailableTitle")} body={reason} /> : null}
      <div className="fgsa-tools-toolbar">
        <Button size="sm" loading={test.busy} disabled={Boolean(unsupported)} disabledReason={reason} onClick={() => void showTest()}>
          {msg("settings.overlay.test")}
        </Button>
        {test.result ? (
          <span className="fgsa-tools-small" role="status">
            {test.result.shown ? msg("settings.overlay.testShown") : msg("settings.overlay.testNotShown", { reason: test.result.reason ?? "" })}
          </span>
        ) : null}
      </div>
      <p className="fgsa-tools-small">{msg("settings.overlay.wayland")}</p>
      <PatchError error={patcher.error} />
    </Card>
  );
}

// ---- FSR 4 pack ----------------------------------------------------------------------------------

/** The packs a manual choice can name, in the order of the list. */
export const FSR4_PACKS = ["rx7000", "rx6000", "igpu_rdna3", "igpu_rdna2", "dgpu", "igpu", "native"] as const;

/** The text for the GPU that was detected. */
export function gpuText(gpu: GpuView | null | undefined, msg: MessageFunction): string {
  if (!gpu) return msg("gpu.unknown");
  const family = gpu.vendor === "amd" && gpu.family ? msg(`gpu.amdFamily.${gpu.family}`) : "";
  const name = gpu.name || (gpu.vendor === "nvidia" ? msg("gpu.nvidia") : gpu.vendor === "intel" ? msg("gpu.intel") : msg("gpu.amdFamily.other"));
  return family && !name.includes(family) ? `${name} (${family})` : name;
}

export function Fsr4Card() {
  const msg = useMessages();
  const { settings } = useSettings();
  const gpu = useRpc("app.gpu", {});
  const patcher = usePatcher();
  const [showUnavailable] = useShowUnavailable();
  const main = gpu.data?.main ?? null;
  const rdna4 = main?.family === "rdna4";
  const amd = main?.vendor === "amd";
  const current: string = rdna4 ? "native" : (settings?.fsr4_pack ?? "auto");
  const detectedPack = main?.fsr4_pack ?? null;

  const options: RadioCardOption[] = [
    {
      id: "auto",
      name: msg("settings.fsr4Auto"),
      description: main
        ? detectedPack
          ? msg("settings.fsr4.autoDetected", { gpu: gpuText(main, msg), pack: msg(`settings.fsr4.pack.${detectedPack}`) })
          : msg("settings.fsr4.autoNative", { gpu: gpuText(main, msg) })
        : msg("settings.fsr4.autoUnknown"),
      availability: rdna4 ? "unavailable" : "available",
      reason: rdna4 ? msg("settings.fsr4.rdna4Reason") : undefined,
      recommended: !rdna4,
    },
    ...FSR4_PACKS.map((pack): RadioCardOption => {
      const blocked = rdna4 ? pack !== "native" : pack === "native";
      return {
        id: pack,
        name: msg(`settings.fsr4.pack.${pack}`),
        description: msg(`settings.fsr4.packHelp.${pack}`),
        availability: blocked ? "unavailable" : "available",
        reason: blocked ? msg(pack === "native" ? "settings.fsr4.nativeReason" : "settings.fsr4.rdna4Reason") : undefined,
        current: pack === current,
      };
    }),
  ];
  const visible = options.filter((option) => showUnavailable || option.availability === "available" || option.id === current);

  return (
    <Card id="fsr4" title={msg("settings.fsr4Build")}>
      <p className="fgsa-tools-quiet">{msg("settings.fsr4.intro")}</p>
      <p className="fgsa-tools-small" data-testid="fsr4-detected">
        {gpu.data ? msg("settings.fsr4.detected", { gpu: gpuText(main, msg) }) : msg("settings.fsr4.detecting")}
      </p>
      {rdna4 ? <Banner tone="info" title={msg("settings.fsr4.rdna4Title")} body={msg("settings.fsr4.rdna4Body")} /> : null}
      <RadioCardList
        label={msg("settings.fsr4Build")}
        options={visible}
        value={current}
        disabled={!settings || patcher.busy}
        onChange={(id) => {
          if (id !== current) void patcher.run({ fsr4_pack: id as api.ParamsOf<"settings.set">["fsr4_pack"] });
        }}
      />
      {!amd && main ? <p className="fgsa-tools-small">{msg("settings.fsr4.notAmd")}</p> : null}
      <p className="fgsa-tools-small">{msg("settings.fsr4.crashTip")}</p>
      <PatchError error={patcher.error} />
    </Card>
  );
}

// ---- HelixSR folder ------------------------------------------------------------------------------

export function HelixCard() {
  const msg = useMessages();
  const text = useToolError();
  const client = useClient();
  const { navigate } = useRouter();
  const { settings, refetch: refetchSettings, patch } = useSettings();
  const status = useRpc("helixsr.status", {});
  const [path, setPath] = useState("");
  const choose = useAction<api.ResultOf<"helixsr.set_folder">>();
  const clear = useAction<api.SettingsDto>();
  const chosen = settings?.helixsr_folder ?? null;
  const found = status.data?.folder ?? null;
  const folder = chosen ?? found;

  const use = async (typed: string = path) => {
    const trimmed = typed.trim();
    if (!trimmed) return;
    const done = await choose.run(() => client.call("helixsr.set_folder", { path: trimmed }));
    if (done) {
      setPath("");
      await Promise.all([refetchSettings(), status.refetch()]);
    }
  };
  // The system's folder picker; the typed field below stays for pasting and outside the shell.
  const browse = async () => {
    const picked = await pickFolder({ title: msg("settings.helix.pickTitle"), startPath: path.trim() || folder });
    if (picked === null) return;
    setPath(picked);
    await use(picked);
  };
  const forget = async () => {
    const done = await clear.run(() => patch({ helixsr_folder: "" }));
    if (done) await status.refetch();
  };

  return (
    <Card id="helixsr" title={msg("settings.card.helixsr")}>
      <p className="fgsa-tools-quiet">{msg("settings.helix.intro")}</p>
      <dl className="fgsa-tools-kv">
        <dt>{msg("settings.helix.folder")}</dt>
        <dd className={folder ? "fgsa-tools-mono" : undefined} data-testid="helix-folder">
          {folder ?? msg("settings.helix.none")}
        </dd>
        {folder ? (
          <>
            <dt>{msg("settings.helix.origin")}</dt>
            <dd>{chosen ? msg("settings.helix.chosen") : msg("settings.helix.auto")}</dd>
          </>
        ) : null}
        {status.data?.version ? (
          <>
            <dt>{msg("settings.helix.version")}</dt>
            <dd>{status.data.version}</dd>
          </>
        ) : null}
      </dl>
      {status.data?.folder && status.data.problem ? (
        <Banner tone="warn" title={msg(`settings.helix.problem.${status.data.problem}`)} />
      ) : null}
      <div className="fgsa-tools-path">
        <input
          className="fgsa-tools-input"
          type="text"
          value={path}
          aria-label={msg("settings.helix.pathLabel")}
          placeholder={msg("settings.helix.pathPlaceholder")}
          onChange={(event) => setPath(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void use();
          }}
        />
        <Button size="sm" icon="folder" disabled={choose.busy} onClick={() => void browse()}>
          {msg("action.browse")}
        </Button>
        <Button size="sm" loading={choose.busy} disabled={path.trim() === ""} onClick={() => void use()}>
          {msg("settings.helix.choose")}
        </Button>
        <Button size="sm" variant="ghost" loading={clear.busy} disabled={!chosen} onClick={() => void forget()}>
          {msg("settings.helix.clear")}
        </Button>
      </div>
      {choose.error ? <Banner tone="danger" title={text(choose.error)} /> : null}
      {clear.error ? <Banner tone="danger" title={text(clear.error)} /> : null}
      <div className="fgsa-tools-toolbar">
        <Button size="sm" variant="ghost" icon="download" onClick={() => navigate("updates")}>
          {msg("settings.helix.download")}
        </Button>
      </div>
    </Card>
  );
}

// ---- show unavailable options ----------------------------------------------------------------------

export function UnavailableCard() {
  const msg = useMessages();
  const [show, setShow] = useShowUnavailable();
  return (
    <Card id="unavailable" title={msg("settings.card.unavailable")}>
      <SwitchRow label={msg("settings.unavailable.label")} checked={show} onChange={setShow} />
      <p className="fgsa-tools-small">{msg("settings.unavailable.help")}</p>
    </Card>
  );
}
