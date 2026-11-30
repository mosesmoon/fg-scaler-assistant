// HelixSR's frame generation (3.4 "custom" and 2.0): the switch, the warning beside MAKO, the
// settings with the backend's range errors on their fields, the unverified labels and the blocks.

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { api } from "@fgsa/ui";
import { makoSlot, renderPanel, setup, testGame } from "./testing";

const helixGame = (overrides: Partial<api.GameDto> = {}) => testGame({ upscaling: { kind: "helix_sr", install: "scaler" }, ...overrides });
const block = () => screen.findByTestId("upscale-hxfg");

describe("HelixSR frame generation", () => {
  it("is marked unverified, lists the known issues and has the switch", async () => {
    const state = setup(helixGame(), { helixBuilt: true });
    renderPanel(state);
    const section = await block();
    expect(within(section).getByRole("heading", { name: /HelixSR frame generation/ })).toHaveTextContent("Unverified");
    expect(within(section).getByText(/never been run by us/)).toBeInTheDocument();
    expect(within(section).getByRole("switch", { name: "Use HelixSR frame generation" })).toHaveAttribute("aria-checked", "false");
    const issues = within(section).getByRole("list", { name: "Known issues of this HelixSR version" });
    expect(within(issues).getAllByRole("listitem")).toHaveLength(6);
    expect(within(issues).getByText("With Preset K, the Steam overlay can make the game freeze.")).toBeInTheDocument();
  });

  it("labels each setting that is not verified, and only those", async () => {
    const state = setup(helixGame(), { helixBuilt: true });
    renderPanel(state);
    const section = await block();
    const field = (name: string) => within(section).getByText(name).closest("[data-field]") as HTMLElement;
    expect(within(field("Multiplier")).getByText("Unverified")).toBeInTheDocument();
    expect(within(field("Most generated frames")).getByText("Unverified")).toBeInTheDocument();
    expect(within(field("Dynamic multiplier")).getByText("Unverified")).toBeInTheDocument();
    expect(within(field("Scene change detection")).queryByText("Unverified")).toBeNull();
    expect(within(field("Latency pacing")).queryByText("Unverified")).toBeNull();
    // The 3.4.1 install reads this one too, and it is not verified.
    expect(within(field("Pause in the menu")).getByText("Unverified")).toBeInTheDocument();
  });

  it("switches on and shows the two-frame-generators warning inline when MAKO is on too", async () => {
    const user = userEvent.setup();
    const state = setup(helixGame({ frame_generation: makoSlot }), { helixBuilt: true });
    renderPanel(state);
    const section = await block();
    await user.click(within(section).getByRole("switch", { name: "Use HelixSR frame generation" }));
    await waitFor(() => expect(state.called("scaler.hx_set_frame_generation")[0]?.params).toEqual({ id: "steam:700", on: true }));
    const warning = await screen.findByTestId("upscale-hxfg-combo");
    expect(warning).toHaveTextContent("Two frame generators are on at once. This is allowed");
    expect(screen.queryByRole("dialog")).toBeNull();
    // It was allowed: the switch is on and the games page is told.
    expect(within(section).getByRole("switch", { name: "Use HelixSR frame generation" })).toHaveAttribute("aria-checked", "true");
    expect(state.onChanged).toHaveBeenCalled();
    // MAKO's column carries the same warning, because both generate frames.
    expect(await screen.findByTestId("upscale-fg-combo")).toBeInTheDocument();
  });

  it("does not warn when MAKO is off", async () => {
    const user = userEvent.setup();
    const state = setup(helixGame(), { helixBuilt: true });
    renderPanel(state);
    const section = await block();
    await user.click(within(section).getByRole("switch", { name: "Use HelixSR frame generation" }));
    await waitFor(() => expect(within(section).getByRole("switch", { name: "Use HelixSR frame generation" })).toHaveAttribute("aria-checked", "true"));
    expect(screen.queryByTestId("upscale-hxfg-combo")).toBeNull();
  });

  it("writes the settings together once they are applied, and Discard puts them back", async () => {
    const user = userEvent.setup();
    const state = setup(helixGame(), { helixBuilt: true });
    renderPanel(state);
    const section = await block();
    expect(within(section).queryByRole("button", { name: "Apply" })).toBeNull();

    await user.click(within(section).getByRole("button", { name: /Multiplier: Automatic/ }));
    await user.click(screen.getByRole("option", { name: "×4" }));
    await user.click(within(section).getByRole("switch", { name: "Dynamic multiplier" }));
    const fps = await within(section).findByRole("spinbutton", { name: "Target FPS" }).catch(() => null);
    expect(fps).toBeNull();
    // Dynamic mode: the target FPS follows the display unless a number is chosen.
    await user.click(within(section).getByRole("switch", { name: "Automatic (display refresh rate)" }));
    const target = await within(section).findByRole("spinbutton", { name: "Target FPS" });
    await user.clear(target);
    await user.type(target, "75");
    await user.click(within(section).getByRole("switch", { name: "Pause in the menu" }));

    await user.click(within(section).getByRole("button", { name: "Discard" }));
    expect(within(section).getByRole("button", { name: /Multiplier: Automatic/ })).toBeInTheDocument();
    expect(within(section).getByRole("switch", { name: "Dynamic multiplier" })).toHaveAttribute("aria-checked", "false");
    expect(state.called("scaler.hx_set_frame_generation_config")).toHaveLength(0);

    await user.click(within(section).getByRole("button", { name: /Multiplier: Automatic/ }));
    await user.click(screen.getByRole("option", { name: "×4" }));
    await user.click(within(section).getByRole("switch", { name: "Pause in the menu" }));
    await user.click(within(section).getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(state.called("scaler.hx_set_frame_generation_config")).toHaveLength(1));
    expect(state.called("scaler.hx_set_frame_generation_config")[0]?.params).toEqual({
      id: "steam:700",
      config: { multiplier: 4, dynamic: false, target_fps: null, max_generated_frames: 5, scene_change: true, latency_pacing: true, pause_in_menu: true },
    });
    await waitFor(() => expect(within(section).queryByRole("button", { name: "Apply" })).toBeNull());
    expect(within(section).getByRole("button", { name: /Multiplier: ×4/ })).toBeInTheDocument();
  });

  it("shows the backend's range error on the field it belongs to and keeps the value", async () => {
    const user = userEvent.setup();
    const state = setup(helixGame(), { helixBuilt: true });
    renderPanel(state);
    const section = await block();
    const frames = within(section).getByRole("spinbutton", { name: "Most generated frames" });
    await user.clear(frames);
    await user.type(frames, "9");
    await user.click(within(section).getByRole("button", { name: "Apply" }));
    const row = frames.closest("[data-field]") as HTMLElement;
    expect(await within(row).findByRole("alert")).toHaveTextContent("9 generated frames is not allowed. Use 1 to 5.");
    // Other fields have no error, the draft is kept and nothing was written.
    expect(within(section).getAllByRole("alert")).toHaveLength(1);
    expect(frames).toHaveValue(9);
    expect(state.fake.stateOf(state.game.id).fgConfig.max_generated_frames).toBe(5);
  });

  it("shows the error on the target FPS field too", async () => {
    const user = userEvent.setup();
    const state = setup(helixGame(), { helixBuilt: true });
    renderPanel(state);
    const section = await block();
    await user.click(within(section).getByRole("switch", { name: "Dynamic multiplier" }));
    await user.click(within(section).getByRole("switch", { name: "Automatic (display refresh rate)" }));
    const target = await within(section).findByRole("spinbutton", { name: "Target FPS" });
    await user.clear(target);
    await user.type(target, "900");
    await user.click(within(section).getByRole("button", { name: "Apply" }));
    const row = target.closest("[data-field]") as HTMLElement;
    expect(await within(row).findByText("The target FPS 900 is not allowed. Use 10 to 600.")).toBeInTheDocument();
  });

  it("translates the reason it cannot be switched on, including files missing", async () => {
    const user = userEvent.setup();
    const state = setup(helixGame(), { helixBuilt: true, hxBlock: "files_missing" });
    renderPanel(state);
    const section = await block();
    const toggle = within(section).getByRole("switch", { name: "Use HelixSR frame generation" });
    expect(toggle).toBeDisabled();
    expect(within(section).getByTestId("upscale-hxfg-reason")).toHaveTextContent("Files are missing. Update the install.");
    await user.click(toggle);
    expect(state.called("scaler.hx_set_frame_generation")).toHaveLength(0);
  });

  it("links a missing build to the components page", async () => {
    const user = userEvent.setup();
    const state = setup(helixGame(), { helixBuilt: true, hxBlock: "not_built" });
    renderPanel(state);
    const section = await block();
    expect(within(section).getByTestId("upscale-hxfg-reason")).toHaveTextContent("HelixSR has not been built yet.");
    await user.click(within(section).getByRole("button", { name: "Go to Updates to build" }));
    expect(window.location.hash).toBe("#/updates");
  });

  it("shows an error that the switch gets back from the backend", async () => {
    const user = userEvent.setup();
    const state = setup(helixGame(), { helixBuilt: true });
    state.transport.handlers["scaler.hx_set_frame_generation"] = () => {
      throw api.makeRpcError("frame_generation_files_missing", {});
    };
    renderPanel(state);
    const section = await block();
    await user.click(within(section).getByRole("switch", { name: "Use HelixSR frame generation" }));
    expect(await within(section).findByRole("alert")).toHaveTextContent("HelixSR's frame generation files are missing. Update the install.");
  });

  it("has no settings form for HelixSR 2.0's frame generation, and nothing for an install without one", async () => {
    const two = setup(helixGame(), { helixBuilt: true, hxKind: "dlssg" });
    const first = renderPanel(two);
    const section = await block();
    expect(within(section).getByRole("switch", { name: "Use HelixSR frame generation" })).toBeInTheDocument();
    expect(within(section).queryByText("Frame generation settings")).toBeNull();
    first.unmount();

    const none = setup(testGame({ upscaling: { kind: "opti_scaler", upscaler: "fsr3", variant: null, proxy_dll: "winmm.dll", legacy_variant: false } }));
    renderPanel(none);
    await screen.findByRole("radio", { name: /^FSR 3/ });
    expect(screen.queryByTestId("upscale-hxfg")).toBeNull();
    expect(none.called("scaler.hx_frame_generation")).toHaveLength(0);
  });

  it("cannot be changed while the game runs", async () => {
    const state = setup(helixGame({ running: true }), { helixBuilt: true });
    renderPanel(state);
    const section = await block();
    const toggle = within(section).getByRole("switch", { name: "Use HelixSR frame generation" });
    expect(toggle).toBeDisabled();
    expect(within(section).getByTestId("upscale-hxfg-reason")).toHaveTextContent("Can't switch while the game is running. Close the game first.");
  });
});
