// Fake backend for the games page: every card state of the mockups (invented titles) and the
// methods the page calls itself (`launch.start`, `scaler.repair`, `scaler.update`, `scaler.info`,
// `tools.takeover`, `launch.close_steam_and_retry`). The extra games, the summary with banners and
// a live `runtime` event are only added outside the test mode (`npm run dev`); tests bring their
// own games through `createDevTransport({ games })` and replace the handlers they need.

import { api } from "@fgsa/ui";
import { fixtureGame, fixtureSummary, type DevFixture } from "../dev-fixture";

type Game = api.GameDto;

const inTest = import.meta.env.MODE === "test";
const wait = (ms: number) => (inTest || ms <= 0 ? Promise.resolve() : new Promise<void>((resolve) => setTimeout(resolve, ms)));

const mako = (summary: Partial<Extract<Game["frame_generation"], { kind: "mako" }>["summary"]> = {}, profile = "profile"): Game["frame_generation"] => ({
  kind: "mako",
  profile,
  summary: { model: "mako_fg", adaptive: false, multiplier: 2, max_multiplier: 3, target_fps: null, paused: false, ...summary },
});

/** Where each game's launch options are written: its write-target badge, as the backend reports it. */
function withWriteTargets(list: Game[]): Game[] {
  const launchOf = (kind: Game["badges"][number]["kind"]): NonNullable<Game["write_target"]>["launch"] =>
    kind === "steam" ? "steam_launch_options" : kind === "shortcut" ? "shortcut_launch_options" : kind === "lutris" ? "lutris_config" : "heroic_config";
  return list.map((game) => {
    const target = game.badges.find((badge) => badge.write_target) ?? game.badges[0];
    if (!target || game.write_target) return game;
    return {
      ...game,
      write_target: { source: target.source, launch: launchOf(target.kind), user_chosen: false, default_source: target.source, choices: game.badges.map((badge) => badge.source) },
    };
  });
}

/** The extra games of the dev page: one per card state. */
export function extraGames(): Game[] {
  return withWriteTargets([
    fixtureGame("steam:900001", "Neon Harbor Nights", {
      names: { tchinese: "霓虹港之夜" },
      api: "dx12",
      builtin_upscalers: ["dlss", "fsr31"],
      frame_generation: mako({ adaptive: true, target_fps: 120, max_multiplier: 3 }, "neon-harbor"),
      upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "lite_lossy", proxy_dll: "winmm.dll", legacy_variant: false },
      status: { kind: "configured" },
      running: true,
      mako_managed: true,
    }),
    fixtureGame("heroic:epic:mistport", "Mistport Voyage", {
      api: "dx12",
      builtin_upscalers: ["fsr31"],
      badges: [
        { kind: "heroic_epic", source: "heroic:epic:mistport", write_target: false, flatpak: false },
        { kind: "shortcut", source: "shortcut:4211", write_target: true, flatpak: false },
      ],
      upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "exact", proxy_dll: "dxgi.dll", legacy_variant: false },
      status: { kind: "needs_repair" },
      issues: ["files_replaced", "game_updated"],
    }),
    fixtureGame("steam:900003", "Ironkiln Hearth", {
      api: "dx12",
      builtin_upscalers: ["dlss", "fsr31"],
      frame_generation: mako({ multiplier: 2 }, "ironkiln"),
      upscaling: { kind: "helix_sr", install: "scaler" },
      status: { kind: "update_available", reason: "newer_component" },
      mako_managed: true,
      launch_command_repeated: true,
    }),
    fixtureGame("lutris:21", "Aurora Frontier", {
      badges: [{ kind: "lutris", source: "lutris:21", write_target: true, flatpak: false }],
      api: "vulkan",
      builtin_upscalers: ["fsr2"],
      frame_generation: mako({ multiplier: 2 }, "aurora"),
      upscaling: { kind: "none" },
      status: { kind: "configured" },
      mako_managed: true,
    }),
    fixtureGame("steam:900005", "Glacier Outpost", {
      api: "dx12",
      builtin_upscalers: ["dlss", "xess"],
      upscaling: { kind: "foreign", tool: "decky_framegen", install: "opti_scaler" },
      status: { kind: "foreign_install", tool: "decky_framegen" },
      foreign: [{ tool: "decky_framegen", install: "opti_scaler", confidence: "high", proxy_dll: "dxgi.dll", dir: "/games/Glacier Outpost" } as Game["foreign"][number]],
    }),
    fixtureGame("shortcut:77", "Deepvoid Freight", {
      badges: [{ kind: "shortcut", source: "shortcut:77", write_target: true, flatpak: false }],
      api: "dx11",
      builtin_upscalers: ["fsr2"],
      upscaling: { kind: "opti_scaler", upscaler: "fsr3", variant: null, proxy_dll: "version.dll", legacy_variant: false },
      status: { kind: "working", operation: "installing", progress: 62 },
    }),
    fixtureGame("heroic:gog:echo", "Echo Woods", {
      badges: [{ kind: "heroic_gog", source: "heroic:gog:echo", write_target: true, flatpak: false }],
      api: "dx12",
      builtin_upscalers: ["dlss", "xess"],
      anti_cheat: ["easy_anti_cheat"],
    }),
    fixtureGame("steam:900008", "Bellmetal Town", {
      api: "dx11",
      can_upscale: false,
      upscaling: { kind: "unavailable", reason: "no_upscaler_in_game" },
    }),
    fixtureGame("steam:900009", "Sunken Archive", {
      folder: null,
      upscaling: { kind: "unavailable", reason: "game_unavailable" },
      status: { kind: "unavailable", reason: "library_offline" },
      can_upscale: false,
    }),
    fixtureGame("steam:900010", "Pale Tide Runner", {
      api: "vulkan",
      frame_generation: { kind: "wrapper_without_profile" },
      status: { kind: "configured" },
    }),
    fixtureGame("steam:900011", "Quiet Meridian", {
      api: "dx12",
      builtin_upscalers: ["fsr3"],
      frame_generation: { kind: "profile_only", profile: "quiet-meridian" },
      status: { kind: "not_configured" },
    }),
    fixtureGame("steam:900012", "Copper Lanterns", {
      api: "dx12",
      builtin_upscalers: ["dlss", "xess"],
      upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "lite", proxy_dll: "winmm.dll", legacy_variant: false },
      status: { kind: "configured" },
      running: true,
    }),
  ]);
}

const hasConfirmation = (given: ReadonlyArray<api.Confirmation>, kind: api.Confirmation["kind"]) => given.some((entry) => entry.kind === kind);

const fixture: DevFixture = ({ transport, games }) => {
  const find = (id: string): Game => {
    const game = games.find((candidate) => candidate.id === id);
    if (!game) throw api.makeRpcError("not_found", { kind: "game", id });
    return game;
  };
  const replace = (id: string, patch: Partial<Game>) => {
    const index = games.findIndex((candidate) => candidate.id === id);
    const current = games[index];
    if (!current) return;
    games[index] = { ...current, ...patch };
    transport.emit({ type: "game_changed", id });
  };
  const progress = (taskId: string, stage: string, done: number, key: string) =>
    transport.emit({ type: "progress", task_id: taskId, stage, done, total: 100, text_key: key });

  /** Runs a fake install-like task: working status, a few progress events, then `finish`. */
  async function work(id: string, taskId: string, operation: Extract<Game["status"], { kind: "working" }>["operation"], finish: Partial<Game>) {
    for (const percent of [5, 35, 70, 95]) {
      replace(id, { status: { kind: "working", operation, progress: percent } });
      const start = operation === "repairing" ? "progress.scaler.repair.start" : operation === "updating" ? "progress.scaler.update.start" : operation === "removing" ? "progress.scaler.uninstall.start" : "progress.scaler.apply.start";
      if (percent < 50) transport.emit({ type: "progress", task_id: taskId, stage: "download", done: percent, total: 100, text_key: "progress.download", item: "optiscaler" });
      else progress(taskId, "install", percent, start);
      await wait(250);
    }
    replace(id, finish);
  }

  const applied = (game: Game): api.ResultOf<"scaler.repair"> =>
    ({
      game: game.id,
      backend: "fsr4:lite_lossy",
      previous: null,
      kind: "update",
      optiscaler_name: null,
      moved_aside: [],
      kept: [],
      downloaded: [],
      launch: [],
      steam_restarted: false,
    }) as unknown as api.ResultOf<"scaler.repair">;

  const handlers: ReturnType<DevFixture> = {
    "launch.start": async (params) => {
      const game = find(params.id);
      await wait(300);
      if (!game.running) replace(game.id, { running: true });
      return null;
    },
    "scaler.info": (params) => {
      const game = find(params.id);
      return {
        game: game.id,
        backend: null,
        proxy_dll: null,
        version: game.status.kind === "update_available" ? "3.2.1" : null,
        issues: game.issues,
        update: game.status.kind === "update_available" ? { from: "3.2.1", to: "3.3.0", reason: game.status.reason } : null,
        hx_upscaler: null,
        hx_upscalers: [],
        frame_generation: null,
        unverified: false,
        anr_model_size: null,
      };
    },
    "scaler.repair": async (params) => {
      const game = find(params.id);
      if (game.running) throw api.makeRpcError("game_running", { game: game.id });
      if (game.badges.some((badge) => badge.kind === "steam") && !hasConfirmation(params.confirmations, "close_steam") && !inTest) {
        throw api.makeRpcError("needs_confirmation", { next: { kind: "close_steam" } });
      }
      await work(game.id, params.task_id, "repairing", { status: { kind: "configured" }, issues: [] });
      return applied(game);
    },
    "scaler.update": async (params) => {
      const game = find(params.id);
      if (game.running) throw api.makeRpcError("game_running", { game: game.id });
      if (!hasConfirmation(params.confirmations, "download")) {
        throw api.makeRpcError("needs_confirmation", {
          next: { kind: "download", components: [{ key: "helixsr", component: "helixsr", version: "3.3.0", size: 294_792_182 }], total_bytes: 294_792_182 },
        });
      }
      await work(game.id, params.task_id, "updating", { status: { kind: "configured" } });
      return applied(game);
    },
    "tools.takeover": async (params) => {
      const game = find(params.id);
      const tool = game.foreign[0]?.tool ?? "unknown";
      await wait(300);
      replace(game.id, { status: { kind: "not_configured" }, upscaling: { kind: "none" }, foreign: [] });
      return { game: game.id, tool, moved: [["dxgi.dll", "fgsa-takeover-backup/dxgi.dll"]], ini_restored: [], launch_removed: [], manual_steps: [], left_in_place: [], suggested: "fsr4:lite_lossy" };
    },
    "launch.close_steam_and_retry": async (params) => {
      progress(params.task_id, "start", 30, "progress.launch.close_steam_and_retry.start");
      await wait(300);
      progress(params.task_id, "write", 80, "progress.launch.close_steam_and_retry.start");
      await wait(200);
      return { target: params.id, launch: "steam_launch_options", outcome: "added", route: null, options: null };
    },
  };

  if (inTest) return handlers;

  // The dev page only: the extra games, the banners of the summary and a runtime event for the running games.
  games.push(...extraGames());
  const summary = (scanned: boolean): api.ScanSummaryDto => ({
    ...fixtureSummary(scanned ? games : [], scanned),
    foreign_games: games.filter((game) => game.status.kind === "foreign_install").length,
    mako_installed: true,
    warnings: scanned
      ? [
          { code: "interrupted_install", launcher: null, game: "steam:900003", path: null, detail: null },
          { code: "launcher_file_unreadable", launcher: "lutris", game: null, path: "/home/dev/.config/lutris/games/21.yml", detail: "permission denied" },
        ]
      : [],
  });
  let scanned = false;
  const sendRuntime = () => {
    transport.emit({
      type: "runtime",
      mako: games
        .filter((game) => game.running && game.frame_generation.kind === "mako")
        .map((game) => ({
          game: game.id,
          pids: [4242],
          summary: {
            state: "live" as const,
            phase: "active" as const,
            profile: "profile",
            frame_generation: { state: "active" as const, mode: { mode: "adaptive" as const, target_fps: 120, max_multiplier: 3 }, model: "mako_fg" as const, flow_scale: null, performance_mode: false, ultra_performance: false, gpu_headroom_percent: null },
            scaling: null,
            layers: { vkbasalt: false, zink: false, alsa: false },
            pending: game.id === "steam:900001" ? ["process_restart" as const] : [],
            error: null,
          },
        })),
      upscaler: games
        .filter((game) => game.running && game.upscaling.kind === "opti_scaler")
        .map((game) => ({
          game: game.id,
          backend: "fsr4:lite_lossy",
          status: {
            headline:
              game.id === "steam:900012"
                ? { kind: "not_loaded_yet" as const, upscaler: { kind: "fsr" as const, choice: { Fsr4: "lite" as const } }, select: "dlss_fsr_or_xess" as const }
                : { kind: "loaded" as const, upscaler: { kind: "fsr" as const, choice: { Fsr4: "lite_lossy" as const } } },
            tone: "good" as const,
            lines: [{ kind: { kind: "opti_scaler" as const, name: "winmm.dll" }, active: game.id !== "steam:900012" }],
            notes: [],
            pids: [4242],
          },
        })),
    });
  };
  return {
    ...handlers,
    "games.scan": async (params) => {
      transport.emit({ type: "progress", task_id: params.task_id, stage: "start", done: 0, total: 100, text_key: "progress.games.scan.start" });
      await wait(600);
      scanned = true;
      transport.emit({ type: "games_rescanned" });
      return summary(true);
    },
    "games.summary": () => summary(scanned),
    "games.list": (params) => {
      setTimeout(sendRuntime, 0);
      const query = params.filter?.query.trim().toLowerCase() ?? "";
      return games.filter((game) => {
        const status = params.filter?.status ?? "all";
        const attention = ["needs_repair", "update_available", "foreign_install"].includes(game.status.kind);
        if (status === "configured" && game.status.kind !== "configured") return false;
        if (status === "not_configured" && game.status.kind !== "not_configured") return false;
        if (status === "needs_attention" && !attention) return false;
        if (status === "running" && !game.running) return false;
        const launchers = params.filter?.launchers ?? [];
        if (launchers.length > 0) {
          const own = game.badges.map((badge) => (badge.kind === "lutris" ? "lutris" : badge.kind.startsWith("heroic") ? "heroic" : "steam"));
          if (!own.some((launcher) => (launchers as string[]).includes(launcher))) return false;
        }
        return (
          query === "" ||
          game.display_title.toLowerCase().includes(query) ||
          Object.values(game.names).some((name) => name.toLowerCase().includes(query)) ||
          game.id.toLowerCase().includes(query)
        );
      });
    },
  };
};

export default fixture;
