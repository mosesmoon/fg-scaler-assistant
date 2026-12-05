// Fake backend of the tools and settings pages: Flatpak, Remote Play, diagnostics, leftovers,
// Lossless Scaling and the migration report. `tools.takeover` belongs to the games area;
// `app.info`, `app.gpu`, `launch.launchers` and `settings.*` are in the basic fixture.

import { api } from "@fgsa/ui";
import type { DevFixture } from "../dev-fixture";
import type { FlatpakAppDto, RemotePlayDto, LeftoverDto, LosslessScalingStatus } from "../tools/types";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

type Flatpak = FlatpakAppDto;

const flatpakApps = (): Flatpak[] => [
  {
    app_id: "net.example.Gamehub",
    name: "Gamehub",
    relevant: true,
    extension: { kind: "not_installed" },
    overrides: { kind: "absent" },
    applied_by_us: false,
  },
  {
    app_id: "org.example.Emulator",
    name: "Emulator Station",
    relevant: true,
    extension: { kind: "installed", version: "24.08" },
    overrides: { kind: "complete" },
    applied_by_us: true,
  },
  {
    app_id: "org.example.Runner",
    name: "Wine Runner",
    relevant: true,
    extension: { kind: "mismatch", installed: ["23.08"], needed: "24.08" },
    overrides: { kind: "partial", present: 2, missing: 1 },
    applied_by_us: false,
  },
  { app_id: "org.example.Notes", name: "Notes", relevant: false, extension: { kind: "unsupported" }, overrides: { kind: "not_checked" }, applied_by_us: false },
  { app_id: "org.example.Player", name: "Media Player", relevant: false, extension: { kind: "unknown" }, overrides: { kind: "unknown" }, applied_by_us: false },
];

const fixture: DevFixture = ({ transport, games }) => {
  let apps = flatpakApps();
  let remote: RemotePlayDto = {
    installed: false,
    managed: false,
    available: true,
    running: [],
    profile_name: "Remote Play",
    conflict: false,
    steam_updated: false,
    newer_client: false,
    launcher: null,
    configuration: null,
    unsupported: null,
    recorded: false,
  };
  let lossless: LosslessScalingStatus = { found: "/games/steamapps/common/Lossless Scaling/Lossless.dll", configured_in_mako: false };
  let leftovers: Record<string, LeftoverDto[]> = {
    [games[0]?.id ?? "steam:910001"]: [
      { path: "/games/Thornveil Crown/dxgi.dll.bak", tool: "scaler_assistant", safe_to_delete: true, kind: "stale_backup", original: "/games/Thornveil Crown/dxgi.dll" },
      { path: "/games/Thornveil Crown/OptiScaler.log", tool: "scaler_assistant", safe_to_delete: true, kind: "log", original: null },
      { path: "/games/Thornveil Crown/fgmod/uninstall.sh", tool: "decky_framegen", safe_to_delete: false, kind: "tool_script", original: null },
    ],
    [games[3]?.id ?? "lutris:12"]: [
      { path: "/games/Quillmoor Saga/old-state.tar", tool: "helix_sr_manager", safe_to_delete: true, kind: "previous_state_archive", original: null },
    ],
  };

  const emit = (task_id: string, stage: string, done: number, total: number, text_key: string) =>
    transport.emit({ type: "progress", task_id, stage, done, total, text_key });

  return {
    "app.migration": () => ({
      already_done: true,
      sources: [
        { tool: "mako_assistant", path: "/home/player/.config/mako-assistant/state.json", status: "read" },
        { tool: "scaler_assistant", path: "/home/player/.config/scaler-assistant/state.json", status: "missing" },
      ],
      imported: [
        { tool: "mako_assistant", item: { kind: "theme" } },
        { tool: "mako_assistant", item: { kind: "language" } },
        { tool: "mako_assistant", item: { kind: "mako_game", game: "steam:910001" } },
      ],
      skipped: [{ tool: "mako_assistant", item: { kind: "helix_sr_folder" }, reason: { kind: "path_missing" } }],
    }),

    "flatpak.status": () => ({ flatpak_available: true, apps }),
    "flatpak.setup": async (params) => {
      const app = apps.find((candidate) => candidate.app_id === params.app_id);
      if (!app) throw api.makeRpcError("not_found", { kind: "flatpak_app", id: params.app_id });
      emit(params.task_id, "download", 0, 100, "progress.flatpak.download");
      await sleep(250);
      emit(params.task_id, "download", 60, 100, "progress.flatpak.download");
      await sleep(250);
      emit(params.task_id, "install_extension", 0, 0, "progress.flatpak.extension");
      await sleep(250);
      emit(params.task_id, "apply_overrides", 0, 0, "progress.flatpak.overrides");
      await sleep(250);
      const reinstalled = app.extension.kind === "installed";
      apps = apps.map((candidate) =>
        candidate.app_id === params.app_id
          ? { ...candidate, extension: { kind: "installed", version: "24.08" }, overrides: { kind: "complete" }, applied_by_us: true }
          : candidate,
      );
      return { app_id: params.app_id, branch: "24.08", extension_reinstalled: reinstalled, filesystem_added: 3, environment_added: 2 };
    },
    "flatpak.undo": (params) => {
      const app = apps.find((candidate) => candidate.app_id === params.app_id);
      if (!app?.applied_by_us) throw api.makeRpcError("no_flatpak_record", { app_id: params.app_id });
      apps = apps.map((candidate) =>
        candidate.app_id === params.app_id ? { ...candidate, overrides: { kind: "absent" }, applied_by_us: false } : candidate,
      );
      return { app_id: params.app_id, filesystem_removed: 3, environment_removed: 2, extension_left_installed: true };
    },

    "remote_play.status": () => remote,
    "remote_play.enable": () => {
      if (remote.running.length > 0) throw api.makeRpcError("remote_play_failed", { reason: "stream_running", pids: remote.running });
      remote = {
        ...remote,
        installed: true,
        managed: true,
        recorded: true,
        launcher: "/home/player/.local/share/mako/remote-play/launch.sh",
        configuration: "/home/player/.config/mako/conf.toml",
      };
      return { client: "/home/player/.steam/steam/ubuntu12_32/steamui/streaming_client", launcher: remote.launcher ?? "", configuration: remote.configuration ?? "" };
    },
    "remote_play.reapply": () => {
      if (remote.running.length > 0) throw api.makeRpcError("remote_play_failed", { reason: "stream_running", pids: remote.running });
      const reason = remote.steam_updated ? "after_steam_update" : remote.newer_client ? "moved_to_newer_client" : "unchanged";
      remote = { ...remote, conflict: false, steam_updated: false, newer_client: false };
      return reason;
    },
    "remote_play.disable": () => {
      if (remote.running.length > 0) throw api.makeRpcError("remote_play_failed", { reason: "stream_running", pids: remote.running });
      remote = { ...remote, installed: false, managed: false, recorded: false, launcher: null, configuration: null, conflict: false };
      return "restored";
    },

    "diagnostics.run": async (params) => {
      emit(params.task_id, "start", 0, 100, "progress.diagnostics.run.start");
      await sleep(300);
      emit(params.task_id, "run", 60, 100, "progress.diagnostics.run.start");
      await sleep(300);
      return {
        source: "helper",
        report_file: `${params.out_dir}/mako-diagnostics-2026-11-30.txt`,
        may_contain_paths: true,
        findings: [
          { kind: "architecture", arch: "x86_64" },
          { kind: "native_install", version: "5.0.0", complete: true, managed: true },
          { kind: "active_layer_owner", owner: "standalone" },
          { kind: "config", check: { kind: "valid" } },
          { kind: "gpu", vendor: "amd", device_id: 29772, name: "Radeon RX 7800 XT", apu: false },
          { kind: "vulkan_loader", found: true },
          { kind: "diagnostics_helper", installed: true },
          { kind: "report_lines", count: 212 },
        ],
      };
    },

    "tools.leftovers": (params) => leftovers[params.id] ?? [],
    "tools.remove_leftovers": (params) => {
      const known = leftovers[params.id] ?? [];
      const removed: string[] = [];
      const skipped: string[] = [];
      const tooLarge: string[] = [];
      for (const path of params.paths) {
        const item = known.find((candidate) => candidate.path === path);
        if (!item?.safe_to_delete) skipped.push(path);
        else if (path.endsWith(".tar")) tooLarge.push(path);
        else removed.push(path);
      }
      leftovers = { ...leftovers, [params.id]: known.filter((item) => !removed.includes(item.path)) };
      return { removed, skipped, too_large: tooLarge };
    },

    "lossless.status": () => lossless,
    "lossless.configure": () => {
      if (!lossless.found) throw api.makeRpcError("lossless_scaling_not_found", {});
      const changed = !lossless.configured_in_mako;
      lossless = { ...lossless, configured_in_mako: true };
      return { dll: lossless.found ?? "", changed };
    },
  };
};

export default fixture;
