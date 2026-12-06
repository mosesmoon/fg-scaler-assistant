// A fake backend for the upscaling panel: realistic, invented answers for the methods the panel
// calls, kept in memory per transport. `dev-fixtures/upscale.ts` exposes `handlers` to the app's
// fake backend; the harness and the tests also install `support` (the methods other areas own:
// `scaler.info`, `mako.settings`, `mako.apply_settings`, `scaler.repair`, `scaler.update`).

import { api } from "@fgsa/ui";
import type { DevFixtureContext } from "../dev-fixture";
import type { AnrModelSize, BackendOption, HxFgConfig, HxFrameGenDto, HxUpscalerName, UpscaleInfo } from "./types";

type Handlers = Partial<api.MockTransport["handlers"]>;
type Component = BackendOption["needs_download"][number];

/** Delay between the steps of a fake task: none in tests, visible in the browser. */
const STEP_MS = import.meta.env.MODE === "test" ? 0 : 350;

const sleep = (ms: number) => (ms > 0 ? new Promise<void>((resolve) => setTimeout(resolve, ms)) : Promise.resolve());

/** What a scenario can change about the fake machine and its HelixSR. */
export interface FakeUpscaleOptions {
  /** HelixSR is downloaded and built, so its ways can be chosen (default: no). */
  helixBuilt?: boolean;
  /** Lossless Scaling is installed, so the LSFG models are available (default: no). */
  lossless?: boolean;
  /** MAKO Renderer is installed (default: yes). */
  makoInstalled?: boolean;
  /** HelixSR's frame generation: the 3.4 "custom" one (default) or 2.0's DLSS-G one. */
  hxKind?: "custom" | "dlssg";
  /** Why HelixSR's frame generation cannot be switched on. */
  hxBlock?: HxFrameGenDto["block"];
  /** Steam is running without a reachable client for these games (they get the close-Steam question). */
  steamMustClose?: (game: api.GameDto) => boolean;
}

interface GameState {
  backend: string | null;
  mako: boolean;
  fgOn: boolean;
  fgConfig: HxFgConfig;
  hxUpscaler: HxUpscalerName;
  anr: AnrModelSize;
  settings: Record<string, boolean | number | string>;
  issues: UpscaleInfo["issues"];
  update: UpscaleInfo["update"];
}

/** The fake upscaling backend of one transport. */
export interface FakeUpscale {
  /** What the app's fake backend answers (`dev-fixtures/upscale.ts`). */
  handlers: Handlers;
  /** The methods other areas own, for the harness and the tests. */
  support: Handlers;
  /** The fake state of a game (tests look at it). */
  stateOf(id: string): GameState;
}

const OPTISCALER: Component = { key: "optiscaler", component: "optiscaler", version: "0.9.4", size: 24_000_000 };
const FSR4_DLL: Component = { key: "fsr4-rx7000", component: "fsr4-dll", version: "2026-11-05", size: 9_000_000 };
const AMD_LITE: Component = { key: "amd-driver-lite", component: "amd-driver-lite", version: "4.1.2", size: 113_000_000 };
const ANR: Component = { key: "anr-fg", component: "anr-fg", version: "0.3.1", size: 18_000_000 };

const MODIFIED = new Set(["fsr4:lite_lossy", "fsr4:lite", "fsr4:lossy", "fsr4:valve_deck", "fsr4:amd_lite"]);
const WARNINGS: Record<string, string> = { "fsr4:lossy": "fsr4_lossy_r2", "fsr4:lite_lossy": "fsr4_lite_lossy" };
const IDS = [
  "fsr4:lite_lossy",
  "fsr4:lite",
  "fsr4:exact",
  "fsr4:lossy",
  "fsr4:valve_deck",
  "fsr4:amd_lite",
  "fsr4:native",
  "fsr3",
  "opti_helix",
  "helixsr:scaler",
  "helixsr:direct",
  "helixsr:optiscaler",
  "helixsr:dlss",
  "anr_fg",
];

const FG_SETTINGS: HxFrameGenDto["settings"] = [
  { id: "HelixSR.QuickFlow", kind: "choice", choices: ["on", "off"], min: null, max: null, default: "auto", verified: false, label_key: "hx_fg.setting.quick_flow.label", editable: false },
  { id: "HelixSR.PauseFGInMenu", kind: "choice", choices: ["on", "off"], min: null, max: null, default: "off", verified: false, label_key: "hx_fg.setting.pause_in_menu.label", editable: true },
  { id: "DLSSG.OverrideInterpolationCount", kind: "range", choices: [], min: 1, max: 5, default: "auto", verified: false, label_key: "hx_fg.setting.multiplier.label", editable: true },
  { id: "DLSSG.OverrideForceDMFG", kind: "choice", choices: ["on", "off"], min: null, max: null, default: "off", verified: false, label_key: "hx_fg.setting.dynamic.label", editable: true },
  { id: "DLSSG.FramerateTargetDMFG", kind: "range", choices: [], min: 10, max: 600, default: "auto", verified: false, label_key: "hx_fg.setting.target_fps.label", editable: true },
  { id: "DlssFrameGeneration.MaxGeneratedFrames", kind: "range", choices: [], min: 1, max: 5, default: "5", verified: false, label_key: "hx_fg.setting.max_generated_frames.label", editable: true },
  { id: "DlssFrameGeneration.SceneChange", kind: "choice", choices: ["on", "off"], min: null, max: null, default: "on", verified: true, label_key: "hx_fg.setting.scene_change.label", editable: true },
  { id: "DlssFrameGeneration.LatencyPacing", kind: "choice", choices: ["on", "off"], min: null, max: null, default: "on", verified: true, label_key: "hx_fg.setting.latency_pacing.label", editable: true },
];

const HX_KNOWN_ISSUES = [
  "helixsr.known_issue.menu_interpolated",
  "helixsr.known_issue.fast_camera_halo",
  "helixsr.known_issue.preset_k_overlay_freeze",
  "helixsr.known_issue.preset_k_deepreuse_hang",
  "helixsr.known_issue.fsr4_full_deepreuse_ghosting",
  "helixsr.known_issue.preset_k_foliage_sparkle",
];

function initialBackend(game: api.GameDto): string | null {
  const slot = game.upscaling;
  if (slot.kind === "opti_scaler") {
    if (slot.upscaler === "fsr3") return "fsr3";
    if (slot.upscaler === "opti_helix") return "opti_helix";
    return `fsr4:${slot.variant ?? "exact"}`;
  }
  if (slot.kind === "helix_sr") return `helixsr:${slot.install === "opti_scaler" ? "optiscaler" : slot.install}`;
  if (slot.kind === "anr_fg") return "anr_fg";
  return null;
}

/** Builds the fake backend for the games of a transport. */
export function createFakeUpscale(context: Pick<DevFixtureContext, "transport" | "games">, options: FakeUpscaleOptions = {}): FakeUpscale {
  const { transport, games } = context;
  const states = new Map<string, GameState>();
  const downloaded = new Set<string>();
  const accepted = new Set<string>();
  const steamMustClose = options.steamMustClose ?? ((game: api.GameDto) => game.badges.some((badge) => badge.kind === "shortcut"));
  const hxKind = options.hxKind ?? "custom";

  const gameOf = (id: string): api.GameDto => {
    const game = games.find((candidate) => candidate.id === id);
    if (!game) throw api.makeRpcError("not_found", { kind: "game", id });
    return game;
  };

  const stateOf = (id: string): GameState => {
    let state = states.get(id);
    if (!state) {
      const game = gameOf(id);
      const summary = game.frame_generation.kind === "mako" ? game.frame_generation.summary : null;
      state = {
        backend: initialBackend(game),
        mako: game.frame_generation.kind === "mako",
        fgOn: false,
        fgConfig: { multiplier: null, dynamic: false, target_fps: null, max_generated_frames: 5, scene_change: true, latency_pacing: true, pause_in_menu: false },
        hxUpscaler: "dlss_e",
        anr: "auto",
        settings: {
          fg_model: summary?.model === "lsfg_quality" ? "lsfg-quality" : summary?.model === "lsfg_performance" ? "lsfg-performance" : "mako-fg",
          adaptive: summary?.adaptive ?? false,
          multiplier: summary?.multiplier ?? 2,
          adaptive_max_multiplier: summary?.max_multiplier ?? 3,
          target_fps: summary?.target_fps ?? 90,
        },
        issues: game.issues,
        update: game.status.kind === "update_available" ? { from: "optiscaler-0.9.3", to: "optiscaler-0.9.4", reason: "newer_component" } : null,
      };
      states.set(id, state);
    }
    return state;
  };

  // ---- options ----------------------------------------------------------------------------------

  const components = (id: string): Component[] => {
    const list: Component[] =
      id === "anr_fg" ? [ANR] : id.startsWith("fsr4:") || id === "fsr3" || id === "opti_helix" ? [OPTISCALER, ...(id.startsWith("fsr4:") ? [FSR4_DLL] : [])] : [];
    if (id === "fsr4:amd_lite") list.push(AMD_LITE);
    return list;
  };
  const needs = (id: string): Component[] => components(id).filter((component) => !downloaded.has(component.key));
  // What the games have installed was downloaded earlier.
  for (const game of games) {
    const installed = initialBackend(game);
    if (installed) for (const component of components(installed)) downloaded.add(component.key);
  }

  const blockOf = (id: string, game: api.GameDto): BackendOption["availability"] => {
    const unavailable = (reason: Extract<BackendOption["availability"], { kind: "unavailable" }>["reason"]): BackendOption["availability"] => ({ kind: "unavailable", reason });
    if (game.platform === "linux") return unavailable({ kind: "native_linux" });
    if (!game.can_upscale) return unavailable({ kind: "no_upscaler_to_take_over" });
    const opti = id.startsWith("fsr4:") || id === "fsr3";
    if (opti && game.api === "vulkan") return unavailable({ kind: "wrong_api", needs: ["dx12", "dx11"], game: "vulkan" });
    if (id === "fsr4:native") return unavailable({ kind: "gpu_not_supported", gpu: "amd_rdna3", why: "needs_rdna4" });
    if (id === "fsr4:valve_deck") return unavailable({ kind: "gpu_not_supported", gpu: "amd_rdna3", why: "needs_rdna2" });
    if (id === "opti_helix") return unavailable({ kind: "needs_helix_sr_legacy" });
    if (id.startsWith("helixsr:")) {
      if (id === "helixsr:optiscaler" || id === "helixsr:dlss") return unavailable({ kind: "helix_sr_way_missing" });
      if (!options.helixBuilt && stateOf(game.id).backend !== id) return unavailable({ kind: "needs_helix_sr_build" });
      if (id === "helixsr:direct") return unavailable({ kind: "no_fsr31" });
    }
    if (id === "anr_fg" && !game.dlss_frame_generation) return unavailable({ kind: "no_dlss_frame_generation" });
    return { kind: "available" };
  };

  const fgWarning = (game: api.GameDto): api.ResultOf<"scaler.hx_set_frame_generation"> => {
    const state = stateOf(game.id);
    return state.mako && (state.backend === "anr_fg" || state.fgOn) ? "two_frame_generators" : null;
  };

  const optionsFor = (game: api.GameDto): BackendOption[] => {
    const state = stateOf(game.id);
    const list: BackendOption[] = IDS.map((id) => {
      const needsDownload = needs(id);
      const availability = blockOf(id, game);
      const unavailableHelix = availability.kind === "unavailable" && availability.reason.kind === "needs_helix_sr_build";
      return {
        id,
        availability,
        current: state.backend === id,
        experimental: id === "anr_fg",
        single_player_only: MODIFIED.has(id),
        one_time_warning: WARNINGS[id] && !accepted.has(WARNINGS[id]) ? WARNINGS[id] : null,
        needs_download: needsDownload,
        needs_helixsr_build: unavailableHelix,
        helixsr_downloads: unavailableHelix
          ? { nvidia_dlss: true, nvidia_frame_generation: false, dxc_2607: true, dxc_2609: false, amd_driver: false, dxc_2609_linux_vulkan: false }
          : null,
        needs_confirmation: state.backend === id ? [] : game.anti_cheat,
        verified: !(id === "fsr4:valve_deck" || id === "fsr4:amd_lite" || id.startsWith("helixsr:") || id === "anr_fg"),
        combo_warning: id === "anr_fg" && state.mako ? "two_frame_generators" : null,
      };
    });
    const recommended = ["fsr4:exact", "fsr4:lite_lossy", "fsr3"].find((id) => list.find((option) => option.id === id)?.availability.kind === "available");
    const pick = list.find((option) => option.id === recommended);
    if (pick) pick.availability = { kind: "recommended" };
    const makoBlocked = game.status.kind === "unavailable";
    return [
      {
        id: "mako",
        availability: makoBlocked ? { kind: "unavailable", reason: { kind: "game_unavailable" } } : { kind: "available" },
        current: state.mako,
        experimental: false,
        single_player_only: false,
        one_time_warning: null,
        needs_download: [],
        needs_helixsr_build: false,
        helixsr_downloads: null,
        needs_confirmation: [],
        verified: true,
        combo_warning: state.mako ? fgWarning(game) : null,
      },
      ...list,
    ];
  };

  // ---- plan and apply ---------------------------------------------------------------------------

  const confirmationsFor = (game: api.GameDto, backend: string): api.Confirmation[] => {
    const state = stateOf(game.id);
    const list: api.Confirmation[] = [];
    const missing = needs(backend);
    if (missing.length > 0) list.push({ kind: "download", components: missing, total_bytes: missing.reduce((sum, component) => sum + component.size, 0) });
    const warning = WARNINGS[backend];
    if (warning && !accepted.has(warning)) {
      list.push({ kind: "one_time_warning", key: warning, text_source: downloaded.has(FSR4_DLL.key) ? "/home/player/.local/share/fg-scaler-assistant/components/fsr4-rx7000/WARNING.txt" : null });
    }
    if (game.anti_cheat.length > 0 && state.backend !== backend) list.push({ kind: "anti_cheat", vendors: game.anti_cheat });
    if (backend === "anr_fg") list.push({ kind: "experimental", backend });
    if (steamMustClose(game)) list.push({ kind: "close_steam" });
    return list;
  };

  const covered = (question: api.Confirmation, given: ReadonlyArray<api.Confirmation>): boolean =>
    given.some((answer) => {
      if (answer.kind !== question.kind) return false;
      if (question.kind === "download" && answer.kind === "download") return question.components.every((component) => answer.components.some((a) => a.key === component.key));
      if (question.kind === "one_time_warning" && answer.kind === "one_time_warning") return question.key === answer.key;
      if (question.kind === "experimental" && answer.kind === "experimental") return question.backend === answer.backend;
      return true;
    });

  const demand = (questions: ReadonlyArray<api.Confirmation>, given: ReadonlyArray<api.Confirmation>) => {
    for (const question of questions) {
      if (!covered(question, given)) throw api.makeRpcError("needs_confirmation", { next: question });
    }
  };

  const overrideOf = (backend: string | null): string | null => (backend === "anr_fg" ? "dxgi" : backend && (backend.startsWith("fsr") || backend === "opti_helix") ? "winmm" : null);

  const plan = (game: api.GameDto, backend: string): api.ChoicePlan => {
    const state = stateOf(game.id);
    const option = optionsFor(game).find((candidate) => candidate.id === backend);
    const steps: api.ChoicePlan["steps"] = [];
    const missing = needs(backend);
    if (steamMustClose(game)) steps.push({ kind: "close_steam" });
    if (state.backend) steps.push({ kind: "remove_backend", backend: state.backend });
    if (missing.length > 0) steps.push({ kind: "download", components: missing, total_bytes: missing.reduce((sum, component) => sum + component.size, 0) });
    steps.push({ kind: "place_files", backend, files: backend.startsWith("helixsr") ? ["ScalerAssistant/HelixSR/"] : ["winmm.dll", "OptiScaler.ini", "amdxcffx64.dll"] });
    const dll = overrideOf(backend);
    if (dll && backend !== "anr_fg") steps.push({ kind: "opti_scaler_name", name: { name: `${dll}.dll`, reason: "default" } });
    const before = overrideOf(state.backend);
    if (before && before !== dll) steps.push({ kind: "remove_launch_override", dll: before });
    if (dll && dll !== before) steps.push({ kind: "add_launch_override", dll });
    return {
      game: game.id,
      backend,
      current: state.backend,
      kind: state.backend ? "switch" : "install",
      block: option?.availability.kind === "unavailable" ? option.availability.reason : null,
      steps,
      confirmations: confirmationsFor(game, backend),
      combo_warning: backend === "anr_fg" && state.mako ? "two_frame_generators" : null,
      launch_failure: null,
      running: game.running,
    };
  };

  const finishApply = (game: api.GameDto, backend: string): api.ApplyResult => {
    const state = stateOf(game.id);
    const previous = state.backend;
    for (const component of needs(backend)) downloaded.add(component.key);
    const warning = WARNINGS[backend];
    if (warning) accepted.add(warning);
    state.backend = backend;
    state.issues = [];
    state.update = null;
    return {
      game: game.id,
      backend,
      previous,
      kind: previous ? "switch" : "install",
      optiscaler_name: overrideOf(backend) ? `${overrideOf(backend)}.dll` : null,
      moved_aside: [],
      kept: [],
      downloaded: [],
      launch: [],
      steam_restarted: steamMustClose(game),
      combo_warning: backend === "anr_fg" && state.mako ? "two_frame_generators" : null,
      frame_generation: null,
    };
  };

  const progress = (taskId: string, stage: string, done: number, total: number, textKey: string, item?: string) =>
    transport.emit({ type: "progress", task_id: taskId, stage, done, total, text_key: textKey, ...(item ? { item } : {}) });

  // ---- HelixSR frame generation -----------------------------------------------------------------

  const hxDto = (game: api.GameDto): HxFrameGenDto => {
    const state = stateOf(game.id);
    return {
      kind: hxKind,
      state: state.fgOn ? "on" : "off",
      block: options.hxBlock ?? null,
      config: hxKind === "custom" ? { ...state.fgConfig } : null,
      settings: hxKind === "custom" ? FG_SETTINGS : [],
      max_multiplier: hxKind === "custom" ? 6 : 2,
      dynamic_supported: hxKind === "custom",
      unverified: hxKind === "custom",
      known_issue_keys: hxKind === "custom" ? HX_KNOWN_ISSUES : [],
      combo_warning: state.fgOn && state.mako ? "two_frame_generators" : null,
    };
  };

  const rangeError = (code: "frame_generation_multiplier_invalid" | "frame_generation_target_fps_invalid" | "frame_generation_cap_invalid", value: number, min: number, max: number) =>
    api.makeRpcError(code, { value, min, max });

  // ---- handlers ---------------------------------------------------------------------------------

  const handlers: Handlers = {
    "scaler.options": ({ id }) => optionsFor(gameOf(id)),
    "scaler.plan": ({ id, backend }) => plan(gameOf(id), backend),
    "scaler.apply": async ({ id, backend, confirmations, task_id }) => {
      const game = gameOf(id);
      if (game.running) throw api.makeRpcError("game_running", { game: id });
      demand(confirmationsFor(game, backend), confirmations);
      const missing = needs(backend);
      progress(task_id, "start", 0, 0, "progress.scaler.apply.start");
      for (const component of missing) {
        for (const step of [0.35, 0.7, 1]) {
          await sleep(STEP_MS);
          progress(task_id, "download", Math.round(component.size * step), component.size, "progress.download", component.key);
        }
      }
      await sleep(STEP_MS);
      progress(task_id, "install", 0, 0, "progress.scaler.apply.start");
      await sleep(STEP_MS);
      return finishApply(game, backend);
    },
    "scaler.uninstall": async ({ id, confirmations, task_id }) => {
      const game = gameOf(id);
      const state = stateOf(id);
      if (game.running) throw api.makeRpcError("game_running", { game: id });
      if (!state.backend) throw api.makeRpcError("not_installed", {});
      demand(steamMustClose(game) ? [{ kind: "close_steam" }] : [], confirmations);
      progress(task_id, "start", 0, 0, "progress.scaler.uninstall.start");
      await sleep(STEP_MS);
      const backend = state.backend;
      state.backend = null;
      state.fgOn = false;
      return { game: id, backend, restored: ["dxgi.dll"], left_in_place: [], launch: [], steam_restarted: steamMustClose(game) };
    },
    "scaler.hx_set_upscaler": ({ id, value }) => {
      stateOf(id).hxUpscaler = value;
      return null;
    },
    "scaler.hx_frame_generation": ({ id }) => hxDto(gameOf(id)),
    "scaler.hx_set_frame_generation": ({ id, on }) => {
      const game = gameOf(id);
      if (on && options.hxBlock) throw api.makeRpcError("frame_generation_unavailable", { block: options.hxBlock });
      stateOf(id).fgOn = on;
      return on ? fgWarning(game) : null;
    },
    "scaler.hx_set_frame_generation_config": ({ id, config }) => {
      const game = gameOf(id);
      if (config.multiplier !== null && (config.multiplier < 2 || config.multiplier > 6)) throw rangeError("frame_generation_multiplier_invalid", config.multiplier, 2, 6);
      if (config.target_fps !== null && (config.target_fps < 10 || config.target_fps > 600)) throw rangeError("frame_generation_target_fps_invalid", config.target_fps, 10, 600);
      if (config.max_generated_frames < 1 || config.max_generated_frames > 5) throw rangeError("frame_generation_cap_invalid", config.max_generated_frames, 1, 5);
      stateOf(id).fgConfig = { ...config };
      return hxDto(game);
    },
    "scaler.anr_model_size": ({ id }) => (stateOf(id).backend === "anr_fg" ? stateOf(id).anr : null),
    "scaler.set_anr_model_size": ({ id, size }) => {
      stateOf(id).anr = size;
      return null;
    },
    // The upstream WARNING.txt of a Lossy build (invented text: the fake has no upstream files).
    "scaler.warning_text": ({ key }) =>
      Object.values(WARNINGS).includes(key) && downloaded.has(FSR4_DLL.key)
        ? {
            text: "LOSSY BUILD - READ ME FIRST\n\nThis build trades a little picture quality for speed.\nIt is not the same as the original network.\nUse the exact build if you compare screenshots.\n",
            source: "/home/player/.local/share/fg-scaler-assistant/components/fsr4-rx7000/WARNING.txt",
          }
        : { text: null, source: null },
    "lossless.status": () => ({ found: options.lossless ? "/home/player/.steam/steamapps/common/Lossless Scaling/Lossless.dll" : null, configured_in_mako: Boolean(options.lossless) }),
    "mako.status": () => ({
      installed: options.makoInstalled ?? true,
      installs: options.makoInstalled === false ? [] : [{ kind: "native", version: "5.0.0", complete: true, managed: true }],
      policy: options.makoInstalled === false ? { kind: "can_install" } : { kind: "can_update", installed: "5.0.0" },
      version: options.makoInstalled === false ? null : "5.0.0",
      generation: options.makoInstalled === false ? null : "v5_0",
      capabilities: { mako_fg: true, power_sets: true, gpu_headroom: true, adaptive_target_refresh_rate: true, hdr_quality: true, mailbox_presentation_compatibility: true },
      update: { kind: "up_to_date" },
      config: "default_profile_present",
      launcher: "/opt/mako/bin/mako-launch",
      cli: "/opt/mako/bin/mako-cli",
      lossless_scaling: options.lossless ? "/home/player/.steam/steamapps/common/Lossless Scaling/Lossless.dll" : null,
    }),
    "mako.enable": async ({ id }) => {
      const game = gameOf(id);
      const state = stateOf(id);
      if (state.mako) throw api.makeRpcError("already_managed", { game: id });
      await sleep(STEP_MS / 2);
      state.mako = true;
      return {
        game: id,
        profile: game.display_title.toLowerCase().replace(/[^a-z0-9]+/g, "-"),
        profile_created: true,
        processes: ["game-win64-shipping.exe"],
        executables: ["/games/bin/game-win64-shipping.exe"],
        warnings: [],
        launch: { target: id, launch: "steam_launch_options", outcome: "added", route: "live", options: null },
        combo_warning: fgWarning(game),
      };
    },
    "mako.disable": async ({ id }) => {
      const state = stateOf(id);
      if (!state.mako) throw api.makeRpcError("not_managed", { game: id });
      await sleep(STEP_MS / 2);
      state.mako = false;
      return { game: id, launch: [], profile_removed: null };
    },
    "mako.import": ({ id }) => {
      stateOf(id).mako = true;
      return { game: id, profile: id, profile_created: true, executables: [], warnings: [] };
    },
  };

  // The methods other areas own: only for the harness and the tests of this panel.
  const support: Handlers = {
    "launch.fix_command": ({ id }) => ({
      target: id,
      launch: "steam_launch_options",
      outcome: "added",
      route: "file",
      options: "~/.local/bin/mako-launch %command%",
    }),
    "scaler.info": ({ id }) => {
      const state = stateOf(id);
      const isHelix = state.backend?.startsWith("helixsr:scaler") ?? false;
      return {
        game: id,
        backend: state.backend,
        proxy_dll: state.backend ? (overrideOf(state.backend) ? `${overrideOf(state.backend)}.dll` : null) : null,
        version: state.backend ? (isHelix ? "3.4.1" : state.backend === "anr_fg" ? "anr-fg-0.3.1" : "optiscaler-0.9.4") : null,
        issues: state.issues,
        update: state.update,
        hx_upscaler: isHelix ? state.hxUpscaler : null,
        hx_upscalers: isHelix
          ? [
              { value: "dlss_e", block: null },
              { value: "dlss_k", block: options.helixBuilt ? null : "preset_k_not_built" },
              { value: "fsr4", block: null },
              { value: "fsr4_full", block: "full_needs_dx12" },
            ]
          : [],
        frame_generation: isHelix ? { kind: hxKind, on: state.fgOn, block: options.hxBlock ?? null } : null,
        unverified: isHelix,
        anr_model_size: state.backend === "anr_fg" ? state.anr : null,
      };
    },
    "scaler.repair": async ({ id, task_id }) => {
      const game = gameOf(id);
      const state = stateOf(id);
      progress(task_id, "start", 0, 0, "progress.scaler.repair.start");
      await sleep(STEP_MS);
      const update = state.update;
      const result = finishApply(game, state.backend ?? "fsr3");
      state.update = update;
      return result;
    },
    "scaler.update": async ({ id, task_id }) => {
      const game = gameOf(id);
      const state = stateOf(id);
      progress(task_id, "start", 0, 0, "progress.scaler.update.start");
      await sleep(STEP_MS);
      const issues = state.issues;
      const result = finishApply(game, state.backend ?? "fsr3");
      state.issues = issues;
      return result;
    },
    "mako.settings": ({ id }) => {
      const state = stateOf(id);
      if (!state.mako) throw api.makeRpcError("no_game_profile", { game: id });
      return {
        game: id,
        profile: gameOf(id).display_title.toLowerCase().replace(/[^a-z0-9]+/g, "-"),
        generation: "v5_0",
        capabilities: { mako_fg: true, power_sets: true, gpu_headroom: true, adaptive_target_refresh_rate: true, hdr_quality: true, mailbox_presentation_compatibility: true },
        sections: [
          {
            id: "fg",
            label_key: "setting.section.fg.label",
            icon: "spark",
            visible: "always",
            fields: [
              { id: "fg_model", kind: { type: "choice", options: [] }, unit: "none", default: "mako-fg", needs_restart: true, min_generation: "V5_0", visible: "always", enabled: "always", label_key: "setting.fg_model.label", desc_key: "setting.fg_model.desc" },
              { id: "adaptive", kind: { type: "choice", options: [] }, unit: "none", default: false, needs_restart: false, min_generation: "V4_0", visible: "always", enabled: "always", label_key: "setting.adaptive.label", desc_key: "setting.adaptive.desc" },
              { id: "multiplier", kind: { type: "ratio", min: 2, max: 5 }, unit: "x", default: 2, needs_restart: false, min_generation: "V4_0", visible: "not_adaptive", enabled: "always", label_key: "setting.multiplier.label", desc_key: "setting.multiplier.desc" },
              { id: "target_fps", kind: { type: "int", min: 10, max: 1000, step: 1, off_at_zero: false }, unit: "fps", default: 120, needs_restart: false, min_generation: "V4_0", visible: "adaptive", enabled: "always", label_key: "setting.target_fps.label", desc_key: "setting.target_fps.desc" },
            ],
          },
        ],
        values: { ...state.settings },
        power_set: "docked",
        power_sets: ["base", "handheld", "docked"],
        active_power: "docked",
      };
    },
    "mako.apply_settings": ({ id, values }) => {
      const state = stateOf(id);
      const changed = Object.keys(values).filter((key) => state.settings[key] !== values[key]);
      Object.assign(state.settings, values);
      return { profile: id, power_set: "docked", changed, needs_restart: changed.includes("fg_model") };
    },
  };

  return { handlers, support, stateOf };
}
