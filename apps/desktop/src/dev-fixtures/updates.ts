// Fake backend of the components and updates page and the first-run guide: `components.*`,
// `mako.status|install|uninstall`, `helixsr.*` and `scaler.update_all`. The state lives per
// transport and can be steered from tests with `updatesDev(transport)`. (`lossless.*`,
// `app.migration` and `app.info` belong to other areas' fixtures.)

import { api } from "@fgsa/ui";
import type { DevFixture } from "../dev-fixture";

type ComponentDto = api.ResultOf<"components.status">[number];
type MakoStatus = api.ResultOf<"mako.status">;
type HelixStatus = api.ResultOf<"helixsr.status">;
type Downloads = NonNullable<Extract<api.Confirmation, { kind: "third_party_downloads" }>["downloads"]>;

/** The states MAKO Renderer can be in, by what its policy lets this tool do. */
export type MakoScenario =
  | "can_install"
  | "idle_plugin"
  | "no_build"
  | "can_update"
  | "up_to_date"
  | "current"
  | "newer_upstream"
  | "system_package"
  | "decky"
  | "conflict"
  | "unknown_owner";

/** What a test (or the browser console) can change about the fake backend. */
export interface UpdatesDev {
  mako: MakoScenario;
  /** The configuration of an installed MAKO: `conf.toml` state. */
  makoConfig: MakoStatus["config"];
  /** `mako.install` fails with this code instead of installing. */
  makoInstallFails: boolean;
  /** What `mako.fg_shaders` reports (MAKO 5.5+). */
  fgShaders: api.ResultOf<"mako.fg_shaders">;
  /** What `mako.prepare_fg_shaders` answers; `started` also begins a preparation of four steps. */
  fgPrepare: api.ResultOf<"mako.prepare_fg_shaders">["kind"];
  /** `mako.prepare_fg_shaders` fails (the program could not be started). */
  fgPrepareFails: boolean;
  /** A running preparation moves one step on with every read of `mako.fg_shaders` (off in tests). */
  fgAdvance: boolean;
  /** Store keys whose download fails (`download_failed`). */
  failKeys: Set<string>;
  /** The AMD Lite download ends with an unverified file waiting for a decision. */
  amdUnverified: boolean;
  manifestSource: api.ResultOf<"components.manifest_status">["manifest"];
  /** `components.refresh_manifests` fails (offline). */
  refreshFails: boolean;
  /** Unused downloads `components.prune` reports once. */
  pruneable: string[];
  /** The build asks for the third-party downloads (always, unless confirmed already). */
  helix: { folder: string | null; outcome: api.ResultOf<"helixsr.build">["outcome"]; downloads: Downloads };
  /** `scaler.update_all`: ask to close Steam first, and which games end skipped or failed. */
  updateAll: { askSteam: boolean; skipRunning: string[]; fail: string[]; needsDownload: boolean };
  /** The components, as the page lists them (mutated by downloads and removals). */
  components: ComponentDto[];
  /** Milliseconds each fake step takes (0 in tests). */
  stepMs: number;
}

const controls = new WeakMap<object, UpdatesDev>();

/** The steering state of a dev transport (created by the fixture). */
export function updatesDev(transport: object): UpdatesDev {
  const dev = controls.get(transport);
  if (!dev) throw new Error("the updates fixture is not installed on this transport");
  return dev;
}

/** Switches the MAKO Renderer state (`can_install`, `up_to_date`, `system_package`, ...). */
export function setMakoScenario(transport: object, scenario: MakoScenario): void {
  updatesDev(transport).mako = scenario;
}

const sleep = (ms: number) => (ms > 0 ? new Promise<void>((resolve) => setTimeout(resolve, ms)) : Promise.resolve());

function initialComponents(): ComponentDto[] {
  return [
    { key: "optiscaler", component: "optiscaler", installed: ["0.9.4"], manifest_version: "0.9.4", state: "ready", size: 12_400_000, experimental: false, used_by: 3 },
    { key: "fsr4-rx7000", component: "fsr4-dll", installed: ["dll-2026-10-29"], manifest_version: "dll-2026-11-05", state: "update_available", size: 9_422_171, experimental: false, used_by: 2 },
    { key: "fsr4-valve-deck", component: "fsr4-valve-deck", installed: [], manifest_version: "4.1.1-valve-2.3.0.2913", state: "not_installed", size: 3_100_000, experimental: false, used_by: 0 },
    { key: "optiscaler-nightly", component: "optiscaler-nightly", installed: [], manifest_version: "nightly-20261108", state: "not_installed", size: 9_800_000, experimental: false, used_by: 0 },
    { key: "optipatcher", component: "optipatcher", installed: [], manifest_version: "0.39", state: "not_installed", size: 210_000, experimental: false, used_by: 0 },
    { key: "amd-fsr4-lite", component: "amd-fsr4-lite", installed: [], manifest_version: "4.1.2", state: "not_installed", size: 113_000_000, experimental: false, used_by: 0 },
    { key: "helixsr-legacy", component: "helixsr-legacy", installed: [], manifest_version: "1.9.3", state: "not_installed", size: 41_000_000, experimental: false, used_by: 0 },
    { key: "anr-fg", component: "anr-fg", installed: [], manifest_version: "V.B20", state: "not_installed", size: 11_729_994, experimental: true, used_by: 0 },
  ];
}

const CAPS: MakoStatus["capabilities"] = {
  mako_fg: true,
  power_sets: true,
  gpu_headroom: true,
  adaptive_target_refresh_rate: true,
  hdr_quality: true,
  mailbox_presentation_compatibility: true,
};

/** `mako.status` for a scenario. */
export function makoStatusFor(scenario: MakoScenario, config: MakoStatus["config"] = "default_profile_present"): MakoStatus {
  const base: MakoStatus = {
    installed: true,
    installs: [{ kind: "native", version: "4.6.2", complete: true, managed: true }],
    policy: { kind: "can_update", installed: "4.6.2" },
    version: "4.6.2",
    generation: "v4_6",
    capabilities: CAPS,
    update: { kind: "update_available", installed: "4.6.2", target: "5.0.0" },
    config,
    launcher: "/home/user/.local/bin/mako-launch",
    cli: "/home/user/.local/bin/mako-cli",
    lossless_scaling: null,
    download_size: 41_943_040,
  };
  switch (scenario) {
    case "can_install":
      return { ...base, installed: false, installs: [], policy: { kind: "can_install" }, version: null, generation: null, update: { kind: "not_installed", can_install: true }, config: "missing", launcher: null, cli: null };
    case "idle_plugin":
      // The MAKO Decky plugin folder exists but it never installed a Renderer: installable.
      return { ...makoStatusFor("can_install"), installs: [{ kind: "decky_mako", version: null, complete: false, managed: false }] };
    case "no_build":
      return { ...makoStatusFor("can_install"), update: { kind: "not_installed", can_install: false } };
    case "can_update":
      return base;
    case "up_to_date":
      return { ...base, version: "5.0.0", generation: "v5_0", installs: [{ kind: "native", version: "5.0.0", complete: true, managed: true }], policy: { kind: "can_update", installed: "5.0.0" }, update: { kind: "up_to_date" } };
    case "current":
      return {
        ...base,
        version: "5.5.0",
        generation: "v5_5",
        installs: [{ kind: "native", version: "5.5.0", complete: true, managed: true }],
        policy: { kind: "can_update", installed: "5.5.0" },
        update: { kind: "up_to_date" },
      };
    case "newer_upstream":
      return { ...makoStatusFor("up_to_date", config), update: { kind: "newer_upstream", latest: "5.1.0" } };
    case "system_package":
      return {
        ...base,
        installs: [{ kind: "system_package", version: "5.0.0", complete: true, managed: false }],
        policy: { kind: "managed_by_system_package", version: "5.0.0" },
        version: "5.0.0",
        generation: "v5_0",
        update: { kind: "managed_elsewhere", by: { kind: "system_package", installed: "5.0.0" } },
      };
    case "decky":
      return {
        ...base,
        installs: [{ kind: "decky_mako", version: "4.6.2", complete: true, managed: false }],
        policy: { kind: "managed_by_decky", plugin: "mako_decky" },
        update: { kind: "managed_elsewhere", by: { kind: "decky", plugin: "mako_decky", installed: "4.6.2" } },
      };
    case "conflict":
      return {
        ...base,
        installs: [
          { kind: "native", version: "4.6.2", complete: true, managed: true },
          { kind: "decky_mako", version: "4.6.2", complete: true, managed: false },
        ],
        policy: { kind: "conflict", plugin: "mako_decky" },
        update: { kind: "blocked", policy: { kind: "conflict", plugin: "mako_decky" } },
      };
    case "unknown_owner":
      return {
        ...base,
        installs: [{ kind: "decky_unknown", version: null, complete: true, managed: false }],
        policy: { kind: "unknown_owner" },
        version: null,
        generation: null,
        update: { kind: "blocked", policy: { kind: "unknown_owner" } },
      };
  }
}

const HELIX_RELEASES: HelixStatus["releases"] = [
  { version: "3.4.1", size: 98_000_000, unverified: true, preset_k: true, vulkan: true },
  { version: "3.3.0", size: 92_000_000, unverified: false, preset_k: true, vulkan: true },
  { version: "3.2.1", size: 88_000_000, unverified: false, preset_k: true, vulkan: false },
  { version: "3.1.0", size: 80_000_000, unverified: false, preset_k: false, vulkan: false },
];

function helixStatus(dev: UpdatesDev, version: string): HelixStatus {
  const has = dev.helix.folder !== null;
  return {
    folder: dev.helix.folder,
    version: has ? version : null,
    layout: has ? "modern" : null,
    ready: has,
    problem: null,
    network_built: has,
    hlx_built: has,
    fg_built: false,
    frame_gen: "none",
    unverified: has && version.startsWith("3.4"),
    downloads: dev.helix.downloads,
    preset_k_available: true,
    preset_k_built: false,
    vulkan_available: true,
    vulkan_built: false,
    ways: [],
    managed: has,
    recommended_version: "3.3.0",
    releases: HELIX_RELEASES,
    releases_unavailable: false,
  };
}

const fixture: DevFixture = ({ transport, games }) => {
  const dev: UpdatesDev = {
    mako: "can_update",
    makoConfig: "default_profile_present",
    makoInstallFails: false,
    fgShaders: { state: "not_prepared", completed_steps: 0, total_steps: 0, seconds: null, finished_at: null, error: null },
    fgPrepare: "started",
    fgPrepareFails: false,
    fgAdvance: import.meta.env.MODE !== "test",
    failKeys: new Set(),
    amdUnverified: false,
    manifestSource: "remote",
    refreshFails: false,
    pruneable: ["/home/user/.local/share/fgsa/components/optiscaler-0.9.3", "/home/user/.local/share/fgsa/components/fsr4-rx7000-dll-2026-09-12"],
    helix: {
      folder: "/home/user/.local/share/fgsa/helixsr/HelixSR-3.3.0",
      outcome: "built",
      downloads: { nvidia_dlss: true, nvidia_frame_generation: false, dxc_2607: true, dxc_2609: false, amd_driver: false, dxc_2609_linux_vulkan: false },
    },
    updateAll: { askSteam: false, skipRunning: [], fail: [], needsDownload: false },
    components: initialComponents(),
    stepMs: import.meta.env.MODE === "test" ? 0 : 280,
  };
  controls.set(transport, dev);
  let helixVersion = "3.3.0";
  let generated = "2026-11-27";
  let pending: { key: string; sha256: string } | null = null;
  // The `text_key`s the real backend sends (PROGRESS_KEYS), by stage unless given.
  const STAGE_KEYS: Record<string, string> = {
    download: "progress.download",
    build: "progress.helixsr.build",
    uninstall: "progress.mako.uninstall.start",
    games: "progress.scaler.update_all.start",
  };
  const emit = (task_id: string, stage: string, done: number, total: number, item?: string, key?: string) =>
    transport.emit({ type: "progress", task_id, stage, done, total, text_key: key ?? STAGE_KEYS[stage] ?? "progress.generic", ...(item === undefined ? {} : { item }) });
  const find = (key: string) => dev.components.find((component) => component.key === key);
  const settle = (key: string, patch: Partial<ComponentDto>) => {
    const index = dev.components.findIndex((component) => component.key === key);
    const current = dev.components[index];
    if (current) dev.components[index] = { ...current, ...patch };
  };

  return {
    "components.manifest_status": () => ({ manifest: dev.manifestSource, generated, compat: dev.manifestSource }),
    "components.refresh_manifests": async ({ task_id }) => {
      emit(task_id, "download", 0, 100, undefined, "progress.components.refresh_manifests.start");
      await sleep(dev.stepMs);
      if (dev.refreshFails) throw api.makeRpcError("download_failed", {});
      emit(task_id, "download", 100, 100, undefined, "progress.components.refresh_manifests.start");
      dev.manifestSource = "remote";
      generated = "2026-11-30";
      return { manifest: "remote", generated, compat: "remote" };
    },
    "components.status": () => dev.components.map((component) => ({ ...component, installed: [...component.installed] })),
    "components.download": async ({ keys, task_id }) => {
      const downloaded: api.ResultOf<"components.download">["downloaded"] = [];
      for (const requested of keys) {
        const key = requested === "fsr4-dll" ? "fsr4-rx7000" : requested;
        const component = find(key);
        if (!component) throw api.makeRpcError("download_failed", { component: key });
        const total = component.size;
        for (const step of [0, 0.25, 0.5, 0.75, 1]) {
          emit(task_id, "download", Math.round(total * step), total, key);
          await sleep(dev.stepMs);
        }
        if (dev.failKeys.has(key)) throw api.makeRpcError("download_failed", { component: key });
        if (key === "amd-fsr4-lite" && dev.amdUnverified) {
          pending = { key, sha256: "9f2c61b7e4a85d03c1f6ab7298de5410b3c7f0a6d84e2915fa30c6b78e1d4a52" };
          settle(key, { state: "unverified" });
          throw api.makeRpcError("needs_confirmation", { next: { kind: "accept_unverified", key, sha256: pending.sha256, size: total } });
        }
        settle(key, { state: "ready", installed: [component.manifest_version ?? "1.0"] });
        downloaded.push({ key, component: component.component, version: component.manifest_version ?? "", size: total });
      }
      return { downloaded, imported: [], ready: [], pruned: [] };
    },
    "components.decide_unverified": ({ key, sha256, accept }) => {
      if (!pending || pending.key !== key || pending.sha256 !== sha256) throw api.makeRpcError("not_found", { kind: "component", id: key });
      pending = null;
      const component = find(key);
      settle(key, accept ? { state: "ready", installed: [component?.manifest_version ?? "1.0"] } : { state: "not_installed", installed: [] });
      return null;
    },
    "components.remove": ({ keys }) => {
      const removed: string[] = [];
      for (const key of keys) {
        const component = find(key);
        if (!component) continue;
        for (const version of component.installed) removed.push(`/home/user/.local/share/fgsa/components/${key}-${version}`);
        settle(key, { state: "not_installed", installed: [] });
      }
      return removed;
    },
    "components.prune": () => {
      const removed = dev.pruneable;
      dev.pruneable = [];
      return removed;
    },

    "mako.status": () => makoStatusFor(dev.mako, dev.makoConfig),
    "mako.install": async ({ task_id }) => {
      const from = dev.mako === "can_install" ? null : "4.6.2";
      for (const [stage, steps] of [["download", 4], ["install", 1], ["configure", 1]] as const) {
        for (let step = 0; step <= steps; step += 1) {
          emit(task_id, stage, Math.round((step / steps) * 100), 100, "mako-renderer", `progress.mako.${stage}`);
          await sleep(dev.stepMs);
        }
      }
      if (dev.makoInstallFails) throw api.makeRpcError("mako_install_failed", { reason: "disk full" });
      dev.mako = "up_to_date";
      dev.makoConfig = "default_profile_present";
      return { from, to: "5.0.0", config: { kind: "created" } };
    },
    "mako.fg_shaders": () => {
      const current = dev.fgShaders;
      if (dev.fgAdvance && current.state === "preparing") {
        const done = current.completed_steps + 1;
        dev.fgShaders =
          done >= current.total_steps
            ? { state: "ready", completed_steps: current.total_steps, total_steps: current.total_steps, seconds: 4.2, finished_at: 1_794_535_577, error: null }
            : { ...current, completed_steps: done };
      }
      return { ...dev.fgShaders };
    },
    "mako.prepare_fg_shaders": () => {
      if (dev.fgPrepareFails) throw api.makeRpcError("host_error", { reason: "io" });
      if (dev.fgPrepare === "started") {
        dev.fgShaders = { state: "preparing", completed_steps: 0, total_steps: 4, seconds: null, finished_at: null, error: null };
      }
      return { kind: dev.fgPrepare };
    },
    "mako.uninstall": async ({ task_id, purge_configuration }) => {
      emit(task_id, "uninstall", 0, 100);
      await sleep(dev.stepMs);
      dev.mako = "can_install";
      return { configuration_kept: !purge_configuration, managed_games: games.filter((game) => game.mako_managed).map((game) => game.id) };
    },

    "helixsr.status": () => helixStatus(dev, helixVersion),
    "helixsr.set_folder": ({ path }) => {
      if (!path.includes("HelixSR")) throw api.makeRpcError("needs_helixsr", {});
      dev.helix.folder = path;
      return helixStatus(dev, helixVersion);
    },
    "helixsr.build": async ({ request, confirmations, task_id }) => {
      const version = request.version ?? "3.4.1";
      for (const step of [1, 2]) {
        emit(task_id, "download", step, 2, undefined, "progress.helixsr.release");
        await sleep(dev.stepMs);
      }
      if (!confirmations.some((given) => given.kind === "third_party_downloads")) {
        throw api.makeRpcError("needs_confirmation", { next: { kind: "third_party_downloads", downloads: dev.helix.downloads } });
      }
      emit(task_id, "download", 1, 3, undefined, "progress.helixsr.dxc");
      await sleep(dev.stepMs);
      const lines = ["[1/4] Preparing Python with numpy", "[2/4] Preparing the DirectX shader compiler (DXC through Proton)", "[3/4] Building the HLX DLSS network", "[4/4] Done"];
      for (const [index, line] of lines.entries()) {
        emit(task_id, "build", index + 1, lines.length, line);
        await sleep(dev.stepMs);
      }
      dev.helix.folder = `/home/user/.local/share/fgsa/helixsr/HelixSR-${version}`;
      helixVersion = version;
      return {
        folder: dev.helix.folder,
        version,
        outcome: dev.helix.outcome,
        fg: null,
        frame_gen: "none",
        vulkan: request.vulkan ? true : null,
        preset_k: request.preset_k ? true : null,
        pruned: [],
        lines,
      };
    },

    "scaler.update_all": async ({ confirmations, task_id }) => {
      const outdated = games.filter((game) => game.status.kind === "update_available");
      if (dev.updateAll.needsDownload && !confirmations.some((given) => given.kind === "download")) {
        const components = [{ key: "fsr4-rx7000", component: "fsr4-dll", version: "dll-2026-11-05", size: 9_422_171 }];
        throw api.makeRpcError("needs_confirmation", { next: { kind: "download", components, total_bytes: 9_422_171 } });
      }
      if (dev.updateAll.askSteam && !confirmations.some((given) => given.kind === "close_steam")) {
        throw api.makeRpcError("needs_confirmation", { next: { kind: "close_steam" } });
      }
      const results: api.ResultOf<"scaler.update_all"> = [];
      for (const [index, game] of outdated.entries()) {
        emit(task_id, "games", index, outdated.length, game.id);
        await sleep(dev.stepMs);
        const update = { from: "fsr4-rx7000-dll-2026-10-29", to: "fsr4-rx7000-dll-2026-11-05", reason: "newer_component" as const };
        if (dev.updateAll.skipRunning.includes(game.id)) {
          results.push({ game: game.id, update, outcome: { kind: "skipped", error: { kind: "game_running", game: game.id } } });
        } else if (dev.updateAll.fail.includes(game.id)) {
          results.push({ game: game.id, update, outcome: { kind: "failed", error: { kind: "download", component: "fsr4-rx7000", detail: "connection reset" } } });
        } else {
          const at = games.indexOf(game);
          if (at >= 0) games[at] = { ...game, status: { kind: "configured" } };
          results.push({
            game: game.id,
            update,
            outcome: {
              kind: "updated",
              result: { game: game.id, backend: "optiscaler_fsr4", previous: null, kind: "update", optiscaler_name: null, moved_aside: [], kept: [], downloaded: [], launch: [], steam_restarted: false, combo_warning: null, frame_generation: null } as unknown as api.ApplyResult,
            },
          });
        }
        transport.emit({ type: "game_changed", id: game.id });
      }
      // The components the games needed are now current.
      for (const component of dev.components) if (component.state === "update_available") settle(component.key, { state: "ready", installed: [component.manifest_version ?? ""] });
      emit(task_id, "games", outdated.length, outdated.length);
      return results;
    },
  };
};

export default fixture;
