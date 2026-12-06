// Fake backend of the details and logs panels: launch settings, the write target, the game folder,
// OptiScaler's file name, HelixSR's settings, frame recording and the upscaler logs. The data is
// invented and follows the game it is asked about, so any game of the fixture answers sensibly.
// (`tools.takeover`, `tools.leftovers`, `tools.remove_leftovers`, `scaler.uninstall` and `mako.disable`
// belong to other areas' fixtures.)

import { api } from "@fgsa/ui";
import type { DevFixture } from "../dev-fixture";

type Game = api.GameDto;
type HxField = api.ResultOf<"scaler.hx_settings">["fields"][number];

/** What the backend's `scaler.log` says about HELIX_LOG (its typed summary). */
const HELIX_SUMMARY: NonNullable<NonNullable<api.ResultOf<"scaler.log">>["summary"]> = {
  version: "3.4.1",
  wave_size: 32,
  wave_line: "wave size: network kernels wave32",
  problems: [
    { kind: "error", line: "Error: network is not running for the first frames" },
    { kind: "red_frame", line: "Presenting the upscaled picture, red frame while the network warms up" },
    { kind: "failed", line: "Network failed to bind output texture 2, retrying" },
  ],
};

const OPTI_OPTIONS = ["dxgi.dll", "winmm.dll", "version.dll", "dbghelp.dll", "winhttp.dll", "wininet.dll", "OptiScaler.asi"];

/** The settings HelixSR documents, as the backend's form lists them (`hxsettings.rs`). */
const HX_FIELDS: Array<Omit<HxField, "value" | "available"> & { available?: boolean }> = [
  { section: "Sharpening", key: "Sharpener", fraction: false, values: ["off", "nvidia", "rcas"] },
  { section: "Sharpening", key: "Sharpness", fraction: true, values: [] },
  { section: "Sharpening", key: "UseGameSlider", fraction: false, values: ["true", "false"] },
  { section: "Upscaling", key: "Int8", fraction: false, values: ["auto", "on", "off"] },
  { section: "Upscaling", key: "UpscaleFilter", fraction: false, values: ["lanczos", "easu"] },
  { section: "Compatibility", key: "WaveSize", fraction: false, values: ["64", "32"] },
  { section: "Upscaling", key: "DeepReuse", fraction: false, values: ["exact", "1:2", "1:4"] },
  { section: "Upscaling", key: "NetworkResolution", fraction: false, values: ["full", "fast"], available: false },
];

const OPTI_LOG = `[2026-11-28 20:14:02] OptiScaler v0.7.9 (build 2026-10-30)
[2026-11-28 20:14:02] Game: LanternDrift.exe, graphics API: DirectX 12
[2026-11-28 20:14:03] Loaded as dxgi.dll
[2026-11-28 20:14:03] Config: OptiScaler.ini found
[2026-11-28 20:14:04] FSR 4 (lite lossy) selected for upscaling
[2026-11-28 20:14:09] DLSS inputs detected, spoofing enabled
[2026-11-28 20:14:21] Frame time 11.2 ms, output 90 fps
`;

const HELIX_LOG = `HelixSR 3.4.1 starting
GPU: AMD Radeon RX 7800 XT (RDNA 3), driver 25.10.2
wave size: network kernels wave32
Loading network preset K
Network ready, 4 kernels compiled
shader cache hit for 3 of 4 kernels
warning: DXC 1.9.2609 not found, using the bundled compiler
Error: network is not running for the first frames
Presenting the upscaled picture, red frame while the network warms up
Network failed to bind output texture 2, retrying
Network ready after 3 retries
frame 1200: 6.9 ms
`;

function notFound(id: string) {
  return api.makeRpcError("not_found", { kind: "game", id });
}

const fixture: DevFixture = ({ transport, games }) => {
  const find = (id: string): Game => {
    const game = games.find((candidate) => candidate.id === id);
    if (!game) throw notFound(id);
    return game;
  };
  const chosenName = new Map<string, string | null>();
  const hxValues = new Map<string, Map<string, string | null>>();
  const recordings = new Map<string, api.ResultOf<"recording.get">>();
  const logReads = new Map<string, number>();

  const hxMap = (id: string) => {
    let values = hxValues.get(id);
    if (!values) {
      values = new Map([["Sharpening.Sharpener", "rcas"], ["Compatibility.WaveSize", null]]);
      hxValues.set(id, values);
    }
    return values;
  };
  const hxForm = (id: string): api.ResultOf<"scaler.hx_settings"> => {
    const values = hxMap(id);
    return {
      files: ["/games/helixsr/helixsr.ini"],
      fields: HX_FIELDS.map((field) => ({
        section: field.section,
        key: field.key,
        fraction: field.fraction,
        values: field.values,
        value: values.get(`${field.section}.${field.key}`) ?? null,
        available: field.available ?? true,
      })),
    };
  };

  /** Options another tool appended a second `%command%` to (`launch_command_repeated`). */
  const repeated = (game: Game): api.ResultOf<"launch.view"> => ({
    has_mako_wrapper: game.mako_managed,
    dll_overrides: { xinput1_4: "n,b" },
    raw: `WINEDLLOVERRIDES="xinput1_4=n,b" %command% ~/.local/bin/mako-launch %command%`,
    command_fix: `WINEDLLOVERRIDES="xinput1_4=n,b" ~/.local/bin/mako-launch %command%`,
  });
  /** The launch settings of one source of a game, as `launch.view` answers for a write target. */
  const launchOf = (game: Game, badge: Game["badges"][number]): api.ResultOf<"launch.view"> => {
    const writes = badge.write_target;
    const proxy = game.upscaling.kind === "opti_scaler" ? game.upscaling.proxy_dll.replace(/\.dll$/, "") : null;
    if (badge.kind === "steam" || badge.kind === "shortcut") {
      const wrapper = writes && game.mako_managed ? "mako-launch " : "";
      const opti = writes && proxy ? `WINEDLLOVERRIDES="${proxy}=n,b" ` : "";
      if (writes && game.launch_command_repeated) return repeated(game);
      return { has_mako_wrapper: writes && game.mako_managed, dll_overrides: {}, raw: wrapper || opti ? `${opti}${wrapper}%command%` : "%command% -windowed", command_fix: null };
    }
    return { has_mako_wrapper: writes && game.mako_managed, dll_overrides: writes && proxy ? { [proxy]: "n,b" } : {}, raw: null, command_fix: null };
  };
  const slug = (title: string) => title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

  return {
    "games.details": ({ id }) => {
      const game = find(id);
      const steam = game.badges.find((badge) => badge.kind === "steam");
      const prefix =
        game.platform !== "windows"
          ? null
          : steam
            ? `/home/player/.local/share/Steam/steamapps/compatdata/${steam.source.replace(/^steam:/, "")}/pfx`
            : `/home/player/Games/Prefixes/${slug(game.display_title)}`;
      const exe = game.folder === null ? null : `${game.display_title.replace(/[^A-Za-z0-9]/g, "")}.exe`;
      return {
        id: game.id,
        exe_dir: game.folder === null ? null : `${game.folder}/Binaries/Win64`,
        exe,
        wine_prefix: prefix,
        sources: game.badges.map((badge) => ({
          id: badge.source,
          badge: badge.kind,
          folder: badge.kind === "shortcut" ? game.folder && `${game.folder}/Binaries/Win64` : game.folder,
          write_target: badge.write_target,
          flatpak: badge.flatpak,
          launch: launchOf(game, badge),
        })),
        mako:
          game.frame_generation.kind === "mako" || game.frame_generation.kind === "profile_only"
            ? { profile: game.frame_generation.profile, executables: exe ? [exe] : [] }
            : null,
      };
    },

    "launch.view": ({ id }) => {
      const game = find(id);
      const kind = game.write_target?.launch;
      if (!kind) throw api.makeRpcError("no_write_target", {});
      if (kind === "steam_launch_options" || kind === "shortcut_launch_options") {
        if (game.launch_command_repeated) return repeated(game);
        const wrapper = game.mako_managed ? "mako-launch " : "";
        const opti = game.upscaling.kind === "opti_scaler" ? `WINEDLLOVERRIDES="${game.upscaling.proxy_dll.replace(/\.dll$/, "")}=n,b" ` : "";
        return { has_mako_wrapper: game.mako_managed, dll_overrides: {}, raw: game.mako_managed || opti ? `${opti}${wrapper}%command%` : "%command% -windowed", command_fix: null };
      }
      return {
        has_mako_wrapper: game.mako_managed,
        dll_overrides: game.upscaling.kind === "opti_scaler" ? { [game.upscaling.proxy_dll.replace(/\.dll$/, "")]: "n,b" } : {},
        raw: null,
        command_fix: null,
      };
    },

    "launch.fix_command": ({ id }) => {
      const game = find(id);
      const target = game.write_target;
      if (!target) throw api.makeRpcError("no_write_target", {});
      const fixed = game.launch_command_repeated ? repeated(game).command_fix : null;
      game.launch_command_repeated = false;
      transport.emit({ type: "game_changed", id });
      return { target: target.source, launch: target.launch, outcome: fixed ? "added" : "already_present", route: fixed ? "file" : null, options: fixed };
    },

    "games.change_write_target": ({ id, target }) => {
      const game = find(id);
      const current = game.write_target;
      if (!current) throw api.makeRpcError("no_write_target", {});
      if (!current.choices.includes(target)) throw api.makeRpcError("invalid_write_target", { game: id, target });
      const launch = target.startsWith("steam:shortcut") ? "shortcut_launch_options" : target.startsWith("steam:") ? "steam_launch_options" : target.startsWith("lutris") ? "lutris_config" : "heroic_config";
      const old = current.source;
      game.write_target = { ...current, source: target, launch, user_chosen: target !== current.default_source };
      game.badges = game.badges.map((badge) => ({ ...badge, write_target: badge.source === target }));
      transport.emit({ type: "game_changed", id });
      return {
        game: id,
        old,
        new: target,
        migration: { mako_wrapper: game.mako_managed, dll_overrides: game.upscaling.kind === "opti_scaler" ? [game.upscaling.proxy_dll.replace(/\.dll$/, "")] : [] },
      };
    },

    "games.set_manual_folder": ({ id, folder }) => {
      const game = find(id);
      if (folder === null) {
        game.folder = null;
        game.folder_origin = "unknown";
      } else {
        if (folder.includes("missing") || !folder.startsWith("/")) throw api.makeRpcError("folder_missing", { path: folder });
        game.folder = folder;
        game.folder_origin = "manual";
      }
      transport.emit({ type: "game_changed", id });
      return null;
    },

    "scaler.opti_names": ({ id }) => {
      const game = find(id);
      const installed = game.upscaling.kind === "opti_scaler" ? game.upscaling.proxy_dll : null;
      const chosen = chosenName.has(id) ? (chosenName.get(id) ?? null) : game.optiscaler_name;
      const vulkan = game.api === "vulkan";
      return {
        current: installed,
        chosen,
        auto: installed
          ? { name: installed, reason: "installed" }
          : vulkan
            ? { name: "dbghelp.dll", reason: "vulkan" }
            : game.compat?.optiscaler_name
              ? { name: game.compat.optiscaler_name, reason: "listed" }
              : { name: "dxgi.dll", reason: "default" },
        options: OPTI_OPTIONS,
      };
    },

    "scaler.set_opti_name": async ({ id, name, task_id }) => {
      const game = find(id);
      const emit = (done: number) =>
        transport.emit({ type: "progress", task_id, stage: "install", done, total: 100, text_key: "progress.scaler.set_opti_name.start" });
      emit(0);
      await new Promise((resolve) => setTimeout(resolve, 0));
      emit(60);
      chosenName.set(id, name);
      game.optiscaler_name = name;
      emit(100);
      if (game.upscaling.kind !== "opti_scaler") return null;
      const used = name ?? "dxgi.dll";
      game.upscaling = { ...game.upscaling, proxy_dll: used };
      transport.emit({ type: "game_changed", id });
      return {
        game: id,
        backend: "fsr4:lite_lossy",
        previous: "fsr4:lite_lossy",
        kind: "update",
        optiscaler_name: used,
        moved_aside: [],
        kept: [],
        downloaded: [],
        launch: [],
        steam_restarted: false,
        combo_warning: null,
        frame_generation: null,
      };
    },

    "scaler.hx_settings": ({ id }) => {
      const game = find(id);
      if (game.upscaling.kind !== "helix_sr") throw api.makeRpcError("not_installed", {});
      return hxForm(id);
    },

    "scaler.hx_set_settings": ({ id, values }) => {
      const game = find(id);
      if (game.upscaling.kind !== "helix_sr") throw api.makeRpcError("not_installed", {});
      const map = hxMap(id);
      for (const [key, value] of Object.entries(values)) {
        const field = HX_FIELDS.find((candidate) => `${candidate.section}.${candidate.key}` === key);
        if (!field) throw api.makeRpcError("setting_rejected", { reason: "unknown_key", field: key });
        if (value !== null && !field.fraction && !field.values.includes(value)) {
          throw api.makeRpcError("setting_rejected", { reason: "value_not_allowed", field: key });
        }
        map.set(key, value);
      }
      return hxForm(id);
    },

    "recording.get": ({ id }) => {
      const game = find(id);
      const launch = game.write_target?.launch;
      if (launch === "heroic_config" || launch === "lutris_config") throw api.makeRpcError("unsupported", { feature: "launcher_has_no_raw_options" });
      return recordings.get(id) ?? null;
    },

    "recording.set": ({ id, mode }) => {
      const game = find(id);
      const launch = game.write_target?.launch;
      if (launch === "heroic_config" || launch === "lutris_config") throw api.makeRpcError("unsupported", { feature: "launcher_has_no_raw_options" });
      recordings.set(id, mode);
      return null;
    },

    "scaler.log": ({ id, which }) => {
      const game = find(id);
      if (which === "opti_scaler" && (game.upscaling.kind === "opti_scaler" || (game.upscaling.kind === "helix_sr" && game.upscaling.install !== "direct"))) {
        const reads = (logReads.get(`${id}:opti`) ?? 0) + 1;
        logReads.set(`${id}:opti`, reads);
        const extra = game.running ? `[2026-11-28 20:14:${String(21 + reads).padStart(2, "0")}] Frame time ${(11 + (reads % 3) / 10).toFixed(1)} ms, output 90 fps\n` : "";
        return { path: `${game.folder ?? "/games"}/OptiScaler.log`, text: OPTI_LOG + extra, truncated: false };
      }
      if (which === "helix_sr" && game.upscaling.kind === "helix_sr") {
        const reads = (logReads.get(`${id}:helix`) ?? 0) + 1;
        logReads.set(`${id}:helix`, reads);
        const extra = game.running ? `frame ${1200 + reads * 60}: ${(6.8 + (reads % 4) / 10).toFixed(1)} ms\n` : "";
        return { path: `${game.folder ?? "/games"}/helixsr/helixsr.log`, text: HELIX_LOG + extra, truncated: true, summary: HELIX_SUMMARY };
      }
      return null;
    },
  };
};

export default fixture;
