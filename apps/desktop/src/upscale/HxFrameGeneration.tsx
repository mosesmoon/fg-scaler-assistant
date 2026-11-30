// HelixSR's own frame generation in a game (HelixSR 2.0's, or 3.4's "custom" one): the on/off
// switch, the warning when MAKO generates frames too (allowed), and for 3.4 its settings. HelixSR
// 3.4's frame generation is not verified: the block says so and every setting that is not
// verified carries the label too. Values are checked by the backend; its range errors appear on
// the field they belong to.

import { useEffect, useMemo, useState } from "react";
import { api, Banner, Button, NumberField, Select, Switch, Tag } from "@fgsa/ui";
import { useClient } from "../client";
import { useRpc } from "../hooks";
import { useMessages } from "../messages";
import { useUpscaleError } from "./errors";
import { hxBlockText } from "./names";
import type { ComboWarning, HxFgConfig, HxFgSetting } from "./types";

export interface HxFrameGenerationProps {
  game: api.GameDto;
  /** `scaler.info` of the game says there is a HelixSR frame generation. */
  available: boolean;
  /** Why nothing can be changed now; `undefined`: it can. */
  lockedReason: string | undefined;
  /** Something changed in the game: the panel fetches again. */
  onChanged: () => void | Promise<void>;
  onOpenUpdates: () => void;
}

/** The setting behind each field of the config (ids in `HxFgSetting.id`). */
const SETTING_IDS = {
  multiplier: "DLSSG.OverrideInterpolationCount",
  dynamic: "DLSSG.OverrideForceDMFG",
  target_fps: "DLSSG.FramerateTargetDMFG",
  max_generated_frames: "DlssFrameGeneration.MaxGeneratedFrames",
  scene_change: "DlssFrameGeneration.SceneChange",
  latency_pacing: "DlssFrameGeneration.LatencyPacing",
  pause_in_menu: "HelixSR.PauseFGInMenu",
} as const;

type FieldName = keyof typeof SETTING_IDS;

/** The release notes' known issues, by the key the backend sends. */
const KNOWN_ISSUES: Record<string, string> = {
  "helixsr.known_issue.menu_interpolated": "upscale.hxfg.issue.menu_interpolated",
  "helixsr.known_issue.fast_camera_halo": "upscale.hxfg.issue.fast_camera_halo",
  "helixsr.known_issue.preset_k_overlay_freeze": "upscale.hxfg.issue.preset_k_overlay_freeze",
  "helixsr.known_issue.preset_k_deepreuse_hang": "upscale.hxfg.issue.preset_k_deepreuse_hang",
  "helixsr.known_issue.fsr4_full_deepreuse_ghosting": "upscale.hxfg.issue.fsr4_full_deepreuse_ghosting",
  "helixsr.known_issue.preset_k_foliage_sparkle": "upscale.hxfg.issue.preset_k_foliage_sparkle",
  "helixsr.known_issue.hlx_dlss_crash_3_4_0": "upscale.hxfg.issue.hlx_dlss_crash_3_4_0",
};

const FIELD_LABELS: Record<FieldName, string> = {
  multiplier: "upscale.hxfg.field.multiplier",
  dynamic: "upscale.hxfg.field.dynamic",
  target_fps: "upscale.hxfg.field.target_fps",
  max_generated_frames: "upscale.hxfg.field.max_generated_frames",
  scene_change: "upscale.hxfg.field.scene_change",
  latency_pacing: "upscale.hxfg.field.latency_pacing",
  pause_in_menu: "upscale.hxfg.field.pause_in_menu",
};

const FIELD_HELP: Record<FieldName, string> = {
  multiplier: "upscale.hxfg.help.multiplier",
  dynamic: "upscale.hxfg.help.dynamic",
  target_fps: "upscale.hxfg.help.target_fps",
  max_generated_frames: "upscale.hxfg.help.max_generated_frames",
  scene_change: "upscale.hxfg.help.scene_change",
  latency_pacing: "upscale.hxfg.help.latency_pacing",
  pause_in_menu: "upscale.hxfg.help.pause_in_menu",
};

type FieldErrors = Partial<Record<"multiplier" | "target_fps" | "max_generated_frames", string>>;

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function Row(props: { name: FieldName; settings: ReadonlyArray<HxFgSetting>; error?: string | undefined; children: React.ReactNode }) {
  const msg = useMessages();
  const setting = props.settings.find((candidate) => candidate.id === SETTING_IDS[props.name]);
  return (
    <div className="upscale-row" data-field={props.name}>
      <div className="upscale-row__label">
        <span>
          {msg(FIELD_LABELS[props.name])}
          {setting && !setting.verified ? (
            <>
              {" "}
              <Tag kind="neutral" label={msg("upscale.unverified")} />
            </>
          ) : null}
        </span>
        <span className="upscale-row__help">{msg(FIELD_HELP[props.name])}</span>
      </div>
      <div className="upscale-row__control">{props.children}</div>
      {props.error ? (
        <p className="upscale-error" role="alert">
          {props.error}
        </p>
      ) : null}
    </div>
  );
}

/** The HelixSR frame generation block of the upscaling column. Renders nothing when there is none. */
export function HxFrameGeneration({ game, available, lockedReason, onChanged, onOpenUpdates }: HxFrameGenerationProps) {
  const msg = useMessages();
  const client = useClient();
  const errorText = useUpscaleError();
  const fg = useRpc("scaler.hx_frame_generation", { id: game.id }, { enabled: available });
  const dto = fg.data;
  const [draft, setDraft] = useState<HxFgConfig | null>(null);
  const [fieldErrors, setFieldErrors] = useState<FieldErrors>({});
  const [error, setError] = useState<string | null>(null);
  const [combo, setCombo] = useState<ComboWarning | null>(null);
  const [busy, setBusy] = useState(false);

  const savedConfig = dto?.config ?? null;
  useEffect(() => {
    setDraft(savedConfig);
    setFieldErrors({});
  }, [JSON.stringify(savedConfig)]); // eslint-disable-line react-hooks/exhaustive-deps

  const dirty = draft !== null && savedConfig !== null && !same(draft, savedConfig);
  const knownIssues = useMemo(() => (dto?.known_issue_keys ?? []).map((key) => msg(KNOWN_ISSUES[key] ?? key)), [dto, msg]);

  if (!available || !dto || dto.kind === "none") return null;
  const on = dto.state === "on";
  const settings = dto.settings;
  const present = (name: FieldName) => settings.some((setting) => setting.id === SETTING_IDS[name]);
  const comboWarning = combo ?? dto.combo_warning;
  const switchOff = lockedReason !== undefined || (dto.block !== null && !on);
  const reason = lockedReason ?? (dto.block !== null && !on ? hxBlockText(msg, dto.block) : undefined);

  async function toggle(next: boolean) {
    setBusy(true);
    setError(null);
    try {
      const warning = await client.call("scaler.hx_set_frame_generation", { id: game.id, on: next });
      setCombo(next ? warning : null);
      await fg.refetch();
      await onChanged();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    if (!draft) return;
    setBusy(true);
    setError(null);
    setFieldErrors({});
    try {
      await client.call("scaler.hx_set_frame_generation_config", { id: game.id, config: draft });
      await fg.refetch();
    } catch (failure) {
      const text = errorText(failure);
      if (api.isErrorCode(failure, "frame_generation_multiplier_invalid")) setFieldErrors({ multiplier: text });
      else if (api.isErrorCode(failure, "frame_generation_target_fps_invalid")) setFieldErrors({ target_fps: text });
      else if (api.isErrorCode(failure, "frame_generation_cap_invalid")) setFieldErrors({ max_generated_frames: text });
      else setError(text);
    } finally {
      setBusy(false);
    }
  }

  const patch = (change: Partial<HxFgConfig>) => setDraft((current) => (current ? { ...current, ...change } : current));
  const multipliers = Array.from({ length: Math.max(0, dto.max_multiplier - 1) }, (_, index) => index + 2);

  return (
    <section className="upscale-hxfg" aria-label={msg("upscale.hxfg.title")} data-testid="upscale-hxfg">
      <h5 className="upscale-subtitle">
        {msg("upscale.hxfg.title")}
        {dto.unverified || dto.kind === "custom" ? <Tag kind="neutral" label={msg("upscale.unverified")} /> : null}
      </h5>
      <div className="upscale-row upscale-row--inline">
        <div className="upscale-row__label">
          <span id={`hxfg-label-${game.id}`}>{msg("upscale.hxfg.switch")}</span>
          <span className="upscale-row__help">{msg("upscale.hxfg.switchHelp")}</span>
        </div>
        <Switch
          labelledBy={`hxfg-label-${game.id}`}
          checked={on}
          disabled={switchOff || busy}
          onChange={(next) => void toggle(next)}
        />
      </div>
      {reason ? (
        <p className="upscale-row__note" data-testid="upscale-hxfg-reason">
          {reason}
          {dto.block === "not_built" || dto.block === "no_folder" ? (
            <>
              {" "}
              <Button size="sm" variant="ghost" onClick={onOpenUpdates}>
                {msg("reason.goToUpdates")}
              </Button>
            </>
          ) : null}
        </p>
      ) : null}
      {comboWarning === "two_frame_generators" ? (
        <Banner tone="warn" title={msg("upscale.combo.twoFrameGenerators")} data-testid="upscale-hxfg-combo" />
      ) : null}
      {dto.unverified ? <Banner tone="info" title={msg("upscale.hxfg.unverifiedNote")} /> : null}
      {error ? (
        <p className="upscale-error" role="alert">
          {error}
        </p>
      ) : null}

      {dto.kind === "custom" && draft ? (
        <fieldset className="upscale-settings" disabled={lockedReason !== undefined || busy}>
          <legend className="upscale-settings__legend">{msg("upscale.hxfg.settings")}</legend>
          {present("multiplier") ? (
            <Row name="multiplier" settings={settings} error={fieldErrors.multiplier}>
              <Select
                size="sm"
                label={msg(FIELD_LABELS.multiplier)}
                options={[
                  { value: "auto", label: msg("upscale.hxfg.auto") },
                  ...multipliers.map((value) => ({ value: String(value), label: msg("upscale.hxfg.times", { n: value }) })),
                ]}
                value={draft.multiplier === null ? "auto" : String(draft.multiplier)}
                onChange={(value) => patch({ multiplier: value === "auto" ? null : Number(value) })}
              />
            </Row>
          ) : null}
          {present("dynamic") && dto.dynamic_supported ? (
            <Row name="dynamic" settings={settings}>
              <Switch label={msg(FIELD_LABELS.dynamic)} checked={draft.dynamic} onChange={(value) => patch({ dynamic: value })} />
            </Row>
          ) : null}
          {present("target_fps") && draft.dynamic ? (
            <Row name="target_fps" settings={settings} error={fieldErrors.target_fps}>
              <Switch
                label={msg("upscale.hxfg.autoFps")}
                checked={draft.target_fps === null}
                onChange={(value) => patch({ target_fps: value ? null : 60 })}
              />
              <span className="upscale-row__inline-text">{msg("upscale.hxfg.autoFps")}</span>
              {draft.target_fps !== null ? (
                <NumberField
                  label={msg(FIELD_LABELS.target_fps)}
                  value={draft.target_fps}
                  min={10}
                  max={600}
                  unit="FPS"
                  onChange={(value) => patch({ target_fps: value })}
                />
              ) : null}
            </Row>
          ) : null}
          {present("max_generated_frames") ? (
            <Row name="max_generated_frames" settings={settings} error={fieldErrors.max_generated_frames}>
              <NumberField
                label={msg(FIELD_LABELS.max_generated_frames)}
                value={draft.max_generated_frames}
                min={1}
                max={5}
                onChange={(value) => patch({ max_generated_frames: value })}
              />
            </Row>
          ) : null}
          {present("scene_change") ? (
            <Row name="scene_change" settings={settings}>
              <Switch label={msg(FIELD_LABELS.scene_change)} checked={draft.scene_change} onChange={(value) => patch({ scene_change: value })} />
            </Row>
          ) : null}
          {present("latency_pacing") ? (
            <Row name="latency_pacing" settings={settings}>
              <Switch label={msg(FIELD_LABELS.latency_pacing)} checked={draft.latency_pacing} onChange={(value) => patch({ latency_pacing: value })} />
            </Row>
          ) : null}
          {present("pause_in_menu") ? (
            <Row name="pause_in_menu" settings={settings}>
              <Switch label={msg(FIELD_LABELS.pause_in_menu)} checked={draft.pause_in_menu} onChange={(value) => patch({ pause_in_menu: value })} />
            </Row>
          ) : null}
          {dirty ? (
            <div className="upscale-settings__buttons">
              <Button size="sm" onClick={() => setDraft(savedConfig)}>
                {msg("action.discard")}
              </Button>
              <Button size="sm" variant="switch" loading={busy} onClick={() => void apply()}>
                {msg("action.apply")}
              </Button>
            </div>
          ) : null}
        </fieldset>
      ) : null}

      {knownIssues.length > 0 ? (
        <div className="upscale-issues">
          <h6 className="upscale-subtitle upscale-subtitle--small">{msg("upscale.hxfg.knownIssues")}</h6>
          <ul className="upscale-list" aria-label={msg("upscale.hxfg.knownIssues")}>
            {knownIssues.map((text) => (
              <li key={text}>{text}</li>
            ))}
          </ul>
        </div>
      ) : null}
    </section>
  );
}
