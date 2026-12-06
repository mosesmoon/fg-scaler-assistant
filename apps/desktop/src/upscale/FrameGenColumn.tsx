// The frame generation column of the expanded game card (MAKO): the "use MAKO in this game" switch
// (applies at once), the quick settings (model, mode, multiplier or target FPS) of the power set
// MAKO uses now, and the way to the full MAKO settings. MAKO that is missing, managed by someone
// else or without a configuration says so and points to the components page.

import { useEffect, useRef, useState } from "react";
import { Banner, Button, ConceptPanel, ExplainBox, Icon, Segmented, Slider, Switch, Tag, type api } from "@fgsa/ui";
import { useChangeFlow } from "../changeFlow";
import { useClient } from "../client";
import { useRpc, type RpcState } from "../hooks";
import { useMessages, type MessageFunction } from "../messages";
import { useUpscaleError } from "./errors";
import { reasonOf } from "./names";
import type { ComboWarning, MakoPolicy, MakoWarning } from "./types";

export interface FrameGenColumnProps {
  game: api.GameDto;
  /** `scaler.options` of the game: MAKO's own entry says whether it can be used and warns about a second frame generator. */
  options: RpcState<"scaler.options">;
  onChanged: () => void;
  /** Opens the components page. */
  onOpenUpdates: () => void;
  /** Switches the card to the MAKO settings tab. */
  onOpenMakoSettings: () => void;
}

type Value = boolean | number | string;

/** The three models of the picker, by the value MAKO stores. */
const MODELS = [
  { value: "mako-fg", key: "setting.fg_model.option.mako-fg" },
  { value: "lsfg-quality", key: "setting.fg_model.option.lsfg-quality" },
  { value: "lsfg-performance", key: "setting.fg_model.option.lsfg-performance" },
] as const;

const POWER_NAMES = { base: "power.base", handheld: "power.handheld", docked: "power.docked" } as const;

const POLICY_NOTES: Partial<Record<MakoPolicy["kind"], string>> = {
  managed_by_system_package: "upscale.fg.policy.managed_by_system_package",
  managed_by_decky: "upscale.fg.policy.managed_by_decky",
  conflict: "upscale.fg.policy.conflict",
  unknown_owner: "upscale.fg.policy.unknown_owner",
};

/** Debounce of the slider: the value is written once it has rested. */
const SLIDER_DELAY_MS = 400;

function warningLines(msg: MessageFunction, warnings: ReadonlyArray<MakoWarning>): string[] {
  return warnings.map((warning) => {
    switch (warning.kind) {
      case "no_executable":
        return msg("upscale.fg.warn.no_executable");
      case "released_from_default":
        return msg("upscale.fg.warn.released_from_default", { processes: warning.processes.join(", "), profile: warning.default_profile });
      case "shared_with_other_profile":
        return msg("upscale.fg.warn.shared_with_other_profile", { processes: warning.processes.join(", "), profile: warning.profile });
    }
  });
}

function numberOf(value: Value | undefined, fallback: number): number {
  return typeof value === "number" ? value : typeof value === "string" && value.trim() !== "" && Number.isFinite(Number(value)) ? Number(value) : fallback;
}

/** The quick settings of MAKO for the game; they are read from and written to the profile at once. */
function QuickSettings({ game, onChanged }: { game: api.GameDto; onChanged: () => void }) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useUpscaleError();
  const lossless = useRpc("lossless.status", {});
  const view = useRpc("mako.settings", { id: game.id }, { refetchOn: ["games_rescanned"] });
  const [error, setError] = useState<string | null>(null);
  const [restart, setRestart] = useState(false);
  const [fps, setFps] = useState<number | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const viewRef = useRef(view.data);
  viewRef.current = view.data;

  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );

  const data = view.data;
  if (view.error && !data) {
    return (
      <p className="upscale-error" role="alert">
        {errorText(view.error)}
      </p>
    );
  }
  if (!data) return null;

  const fields = data.sections.flatMap((section) => section.fields);
  const field = (id: string) => fields.find((candidate) => candidate.id === id);
  const values = data.values;
  const adaptive = values.adaptive === true || values.adaptive === "true";
  const ratio = field("multiplier")?.kind;
  const rangeOf = (kind: typeof ratio, fallback: [number, number]): [number, number] =>
    kind && (kind.type === "ratio" || kind.type === "int") ? [kind.min, kind.max] : fallback;
  const [minMultiplier, maxMultiplier] = rangeOf(ratio, [2, 5]);
  const [minFps, maxFps] = rangeOf(field("target_fps")?.kind, [10, 1000]);
  const fgModel = String(values.fg_model ?? "mako-fg");
  const hasLossless = lossless.data?.found != null;

  async function write(change: Record<string, Value>) {
    if (!viewRef.current) return;
    setError(null);
    try {
      const applied = await client.call("mako.apply_settings", { id: game.id, power_set: viewRef.current.power_set, values: change });
      if (applied.needs_restart) setRestart(true);
      await view.refetch();
      onChanged();
    } catch (failure) {
      setError(errorText(failure));
      setFps(null);
      await view.refetch();
    }
  }

  const multipliers = Array.from({ length: Math.max(0, maxMultiplier - minMultiplier + 1) }, (_, index) => minMultiplier + index);
  const targetFps = fps ?? numberOf(values.target_fps, 120);
  const maxFactor = numberOf(values.adaptive_max_multiplier, 3);
  const active = data.active_power;

  return (
    <div className="upscale-quick" data-testid="upscale-quick">
      {field("fg_model") ? (
        <div className="upscale-row">
          <div className="upscale-row__label">
            <span>{msg("mako.model")}</span>
          </div>
          <Segmented
            full
            label={msg("mako.model")}
            options={MODELS.map((model) => {
              const locked = model.value !== "mako-fg" && !hasLossless;
              return {
                value: model.value,
                label: msg(model.key),
                disabled: locked,
                ...(locked ? { reason: msg("reason.needsLossless") } : {}),
              };
            })}
            value={fgModel}
            onChange={(value) => void write({ fg_model: value })}
          />
          {!hasLossless ? (
            <p className="upscale-row__note upscale-row__note--lock">
              <Icon name="lock" size="sm" />
              <span>{msg("reason.needsLossless")}</span>
            </p>
          ) : null}
        </div>
      ) : (
        <p className="upscale-row__note">{msg("mako.needsVersion", { version: "5.0" })}</p>
      )}

      <div className="upscale-row">
        <div className="upscale-row__label">
          <span>{msg("mako.mode")}</span>
        </div>
        <Segmented
          full
          label={msg("mako.mode")}
          options={[
            { value: "fixed", label: msg("mako.modeFixed") },
            { value: "adaptive", label: msg("mako.modeAdaptive") },
          ]}
          value={adaptive ? "adaptive" : "fixed"}
          onChange={(value) => void write({ adaptive: value === "adaptive" })}
        />
      </div>

      {adaptive ? (
        <div className="upscale-row">
          <div className="upscale-row__label">
            <span>{msg("mako.targetFps")}</span>
            <span className="upscale-row__help">{msg("upscale.fg.targetValue", { fps: targetFps, max: maxFactor })}</span>
          </div>
          <Slider
            label={msg("mako.targetFps")}
            min={minFps}
            max={Math.min(maxFps, 360)}
            value={Math.min(targetFps, 360)}
            format={(value) => `${value} FPS`}
            showValue={false}
            onChange={(value) => {
              setFps(value);
              if (timer.current) clearTimeout(timer.current);
              timer.current = setTimeout(() => void write({ target_fps: value }), SLIDER_DELAY_MS);
            }}
          />
        </div>
      ) : (
        <div className="upscale-row">
          <div className="upscale-row__label">
            <span>{msg("mako.multiplier")}</span>
          </div>
          <Segmented
            full
            label={msg("mako.multiplier")}
            options={multipliers.map((value) => ({ value: String(value), label: msg("upscale.fg.times", { n: value }) }))}
            value={String(numberOf(values.multiplier, 2))}
            onChange={(value) => void write({ multiplier: Number(value) })}
          />
        </div>
      )}

      {error ? (
        <p className="upscale-error" role="alert">
          {error}
        </p>
      ) : null}
      {restart ? <p className="upscale-row__note">{msg("tag.restartTip")}</p> : null}

      <div className="upscale-editing">
        <Tag kind="neutral" label={`${msg("power.label")} ${msg(POWER_NAMES[data.power_set])}`} />
        <span className="upscale-editing__text">
          {data.power_set === active ? msg("upscale.fg.usingThis") : msg("power.using", { mode: msg(POWER_NAMES[active]) })}
        </span>
      </div>
    </div>
  );
}

/** The frame generation column. */
export function FrameGenColumn({ game, options, onChanged, onOpenUpdates, onOpenMakoSettings }: FrameGenColumnProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useUpscaleError();
  const status = useRpc("mako.status", {}, { refetchOn: ["games_rescanned"] });
  const [override, setOverride] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<{ text: string; retry: () => void } | null>(null);
  const [notes, setNotes] = useState<string[]>([]);
  const [combo, setCombo] = useState<ComboWarning | null | undefined>(undefined);
  const flow = useChangeFlow(game.display_title);

  const slot = game.frame_generation.kind;
  // The card's own state wins again once the games page has fetched the game after a change.
  useEffect(() => {
    setOverride(null);
  }, [slot]);
  useEffect(() => {
    setNotes([]);
    setCombo(undefined);
    setError(null);
  }, [game.id]);

  const on = override ?? slot === "mako";
  const makoOption = options.data?.find((option) => option.id === "mako");
  const blockedReason = makoOption?.availability.kind === "unavailable" ? reasonOf(msg, makoOption.availability.reason, game.api).text : null;
  const makoStatus = status.data;
  const missing = makoStatus ? !makoStatus.installed : false;
  const configBlocked = makoStatus ? makoStatus.installed && (makoStatus.config === "missing" || makoStatus.config === "unreadable") : false;
  const policyNote = makoStatus ? POLICY_NOTES[makoStatus.policy.kind] : undefined;
  const cannotEnable = missing || configBlocked || blockedReason !== null;
  const comboWarning = on ? (combo === undefined ? (makoOption?.combo_warning ?? null) : combo) : null;

  async function enable() {
    setBusy(true);
    setError(null);
    try {
      const report = await client.call("mako.enable", { id: game.id });
      setNotes(warningLines(msg, report.warnings));
      setCombo(report.combo_warning);
      setOverride(true);
      onChanged();
      await options.refetch();
    } catch (failure) {
      setError({ text: errorText(failure), retry: () => void enable() });
    } finally {
      setBusy(false);
    }
  }

  async function disable() {
    setBusy(true);
    setError(null);
    try {
      await client.call("mako.disable", { id: game.id, remove_profile: false });
      setNotes([]);
      setCombo(null);
      setOverride(false);
      onChanged();
      await options.refetch();
    } catch (failure) {
      setError({ text: errorText(failure), retry: () => void disable() });
    } finally {
      setBusy(false);
    }
  }

  async function fixCommand() {
    setBusy(true);
    setError(null);
    try {
      const outcome = await flow.guard(() => client.call("launch.fix_command", { id: game.id }));
      if (outcome.status === "done") {
        setNotes([msg("status.commandFixed")]);
        onChanged();
      }
    } catch (failure) {
      setError({ text: errorText(failure), retry: () => void fixCommand() });
    } finally {
      setBusy(false);
    }
  }

  async function importSettings() {
    setBusy(true);
    setError(null);
    try {
      const report = await client.call("mako.import", { id: game.id });
      setNotes(warningLines(msg, report.warnings));
      onChanged();
    } catch (failure) {
      setError({ text: errorText(failure), retry: () => void importSettings() });
    } finally {
      setBusy(false);
    }
  }

  const switchBlocked = !on && cannotEnable;
  const reason = missing ? msg("banner.makoMissing") : configBlocked ? msg(makoStatus?.config === "missing" ? "upscale.fg.config.missing" : "upscale.fg.config.unreadable") : blockedReason;
  const profile = game.frame_generation.kind === "mako" || game.frame_generation.kind === "profile_only" ? game.frame_generation.profile : null;

  return (
    <ConceptPanel concept="fg" className="upscale-col" data-testid="upscale-fg">
      <div className="upscale-stack">
        {missing ? (
          <Banner
            tone="info"
            title={msg("banner.makoMissing")}
            action={
              <Button size="sm" onClick={onOpenUpdates}>
                {msg("upscale.fg.goToUpdates")}
              </Button>
            }
          />
        ) : null}
        {configBlocked ? (
          <Banner
            tone="warn"
            title={msg(makoStatus?.config === "missing" ? "upscale.fg.config.missing" : "upscale.fg.config.unreadable")}
            action={
              <Button size="sm" onClick={onOpenUpdates}>
                {msg("upscale.fg.goToUpdates")}
              </Button>
            }
          />
        ) : null}
        {policyNote && makoStatus?.installed ? (
          <Banner
            tone="info"
            title={msg(policyNote)}
            action={
              <Button size="sm" onClick={onOpenUpdates}>
                {msg("upscale.fg.goToUpdates")}
              </Button>
            }
          />
        ) : null}

        <div className="upscale-row upscale-row--inline">
          <div className="upscale-row__label">
            <span id={`mako-switch-${game.id}`}>{msg("mako.useInGame")}</span>
            <span className="upscale-row__help">
              {on && profile ? msg("upscale.fg.onHelp", { profile }) : msg("upscale.fg.offHelp")}
            </span>
          </div>
          <Switch
            labelledBy={`mako-switch-${game.id}`}
            checked={on}
            disabled={busy || switchBlocked}
            onChange={(next) => void (next ? enable() : disable())}
          />
        </div>
        {switchBlocked && reason && !missing && !configBlocked ? <p className="upscale-row__note">{reason}</p> : null}

        {slot === "wrapper_without_profile" && !on ? (
          <div className="upscale-action" data-testid="upscale-import">
            <p>{msg("status.noProfile")}</p>
            <Button size="sm" variant="install" loading={busy} onClick={() => void importSettings()}>
              {msg("action.importSettings")}
            </Button>
          </div>
        ) : null}
        {game.launch_command_repeated ? (
          <div className="upscale-action" data-testid="upscale-command-fix">
            <p>{msg("status.commandRepeated")}</p>
            <Button size="sm" variant="install" loading={busy} disabled={busy} onClick={() => void fixCommand()}>
              {msg("action.fixLaunchCommand")}
            </Button>
          </div>
        ) : null}
        {slot === "profile_only" && !on ? (
          <div className="upscale-action" data-testid="upscale-reenable">
            <p>{msg("status.profileOnly")}</p>
            <Button size="sm" variant="install" disabled={busy || switchBlocked} loading={busy} onClick={() => void enable()}>
              {msg("action.reenable")}
            </Button>
          </div>
        ) : null}

        {error ? (
          <div className="upscale-action" role="alert">
            <p className="upscale-error">{error.text}</p>
            <Button size="sm" onClick={error.retry}>
              {msg("action.retry")}
            </Button>
          </div>
        ) : null}
        {comboWarning === "two_frame_generators" ? (
          <Banner tone="warn" title={msg("upscale.combo.twoFrameGenerators")} data-testid="upscale-fg-combo" />
        ) : null}
        {notes.length > 0 ? (
          <ul className="upscale-list" aria-label={msg("upscale.fg.notes")}>
            {notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
        ) : null}

        {on ? (
          <QuickSettings game={game} onChanged={onChanged} />
        ) : (
          <p className="upscale-row__note upscale-dim">{msg("concept.fgOffHint")}</p>
        )}

        <div className="upscale-fullrow">
          <Button size="sm" icon="sliders" disabled={!on} onClick={onOpenMakoSettings}>
            {msg("mako.allSettings")}
          </Button>
          {profile ? <span className="upscale-fullrow__text">{msg("mako.profileTag", { profile })}</span> : null}
          {makoStatus?.version ? <span className="upscale-fullrow__text">{msg("upscale.fg.rendererVersion", { version: makoStatus.version })}</span> : null}
        </div>

        <ExplainBox icon="info">{msg("concept.both")}</ExplainBox>
      </div>
      {flow.dialog}
    </ConceptPanel>
  );
}
