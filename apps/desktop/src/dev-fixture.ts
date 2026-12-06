// A small fake backend for developing the UI without the Rust side: `npm run dev -w fgsa-desktop`
// and open the printed URL in any browser. It answers the calls the shell and the shared hooks
// make from in-memory fixtures (settings are kept while the page lives) and emits the same
// events the real backend does. Tests build on it too: `createDevTransport({ scanDelayMs: 0 })`
// and replace or add handlers on `transport.handlers`.

import { api } from "@fgsa/ui";

type Game = api.GameDto;
type Summary = api.ScanSummaryDto;
type Settings = api.SettingsDto;

/** A complete `GameDto` with the fields a test usually does not care about filled in. */
export function fixtureGame(id: string, title: string, overrides: Partial<Game> = {}): Game {
  return {
    id,
    title,
    display_title: title,
    names: {},
    badges: [{ kind: "steam", source: id, write_target: true, flatpak: false }],
    cover: null,
    folder: `/games/${title}`,
    folder_origin: "launcher",
    api: "dx12",
    builtin_upscalers: [],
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

/** The games of the dev fixture. */
export const fixtureGames: Game[] = [
  fixtureGame("steam:910001", "Thornveil Crown", {
    frame_generation: {
      kind: "mako",
      profile: "thornveil-crown",
      summary: { model: "mako_fg", adaptive: true, multiplier: 2, max_multiplier: 3, target_fps: 120, paused: false },
    } as Game["frame_generation"],
    status: { kind: "configured" },
    mako_managed: true,
    running: true,
  }),
  fixtureGame("steam:910002", "Chromeline 2099", { status: { kind: "update_available", reason: "newer_component" } as Game["status"] }),
  fixtureGame("heroic:epic:emberdeep", "Emberdeep Descent", {
    badges: [{ kind: "heroic_epic", source: "heroic:epic:emberdeep", write_target: true, flatpak: false }],
  }),
  fixtureGame("lutris:12", "Quillmoor Saga", {
    badges: [{ kind: "lutris", source: "lutris:12", write_target: true, flatpak: false }],
    status: { kind: "needs_repair" },
  }),
];

function countsOf(games: ReadonlyArray<Game>): api.ScanSummaryDto["counts"] {
  const has = (game: Game, ...kinds: string[]) => game.badges.some((badge) => kinds.includes(badge.kind));
  return {
    all: games.length,
    configured: games.filter((game) => game.status.kind === "configured").length,
    not_configured: games.filter((game) => game.status.kind === "not_configured").length,
    needs_attention: games.filter((game) => ["needs_repair", "update_available", "foreign_install"].includes(game.status.kind)).length,
    running: games.filter((game) => game.running).length,
    steam: games.filter((game) => has(game, "steam", "shortcut")).length,
    heroic: games.filter((game) => has(game, "heroic_epic", "heroic_gog", "heroic_amazon", "heroic_sideload")).length,
    lutris: games.filter((game) => has(game, "lutris")).length,
  };
}

/** The scan summary of the fixture. */
export function fixtureSummary(games: ReadonlyArray<Game> = fixtureGames, scanned = true): Summary {
  const counts = countsOf(games);
  return {
    scanned,
    scanned_at: scanned ? Math.floor(Date.now() / 1000) : null,
    counts,
    launchers: [
      { launcher: "steam", found: true, games: counts.steam },
      { launcher: "heroic", found: true, games: counts.heroic },
      { launcher: "lutris", found: true, games: counts.lutris },
    ],
    foreign_games: 0,
    mako_installed: true,
    warnings: [],
    mako_sync: [],
  };
}

/** The settings of the fixture. */
export const fixtureSettings: Settings = {
  language: null,
  theme: "auto",
  overlay: true,
  helixsr_folder: null,
  fsr4_pack: "auto",
  accepted_warnings: [],
  component_roots: [],
  helixsr_roots: [],
  first_run_done: false,
};

/** The launchers of the dev fixture: Steam running with its client reachable, the others closed. */
export function fixtureLaunchers(games: ReadonlyArray<Game> = fixtureGames): api.ResultOf<"launch.launchers"> {
  const counts = countsOf(games);
  return [
    { launcher: "steam", found: true, flatpak: false, running: true, write_mode: "live", games: counts.steam },
    { launcher: "heroic", found: true, flatpak: false, running: false, write_mode: "file", games: counts.heroic },
    { launcher: "lutris", found: true, flatpak: false, running: false, write_mode: "file", games: counts.lutris },
  ];
}

/** The GPU of the dev fixture (what `app.gpu` answers). */
export const fixtureGpu: api.ResultOf<"app.gpu"> = {
  gpus: [{ vendor: "amd", family: "rdna3", name: "Radeon RX 7800 XT", apu: false, fsr4_pack: "rx7000" }],
  main: { vendor: "amd", family: "rdna3", name: "Radeon RX 7800 XT", apu: false, fsr4_pack: "rx7000" },
};

/** Options of [`createDevTransport`]. */
export interface DevOptions {
  /** How long the fake scan takes (default 600 ms, so the progress is visible). */
  scanDelayMs?: number;
  games?: Game[];
  settings?: Partial<Settings>;
}

function matches(game: Game, filter: api.GameFilter | undefined): boolean {
  if (!filter) return true;
  const counts = countsOf([game]);
  const status: Record<api.GameFilter["status"], boolean> = {
    all: true,
    configured: counts.configured === 1,
    not_configured: counts.not_configured === 1,
    needs_attention: counts.needs_attention === 1,
    running: counts.running === 1,
  };
  if (!status[filter.status]) return false;
  if (filter.launchers.length > 0) {
    const wanted = new Set<string>(filter.launchers);
    const own = new Set<string>();
    if (counts.steam) own.add("steam");
    if (counts.heroic) own.add("heroic");
    if (counts.lutris) own.add("lutris");
    if (![...own].some((launcher) => wanted.has(launcher))) return false;
  }
  const query = filter.query.trim().toLowerCase();
  return query === "" || game.display_title.toLowerCase().includes(query) || game.id.toLowerCase().includes(query);
}

/** The fake backend as a mock transport; add or replace handlers on `.handlers`. */
export function createDevTransport(options: DevOptions = {}): api.MockTransport {
  const games = options.games ?? fixtureGames;
  let settings: Settings = { ...fixtureSettings, ...options.settings };
  let scanned = false;
  const scanDelay = options.scanDelayMs ?? 600;
  const transport = api.mockTransport({
    "app.info": () => ({ version: "dev", state_path: "/dev/null/state.json", methods: 0 }),
    "app.migration": () => null,
    "app.gpu": () => fixtureGpu,
    "launch.launchers": () => fixtureLaunchers(games),
    "settings.get": () => settings,
    "settings.set": (patch) => {
      const { language, helixsr_folder, ...rest } = patch;
      settings = {
        ...settings,
        ...rest,
        ...(language === undefined ? {} : { language: language === "" ? null : language }),
        ...(helixsr_folder === undefined ? {} : { helixsr_folder: helixsr_folder === "" ? null : helixsr_folder }),
      };
      transport.emit({ type: "log", level: "info", key: "log.settings.set.ok", params: {} });
      return settings;
    },
    "games.scan": async (params) => {
      const emit = (done: number, stage: string) =>
        transport.emit({ type: "progress", task_id: params.task_id, stage, done, total: 100, text_key: `progress.games.scan.${stage}` });
      emit(0, "start");
      if (scanDelay > 0) await new Promise((resolve) => setTimeout(resolve, scanDelay / 2));
      emit(50, "steam");
      if (scanDelay > 0) await new Promise((resolve) => setTimeout(resolve, scanDelay / 2));
      scanned = true;
      transport.emit({ type: "games_rescanned" });
      return fixtureSummary(games);
    },
    "games.summary": () => fixtureSummary(scanned ? games : [], scanned),
    "games.list": (params) => games.filter((game) => matches(game, params.filter)),
    "games.counts": () => countsOf(games),
    "games.get": (params) => {
      const game = games.find((candidate) => candidate.id === params.id);
      if (!game) throw api.makeRpcError("not_found", { kind: "game", id: params.id });
      return game;
    },
    "mako.sync": () => [],
    "components.status": () => [
      { key: "optiscaler", component: "optiscaler", installed: ["0.7.9"], manifest_version: "0.7.9", state: "ready", size: 12_000_000, experimental: false, used_by: 1 },
      { key: "mako-renderer", component: "mako-renderer", installed: ["5.0.0"], manifest_version: "5.0.1", state: "update_available", size: 48_000_000, experimental: false, used_by: 1 },
    ],
    "runtime.poll": () => ({ mako: [], upscaler: [], stale: false }),
  });
  // Each screen area keeps its fake handlers in its own file under `./dev-fixtures/`: every
  // `*.ts` there (not `*.test.ts`) default-exports a function that receives this context and
  // returns handlers; they are added here and may replace the basic ones above. Nothing is
  // registered by hand. See `dev-fixtures/README.md`.
  const context: DevFixtureContext = {
    transport,
    games,
    getSettings: () => settings,
  };
  for (const [path, module] of Object.entries(areaFixtures)) {
    if (path.endsWith(".test.ts")) continue;
    Object.assign(transport.handlers, module.default(context));
  }
  return transport;
}

/** What an area's fixture file gets to build its handlers. */
export interface DevFixtureContext {
  /** The transport being built: use `transport.emit(event)` to send events. */
  transport: api.MockTransport;
  /** The fixture games (the same array the basic `games.*` handlers answer from). */
  games: Game[];
  /** The current fake settings. */
  getSettings(): Settings;
}

/** An area's fixture file default-exports this. */
export type DevFixture = (context: DevFixtureContext) => Partial<api.MockTransport["handlers"]>;

const areaFixtures = import.meta.glob<{ default: DevFixture }>(["./dev-fixtures/*.ts", "!./dev-fixtures/*.test.ts"], { eager: true });
