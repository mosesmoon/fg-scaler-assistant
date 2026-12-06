// The frame generation column: the MAKO switch, the combination warning, the quick settings and the
// states of MAKO that is missing, managed elsewhere or without a configuration.

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { api } from "@fgsa/ui";
import { fsr3Slot, makoSlot, renderPanel, setup, testGame } from "./testing";

const mako = () => screen.findByRole("switch", { name: "Use MAKO in this game" });

describe("the MAKO switch", () => {
  it("turns MAKO on at once, shows its quick settings and turns it off again", async () => {
    const user = userEvent.setup();
    const state = setup();
    renderPanel(state);
    const toggle = await mako();
    expect(toggle).toHaveAttribute("aria-checked", "false");
    expect(screen.getByText("Turn on MAKO to choose a model and multiplier")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "All MAKO settings" })).toHaveAttribute("disabled");

    await user.click(toggle);
    await waitFor(() => expect(state.called("mako.enable")).toHaveLength(1));
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "true"));
    expect(state.onChanged).toHaveBeenCalledTimes(1);
    // The quick settings of the set MAKO uses now appear.
    expect(await screen.findByRole("radio", { name: "MAKO FG" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("radio", { name: "Fixed multiplier" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByText("Editing: Docked (AC)")).toBeInTheDocument();
    expect(screen.getByText("MAKO is using this set now")).toBeInTheDocument();
    expect(screen.queryByTestId("upscale-fg-combo")).toBeNull();

    await user.click(toggle);
    await waitFor(() => expect(state.called("mako.disable")).toHaveLength(1));
    expect(state.called("mako.disable")[0]?.params).toEqual({ id: "steam:700", remove_profile: false });
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "false"));
    expect(state.onChanged).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("radio", { name: "MAKO FG" })).toBeNull();
  });

  it("is operated with the keyboard", async () => {
    const user = userEvent.setup();
    const state = setup();
    renderPanel(state);
    (await mako()).focus();
    await user.keyboard(" ");
    await waitFor(() => expect(state.called("mako.enable")).toHaveLength(1));
  });

  it("shows the combination warning inline when another frame generator is on, and does not block", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: { kind: "anr_fg", proxy_dll: "dxgi.dll" } }));
    renderPanel(state);
    await user.click(await mako());
    const warning = await screen.findByTestId("upscale-fg-combo");
    expect(warning).toHaveTextContent("Two frame generators are on at once. This is allowed");
    expect(warning).not.toHaveAttribute("role", "alertdialog");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(state.fake.stateOf(state.game.id).mako).toBe(true);
    await user.click(await mako());
    await waitFor(() => expect(screen.queryByTestId("upscale-fg-combo")).toBeNull());
  });

  it("shows the notes MAKO gives about the executable and the default profile", async () => {
    const user = userEvent.setup();
    const state = setup();
    state.transport.handlers["mako.enable"] = () => ({
      game: "steam:700",
      profile: "lantern-run",
      profile_created: true,
      processes: ["lantern.exe"],
      executables: ["/g/lantern.exe"],
      warnings: [{ kind: "released_from_default", processes: ["lantern.exe"], default_profile: "mako", profile: "lantern-run" }, { kind: "no_executable" }],
      launch: { target: "steam:700", launch: "steam_launch_options", outcome: "added", route: "live", options: null },
      combo_warning: null,
    });
    renderPanel(state);
    await user.click(await mako());
    const notes = await screen.findByRole("list", { name: "Notes about MAKO for this game" });
    expect(within(notes).getByText("lantern.exe was taken out of the default profile mako.")).toBeInTheDocument();
    expect(within(notes).getByText(/The game's executable was not found/)).toBeInTheDocument();
  });

  it("shows an error with Retry when Steam has to be closed, and tries again", async () => {
    const user = userEvent.setup();
    const state = setup();
    const original = state.transport.handlers["mako.enable"] as NonNullable<(typeof state.transport.handlers)["mako.enable"]>;
    let fail = true;
    state.transport.handlers["mako.enable"] = (params) => {
      if (fail) throw api.makeRpcError("steam_must_close", {});
      return original(params);
    };
    renderPanel(state);
    await user.click(await mako());
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Steam has to be closed first");
    expect(await mako()).toHaveAttribute("aria-checked", "false");
    fail = false;
    await user.click(within(alert).getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(state.fake.stateOf(state.game.id).mako).toBe(true));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("imports a launch option that has no profile, and re-enables a kept profile", async () => {
    const user = userEvent.setup();
    const imported = setup(testGame({ frame_generation: { kind: "wrapper_without_profile" } }));
    const first = renderPanel(imported);
    expect(await screen.findByText("mako-launch added, but there is no profile")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Import settings" }));
    await waitFor(() => expect(imported.called("mako.import")).toHaveLength(1));
    first.unmount();

    const kept = setup(testGame({ frame_generation: { kind: "profile_only", profile: "lantern-run" } }));
    renderPanel(kept);
    expect(await screen.findByText("Only the MAKO profile is kept")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Re-enable" }));
    await waitFor(() => expect(kept.called("mako.enable")).toHaveLength(1));
  });
});

describe("repeated %command%", () => {
  it("warns when the launch options hold %command% twice and fixes them", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ launch_command_repeated: true }));
    renderPanel(state);
    const block = await screen.findByTestId("upscale-command-fix");
    expect(block).toHaveTextContent("more than once");
    await user.click(within(block).getByRole("button", { name: "Fix launch options" }));
    await waitFor(() => expect(state.called("launch.fix_command")).toHaveLength(1));
    expect(state.called("launch.fix_command")[0]?.params).toEqual({ id: state.game.id });
    expect(await screen.findByText("Launch options fixed: they now contain a single %command%")).toBeInTheDocument();
    expect(state.onChanged).toHaveBeenCalledTimes(1);
  });

  it("shows nothing when the options are fine", async () => {
    renderPanel(setup());
    await mako();
    expect(screen.queryByTestId("upscale-command-fix")).toBeNull();
  });
});

describe("the quick settings", () => {
  it("locks the LSFG models with the reason when Lossless Scaling is not found", async () => {
    const state = setup(testGame({ frame_generation: makoSlot }));
    renderPanel(state);
    // The segment's accessible name carries the reason, and the reason is printed under the control.
    const quality = await screen.findByRole("radio", { name: /^LSFG Quality.*LSFG needs Lossless Scaling \(not detected\)/ });
    expect(quality).toHaveAttribute("aria-disabled", "true");
    expect(screen.getByRole("radio", { name: /^LSFG Performance/ })).toHaveAttribute("aria-disabled", "true");
    expect(screen.getAllByText("LSFG needs Lossless Scaling (not detected)").length).toBeGreaterThan(0);
    expect(screen.getByRole("radio", { name: "MAKO FG" })).not.toHaveAttribute("aria-disabled");
  });

  it("writes the model, the mode and the multiplier to the power set MAKO uses now", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ frame_generation: makoSlot }), { lossless: true });
    renderPanel(state);
    await user.click(await screen.findByRole("radio", { name: "LSFG Quality" }));
    await waitFor(() => expect(state.called("mako.apply_settings")).toHaveLength(1));
    expect(state.called("mako.apply_settings")[0]?.params).toEqual({ id: "steam:700", power_set: "docked", values: { fg_model: "lsfg-quality" } });
    await waitFor(() => expect(screen.getByRole("radio", { name: "LSFG Quality" })).toHaveAttribute("aria-checked", "true"));
    expect(screen.getByText("Takes effect the next time the game starts")).toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: "×4" }));
    await waitFor(() => expect(state.called("mako.apply_settings")[1]?.params).toMatchObject({ values: { multiplier: 4 } }));

    await user.click(screen.getByRole("radio", { name: "Adaptive" }));
    await waitFor(() => expect(state.called("mako.apply_settings")[2]?.params).toMatchObject({ values: { adaptive: true } }));
    const slider = await screen.findByRole("slider", { name: "Target FPS" });
    expect(slider).toHaveAttribute("aria-valuetext", "90 FPS");
    expect(screen.getByText("90 FPS · up to ×3")).toBeInTheDocument();
  });

  it("shows the error MAKO gives for a value and puts the control back", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ frame_generation: makoSlot }));
    state.transport.handlers["mako.apply_settings"] = () => {
      throw api.makeRpcError("setting_rejected", { reason: "out of range", field: "multiplier", min: 2, max: 5 });
    };
    renderPanel(state);
    await user.click(await screen.findByRole("radio", { name: "×3" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("MAKO did not accept the value for multiplier (out of range). Nothing was changed.");
    await waitFor(() => expect(screen.getByRole("radio", { name: "×2" })).toHaveAttribute("aria-checked", "true"));
  });

  it("says which set is edited when it is not the one in use", async () => {
    const state = setup(testGame({ frame_generation: makoSlot }));
    const original = state.transport.handlers["mako.settings"] as NonNullable<(typeof state.transport.handlers)["mako.settings"]>;
    state.transport.handlers["mako.settings"] = async (params) => ({ ...(await original(params)), power_set: "base", active_power: "handheld" });
    renderPanel(state);
    expect(await screen.findByText("Editing: Base")).toBeInTheDocument();
    expect(screen.getByText("MAKO is using: Handheld (battery)")).toBeInTheDocument();
  });

  it("switches the card to the MAKO settings tab", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ frame_generation: makoSlot }));
    renderPanel(state);
    await user.click(await screen.findByRole("button", { name: "All MAKO settings" }));
    expect(window.location.hash).toContain("tab=mako");
    expect(window.location.hash).toContain("game=steam%3A700");
    expect(window.location.hash.startsWith("#/games")).toBe(true);
  });
});

describe("MAKO that cannot be used", () => {
  it("says when MAKO Renderer is not installed and points to the components page", async () => {
    const user = userEvent.setup();
    const state = setup(testGame(), { makoInstalled: false });
    renderPanel(state);
    expect(await screen.findByText("MAKO Renderer is not installed yet. Frame generation needs it.")).toBeInTheDocument();
    expect(await mako()).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Open Updates" }));
    expect(window.location.hash).toBe("#/updates");
  });

  it("says when MAKO's configuration is missing, but still lets MAKO be turned off", async () => {
    const user = userEvent.setup();
    const off = setup();
    const original = off.transport.handlers["mako.status"] as NonNullable<(typeof off.transport.handlers)["mako.status"]>;
    off.transport.handlers["mako.status"] = async () => ({ ...(await original({})), config: "missing" });
    const first = renderPanel(off);
    expect(await screen.findByText("MAKO's configuration file was not found, so it cannot be turned on here.")).toBeInTheDocument();
    expect(await mako()).toBeDisabled();
    first.unmount();

    const on = setup(testGame({ frame_generation: makoSlot }));
    const status = on.transport.handlers["mako.status"] as NonNullable<(typeof on.transport.handlers)["mako.status"]>;
    on.transport.handlers["mako.status"] = async () => ({ ...(await status({})), config: "missing" });
    renderPanel(on);
    const toggle = await mako();
    await waitFor(() => expect(screen.getByText(/configuration file was not found/)).toBeInTheDocument());
    expect(toggle).toBeEnabled();
    await user.click(toggle);
    await waitFor(() => expect(on.called("mako.disable")).toHaveLength(1));
  });

  it("explains MAKO that another package or plugin manages", async () => {
    const state = setup();
    const original = state.transport.handlers["mako.status"] as NonNullable<(typeof state.transport.handlers)["mako.status"]>;
    state.transport.handlers["mako.status"] = async () => ({ ...(await original({})), policy: { kind: "managed_by_system_package", version: "5.0.0" } });
    renderPanel(state);
    expect(await screen.findByText("MAKO Renderer comes from a system package. It is used as it is and not changed here.")).toBeInTheDocument();
    expect(await mako()).toBeEnabled();
  });

  it("explains why MAKO cannot be used for a game that is unavailable", async () => {
    const state = setup(testGame({ status: { kind: "unavailable", reason: "library_offline" }, upscaling: fsr3Slot }));
    renderPanel(state);
    expect(await screen.findByText("The game is unavailable")).toBeInTheDocument();
    expect(await mako()).toBeDisabled();
  });
});
