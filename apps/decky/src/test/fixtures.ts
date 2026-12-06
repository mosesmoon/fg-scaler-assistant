// Invented data for tests: games, options, plans and a backend that answers from handlers. No real
// game names or artwork.

import { api } from "@fgsa/ui";
import { setClient } from "../backend/client";
import type { BackendOption, ChoicePlan, ComponentDto, GameDto, MakoSettingsView, MakoStatus, RuntimePoll } from "../types";

export function makeGame(overrides: Partial<GameDto> = {}): GameDto {
  const id = overrides.id ?? "steam:1001";
  return {
    id,
    title: "Test Game",
    display_title: "Test Game",
    names: {},
    badges: [{ kind: "steam", source: id, write_target: true, flatpak: false }],
    cover: null,
    folder: "/games/test",
    folder_origin: "launcher",
    api: "dx12",
    builtin_upscalers: ["fsr31"],
    dlss_frame_generation: false,
    anti_cheat: [],
    platform: "windows",
    frame_generation: { kind: "off" },
    upscaling: { kind: "none" },
    can_upscale: true,
    status: { kind: "not_configured" },
    running: false,
    issues: [],
    foreign: [],
    write_target: null,
    optiscaler_name: null,
    compat: null,
    mako_managed: false,
    launch_command_repeated: false,
    ...overrides,
  };
}

/** A game with MAKO on (fixed ×3). */
export function makoGame(overrides: Partial<GameDto> = {}): GameDto {
  return makeGame({
    frame_generation: { kind: "mako", profile: "test", summary: { model: "mako_fg", adaptive: false, multiplier: 3, max_multiplier: 3, target_fps: null, paused: false } },
    status: { kind: "configured" },
    mako_managed: true,
    ...overrides,
  });
}

export function makeOption(id: string, overrides: Partial<BackendOption> = {}): BackendOption {
  return {
    id,
    availability: { kind: "available" },
    current: false,
    experimental: false,
    single_player_only: false,
    one_time_warning: null,
    needs_download: [],
    needs_helixsr_build: false,
    helixsr_downloads: null,
    needs_confirmation: [],
    verified: true,
    combo_warning: null,
    ...overrides,
  };
}

export const defaultOptions = (): BackendOption[] => [
  makeOption("mako"),
  makeOption("fsr4:exact", { availability: { kind: "recommended" } }),
  makeOption("fsr4:lossy", { one_time_warning: "fsr4_lossy_r2" }),
  makeOption("fsr4:lite"),
  makeOption("fsr4:lite_lossy", { one_time_warning: "fsr4_lite_lossy" }),
  makeOption("fsr3"),
  makeOption("helixsr:scaler", { availability: { kind: "unavailable", reason: { kind: "needs_helix_sr_build" } }, needs_helixsr_build: true }),
  makeOption("anr_fg", { experimental: true }),
];

export function makePlan(overrides: Partial<ChoicePlan> = {}): ChoicePlan {
  return {
    game: "steam:1001",
    backend: "fsr4:exact",
    current: null,
    kind: "install",
    block: null,
    steps: [{ kind: "download", components: [{ key: "fsr4-dll:rx7000", component: "fsr4-dll", version: "dll-2026-11-05", size: 9_437_184 }], total_bytes: 9_437_184 }],
    confirmations: [],
    combo_warning: null,
    launch_failure: null,
    running: false,
    ...overrides,
  };
}

export function applyResult(game = "steam:1001", backend = "fsr4:exact"): api.ApplyResult {
  return { game, backend, previous: null, kind: "install", optiscaler_name: null, moved_aside: [], kept: [], downloaded: [], launch: [], steam_restarted: false, combo_warning: null, frame_generation: null };
}

export function component(overrides: Partial<ComponentDto> = {}): ComponentDto {
  return { key: "optiscaler:0.9.4", component: "optiscaler", installed: ["0.9.3"], manifest_version: "0.9.4", state: "update_available", size: 12_000_000, experimental: false, used_by: 1, ...overrides };
}

export function makoView(values: Record<string, boolean | number | string> = {}, overrides: Partial<MakoSettingsView> = {}): MakoSettingsView {
  const field = (id: string, kind: MakoSettingsView["sections"][number]["fields"][number]["kind"], extra: Record<string, unknown> = {}) => ({
    id,
    kind,
    unit: "none" as const,
    default: false as boolean | number | string,
    needs_restart: false,
    min_generation: "V4_0" as const,
    visible: "always" as const,
    enabled: "always" as const,
    label_key: `setting.${id}.label`,
    desc_key: `setting.${id}.desc`,
    ...extra,
  });
  return {
    game: "steam:1001",
    profile: "test",
    generation: "v5_0",
    capabilities: { mako_fg: true, power_sets: true, gpu_headroom: true, adaptive_target_refresh_rate: true, hdr_quality: true, mailbox_presentation_compatibility: true },
    sections: [
      {
        id: "fg",
        label_key: "setting.section.fg.label",
        icon: "spark",
        visible: "always",
        fields: [
          field("adaptive", { type: "choice", options: [{ value: false, label_key: "setting.adaptive.option.false" }, { value: true, label_key: "setting.adaptive.option.true" }] }, { default: false }),
          field("multiplier", { type: "ratio", min: 2, max: 5 }, { unit: "x", default: 2, visible: "not_adaptive" }),
          field("adaptive_max_multiplier", { type: "ratio", min: 2, max: 5 }, { unit: "x", default: 3, visible: "adaptive" }),
          field("flow_scale", { type: "float", min: 0.25, max: 1, step: 0.25 }, { unit: "percent", default: 0.75 }),
          field("mako_fg_mode", { type: "choice", options: [{ value: "balanced", label_key: "setting.mako_fg_mode.option.balanced" }, { value: "quality", label_key: "setting.mako_fg_mode.option.quality" }] }, { default: "balanced" }),
        ],
      },
      {
        id: "adaptive",
        label_key: "setting.section.adaptive.label",
        icon: "gauge",
        visible: "adaptive",
        fields: [field("target_fps", { type: "int", min: 10, max: 1000, step: 1, off_at_zero: false }, { unit: "fps", default: 60 })],
      },
      {
        id: "scaling",
        label_key: "setting.section.scaling.label",
        icon: "expand",
        visible: "always",
        fields: [
          field("scaling_enabled", { type: "toggle" }, { default: false }),
          field("scaling_method", { type: "choice", options: [{ value: "native", label_key: "setting.scaling_method.option.native" }, { value: "mako", label_key: "setting.scaling_method.option.mako" }] }, { default: "native", enabled: "scaling_on" }),
        ],
      },
      {
        id: "pacing",
        label_key: "setting.section.pacing.label",
        icon: "pulse",
        visible: "always",
        fields: [field("base_fps_cap", { type: "int", min: 0, max: 1000, step: 1, off_at_zero: true }, { unit: "fps", default: 0 })],
      },
    ],
    values: { adaptive: false, multiplier: 3, adaptive_max_multiplier: 3, flow_scale: 0.75, mako_fg_mode: "balanced", target_fps: 90, scaling_enabled: false, scaling_method: "native", base_fps_cap: 0, ...values },
    power_set: "base",
    power_sets: ["base"],
    active_power: "base",
    ...overrides,
  };
}

export function makoStatus(overrides: Partial<MakoStatus> = {}): MakoStatus {
  return {
    installed: true,
    installs: [],
    policy: { kind: "can_update", installed: "5.0.0" },
    version: "5.0.0",
    generation: "v5_0",
    capabilities: { mako_fg: true, power_sets: true, gpu_headroom: true, adaptive_target_refresh_rate: true, hdr_quality: true, mailbox_presentation_compatibility: true },
    update: { kind: "up_to_date" },
    config: {} as MakoStatus["config"],
    launcher: null,
    cli: null,
    lossless_scaling: null,
    ...overrides,
  };
}

export const emptyPoll = (): RuntimePoll => ({ mako: [], upscaler: [], stale: false });

/** A backend that answers from handlers (unknown methods fail with method_not_found); it becomes the client. */
export function installBackend(handlers: api.MockHandlers = {}): api.MockTransport {
  const transport = api.mockTransport(handlers);
  setClient(api.createClient(transport));
  return transport;
}

/** The calls made to one method. */
export function callsTo(transport: api.MockTransport, method: string): unknown[] {
  return transport.calls.filter((entry) => entry.method === method).map((entry) => entry.params);
}
