import { api } from "@fgsa/ui";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { backendInfo, setPythonCall } from "../backend/client";
import { languagePreferenceStore } from "../i18n";
import { runTask, tasksStore } from "../store/tasks";
import { picker } from "../test/fake-decky-api";
import { applyResult, callsTo, component, emptyPoll, installBackend, makeGame, makoStatus } from "../test/fixtures";
import { Panel, tabStore } from "./Panel";
import { summarizeComponents } from "./UpdatesPage";

const user = userEvent.setup();

const settings = (overrides: Partial<api.SettingsDto> = {}): api.SettingsDto => ({
  language: null,
  theme: "auto",
  overlay: true,
  helixsr_folder: null,
  fsr4_pack: "auto",
  accepted_warnings: [],
  component_roots: [],
  helixsr_roots: [],
  first_run_done: true,
  ...overrides,
});

const helix = (overrides: Record<string, unknown> = {}) =>
  ({ folder: "/home/deck/HelixSR-3.4.1", version: "3.4.1", layout: null, ready: true, problem: null, network_built: true, hlx_built: true, fg_built: false, frame_gen: "none", unverified: false, downloads: null, preset_k_available: false, preset_k_built: false, vulkan_available: false, vulkan_built: false, ways: [], managed: true, recommended_version: "3.4.1", releases: [], releases_unavailable: false, ...overrides }) as never;

function openUpdates(extra: api.MockHandlers = {}, games = [makeGame({ id: "steam:2", display_title: "Old Game", status: { kind: "update_available", reason: "newer_component" } })]) {
  tabStore.set("updates");
  const transport = installBackend({
    "games.scan": () => ({}) as never,
    "games.list": () => games,
    "scaler.options": () => [],
    "runtime.poll": () => emptyPoll(),
    "components.status": () => [
      component(),
      component({ key: "fsr4-dll:rx7000", component: "fsr4-dll", installed: ["dll-2026-10-29"], manifest_version: "dll-2026-11-05", state: "update_available" }),
      component({ key: "anr-fg:b20", component: "anr-fg", installed: [], manifest_version: "V.B20", state: "not_installed", experimental: true }),
      component({ key: "7zip:25.01", component: "7zip", installed: [], state: "not_installed" }),
    ],
    "components.manifest_status": () => ({ manifest: "remote", generated: "2026-11-28", compat: "remote" }),
    "mako.status": () => makoStatus({ update: { kind: "update_available", installed: "4.6.2", target: "5.0.0" }, version: "4.6.2" }),
    "helixsr.status": () => helix(),
    ...extra,
  });
  render(<Panel />);
  return transport;
}

describe("the updates page", () => {
  it("counts what can be updated on the button, and lists the components with their state", async () => {
    openUpdates();
    // 2 components (OptiScaler, FSR 4.1 DLL) + 1 game + MAKO Renderer
    expect(await screen.findByRole("button", { name: "Update all (4)" })).toBeEnabled();
    expect(screen.getByText(/Version list 2026-11-28 · online/)).toBeInTheDocument();
    const mako = await screen.findByRole("group", { name: "MAKO Renderer" });
    expect(within(mako).getByText("4.6.2 → 5.0.0")).toBeInTheDocument();
    expect(within(mako).getByText("Update available")).toBeInTheDocument();
    const optiscaler = screen.getByRole("group", { name: "OptiScaler" });
    expect(within(optiscaler).getByText("0.9.3 → 0.9.4")).toBeInTheDocument();
    const anr = screen.getByRole("group", { name: "ANR FG" });
    expect(within(anr).getByText("Not downloaded")).toBeInTheDocument();
    expect(within(anr).getByText("Experimental")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "7-Zip" })).toBeNull(); // a tool of other steps, not listed
    const helixsr = screen.getByRole("group", { name: "HelixSR" });
    expect(within(helixsr).getByText("3.4.1 · built")).toBeInTheDocument();
  });

  it("updates everything after one consent", async () => {
    const transport = openUpdates({
      "components.download": () => ({}) as never,
      "scaler.update_all": () => [{ game: "steam:2", update: { from: "a", to: "b", reason: "newer_component" }, outcome: { kind: "updated", result: applyResult("steam:2") } }],
      "mako.install": () => ({ from: "4.6.2", to: "5.0.0", config: {} as never }),
    });
    await user.click(await screen.findByRole("button", { name: "Update all (4)" }));
    expect(await screen.findByRole("dialog", { name: "Update everything?" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Download and update" }));
    await user.click(await screen.findByRole("button", { name: "OK" })); // the result
    await waitFor(() => expect(callsTo(transport, "mako.install")).toHaveLength(1));
    expect(callsTo(transport, "components.download")[0]).toMatchObject({ keys: ["optiscaler:0.9.4", "fsr4-dll:rx7000"] });
  });

  it("disables the button when there is nothing to update, and when the version list is the built-in one", async () => {
    openUpdates({ "components.status": () => [], "mako.status": () => makoStatus() }, []);
    expect(await screen.findByRole("button", { name: "Update all (0)" })).toBeDisabled();
  });

  it("explains an offline version list and disables update all", async () => {
    openUpdates({ "components.manifest_status": () => ({ manifest: "bundled", generated: "2026-11-28", compat: "bundled" }) });
    expect(await screen.findByText("Cannot reach the latest version list; using the built-in list (2026-11-28).")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Update all/ })).toBeDisabled();
  });

  it("installs or updates MAKO Renderer with its own consent", async () => {
    const transport = openUpdates({ "mako.install": () => ({ from: "4.6.2", to: "5.0.0", config: {} as never }) });
    await user.click(await screen.findByRole("button", { name: "Update MAKO Renderer" }));
    await user.click(await screen.findByRole("button", { name: "Download and continue" }));
    await waitFor(() => expect(callsTo(transport, "mako.install")).toHaveLength(1));
  });

  it("does not offer to update a MAKO Renderer that a package manager owns", async () => {
    openUpdates({ "mako.status": () => makoStatus({ update: { kind: "managed_elsewhere", by: { kind: "system_package", installed: "5.0.0" } } }) });
    expect(await screen.findByText(/managed by a system package or another plugin/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /MAKO Renderer$/ })).toBeNull();
  });

  it("builds HelixSR and says it takes minutes and the panel can be closed", async () => {
    const transport = openUpdates({
      "helixsr.build": () => ({ folder: "/h", version: "3.4.1", outcome: "built", fg: null, frame_gen: "none", vulkan: null, preset_k: null, pruned: [], lines: [] }),
    });
    expect(await screen.findByText(/Building takes several minutes\. You can leave this page/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Download and build HelixSR" }));
    await waitFor(() => expect(callsTo(transport, "helixsr.build")).toHaveLength(1));
  });

  it("restores a running build's progress when the page is opened again", async () => {
    tabStore.set("updates");
    const transport = installBackend({
      "games.scan": () => ({}) as never,
      "games.list": () => [],
      "components.status": () => [],
      "components.manifest_status": () => ({ manifest: "remote", generated: "2026-11-28", compat: "remote" }),
      "mako.status": () => makoStatus(),
      "helixsr.status": () => helix({ ready: false }),
    });
    // a build started earlier in this session, still running in the backend
    let finish!: () => void;
    const running = runTask("helixsr_build", "helixsr.build", () => new Promise<void>((resolve) => (finish = resolve)), { notify: true });
    const first = render(<Panel />);
    act(() => transport.emit({ type: "progress", task_id: "helixsr.build#1-a", stage: "build", done: 10, total: 100, text_key: "progress.helixsr.build", item: "Compiling shaders 10%" }));
    expect((await screen.findAllByText("Compiling shaders 10%")).length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: "Download and build HelixSR" })).toBeDisabled();
    first.unmount();
    act(() => transport.emit({ type: "progress", task_id: "helixsr.build#1-a", stage: "build", done: 70, total: 100, text_key: "progress.helixsr.build", item: "Compiling shaders 70%" }));
    render(<Panel />);
    expect((await screen.findAllByText("Compiling shaders 70%")).length).toBeGreaterThan(0);
    finish();
    await running;
    expect(tasksStore.get().helixsr_build?.status).toBe("done");
  });

  it("summarizes the library's files into one row per component, with the worst state", () => {
    const rows = summarizeComponents([
      component({ key: "fsr4-dll:a", component: "fsr4-dll", state: "ready", installed: ["x"] }),
      component({ key: "fsr4-dll:b", component: "fsr4-dll", state: "update_available", installed: ["y"] }),
      component({ key: "7zip", component: "7zip", state: "ready" }),
    ]);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toMatchObject({ component: "fsr4-dll", state: "update_available", installed: ["x", "y"] });
  });
});

function openSettings(extra: api.MockHandlers = {}) {
  tabStore.set("settings");
  const transport = installBackend({
    "games.scan": () => ({}) as never,
    "games.list": () => [],
    "settings.get": () => settings(),
    "settings.set": (patch) => settings(patch as Partial<api.SettingsDto>),
    "app.gpu": () => ({ gpus: [], main: { vendor: "amd", family: null, name: "AMD Custom GPU 0932", apu: true, fsr4_pack: "igpu_rdna2" } }) as never,
    "remote_play.status": () => ({ installed: false, managed: false, available: true, running: [], profile_name: null, conflict: false, steam_updated: false, newer_client: false, launcher: null, configuration: null, unsupported: null, recorded: false }),
    "helixsr.status": () => helix({ folder: null, ready: false }),
    ...extra,
  });
  setPythonCall(async (route) => (route === "backend_info" ? { ok: true, version: "0.1.0", running: true } : undefined));
  render(<Panel />);
  return transport;
}

describe("the settings page", () => {
  it("turns the game-start notification on and off", async () => {
    const transport = openSettings();
    const toggle = await screen.findByRole("switch", { name: "Notify when a game starts" });
    await waitFor(() => expect(toggle).toBeChecked());
    await user.click(toggle);
    await waitFor(() => expect(callsTo(transport, "settings.set")).toEqual([{ overlay: false }]));
  });

  it("follows Steam's language by default and changes it on request", async () => {
    openSettings();
    const select = await screen.findByLabelText("Language");
    expect(select).toHaveDisplayValue("English");
    await user.selectOptions(select, "Follow Steam");
    expect(languagePreferenceStore.get()).toBe("steam");
    await user.selectOptions(screen.getByLabelText("Language"), "台灣正體中文");
    expect(languagePreferenceStore.get()).toBe("zh-TW");
    expect(await screen.findByRole("tab", { name: /設定/ })).toBeInTheDocument();
    expect(localStorage.getItem("fgsa:language")).toBe("zh-TW");
  });

  it("chooses the FSR 4.1 build, with the GPU named", async () => {
    const transport = openSettings();
    const select = await screen.findByLabelText("FSR 4.1 DLL build");
    expect(screen.getByText("Chosen for your graphics card: AMD Custom GPU 0932")).toBeInTheDocument();
    await user.selectOptions(select, "Built-in RDNA 2 (Steam Deck)");
    await waitFor(() => expect(callsTo(transport, "settings.set")).toEqual([{ fsr4_pack: "igpu_rdna2" }]));
  });

  it("sets up and removes Remote Play for MAKO", async () => {
    let installed = false;
    const transport = openSettings({
      "remote_play.status": () => ({ installed, managed: installed, available: true, running: [], profile_name: null, conflict: false, steam_updated: false, newer_client: false, launcher: null, configuration: null, unsupported: null, recorded: installed }),
      "remote_play.enable": () => {
        installed = true;
        return { client: "c", launcher: "l", configuration: "x" };
      },
      "remote_play.disable": () => {
        installed = false;
        return "restored";
      },
    });
    const toggle = await screen.findByRole("switch", { name: "Remote Play with MAKO" });
    await user.click(toggle);
    await waitFor(() => expect(callsTo(transport, "remote_play.enable")).toHaveLength(1));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Remote Play with MAKO" })).toBeChecked());
    await user.click(screen.getByRole("switch", { name: "Remote Play with MAKO" }));
    await waitFor(() => expect(callsTo(transport, "remote_play.disable")).toHaveLength(1));
  });

  it("offers to reapply Remote Play after Steam updated its streaming client", async () => {
    let updated = true;
    const transport = openSettings({
      "remote_play.status": () => ({ installed: !updated, managed: true, available: true, running: [], profile_name: null, conflict: updated, steam_updated: updated, newer_client: false, launcher: null, configuration: null, unsupported: null, recorded: true }),
      "remote_play.reapply": () => {
        updated = false;
        return "after_steam_update";
      },
    });
    expect(await screen.findByText("Steam updated its streaming client. End any stream, then reapply.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Reapply Remote Play" }));
    await waitFor(() => expect(callsTo(transport, "remote_play.reapply")).toHaveLength(1));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Reapply Remote Play" })).not.toBeInTheDocument());
  });

  it("does not offer to reapply a Remote Play setup this app did not make", async () => {
    openSettings({
      "remote_play.status": () => ({ installed: false, managed: true, available: true, running: [], profile_name: null, conflict: true, steam_updated: true, newer_client: false, launcher: null, configuration: null, unsupported: null, recorded: false }),
    });
    expect(await screen.findByText("Another MAKO plugin is also set up for Remote Play.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Reapply Remote Play" })).not.toBeInTheDocument();
  });

  it("says why Remote Play cannot be set up", async () => {
    openSettings({ "remote_play.status": () => ({ installed: false, managed: false, available: false, running: [], profile_name: null, conflict: false, steam_updated: false, newer_client: false, launcher: null, configuration: null, unsupported: "flatpak_steam", recorded: false }) });
    expect(await screen.findByText("Not supported with Flatpak Steam")).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Remote Play with MAKO" })).toBeDisabled();
  });

  it("shows a Remote Play failure from the backend", async () => {
    openSettings({
      "remote_play.enable": () => {
        throw api.makeRpcError("remote_play_failed", { reason: "steam is running" });
      },
    });
    await user.click(await screen.findByRole("switch", { name: "Remote Play with MAKO" }));
    expect(await screen.findByText("Remote Play could not be changed (steam is running).")).toBeInTheDocument();
  });

  it("picks a HelixSR folder with Decky's file picker", async () => {
    const transport = openSettings({ "helixsr.set_folder": () => helix() });
    picker.answer = { path: "/home/deck/HelixSR-3.4.1", realpath: "/home/deck/HelixSR-3.4.1" };
    await user.click(await screen.findByRole("button", { name: "Use an existing HelixSR folder…" }));
    await waitFor(() => expect(callsTo(transport, "helixsr.set_folder")).toEqual([{ path: "/home/deck/HelixSR-3.4.1" }]));
    expect(picker.calls[0]?.slice(0, 1)).toEqual([1]); // folders
  });

  it("does nothing when the picker is closed", async () => {
    const transport = openSettings();
    picker.answer = null;
    await user.click(await screen.findByRole("button", { name: "Use an existing HelixSR folder…" }));
    await waitFor(() => expect(picker.calls).toHaveLength(1));
    expect(callsTo(transport, "helixsr.set_folder")).toHaveLength(0);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("lists what has to be done in the desktop app, and the versions", async () => {
    openSettings();
    expect(await screen.findByText(/Use the FG-Scaler Assistant desktop app \(Desktop Mode\) for: Flatpak setup, shader settings, the HelixSR settings \(helixsr\.ini\)/)).toBeInTheDocument();
    expect(await screen.findByText(/FG-Scaler Assistant 0\.0\.0-test · backend 0\.1\.0/)).toBeInTheDocument();
  });

  it("says when the backend is not running", async () => {
    openSettings();
    setPythonCall(async () => ({ ok: false, error: { code: "backend_unavailable", params: {}, message_key: "error.backend_unavailable" }, running: false }));
    expect(await backendInfo()).toMatchObject({ ok: false });
  });
});
