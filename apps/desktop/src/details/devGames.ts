// Invented games for developing and testing the details and logs panels (no real titles).

import { fixtureGame } from "../dev-fixture";
import type { GameDto } from "../panels/types";

/** A Steam game with OptiScaler (FSR 4) and MAKO, running; the plain case. */
export const plainGame: GameDto = fixtureGame("steam:9100001", "Lantern Drift", {
  folder: "/home/player/.steam/steamapps/common/Lantern Drift",
  api: "dx12",
  builtin_upscalers: ["dlss", "fsr3"],
  dlss_frame_generation: true,
  anti_cheat: ["easy_anti_cheat"],
  upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "lite_lossy", proxy_dll: "dxgi.dll", legacy_variant: false },
  frame_generation: {
    kind: "mako",
    profile: "lantern-drift",
    summary: { model: "mako_fg", adaptive: true, multiplier: 2, max_multiplier: 3, target_fps: 90, paused: false },
  } as GameDto["frame_generation"],
  status: { kind: "configured" },
  mako_managed: true,
  can_upscale: true,
  write_target: {
    source: "steam:9100001",
    launch: "steam_launch_options",
    user_chosen: false,
    default_source: "steam:9100001",
    choices: ["steam:9100001"],
  },
});

/** A Heroic game that was also added to Steam: two sources, one of them the write target. */
export const mergedGame: GameDto = fixtureGame("heroic:epic:moss-harbor", "Moss Harbor", {
  badges: [
    { kind: "heroic_epic", source: "heroic:epic:moss-harbor", write_target: false, flatpak: false },
    { kind: "shortcut", source: "steam:shortcut:3000001", write_target: true, flatpak: false },
  ],
  folder: "/home/player/Games/Heroic/Moss Harbor",
  api: "dx11",
  builtin_upscalers: ["fsr2"],
  write_target: {
    source: "steam:shortcut:3000001",
    launch: "shortcut_launch_options",
    user_chosen: false,
    default_source: "steam:shortcut:3000001",
    choices: ["heroic:epic:moss-harbor", "steam:shortcut:3000001"],
  },
  can_upscale: true,
});

/** A game with HelixSR installed the OptiScaler way; running, so its log refreshes. */
export const helixGame: GameDto = fixtureGame("steam:9100002", "Glasswing Run", {
  folder: "/home/player/.steam/steamapps/common/Glasswing Run",
  api: "dx12",
  builtin_upscalers: ["dlss", "xess"],
  upscaling: { kind: "helix_sr", install: "opti_scaler" },
  status: { kind: "configured" },
  running: true,
  can_upscale: true,
  write_target: {
    source: "steam:9100002",
    launch: "steam_launch_options",
    user_chosen: false,
    default_source: "steam:9100002",
    choices: ["steam:9100002"],
  },
});

/** A game another tool installed an upscaler into. */
export const foreignGame: GameDto = fixtureGame("steam:9100003", "Ember Tide", {
  folder: "/home/player/.steam/steamapps/common/Ember Tide",
  status: { kind: "foreign_install", tool: "decky_framegen" },
  upscaling: { kind: "foreign", tool: "decky_framegen", install: "opti_scaler" },
  foreign: [{ tool: "decky_framegen", install: "opti_scaler", confidence: "high", proxy_dll: "winmm.dll", dir: "/home/player/.steam/steamapps/common/Ember Tide/bin" }],
  can_upscale: true,
  write_target: {
    source: "steam:9100003",
    launch: "steam_launch_options",
    user_chosen: false,
    default_source: "steam:9100003",
    choices: ["steam:9100003"],
  },
});

/** A Steam shortcut whose folder could not be found. */
export const noFolderGame: GameDto = fixtureGame("steam:shortcut:3000002", "Quiet Orchard", {
  badges: [{ kind: "shortcut", source: "steam:shortcut:3000002", write_target: true, flatpak: false }],
  folder: null,
  folder_origin: "unknown",
  api: null,
  platform: "unknown",
  can_upscale: false,
  upscaling: { kind: "unavailable", reason: "folder_unknown" },
  write_target: {
    source: "steam:shortcut:3000002",
    launch: "shortcut_launch_options",
    user_chosen: false,
    default_source: "steam:shortcut:3000002",
    choices: ["steam:shortcut:3000002"],
  },
});

/** A Heroic game: launch settings are file based and frame recording is not offered. */
export const heroicGame: GameDto = fixtureGame("heroic:gog:tidewater", "Tidewater", {
  badges: [{ kind: "heroic_gog", source: "heroic:gog:tidewater", write_target: true, flatpak: false }],
  folder: "/home/player/Games/Heroic/Tidewater",
  can_upscale: true,
  write_target: {
    source: "heroic:gog:tidewater",
    launch: "heroic_config",
    user_chosen: false,
    default_source: "heroic:gog:tidewater",
    choices: ["heroic:gog:tidewater"],
  },
});

/** The games of the harness and of the fixture's scenarios. */
export const devGames: GameDto[] = [plainGame, mergedGame, helixGame, foreignGame, noFolderGame, heroicGame];
