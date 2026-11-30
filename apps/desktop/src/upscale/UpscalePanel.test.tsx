// The upscaling column: the list, the plan bar, the confirmation sequence, applying, failing,
// removing, and the states around them.

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { api } from "@fgsa/ui";
import { deferred } from "../test/helpers";
import { emitEvent, fsr3Slot, makoSlot, renderPanel, setup, testGame } from "./testing";
import { resetShowUnavailable, SHOW_UNAVAILABLE_KEY } from "../tools/useShowUnavailable";

type User = ReturnType<typeof userEvent.setup>;

const planBar = () => screen.findByRole("region", { name: "Planned change" });
const confirmationsOf = (call: { params: unknown } | undefined) => (call?.params as { confirmations: Array<{ kind: string }> }).confirmations.map((c) => c.kind);

async function choose(user: User, name: string | RegExp) {
  await user.click(await screen.findByRole("radio", { name }));
}

/** Opens the FSR 4.1 group and picks one of its variants, then waits for the plan. */
async function chooseFsr4(user: User, variant: string) {
  await choose(user, /^FSR 4\.1 \(via OptiScaler\)/);
  await choose(user, variant);
  return planBar();
}

describe("the list of upscalers", () => {
  it("lists the choices in the design's order with exactly one recommended mark", async () => {
    const user = userEvent.setup();
    const state = setup();
    renderPanel(state);
    await screen.findByRole("radio", { name: /^None/ });
    const names = screen.getAllByRole("radio").map((radio) => radio.textContent);
    expect(names[0]).toMatch(/^None/);
    expect(names.some((name) => /^FSR 3/.test(name ?? ""))).toBe(true);
    expect(names.some((name) => /^HelixSR/.test(name ?? ""))).toBe(true);
    expect(names.some((name) => /^OptiScaler \+ HelixSR/.test(name ?? ""))).toBe(true);
    expect(names.some((name) => /^ANR FG/.test(name ?? ""))).toBe(true);
    // The recommended mark sits on the group while its variants are hidden, and on the variant once open.
    expect(screen.getAllByText("Recommended")).toHaveLength(1);
    await choose(user, /^FSR 4\.1 \(via OptiScaler\)/);
    expect(screen.getAllByText("Recommended")).toHaveLength(1);
    expect(within(screen.getByRole("radio", { name: "Exact" }).closest("[data-option]") as HTMLElement).getByText("Recommended")).toBeInTheDocument();
  });

  it("marks the one in use, experimental and single-player-only choices, and the unverified ones", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: fsr3Slot }));
    renderPanel(state);
    const fsr3 = (await screen.findByRole("radio", { name: /^FSR 3/ })).closest("[data-option]") as HTMLElement;
    expect(within(fsr3).getByText("In use")).toBeInTheDocument();
    const anr = screen.getByRole("radio", { name: /^ANR FG/ }).closest("[data-option]") as HTMLElement;
    expect(within(anr).getByText("Experimental")).toBeInTheDocument();
    expect(within(anr).getByText("Unverified")).toBeInTheDocument();
    await choose(user, /^FSR 4\.1 \(via OptiScaler\)/);
    const liteLossy = screen.getByRole("radio", { name: "Lite Lossy" }).closest("[data-option]") as HTMLElement;
    expect(within(liteLossy).getByText("Single-player only")).toBeInTheDocument();
    expect(within(liteLossy).getByText("Needs a 9 MB download")).toBeInTheDocument();
  });

  it("hides the options this PC cannot use when the setting says so, says how many, and shows them on request", async () => {
    const user = userEvent.setup();
    window.localStorage.setItem(SHOW_UNAVAILABLE_KEY, "false");
    resetShowUnavailable();
    try {
      const state = setup();
      renderPanel(state);
      const line = await screen.findByTestId("upscale-hidden");
      expect(line).toHaveTextContent(/options this PC cannot use are hidden/);
      expect(screen.queryByRole("radio", { name: "HelixSR" })).toBeNull();
      await choose(user, /^FSR 4\.1 \(via OptiScaler\)/);
      expect(screen.queryByRole("radio", { name: "AMD native FSR 4.1" })).toBeNull();
      await user.click(within(screen.getByTestId("upscale-hidden")).getByRole("button", { name: "Show them" }));
      expect(await screen.findByRole("radio", { name: "AMD native FSR 4.1" })).toHaveAttribute("aria-disabled", "true");
      expect(screen.queryByTestId("upscale-hidden")).toBeNull();
    } finally {
      window.localStorage.clear();
      resetShowUnavailable();
    }
  });

  it("keeps an unavailable option visible and focusable with its reason, but cannot select it", async () => {
    const user = userEvent.setup();
    const state = setup();
    renderPanel(state);
    await choose(user, /^FSR 4\.1 \(via OptiScaler\)/);
    const native = screen.getByRole("radio", { name: "AMD native FSR 4.1" });
    expect(native).toHaveAttribute("aria-disabled", "true");
    expect(native).toHaveAccessibleDescription(/Radeon RX 9000/);
    expect(screen.getAllByText(/Only for Radeon RX 9000/).length).toBeGreaterThan(0);
    native.focus();
    expect(native).toHaveFocus();
    await user.click(native);
    await user.keyboard(" ");
    expect(state.called("scaler.plan").filter((call) => (call.params as { backend: string }).backend === "fsr4:native")).toHaveLength(0);
    // The selection did not move to it.
    expect(native).toHaveAttribute("aria-checked", "false");
    // HelixSR is not built: its reason has a way out to the components page.
    expect(screen.getByRole("radio", { name: "HelixSR" })).toHaveAttribute("aria-disabled", "true");
    await user.click(screen.getAllByRole("button", { name: "Go to Updates to build" })[0] as HTMLElement);
    expect(window.location.hash).toBe("#/updates");
  });

  it("translates the typed reason of every kind of block", async () => {
    const state = setup(testGame({ api: "vulkan" }));
    renderPanel(state);
    await screen.findByRole("radio", { name: /^None/ });
    // A Vulkan game cannot use OptiScaler: the reason names both APIs.
    expect(screen.getAllByText("Needs Direct3D 12 / Direct3D 11 (this game uses Vulkan)").length).toBeGreaterThan(0);
  });
});

describe("plan, confirm and apply", () => {
  it("shows the plan bar first, then asks the confirmations in order and applies", async () => {
    const user = userEvent.setup();
    const state = setup();
    renderPanel(state);
    const bar = await chooseFsr4(user, "Lite Lossy");
    // Selecting changes nothing yet.
    expect(state.called("scaler.apply")).toHaveLength(0);
    expect(within(bar).getByText(/Download 2 files \(33 MB\)/)).toBeInTheDocument();
    expect(within(bar).getByText(/Place FSR 4\.1 Lite Lossy in the game folder/)).toBeInTheDocument();
    expect(within(bar).getByText(/OptiScaler's file name is winmm\.dll \(the default name\)/)).toBeInTheDocument();
    expect(within(bar).getByText(/Add winmm to the launch options/)).toBeInTheDocument();

    await user.click(within(bar).getByRole("button", { name: "Install FSR 4.1 Lite Lossy" }));
    // 1. download consent
    const download = await screen.findByRole("dialog", { name: "Need to download 2 files" });
    expect(within(download).getByText("33 MB")).toBeInTheDocument();
    await user.click(within(download).getByRole("button", { name: "Download and continue" }));
    // 2. the one-time Lossy warning, with the upstream text's place
    const lossy = await screen.findByRole("dialog", { name: "Before you use FSR 4.1 Lite Lossy" });
    // Nothing is downloaded yet, so the upstream notes cannot be named: the summary says where they come from.
    expect(within(lossy).getByText(/come with the download/)).toBeInTheDocument();
    await user.click(within(lossy).getByRole("button", { name: "I understand, continue" }));

    expect(await screen.findByTestId("upscale-done")).toHaveTextContent("FSR 4.1 Lite Lossy is in this game now.");
    const calls = state.called("scaler.apply");
    expect(calls).toHaveLength(3);
    expect(confirmationsOf(calls[0])).toEqual([]);
    expect(confirmationsOf(calls[1])).toEqual(["download"]);
    expect(confirmationsOf(calls[2])).toEqual(["download", "one_time_warning"]);
    expect(state.fake.stateOf(state.game.id).backend).toBe("fsr4:lite_lossy");
    expect(state.onChanged).toHaveBeenCalledTimes(1);
    // The list and the status of the install are fetched again.
    expect(await screen.findByText("In this game now")).toBeInTheDocument();
    await waitFor(() => expect(within(screen.getByRole("radio", { name: "Lite Lossy" }).closest("[data-option]") as HTMLElement).getByText("In use")).toBeInTheDocument());
    expect(screen.queryByRole("region", { name: "Planned change" })).toBeNull();
  });

  it("names the upstream WARNING.txt of a Lossy build once its files are downloaded, and offers Exact instead", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "exact", proxy_dll: "winmm.dll", legacy_variant: false } }));
    renderPanel(state);
    const bar = await chooseFsr4(user, "Lossy");
    await user.click(within(bar).getByRole("button", { name: "Switch to FSR 4.1 Lossy" }));
    const dialog = await screen.findByRole("dialog", { name: "Before you use FSR 4.1 Lossy" });
    // the upstream text itself, scrollable, with the file it came from as secondary information
    const text = await within(dialog).findByRole("region", { name: "WARNING.txt, as its author wrote it" });
    expect(text).toHaveTextContent("LOSSY BUILD - READ ME FIRST");
    expect(text).toHaveAttribute("tabindex", "0");
    expect(within(dialog).getByText(/From .*fsr4-rx7000\/WARNING\.txt/)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Show file" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Use Exact instead" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    // Exact is what is in the game, so choosing it leaves nothing to change and nothing was applied.
    expect(await screen.findByRole("radio", { name: "Exact" })).toHaveAttribute("aria-checked", "true");
    expect(screen.queryByRole("region", { name: "Planned change" })).toBeNull();
    expect(state.fake.stateOf(state.game.id).backend).toBe("fsr4:exact");
    expect(state.onChanged).not.toHaveBeenCalled();
  });

  it("shows progress in the plan bar while a change runs", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: fsr3Slot, issues: ["files_replaced"] }));
    const gate = deferred();
    state.transport.handlers["scaler.repair"] = async (params) => {
      state.transport.emit({ type: "progress", task_id: params.task_id, stage: "download", done: 4_500_000, total: 9_000_000, text_key: "progress.download", item: "fsr4-rx7000" });
      await gate.promise;
      return (state.fake.support["scaler.repair"] as NonNullable<(typeof state.fake.support)["scaler.repair"]>)(params);
    };
    renderPanel(state);
    await user.click(await screen.findByRole("button", { name: "Repair" }));
    const bar = await screen.findByRole("region", { name: "Planned change" });
    await waitFor(() => expect(within(bar).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "50"));
    expect(within(bar).getAllByText("Downloading FSR 4.1 DLL (RX 7000)…").length).toBeGreaterThan(0);
    expect(within(bar).queryByRole("button")).toBeNull();
    gate.resolve();
    expect(await screen.findByTestId("upscale-done")).toHaveTextContent("FSR 3 was repaired.");
  });

  it.each([
    ["download", 1, "Need to download 2 files"],
    ["Lossy warning", 2, "Before you use FSR 4.1 Lite Lossy"],
  ])("declining at the %s question changes nothing", async (_name, asked, title) => {
    const user = userEvent.setup();
    const state = setup();
    renderPanel(state);
    const bar = await chooseFsr4(user, "Lite Lossy");
    await user.click(within(bar).getByRole("button", { name: "Install FSR 4.1 Lite Lossy" }));
    if (asked === 2) {
      await user.click(within(await screen.findByRole("dialog", { name: "Need to download 2 files" })).getByRole("button", { name: "Download and continue" }));
    }
    const dialog = await screen.findByRole("dialog", { name: title });
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(state.called("scaler.apply")).toHaveLength(asked);
    expect(state.fake.stateOf(state.game.id).backend).toBeNull();
    expect(state.onChanged).not.toHaveBeenCalled();
    // The choice stays selected: the plan bar is still there, with no error.
    expect(await planBar()).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("asks about anti-cheat in red, and Escape declines it", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ anti_cheat: ["easy_anti_cheat", "battl_eye"] }));
    renderPanel(state);
    expect(await screen.findByTestId("upscale-anticheat")).toHaveTextContent("This game uses anti-cheat (Easy Anti-Cheat, BattlEye).");
    await choose(user, /^FSR 3/);
    await user.click(await screen.findByRole("button", { name: "Install FSR 3" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Need to download 1 file" })).getByRole("button", { name: "Download and continue" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Lantern Run uses anti-cheat (Easy Anti-Cheat, BattlEye)" });
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    expect(within(dialog).getByRole("button", { name: "I understand the risk, install anyway" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(state.fake.stateOf(state.game.id).backend).toBeNull();
    expect(state.onChanged).not.toHaveBeenCalled();
  });

  it("asks about an experimental backend and installs it once accepted", async () => {
    const user = userEvent.setup();
    const state = setup();
    renderPanel(state);
    await choose(user, /^ANR FG/);
    await user.click(await screen.findByRole("button", { name: "Install ANR FG" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Need to download 1 file" })).getByRole("button", { name: "Download and continue" }));
    const experimental = await screen.findByRole("dialog", { name: "ANR FG is experimental" });
    await user.click(within(experimental).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(state.fake.stateOf(state.game.id).backend).toBeNull();
    // Nothing was downloaded, so the sequence starts again from the download question.
    await user.click(await screen.findByRole("button", { name: "Install ANR FG" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Need to download 1 file" })).getByRole("button", { name: "Download and continue" }));
    await user.click(within(await screen.findByRole("dialog", { name: "ANR FG is experimental" })).getByRole("button", { name: "I understand, install ANR FG" }));
    expect(await screen.findByTestId("upscale-done")).toBeInTheDocument();
    expect(state.fake.stateOf(state.game.id).backend).toBe("anr_fg");
  });

  it("works with the keyboard alone: arrow keys choose, Enter confirms, Escape declines", async () => {
    const user = userEvent.setup();
    const state = setup();
    renderPanel(state);
    const none = await screen.findByRole("radio", { name: /^None/ });
    none.focus();
    await user.keyboard("{ArrowDown}");
    // The group's best variant (the recommended one) is selected and its plan appears.
    expect(await screen.findByRole("button", { name: "Install FSR 4.1 Exact" })).toBeInTheDocument();
    (screen.getByRole("button", { name: "Install FSR 4.1 Exact" })).focus();
    await user.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog", { name: "Need to download 2 files" });
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(state.fake.stateOf(state.game.id).backend).toBeNull();
  });

  it("cancel puts the list back to what is in the game", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: fsr3Slot }));
    renderPanel(state);
    const bar = await chooseFsr4(user, "Exact");
    expect(within(bar).getByText(/Remove FSR 3 and put the game's original files back/)).toBeInTheDocument();
    await user.click(within(bar).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("region", { name: "Planned change" })).toBeNull();
    expect(screen.getByRole("radio", { name: /^FSR 3/ })).toHaveAttribute("aria-checked", "true");
    expect(state.called("scaler.apply")).toHaveLength(0);
  });
});

describe("Steam and the launchers", () => {
  const shortcut = () => testGame({ badges: [{ kind: "shortcut", source: "steam:700", write_target: true, flatpak: false }] });

  it("offers to close Steam and applies once it is allowed", async () => {
    const user = userEvent.setup();
    const state = setup(shortcut());
    renderPanel(state);
    await choose(user, /^FSR 3/);
    const bar = await planBar();
    expect(within(bar).getByText(/Steam is closed for a moment/)).toBeInTheDocument();
    await user.click(within(bar).getByRole("button", { name: "Install FSR 3" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Need to download 1 file" })).getByRole("button", { name: "Download and continue" }));
    const dialog = await screen.findByRole("dialog", { name: "Steam has to close to apply this" });
    // The launch changes are listed in the dialog.
    expect(within(dialog).getByText("Add winmm to the launch options (WINEDLLOVERRIDES).")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Close Steam and apply" })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: "Close Steam and apply" }));
    expect(await screen.findByTestId("upscale-done")).toHaveTextContent("Steam was closed for this change and started again.");
    expect(confirmationsOf(state.called("scaler.apply").at(-1))).toEqual(["download", "close_steam"]);
  });

  it("waits for the user to close Steam themselves and then goes on", async () => {
    const user = userEvent.setup();
    const state = setup(shortcut());
    let running = true;
    let checks = 0;
    state.transport.handlers["launch.launchers"] = () => {
      checks += 1;
      if (checks >= 3) running = false;
      return [{ launcher: "steam", found: true, flatpak: false, running, write_mode: "must_close", games: 1 }];
    };
    renderPanel(state);
    await choose(user, /^FSR 3/);
    await user.click(await screen.findByRole("button", { name: "Install FSR 3" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Need to download 1 file" })).getByRole("button", { name: "Download and continue" }));
    const dialog = await screen.findByRole("dialog", { name: "Steam has to close to apply this" });
    await user.click(within(dialog).getByRole("button", { name: "Close Steam myself" }));
    expect(await screen.findByText("Waiting for Steam to close…")).toBeInTheDocument();
    expect(await screen.findByTestId("upscale-done", undefined, { timeout: 5000 })).toBeInTheDocument();
    expect(state.fake.stateOf(state.game.id).backend).toBe("fsr3");
  });

  it("closes Steam through the shared flow after a steam_must_close error and tries again with the answers given", async () => {
    const user = userEvent.setup();
    const state = setup();
    let steamClosed = false;
    const original = state.transport.handlers["scaler.apply"] as NonNullable<(typeof state.transport.handlers)["scaler.apply"]>;
    state.transport.handlers["scaler.apply"] = (params) => {
      const downloaded = params.confirmations.some((c) => c.kind === "download");
      if (downloaded && !steamClosed) throw api.makeRpcError("steam_must_close", { can_close: true });
      return original(params);
    };
    state.transport.handlers["steam.shutdown"] = () => {
      steamClosed = true;
      return true;
    };
    state.transport.handlers["steam.start"] = () => null;
    renderPanel(state);
    await choose(user, /^FSR 3/);
    await user.click(await screen.findByRole("button", { name: "Install FSR 3" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Need to download 1 file" })).getByRole("button", { name: "Download and continue" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Steam has to close to apply this" })).getByRole("button", { name: "Close Steam and apply" }));
    expect(await screen.findByTestId("upscale-done")).toBeInTheDocument();
    // the download was not asked again, and Steam is started again afterwards
    expect(confirmationsOf(state.called("scaler.apply").at(-1))).toContain("download");
    expect(state.called("steam.start").length).toBe(1);
  });

  it("waits for Heroic to be closed by the user and continues by itself", async () => {
    const user = userEvent.setup();
    const state = setup();
    let heroicRunning = true;
    const original = state.transport.handlers["scaler.apply"] as NonNullable<(typeof state.transport.handlers)["scaler.apply"]>;
    state.transport.handlers["scaler.apply"] = (params) => {
      if (params.confirmations.some((c) => c.kind === "download") && heroicRunning) {
        throw api.makeRpcError("needs_confirmation", { next: { kind: "close_launcher", launcher: "heroic" } });
      }
      return original(params);
    };
    state.transport.handlers["launch.launchers"] = () => [{ launcher: "heroic", found: true, flatpak: false, running: heroicRunning, write_mode: "must_close", games: 1 }];
    renderPanel(state);
    await choose(user, /^FSR 3/);
    await user.click(await screen.findByRole("button", { name: "Install FSR 3" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Need to download 1 file" })).getByRole("button", { name: "Download and continue" }));
    const dialog = await screen.findByRole("dialog", { name: "Please close Heroic first" });
    expect(within(dialog).getByText("This continues automatically once it is closed.")).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: /Close Heroic/ })).toBeNull();
    heroicRunning = false;
    expect(await screen.findByTestId("upscale-done", undefined, { timeout: 5000 })).toBeInTheDocument();
  });
});

describe("failures", () => {
  it("shows the failure in the plan bar with View log and Retry", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: fsr3Slot }));
    const original = state.transport.handlers["scaler.apply"] as NonNullable<(typeof state.transport.handlers)["scaler.apply"]>;
    let fail = true;
    state.transport.handlers["scaler.apply"] = (params) => {
      if (!fail || params.confirmations.length === 0) return original(params);
      throw api.makeRpcError("rolled_back", { cause: api.makeRpcError("engine_failed", { engine: "scaler", code: "io", paths: [] }), restored: true });
    };
    renderPanel(state);
    const bar = await chooseFsr4(user, "Exact");
    await user.click(within(bar).getByRole("button", { name: "Switch to FSR 4.1 Exact" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Download and continue" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Could not apply the change");
    expect(alert).toHaveTextContent("The change failed and was undone. The game is as it was. The install failed (io).");
    expect(state.onChanged).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "View log" }));
    expect(window.location.hash).toContain("tab=logs");
    expect(window.location.hash).toContain("game=steam%3A700");

    fail = false;
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Need to download 1 file" })).getByRole("button", { name: "Download and continue" }));
    expect(await screen.findByTestId("upscale-done")).toBeInTheDocument();
    expect(state.fake.stateOf(state.game.id).backend).toBe("fsr4:exact");
  });

  it("explains a game_running answer in the plan bar", async () => {
    const user = userEvent.setup();
    const state = setup();
    state.transport.handlers["scaler.apply"] = () => {
      throw api.makeRpcError("game_running", { game: "steam:700" });
    };
    renderPanel(state);
    await choose(user, /^FSR 3/);
    await user.click(await screen.findByRole("button", { name: "Install FSR 3" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The game is running. Close it first.");
  });

  it("shows why a plan cannot be made", async () => {
    const user = userEvent.setup();
    const state = setup();
    state.transport.handlers["scaler.plan"] = () => {
      throw api.makeRpcError("unavailable", { reason: { kind: "no_executable" } });
    };
    renderPanel(state);
    await choose(user, /^FSR 3/);
    expect(await screen.findByRole("alert")).toHaveTextContent("This choice is not available: The game's executable was not found");
  });
});

describe("removing", () => {
  it("asks first, passes the settings choice, and puts the original back", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: fsr3Slot }));
    renderPanel(state);
    await choose(user, /^None/);
    const bar = await planBar();
    expect(within(bar).getByText(/Remove FSR 3: the files it replaced are put back/)).toBeInTheDocument();
    await user.click(within(bar).getByRole("button", { name: "Remove" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Remove from Lantern Run" });
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    // Declining removes nothing.
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(state.called("scaler.uninstall")).toHaveLength(0);

    await user.click(within(await planBar()).getByRole("button", { name: "Remove" }));
    const again = await screen.findByRole("alertdialog", { name: "Remove from Lantern Run" });
    await user.click(within(again).getByRole("checkbox", { name: /Also remove the settings files/ }));
    await user.click(within(again).getByRole("button", { name: "Remove" }));
    expect(await screen.findByTestId("upscale-done")).toHaveTextContent("FSR 3 was removed and the original files are back.");
    expect(state.called("scaler.uninstall")[0]?.params).toMatchObject({ id: "steam:700", remove_settings: true });
    expect(state.fake.stateOf(state.game.id).backend).toBeNull();
    expect(state.onChanged).toHaveBeenCalledTimes(1);
  });
});

describe("what is installed", () => {
  it("shows version, proxy DLL, update and issues, and runs Update and Repair", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: fsr3Slot, issues: ["files_replaced"], status: { kind: "update_available", reason: "newer_component" } }));
    renderPanel(state);
    const section = await screen.findByRole("region", { name: "In this game now" });
    expect(within(section).getByText("optiscaler-0.9.4")).toBeInTheDocument();
    expect(within(section).getByText("winmm.dll")).toBeInTheDocument();
    expect(within(section).getByText("An update is available: optiscaler-0.9.3 → optiscaler-0.9.4")).toBeInTheDocument();
    expect(within(section).getByText("A game update put the game's own files back")).toBeInTheDocument();

    await user.click(within(section).getByRole("button", { name: "Repair" }));
    await waitFor(() => expect(state.called("scaler.repair")).toHaveLength(1));
    expect(await screen.findByTestId("upscale-done")).toHaveTextContent("FSR 3 was repaired.");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Repair" })).toBeNull());

    await user.click(await screen.findByRole("button", { name: "Update" }));
    await waitFor(() => expect(state.called("scaler.update")).toHaveLength(1));
    expect(state.onChanged).toHaveBeenCalledTimes(2);
  });

  it("lets the user pick HelixSR Scaler's upscaler, with the reasons of the ones that cannot be", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: { kind: "helix_sr", install: "scaler" } }), { helixBuilt: false });
    renderPanel(state);
    const picker = await screen.findByRole("button", { name: /HelixSR Scaler upscaler: HLX DLSS · Preset E/ });
    await user.click(picker);
    expect(screen.getByRole("option", { name: /HLX DLSS · Preset K/ })).toHaveAttribute("aria-disabled", "true");
    expect(screen.getAllByText("Preset K has not been built yet. Build it from Updates.").length).toBeGreaterThan(0);
    await user.click(screen.getByRole("option", { name: /HLX FSR 4 · Lite/ }));
    await waitFor(() => expect(state.called("scaler.hx_set_upscaler")[0]?.params).toEqual({ id: "steam:700", value: "fsr4" }));
    await screen.findByRole("button", { name: /HelixSR Scaler upscaler: HLX FSR 4 · Lite/ });
  });

  it("sets ANR FG's model size", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: { kind: "anr_fg", proxy_dll: "dxgi.dll" } }));
    renderPanel(state);
    await user.click(await screen.findByRole("radio", { name: "Small" }));
    await waitFor(() => expect(state.called("scaler.set_anr_model_size")[0]?.params).toEqual({ id: "steam:700", size: "small" }));
    await waitFor(() => expect(screen.getByRole("radio", { name: "Small" })).toHaveAttribute("aria-checked", "true"));
  });
});

describe("while the game runs", () => {
  it("disables the list and the actions with the reason, and still shows what is loaded", async () => {
    const state = setup(testGame({ running: true, upscaling: fsr3Slot, issues: ["files_replaced"], frame_generation: makoSlot }));
    renderPanel(state);
    expect(await screen.findByTestId("upscale-running")).toHaveTextContent("Upscaling can't be switched while the game is running. Close the game first.");
    for (const radio of await screen.findAllByRole("radio", { name: /^(None|FSR 3|HelixSR)/ })) {
      expect(radio.closest("[role=radiogroup]")).toHaveAttribute("aria-disabled", "true");
    }
    const repair = await screen.findByRole("button", { name: "Repair" });
    expect(repair).toHaveAttribute("aria-disabled", "true");
    expect(repair).toHaveAccessibleDescription("Can't switch while the game is running. Close the game first.");
    // Frame generation can still be changed.
    expect(await screen.findByRole("switch", { name: "Use MAKO in this game" })).toBeEnabled();
  });

  it("shows the live status: what is loaded, the in-game hint and the wave-size note", async () => {
    const state = setup(testGame({ upscaling: fsr3Slot }));
    renderPanel(state);
    await screen.findByRole("radio", { name: /^None/ });
    emitEvent(state, {
      type: "runtime",
      mako: [],
      upscaler: [
        {
          game: "steam:700",
          backend: "fsr3",
          status: {
            headline: { kind: "not_loaded_yet", upscaler: { kind: "fsr", choice: "Fsr3" }, select: "dlss_fsr_or_xess" },
            tone: "info",
            lines: [
              { kind: { kind: "opti_scaler", name: "winmm.dll" }, active: true },
              { kind: { kind: "wave_size", lanes: 32 }, active: false },
            ],
            notes: [{ kind: "issue", issue: "files_replaced" }],
            pids: [4242],
          },
        },
      ],
    });
    const live = await screen.findByTestId("upscale-live");
    expect(within(live).getByText(/FSR 3 is installed but not loaded yet/)).toBeInTheDocument();
    expect(within(live).getByText(/In the game, select DLSS, FSR or XeSS as the upscaler\./)).toBeInTheDocument();
    expect(within(live).getByText(/OptiScaler loaded \(winmm\.dll\)/)).toBeInTheDocument();
    expect(within(live).getByText("The graphics card runs this game with a wave size of 32.")).toBeInTheDocument();
    expect(within(live).getByText("A game update put the game's own files back")).toBeInTheDocument();
    // A game that runs only because the runtime event says so is locked too.
    expect(screen.getByTestId("upscale-running")).toBeInTheDocument();
  });
});

describe("loading, empty and error states", () => {
  it("shows loading, then the list", async () => {
    const state = setup();
    const gate = deferred<api.ResultOf<"scaler.options">>();
    const original = state.transport.handlers["scaler.options"] as NonNullable<(typeof state.transport.handlers)["scaler.options"]>;
    state.transport.handlers["scaler.options"] = async (params) => {
      await gate.promise;
      return original(params);
    };
    renderPanel(state);
    expect(await screen.findByText("Loading")).toBeInTheDocument();
    gate.resolve([]);
    expect(await screen.findByRole("radio", { name: /^None/ })).toBeInTheDocument();
  });

  it("shows an empty state when there is nothing to choose", async () => {
    const state = setup();
    state.transport.handlers["scaler.options"] = () => [];
    renderPanel(state);
    expect(await screen.findByText("No upscaling choices are available for this game.")).toBeInTheDocument();
  });

  it("shows an error with Retry when the choices cannot be read", async () => {
    const user = userEvent.setup();
    const state = setup();
    const original = state.transport.handlers["scaler.options"] as NonNullable<(typeof state.transport.handlers)["scaler.options"]>;
    let fail = true;
    state.transport.handlers["scaler.options"] = (params) => {
      if (fail) throw api.makeRpcError("state_error", {});
      return original(params);
    };
    renderPanel(state);
    expect(await screen.findByText("The saved state could not be read or written.")).toBeInTheDocument();
    fail = false;
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("radio", { name: /^None/ })).toBeInTheDocument();
  });
});

describe("anti-cheat and other tools", () => {
  it("says when another tool installed something", async () => {
    const state = setup(testGame({ upscaling: { kind: "foreign", tool: "decky_framegen", install: "opti_scaler" } as api.GameDto["upscaling"] }));
    renderPanel(state);
    expect(await screen.findByText("Installed by Decky Framegen")).toBeInTheDocument();
  });
});
