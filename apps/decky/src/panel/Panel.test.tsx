import { api } from "@fgsa/ui";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { languagePreferenceStore } from "../i18n";
import { applyResult, callsTo, defaultOptions, emptyPoll, installBackend, makeGame, makePlan, makoGame, makoStatus, makoView } from "../test/fixtures";
import { Router } from "../test/fake-decky-ui";
import type { GameDto } from "../types";
import { Panel, stepTab, tabStore } from "./Panel";

const user = userEvent.setup();

const emptySummary = { games: 0 } as never;

/** The handlers every page needs; tests add or replace the ones they care about. */
function backend(games: GameDto[], extra: api.MockHandlers = {}) {
  return installBackend({
    "games.scan": () => emptySummary,
    "games.list": () => games,
    "scaler.options": () => defaultOptions(),
    "runtime.poll": () => emptyPoll(),
    "mako.status": () => makoStatus(),
    "mako.settings": () => makoView(),
    "mako.shaders": () => ({ available: false, catalogue: [], enabled: [], values: {}, conf_path: null }),
    ...extra,
  });
}

const alpha = makeGame({ id: "steam:100", display_title: "Alpha Quest" });
const beta = makoGame({ id: "steam:200", display_title: "Beta Drive" });

describe("the games page: which game, and why", () => {
  it("shows the running game, marked as chosen automatically", async () => {
    Router.MainRunningApp = { appid: 100, display_name: "Alpha Quest" };
    backend([alpha, beta]);
    render(<Panel />);
    expect(await screen.findByText("Alpha Quest")).toBeInTheDocument();
    expect(screen.getByText("Running · chosen automatically")).toBeInTheDocument();
  });

  it("shows the game whose page is open in the library when nothing runs", async () => {
    Router.WindowStore.GamepadUIMainWindowInstance.m_history.location.pathname = "/library/app/200";
    backend([alpha, beta]);
    render(<Panel />);
    expect(await screen.findByText("Beta Drive")).toBeInTheDocument();
    expect(screen.getByText("Library page")).toBeInTheDocument();
  });

  it("shows the list when nothing applies, running and set-up games first, and remembers the choice", async () => {
    backend([alpha, beta]);
    render(<Panel />);
    const list = await screen.findByRole("region", { name: "Choose a game" });
    const names = within(list).getAllByRole("button").map((button) => button.textContent);
    expect(names.slice(0, 2)).toEqual(["Beta Drive", "Alpha Quest"]); // beta has MAKO on
    await user.click(within(list).getByRole("button", { name: "Alpha Quest" }));
    expect(await screen.findByText("Chosen by you")).toBeInTheDocument();
    expect(localStorage.getItem("fgsa:picked")).toBe("steam:100");
  });

  it("scans the libraries when the list is empty and shows the games when the scan is done", async () => {
    let scanned = false;
    const transport = backend([], {
      "games.scan": () => {
        scanned = true;
        return emptySummary;
      },
      "games.list": () => (scanned ? [alpha] : []),
    });
    render(<Panel />);
    expect(await screen.findByRole("region", { name: "Choose a game" })).toBeInTheDocument();
    await waitFor(() => expect(callsTo(transport, "games.scan")).toHaveLength(1));
    transport.emit({ type: "games_rescanned" });
    expect(await screen.findByText("Alpha Quest")).toBeInTheDocument();
  });

  it("lets the user pick another game with the header, and go back to the running one", async () => {
    Router.MainRunningApp = { appid: 100, display_name: "Alpha Quest" };
    backend([alpha, beta]);
    render(<Panel />);
    await screen.findByText("Running · chosen automatically");
    await user.click(screen.getByRole("button", { name: "Choose another game" }));
    const modal = await screen.findByRole("dialog");
    await user.click(within(modal).getByRole("button", { name: "Beta Drive" }));
    expect(await screen.findByText("Chosen by you")).toBeInTheDocument();
    expect(screen.getByText("Beta Drive")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Back to the current game" }));
    expect(await screen.findByText("Running · chosen automatically")).toBeInTheDocument();
    expect(screen.getByText("Alpha Quest")).toBeInTheDocument();
  });

  it("says so when the running app is not in the game list", async () => {
    Router.MainRunningApp = { appid: 999, display_name: "Mystery Box" };
    backend([alpha]);
    render(<Panel />);
    expect(await screen.findByText(/Mystery Box is running, but it is not in the game list/)).toBeInTheDocument();
  });

  it("shows a failed read with a way to retry", async () => {
    installBackend({
      "games.scan": () => emptySummary,
      "games.list": () => {
        throw api.makeRpcError("state_error", {});
      },
    });
    render(<Panel />);
    expect(await screen.findByText("The saved state could not be read or written.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });
});

describe("the games page: slots, MAKO and the upscaler", () => {
  async function open(game: GameDto, extra: api.MockHandlers = {}, games: GameDto[] = [game]) {
    Router.MainRunningApp = undefined;
    Router.WindowStore.GamepadUIMainWindowInstance.m_history.location.pathname = `/library/app/${game.id.split(":")[1]}`;
    const transport = backend(games, extra);
    render(<Panel />);
    await screen.findByText(game.display_title);
    return transport;
  }

  it("shows the two slots, always, as text", async () => {
    await open(makoGame({ id: "steam:200", display_title: "Beta Drive", upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "lite_lossy", proxy_dll: "dxgi.dll", legacy_variant: false } }));
    const group = screen.getByRole("group", { name: "Frame generation and upscaling" });
    expect(within(group).getByRole("group", { name: /Frame gen: MAKO FG · Fixed ×3/ })).toBeInTheDocument();
    expect(within(group).getByRole("group", { name: /Upscaling: FSR 4.1 Lite Lossy/ })).toBeInTheDocument();
  });

  it("warns about a repeated %command% and fixes it", async () => {
    const transport = await open(makeGame({ id: "steam:300", display_title: "Gamma Ridge", launch_command_repeated: true }), {
      "launch.fix_command": () => ({ target: "steam:300", launch: "steam_launch_options", outcome: "added", route: "live", options: "mako-launch %command%" }),
    });
    expect(screen.getByText(/more than once/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Fix launch options" }));
    await waitFor(() => expect(callsTo(transport, "launch.fix_command")).toEqual([{ id: "steam:300" }]));
  });

  it("turns MAKO on with the switch", async () => {
    const transport = await open(alpha, {
      "mako.enable": () => ({ game: "steam:100", profile: "p", profile_created: true, processes: [], executables: [], warnings: [], launch: {} as never, combo_warning: null }),
    });
    const toggle = await screen.findByRole("switch", { name: "Use MAKO in this game" });
    expect(toggle).not.toBeChecked();
    await user.click(toggle);
    await waitFor(() => expect(callsTo(transport, "mako.enable")).toEqual([{ id: "steam:100" }]));
  });

  it("says what it does while MAKO is being turned on", async () => {
    let release: () => void = () => {};
    const gate = new Promise<void>((resolve) => (release = resolve));
    const transport = await open(alpha, {
      "mako.enable": async () => {
        await gate;
        return { game: "steam:100", profile: "p", profile_created: true, processes: [], executables: [], warnings: [], launch: {} as never, combo_warning: null };
      },
    });
    await user.click(await screen.findByRole("switch", { name: "Use MAKO in this game" }));
    expect(await screen.findByText("Turning on MAKO…")).toBeInTheDocument();
    release();
    await waitFor(() => expect(callsTo(transport, "mako.enable")).toHaveLength(1));
    await waitFor(() => expect(screen.queryByText("Turning on MAKO…")).not.toBeInTheDocument());
  });

  it("turns MAKO off with the switch", async () => {
    const transport = await open(beta, { "mako.disable": () => ({ game: "steam:200", launch: [], profile_removed: null }) });
    const toggle = await screen.findByRole("switch", { name: "Use MAKO in this game" });
    expect(toggle).toBeChecked();
    await user.click(toggle);
    await waitFor(() => expect(callsTo(transport, "mako.disable")).toEqual([{ id: "steam:200", remove_profile: false }]));
  });

  it("changes the multiplier at once", async () => {
    const transport = await open(beta, {
      "mako.apply_settings": () => ({ profile: "test", power_set: "base", changed: ["multiplier"], needs_restart: false }),
    });
    const select = await screen.findByLabelText("Multiplier");
    expect(select).toHaveDisplayValue("×3");
    await user.selectOptions(select, "×4");
    await waitFor(() => expect(callsTo(transport, "mako.apply_settings")).toEqual([{ id: "steam:1001", power_set: "base", values: { multiplier: 4 } }]));
  });

  it("offers the target FPS instead of the multiplier in adaptive mode", async () => {
    await open(beta, { "mako.settings": () => makoView({ adaptive: true }) });
    expect(await screen.findByLabelText("Target FPS")).toBeInTheDocument();
    expect(screen.queryByLabelText("Multiplier")).toBeNull();
  });

  it("starts the choice of an upscaler from the method dropdown: plan, then apply", async () => {
    const transport = await open(alpha, {
      "scaler.plan": () => makePlan({ game: "steam:100" }),
      "scaler.apply": () => applyResult("steam:100"),
    });
    const select = await screen.findByLabelText("Upscaling method");
    expect(within(select).getByRole("option", { name: "FSR 4.1 · Recommended" })).toBeInTheDocument();
    expect(within(select).getByRole("option", { name: "HelixSR · Unavailable" })).toBeInTheDocument();
    expect(within(select).getByRole("option", { name: "ANR FG · Experimental" })).toBeInTheDocument();
    await user.selectOptions(select, "FSR 4.1 · Recommended");
    expect(await screen.findByRole("dialog", { name: "Install FSR 4.1 Exact?" })).toBeInTheDocument();
    expect(callsTo(transport, "scaler.plan")).toEqual([{ id: "steam:100", backend: "fsr4:exact" }]);
    await user.click(screen.getByRole("button", { name: "Install FSR 4.1 Exact" }));
    await waitFor(() => expect(callsTo(transport, "scaler.apply")).toHaveLength(1));
  });

  it("shows the versions of the current family and switches with the version dropdown", async () => {
    const options = defaultOptions().map((option) => (option.id === "fsr4:exact" ? { ...option, current: true } : option));
    const transport = await open(alpha, {
      "scaler.options": () => options,
      "scaler.plan": (params) => makePlan({ game: "steam:100", backend: params.backend, kind: "switch", current: "fsr4:exact" }),
      "scaler.apply": () => applyResult("steam:100", "fsr4:lite"),
    });
    const version = await screen.findByLabelText("Version");
    expect(version).toHaveDisplayValue("FSR 4.1 Exact · Recommended");
    await user.selectOptions(version, "FSR 4.1 Lite");
    expect(await screen.findByRole("dialog", { name: "Switch to FSR 4.1 Lite?" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Switch to FSR 4.1 Lite" }));
    await waitFor(() => expect(callsTo(transport, "scaler.apply")).toHaveLength(1));
    expect(callsTo(transport, "scaler.plan")).toEqual([{ id: "steam:100", backend: "fsr4:lite" }]);
  });

  it("explains an unavailable option instead of applying it", async () => {
    const transport = await open(alpha, {});
    const select = await screen.findByLabelText("Upscaling method");
    await user.selectOptions(select, "HelixSR · Unavailable");
    expect(await screen.findByText("Download and build HelixSR first.")).toBeInTheDocument();
    expect(callsTo(transport, "scaler.plan")).toHaveLength(0);
  });

  it("removes the upscaler when None is picked, after the confirmation", async () => {
    const options = defaultOptions().map((option) => (option.id === "fsr4:exact" ? { ...option, current: true } : option));
    const transport = await open(alpha, {
      "scaler.options": () => options,
      "scaler.uninstall": () => ({ game: "steam:100", backend: "fsr4:exact", restored: [], left_in_place: [], launch: [], steam_restarted: false }),
    });
    const select = await screen.findByLabelText("Upscaling method");
    await user.selectOptions(select, "None (the game's own)");
    expect(await screen.findByRole("dialog", { name: "Remove from FSR 4.1 Exact" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(callsTo(transport, "scaler.uninstall")).toHaveLength(1));
  });

  it("makes Repair the first action of a game that needs it, and repairs", async () => {
    const broken = makeGame({ id: "steam:100", display_title: "Alpha Quest", status: { kind: "needs_repair" }, issues: ["files_replaced"] });
    const transport = await open(broken, { "scaler.repair": () => applyResult("steam:100") });
    const repair = await screen.findByRole("button", { name: "Repair" });
    const buttons = screen.getAllByRole("button");
    expect(buttons.indexOf(repair)).toBeLessThan(buttons.indexOf(screen.getByRole("button", { name: "Choose another game" })));
    expect(screen.getByText("A game update put the game's own files back")).toBeInTheDocument();
    await user.click(repair);
    await waitFor(() => expect(callsTo(transport, "scaler.repair")).toHaveLength(1));
  });

  it("offers Update for an outdated install", async () => {
    const old = makeGame({ id: "steam:100", display_title: "Alpha Quest", status: { kind: "update_available", reason: "newer_component" } });
    const transport = await open(old, { "scaler.update": () => applyResult("steam:100") });
    await user.click(await screen.findByRole("button", { name: "Update" }));
    await waitFor(() => expect(callsTo(transport, "scaler.update")).toHaveLength(1));
  });

  it("tells that another tool's install is taken over in the desktop app", async () => {
    await open(makeGame({ id: "steam:100", display_title: "Alpha Quest", status: { kind: "foreign_install", tool: "decky_framegen" } }));
    expect(await screen.findByText(/Installed by Decky Framegen\. Take it over in the desktop app/)).toBeInTheDocument();
  });

  it("disables what cannot change while the game runs, and says why", async () => {
    const running = makoGame({ id: "steam:200", display_title: "Beta Drive", running: true, upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "exact", proxy_dll: "dxgi.dll", legacy_variant: false } });
    Router.MainRunningApp = { appid: 200, display_name: "Beta Drive" };
    const transport = backend([running], {
      "scaler.options": () => defaultOptions().map((option) => (option.id === "fsr4:exact" ? { ...option, current: true } : option)),
    });
    render(<Panel />);
    const select = await screen.findByLabelText("Upscaling method");
    expect(select).toBeDisabled();
    expect(screen.getByText("Upscaling can't be switched while the game is running. Close the game first.")).toBeInTheDocument();
    expect(screen.getByLabelText("Version")).toBeDisabled();
    await waitFor(() => expect(callsTo(transport, "runtime.poll").length).toBeGreaterThan(0));
  });

  it("shows what the running game has loaded", async () => {
    const running = makoGame({ id: "steam:200", display_title: "Beta Drive", running: true });
    Router.MainRunningApp = { appid: 200, display_name: "Beta Drive" };
    backend([running], {
      "runtime.poll": () => ({
        stale: false,
        upscaler: [],
        mako: [
          {
            game: "steam:200",
            pids: [1],
            summary: {
              state: "live",
              phase: "active",
              profile: "test",
              frame_generation: { state: "active", mode: { mode: "fixed", multiplier: 3 }, model: "mako_fg", flow_scale: 0.75, performance_mode: false, ultra_performance: false, gpu_headroom_percent: null },
              scaling: null,
              layers: { vkbasalt: false, zink: false, alsa: false },
              pending: [],
              error: null,
            },
          },
        ],
      }),
    });
    render(<Panel />);
    const status = await screen.findByRole("status", { name: "What the running game has loaded" });
    expect(await within(status).findByText(/MAKO FG ×3/)).toBeInTheDocument();
  });
});

describe("the tabs", () => {
  it("steps through the four pages with L1 and R1 (wrapping around)", () => {
    expect(stepTab("games", 1)).toBe("mako");
    expect(stepTab("settings", 1)).toBe("games");
    expect(stepTab("games", -1)).toBe("settings");
    expect(stepTab("updates", -1)).toBe("mako");
  });

  it("switches pages with the buttons and with the bumpers, and opens on the page it was left on", async () => {
    backend([alpha], {
      "components.status": () => [],
      "components.manifest_status": () => ({ manifest: "remote", generated: "2026-11-28", compat: "remote" }),
      "helixsr.status": () => ({ folder: null }) as never,
      "settings.get": () => ({ language: null, theme: "auto", overlay: true, helixsr_folder: null, fsr4_pack: "auto", accepted_warnings: [], component_roots: [], helixsr_roots: [], first_run_done: true }),
      "app.gpu": () => ({ gpus: [], main: null }),
      "remote_play.status": () => ({ installed: false, managed: false, available: true, running: [], profile_name: null, conflict: false, steam_updated: false, newer_client: false, launcher: null, configuration: null, unsupported: null, recorded: false }),
    });
    const first = render(<Panel />);
    expect(await screen.findByRole("tab", { name: /Games/ })).toHaveAttribute("aria-selected", "true");
    await user.click(screen.getByRole("tab", { name: /Updates/ }));
    expect(await screen.findByRole("button", { name: /Update all/ })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /Updates/ })).toHaveAttribute("aria-selected", "true");

    first.unmount(); // closed
    render(<Panel />); // opened again
    expect(await screen.findByRole("button", { name: /Update all/ })).toBeInTheDocument();

    const tablist = screen.getByRole("tablist").parentElement as HTMLElement;
    await user.type(tablist, "{PageDown}"); // R1
    expect(tabStore.get()).toBe("settings");
    await user.type(tablist, "{PageUp}{PageUp}"); // L1 twice
    expect(tabStore.get()).toBe("mako");
  });

  it("is in Traditional Chinese when Steam is", async () => {
    languagePreferenceStore.set("zh-TW");
    backend([alpha]);
    render(<Panel />);
    expect(await screen.findByRole("tab", { name: /遊戲/ })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /更新/ })).toBeInTheDocument();
    expect(await screen.findByText("選擇遊戲")).toBeInTheDocument();
  });
});
