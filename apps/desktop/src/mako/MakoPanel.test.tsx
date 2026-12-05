import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "@fgsa/ui";
import { fixtureGame, fixtureGames } from "../dev-fixture";
import { schemaFor } from "../dev-fixtures/mako";
import { MakoPanel } from "../panels/MakoPanel";
import type { GameDto } from "../panels/types";
import { RouterProvider } from "../router";
import { clientWrapper, deferred, testTransport } from "../test/helpers";

const running = fixtureGames[0] as GameDto;
const idle: GameDto = { ...running, running: false };

function setup(options: { game?: GameDto; language?: "en" | "zh-TW"; handlers?: Partial<api.MockTransport["handlers"]> } = {}) {
  const transport = testTransport();
  const original = { ...transport.handlers };
  Object.assign(transport.handlers, options.handlers ?? {});
  const onChanged = vi.fn();
  const Wrapper = clientWrapper(transport, options.language ?? "en");
  const user = userEvent.setup();
  const view = render(
    <Wrapper>
      <RouterProvider firstRun={false}>
        <MakoPanel game={options.game ?? running} onChanged={onChanged} />
      </RouterProvider>
    </Wrapper>,
  );
  return { transport, original, onChanged, user, view };
}

async function loaded() {
  return screen.findByTestId("panel-mako");
}

const callsOf = (transport: api.MockTransport, method: string) => transport.calls.filter((call) => call.method === method);
const field = (name: string | RegExp) => screen.getByRole("group", { name });
const pending = () => within(screen.getByRole("region", { name: "Unsaved settings" })).getByRole("status");
const bar = () => screen.queryByRole("region", { name: "Unsaved settings" });

async function typeInto(user: ReturnType<typeof userEvent.setup>, input: HTMLElement, text: string) {
  await user.clear(input);
  await user.type(input, text);
}

beforeEach(() => {
  window.location.hash = "";
});
afterEach(() => {
  window.location.hash = "";
});

describe("layout and setting sets", () => {
  it("shows the sections, the set switcher and which set MAKO is using", async () => {
    setup({ game: idle });
    await loaded();
    for (const title of [/Frame generation/, /^Adaptive/, /Pacing & limits/]) {
      expect(screen.getByRole("heading", { name: title })).toBeInTheDocument();
    }
    expect(await screen.findByRole("heading", { name: /Shaders \(vkBasalt\)/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Spatial scaling/ })).toHaveAttribute("aria-expanded", "false");
    expect(screen.getByRole("button", { name: /HDR & compatibility/ })).toHaveAttribute("aria-expanded", "false");
    const switcher = screen.getByRole("radiogroup", { name: "Settings set being edited" });
    expect(within(switcher).getByRole("radio", { name: /Docked/ })).toBeChecked();
    expect(screen.getByText("MAKO is using: Docked (AC)")).toBeInTheDocument();
    expect(screen.getByText("Profile “thornveil-crown”")).toBeInTheDocument();
    expect(screen.queryByTestId("mako-running")).not.toBeInTheDocument();
  });

  it("shows only the base set when the profile has no separate power sets", async () => {
    const { original } = setup({ game: idle });
    void original;
    cleanup();
    const transport = testTransport();
    const base = transport.handlers["mako.settings"];
    if (!base) throw new Error("no fixture");
    transport.handlers["mako.settings"] = async (params) => ({ ...(await base(params)), power_set: "base", power_sets: ["base"], active_power: "base" });
    const Wrapper = clientWrapper(transport, "en");
    render(
      <Wrapper>
        <RouterProvider firstRun={false}>
          <MakoPanel game={idle} onChanged={() => undefined} />
        </RouterProvider>
      </Wrapper>,
    );
    await loaded();
    expect(screen.queryByRole("radiogroup", { name: "Settings set being edited" })).not.toBeInTheDocument();
    expect(screen.getByText("Base")).toBeInTheDocument();
    expect(screen.queryByText(/MAKO is using/)).not.toBeInTheDocument();
  });

  it("tags the fields that need a restart and says the game is running", async () => {
    setup();
    await loaded();
    expect(within(field(/Enable Frame Generation/)).getByText("Restart")).toBeInTheDocument();
    expect(within(field(/Flow scale/)).queryByText("Restart")).not.toBeInTheDocument();
    expect(screen.getByTestId("mako-running")).toHaveTextContent("The game is running");
  });

  it("shows the 0x multiplier as paused", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    await user.click(within(field(/Maximum multiplier/)).getByRole("radio", { name: "0x" }));
    expect(within(field(/Maximum multiplier/)).getByText("0x (paused)")).toBeInTheDocument();
  });

  it("hides the options an older renderer does not have and says so", async () => {
    const transport = testTransport();
    const original = transport.handlers["mako.settings"];
    if (!original) throw new Error("no fixture");
    const Wrapper = clientWrapper(transport, "en");
    transport.handlers["mako.settings"] = async (params) => ({
      ...(await original(params)),
      generation: "v4_0",
      sections: schemaFor("V4_0"),
      capabilities: { mako_fg: false, power_sets: false, gpu_headroom: false, adaptive_target_refresh_rate: false, hdr_quality: false, mailbox_presentation_compatibility: false },
    });
    render(
      <Wrapper>
        <RouterProvider firstRun={false}>
          <MakoPanel game={idle} onChanged={() => undefined} />
        </RouterProvider>
      </Wrapper>,
    );
    await loaded();
    expect(screen.getByTestId("mako-older")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /Frame Generation model/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /Graphics card headroom/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /MAKO FG mode/ })).not.toBeInTheDocument();
  });
});

describe("rules", () => {
  it("hides the adaptive-only fields and shows the fixed multiplier when the mode changes", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    expect(screen.getByRole("heading", { name: "Adaptive" })).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /^Multiplier/ })).not.toBeInTheDocument();
    await user.click(within(field(/^Mode/)).getByRole("radio", { name: "Fixed multiplier" }));
    expect(screen.queryByRole("heading", { name: "Adaptive" })).not.toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /Maximum multiplier/ })).not.toBeInTheDocument();
    expect(field(/^Multiplier/)).toBeInTheDocument();
    expect(pending()).toHaveTextContent("1 change is not applied yet");
    // Back to the saved mode: the edit equals the saved value, so nothing is pending.
    await user.click(within(field(/^Mode/)).getByRole("radio", { name: "Adaptive" }));
    expect(bar()).not.toBeInTheDocument();
  });

  it("locks Target FPS while the display refresh rate is matched", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    const target = within(field(/Target FPS/)).getByRole("spinbutton", { name: "Target FPS" });
    expect(target).toBeEnabled();
    await user.click(screen.getByRole("switch", { name: "Match display refresh rate" }));
    expect(target).toBeDisabled();
    expect(within(field(/Target FPS/)).getByText(/Not available with the current choices/)).toBeInTheDocument();
  });

  it("shows the MAKO FG mode only with the MAKO FG model", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    expect(screen.getByRole("group", { name: /MAKO FG mode/ })).toBeInTheDocument();
    await user.click(within(field(/Frame Generation model/)).getByRole("radio", { name: "LSFG Quality" }));
    expect(screen.queryByRole("group", { name: /MAKO FG mode/ })).not.toBeInTheDocument();
  });

  it("locks the frame generation fields when generation is turned off", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Enable Frame Generation" }));
    expect(screen.getByRole("switch", { name: "Ultra Performance" })).toBeDisabled();
    expect(within(field(/Maximum multiplier/)).getByRole("radio", { name: "3x" })).toHaveAttribute("aria-disabled", "true");
  });

  it("unfolds the scaling section and follows its rules (sharpness locked for the native method)", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("button", { name: /Spatial scaling/ }));
    expect(screen.getByRole("slider", { name: "Scale factor" })).toBeEnabled();
    expect(screen.getByRole("slider", { name: "Sharpness" })).toBeEnabled();
    await user.click(within(field(/Scaling method/)).getByRole("button", { name: /^Scaling method/ }));
    await user.click(screen.getByRole("option", { name: "Native" }));
    expect(screen.getByRole("slider", { name: "Sharpness" })).toBeDisabled();
    expect(screen.getByRole("slider", { name: "Scale factor" })).toBeEnabled();
  });
});

describe("staging", () => {
  it("counts the changes, sends only the changed keys on Apply and calls onChanged", async () => {
    const { user, transport, onChanged } = setup({ game: idle });
    await loaded();
    expect(bar()).not.toBeInTheDocument();
    await typeInto(user, screen.getByRole("spinbutton", { name: "Target FPS" }), "60");
    expect(pending()).toHaveTextContent("1 change is not applied yet");
    expect(within(field(/Target FPS/)).getByText("Modified")).toBeInTheDocument();
    fireEvent.change(screen.getByRole("slider", { name: "Flow scale" }), { target: { value: "0.8" } });
    expect(pending()).toHaveTextContent("2 changes are not applied yet");
    expect(screen.getByText("Editing: Docked (AC)")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(bar()).not.toBeInTheDocument());
    const [call] = callsOf(transport, "mako.apply_settings");
    expect(call?.params).toEqual({ id: running.id, power_set: "docked", values: { target_fps: 60, flow_scale: 0.8 } });
    expect(onChanged).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId("mako-notice")).toHaveTextContent("Saved");
    // The saved values were read again.
    expect(callsOf(transport, "mako.settings").length).toBeGreaterThanOrEqual(2);
    expect(screen.getByRole("spinbutton", { name: "Target FPS" })).toHaveValue(60);
  });

  it("restores the saved values on Discard", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    const toggle = screen.getByRole("switch", { name: "Smooth cadence" });
    expect(toggle).toBeChecked();
    await user.click(toggle);
    expect(toggle).not.toBeChecked();
    await user.click(screen.getByRole("button", { name: "Discard" }));
    expect(screen.getByRole("switch", { name: "Smooth cadence" })).toBeChecked();
    expect(bar()).not.toBeInTheDocument();
    expect(callsOf(transport, "mako.apply_settings")).toHaveLength(0);
  });

  it("sends the paused multiplier as 0 and the model picker under its own key, and says a restart is needed", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    await user.click(within(field(/Maximum multiplier/)).getByRole("radio", { name: "0x" }));
    await user.click(within(field(/Frame Generation model/)).getByRole("radio", { name: "LSFG Quality" }));
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(callsOf(transport, "mako.apply_settings")).toHaveLength(1));
    expect(callsOf(transport, "mako.apply_settings")[0]?.params).toMatchObject({ values: { adaptive_max_multiplier: 0, fg_model: "lsfg-quality" } });
    await waitFor(() => expect(screen.getByTestId("mako-notice")).toHaveTextContent("apply the next time the game starts"));
    // Paused: the multiplier reads 0 afterwards.
    expect(within(field(/Maximum multiplier/)).getByRole("radio", { name: "0x" })).toBeChecked();
  });

  it("keeps the staged changes through a rescan and a language-independent refetch", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    const before = callsOf(transport, "mako.settings").length;
    transport.emit({ type: "games_rescanned" });
    await waitFor(() => expect(callsOf(transport, "mako.settings").length).toBeGreaterThan(before));
    expect(pending()).toHaveTextContent("1 change is not applied yet");
    expect(screen.getByRole("switch", { name: "Smooth cadence" })).not.toBeChecked();
  });

  it("drops the staged changes when the game changes", async () => {
    const { user, view, transport, onChanged } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    expect(bar()).toBeInTheDocument();
    const Wrapper = clientWrapper(transport, "en");
    const other: GameDto = { ...idle, id: "steam:910002", mako_managed: false };
    view.rerender(
      <Wrapper>
        <RouterProvider firstRun={false}>
          <MakoPanel game={other} onChanged={onChanged} />
        </RouterProvider>
      </Wrapper>,
    );
    expect(await screen.findByTestId("mako-not-managed")).toBeInTheDocument();
    expect(bar()).not.toBeInTheDocument();
  });

  it("applies with Ctrl+Enter", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    await user.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => expect(callsOf(transport, "mako.apply_settings")).toHaveLength(1));
  });
});

describe("backend errors", () => {
  it("shows an out-of-range value on the field and in the bar, keeps the edit, and clears it when edited", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    const input = screen.getByRole("spinbutton", { name: "Target FPS" });
    await typeInto(user, input, "5000");
    await user.click(screen.getByRole("button", { name: "Apply" }));
    expect(await screen.findByText("Target FPS: Must be between 10 and 1000.")).toBeInTheDocument();
    expect(within(field(/Target FPS/)).getByText("Must be between 10 and 1000.")).toBeInTheDocument();
    expect(screen.getByText("MAKO did not accept these values; they were rolled back")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Discard" })).toBeInTheDocument();
    await typeInto(user, input, "75");
    expect(within(field(/Target FPS/)).queryByText("Must be between 10 and 1000.")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(bar()).not.toBeInTheDocument());
  });

  it("shows that MAKO rejected the file and restored it, on the offending field", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("button", { name: /HDR & compatibility/ }));
    await user.click(screen.getByRole("switch", { name: "Mailbox presentation" }));
    await user.click(screen.getByRole("switch", { name: "Game swapchain images" }));
    await user.click(screen.getByRole("button", { name: "Apply" }));
    const message = "MAKO did not accept these values. The profile was restored to what it was.";
    expect(await screen.findAllByText(message)).toHaveLength(2);
    expect(within(field(/Mailbox presentation/)).getByText(message)).toBeInTheDocument();
    expect(callsOf(transport, "mako.apply_settings")).toHaveLength(1);
  });

  it("opens a folded section that holds a rejected value", async () => {
    const { user } = setup({
      game: idle,
      handlers: { "mako.apply_settings": () => Promise.reject(api.makeRpcError("setting_rejected", { reason: "out_of_range", field: "scaling_factor", min: 1, max: 2 })) },
    });
    await loaded();
    await user.click(screen.getByRole("button", { name: /Spatial scaling/ }));
    fireEvent.change(screen.getByRole("slider", { name: "Scale factor" }), { target: { value: "1.55" } });
    await user.click(screen.getByRole("button", { name: /Spatial scaling/ }));
    expect(screen.queryByRole("slider", { name: "Scale factor" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Apply" }));
    expect(await screen.findByRole("slider", { name: "Scale factor" })).toBeInTheDocument();
    expect(within(field(/Scale factor/)).getByText("Must be between 1 and 2.")).toBeInTheDocument();
  });

  it("shows any other error through the shell's texts", async () => {
    const { user } = setup({
      game: idle,
      handlers: { "mako.apply_settings": () => Promise.reject(api.makeRpcError("not_found", { kind: "game", id: "gone" })) },
    });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    await user.click(screen.getByRole("button", { name: "Apply" }));
    expect(await screen.findByText("game gone was not found.")).toBeInTheDocument();
  });
});

describe("switching the setting set", () => {
  it("switches at once when nothing is pending, and shows that set's values", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("radio", { name: /Handheld/ }));
    await waitFor(() => expect(screen.getByRole("spinbutton", { name: "Target FPS" })).toHaveValue(60));
    expect(callsOf(transport, "mako.settings").at(-1)?.params).toEqual({ id: running.id, power_set: "handheld" });
    expect(screen.getByText("MAKO is using: Docked (AC)")).toBeInTheDocument();
  });

  it("asks to apply or discard first when changes are pending, and Cancel stays", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    expect(screen.getByText("Apply or discard your changes before switching to another set.")).toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: /Handheld/ }));
    const dialog = await screen.findByRole("alertdialog", { name: "Apply or discard your changes?" }).catch(() => screen.findByRole("dialog", { name: "Apply or discard your changes?" }));
    expect(dialog).toHaveTextContent("1 change is not applied yet");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByText("Apply or discard your changes?")).not.toBeInTheDocument();
    expect(screen.getByRole("radio", { name: /Docked/ })).toBeChecked();
    expect(pending()).toHaveTextContent("1 change is not applied yet");
  });

  it("discards and switches", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    await user.click(screen.getByRole("radio", { name: /Handheld/ }));
    await user.click(await screen.findByRole("button", { name: "Discard and switch" }));
    await waitFor(() => expect(screen.getByRole("radio", { name: /Handheld/ })).toBeChecked());
    expect(bar()).not.toBeInTheDocument();
    expect(callsOf(transport, "mako.apply_settings")).toHaveLength(0);
  });

  it("applies and switches; the changes are written to the set that was being edited", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    await user.click(screen.getByRole("radio", { name: /Handheld/ }));
    await user.click(await screen.findByRole("button", { name: "Apply and switch" }));
    await waitFor(() => expect(screen.getByRole("radio", { name: /Handheld/ })).toBeChecked());
    expect(callsOf(transport, "mako.apply_settings")[0]?.params).toMatchObject({ power_set: "docked", values: { adaptive_stable_cadence: false } });
  });

  it("stays on the set and keeps the dialog's changes when Apply fails", async () => {
    const { user } = setup({
      game: idle,
      handlers: { "mako.apply_settings": () => Promise.reject(api.makeRpcError("mako_config_invalid", { reason: "rejected" })) },
    });
    await loaded();
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    await user.click(screen.getByRole("radio", { name: /Handheld/ }));
    await user.click(await screen.findByRole("button", { name: "Apply and switch" }));
    expect(await screen.findByText("MAKO did not accept these values. The profile was restored to what it was.")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: /Docked/ })).toBeChecked();
  });
});

describe("states", () => {
  it("asks to enable MAKO first when the game is not managed, and goes to the frame generation tab", async () => {
    const game = fixtureGame("local:9", "Test Game", { mako_managed: false });
    const { user, transport } = setup({ game });
    const state = await screen.findByTestId("mako-not-managed");
    expect(state).toHaveTextContent("Turn on MAKO for this game first");
    await user.click(within(state).getByRole("button", { name: "Go to Frame generation" }));
    expect(window.location.hash).toBe("#/games?game=local%3A9&tab=upscale");
    expect(callsOf(transport, "mako.settings")).toHaveLength(0);
  });

  it("says MAKO is not installed and points to the components page", async () => {
    const { user } = setup({ game: idle, handlers: { "mako.settings": () => Promise.reject(api.makeRpcError("mako_not_installed", {})) } });
    const state = await screen.findByTestId("mako-not-installed");
    await user.click(within(state).getByRole("button", { name: "Open Components" }));
    expect(window.location.hash).toBe("#/updates");
  });

  it("says the configuration is missing and retries", async () => {
    let fail = true;
    const { user, original } = setup({
      game: idle,
      handlers: {
        "mako.settings": (params) => (fail ? Promise.reject(api.makeRpcError("mako_config_missing", { path: "/home/u/.config/mako/conf.toml" })) : (original["mako.settings"] as NonNullable<(typeof original)["mako.settings"]>)(params)),
      },
    });
    const state = await screen.findByTestId("mako-config-missing");
    expect(state).toHaveTextContent("/home/u/.config/mako/conf.toml");
    fail = false;
    await user.click(within(state).getByRole("button", { name: "Retry" }));
    await loaded();
  });

  it("says the game has no profile of its own", async () => {
    setup({ game: idle, handlers: { "mako.settings": () => Promise.reject(api.makeRpcError("no_game_profile", { game: idle.id })) } });
    expect(await screen.findByTestId("mako-no-profile")).toHaveTextContent("no profile of its own");
  });

  it("shows other load errors with a retry", async () => {
    setup({ game: idle, handlers: { "mako.settings": () => Promise.reject(api.makeRpcError("internal", {})) } });
    const state = await screen.findByTestId("mako-error");
    expect(state).toHaveTextContent("An internal error occurred.");
    expect(within(state).getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("shows a loading state while the settings are read", async () => {
    const gate = deferred<void>();
    const { original } = setup({ game: idle, handlers: { "mako.settings": async (params) => (await gate.promise, (original["mako.settings"] as NonNullable<(typeof original)["mako.settings"]>)(params)) } });
    expect(await screen.findByTestId("mako-loading")).toHaveTextContent("Loading MAKO settings");
    gate.resolve();
    await loaded();
    expect(screen.queryByTestId("mako-loading")).not.toBeInTheDocument();
  });
});

describe("shaders", () => {
  it("lists the enabled effects in order with their parameters, and the others under All effects", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    const list = await screen.findByRole("list", { name: "Effects that are on, in order" });
    expect(within(list).getAllByRole("checkbox").map((box) => (box as HTMLInputElement).labels?.[0]?.textContent)).toEqual(["Vibrance", "Clarity"]);
    expect(screen.getByRole("slider", { name: "Vibrance" })).toHaveValue("0.35");
    await user.click(screen.getByRole("button", { name: "All effects…" }));
    const others = screen.getByRole("list", { name: "Effects that are off" });
    expect(within(others).getByRole("checkbox", { name: "Noir" })).not.toBeChecked();
    expect(within(others).getByRole("checkbox", { name: "Deband" })).toBeInTheDocument();
  });

  it("stages an effect switched on and writes the new chain on Apply", async () => {
    const { user, transport } = setup({ game: idle });
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    await user.click(screen.getByRole("button", { name: "All effects…" }));
    await user.click(screen.getByRole("checkbox", { name: "Noir" }));
    expect(pending()).toHaveTextContent("1 change is not applied yet");
    expect(callsOf(transport, "mako.set_shaders")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(callsOf(transport, "mako.set_shaders")).toHaveLength(1));
    expect(callsOf(transport, "mako.set_shaders")[0]?.params).toEqual({ id: running.id, enabled: ["vibrance", "clarity", "noir"] });
    expect(callsOf(transport, "mako.apply_settings")).toHaveLength(0);
    await waitFor(() => expect(bar()).not.toBeInTheDocument());
    expect(within(screen.getByRole("list", { name: "Effects that are on, in order" })).getByRole("checkbox", { name: "Noir" })).toBeChecked();
  });

  it("reorders with the move buttons and writes the order", async () => {
    const { user, transport } = setup({ game: idle });
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    await user.click(screen.getByRole("button", { name: "Move down: Vibrance" }));
    const boxes = within(screen.getByRole("list", { name: "Effects that are on, in order" })).getAllByRole("checkbox");
    expect(boxes.map((box) => (box as HTMLInputElement).labels?.[0]?.textContent)).toEqual(["Clarity", "Vibrance"]);
    expect(screen.getByRole("button", { name: "Move up: Clarity" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(callsOf(transport, "mako.set_shaders")[0]?.params).toEqual({ id: running.id, enabled: ["clarity", "vibrance"] }));
  });

  it("switches an effect off", async () => {
    const { user, transport } = setup({ game: idle });
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    await user.click(screen.getByRole("checkbox", { name: "Vibrance" }));
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(callsOf(transport, "mako.set_shaders")[0]?.params).toEqual({ id: running.id, enabled: ["clarity"] }));
  });

  it("stages a parameter edit and writes only that key", async () => {
    const { user, transport } = setup({ game: idle });
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    fireEvent.change(screen.getByRole("slider", { name: "Strength" }), { target: { value: "3" } });
    expect(pending()).toHaveTextContent("1 change is not applied yet");
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(callsOf(transport, "mako.set_shader_params")).toHaveLength(1));
    expect(callsOf(transport, "mako.set_shader_params")[0]?.params).toEqual({ id: running.id, changes: { makoShader_clarity_Strength_0: 3 } });
    expect(callsOf(transport, "mako.set_shaders")).toHaveLength(0);
  });

  it("resets an effect's parameters to their defaults (a staged null) and writes them", async () => {
    const { user, transport } = setup({ game: idle });
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    expect(screen.getByRole("slider", { name: "Vibrance" })).toHaveValue("0.35");
    await user.click(within(screen.getByRole("list", { name: "Effects that are on, in order" })).getAllByRole("button", { name: "Reset to defaults" })[0] as HTMLElement);
    expect(screen.getByRole("slider", { name: "Vibrance" })).toHaveValue("0.15");
    expect(pending()).toHaveTextContent("1 change is not applied yet");
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(callsOf(transport, "mako.set_shader_params")[0]?.params).toEqual({ id: running.id, changes: { makoShader_vibrance_Vibrance_0: null } }));
  });

  it("discards staged shader changes together with the settings", async () => {
    const { user } = setup({ game: idle });
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    await user.click(screen.getByRole("checkbox", { name: "Vibrance" }));
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    expect(pending()).toHaveTextContent("2 changes are not applied yet");
    await user.click(screen.getByRole("button", { name: "Discard" }));
    expect(screen.getByRole("checkbox", { name: "Vibrance" })).toBeChecked();
    expect(bar()).not.toBeInTheDocument();
  });

  it("shows a failed shader write in the bar and keeps the shader edits", async () => {
    const { user } = setup({
      game: idle,
      handlers: { "mako.set_shaders": () => Promise.reject(api.makeRpcError("shader_failed", { reason: "io" })) },
    });
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    await user.click(screen.getByRole("checkbox", { name: "Vibrance" }));
    await user.click(screen.getByRole("button", { name: "Apply" }));
    expect(await screen.findByText("The shader changes could not be saved (io).")).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: "Vibrance" })).not.toBeChecked();
    expect(screen.getByRole("button", { name: "Discard" })).toBeInTheDocument();
  });

  it("clears the settings edits that were written when a later shader step fails", async () => {
    const { user, transport, onChanged } = setup({
      game: idle,
      handlers: { "mako.set_shaders": () => Promise.reject(api.makeRpcError("shader_failed", { reason: "io" })) },
    });
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    await user.click(screen.getByRole("switch", { name: "Smooth cadence" }));
    await user.click(screen.getByRole("checkbox", { name: "Vibrance" }));
    await user.click(screen.getByRole("button", { name: "Apply" }));
    await screen.findByText("The shader changes could not be saved (io).");
    expect(callsOf(transport, "mako.apply_settings")).toHaveLength(1);
    expect(onChanged).toHaveBeenCalled();
    expect(screen.getByRole("switch", { name: "Smooth cadence" })).not.toBeChecked();
  });

  it("says no effect is on, and shows a shader load error with a retry", async () => {
    const calls = { n: 0 };
    const { user, original } = setup({
      game: idle,
      handlers: {
        "mako.shaders": (params) => {
          calls.n += 1;
          if (calls.n === 1) return Promise.reject(api.makeRpcError("shader_failed", { reason: "io" }));
          return original["mako.shaders"]?.(params) as never;
        },
      },
    });
    const failure = await screen.findByTestId("mako-shaders-error");
    await user.click(within(failure).getByRole("button", { name: "Retry" }));
    await screen.findByRole("list", { name: "Effects that are on, in order" });
    await user.click(screen.getByRole("checkbox", { name: "Vibrance" }));
    await user.click(screen.getByRole("checkbox", { name: "Clarity" }));
    expect(screen.getByTestId("mako-shaders-none")).toHaveTextContent("No effects are on.");
  });

  it("says shaders need the game's own profile when the backend shows the catalogue only", async () => {
    const { original } = setup({
      game: idle,
      handlers: {
        "mako.shaders": async (params) => ({ ...(await (original["mako.shaders"]?.(params) as never as Promise<api.ResultOf<"mako.shaders">>)), available: false, enabled: [] }),
      },
    });
    expect(await screen.findByText("Shader settings need the game's own MAKO profile.")).toBeInTheDocument();
  });
});

describe("reset to defaults", () => {
  it("asks first, says what is kept and what is lost, and does nothing on Cancel", async () => {
    const { user, transport } = setup({ game: idle });
    await loaded();
    await user.click(screen.getByTestId("mako-reset"));
    const dialog = await screen.findByRole("dialog", { name: "Reset “thornveil-crown” to defaults?" });
    expect(dialog).toHaveTextContent("Every setting of “thornveil-crown” goes back to its default");
    expect(dialog).toHaveTextContent("separate battery and mains settings");
    expect(dialog).toHaveTextContent("all shaders are switched off");
    expect(dialog).toHaveTextContent("Kept: the profile's name, the programs it applies to");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(callsOf(transport, "mako.reset_settings")).toHaveLength(0);
  });

  it("resets, reloads the panel, drops the staged edits and says so", async () => {
    const { user, transport, onChanged } = setup({ game: idle });
    await loaded();
    // Staged, not applied: a changed value and a shader switched off.
    await user.click(within(field(/Maximum multiplier/)).getByRole("radio", { name: "4x" }));
    expect(pending()).toHaveTextContent("1 change");
    await user.click(screen.getByTestId("mako-reset"));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Reset to defaults" }));
    expect(await screen.findByTestId("mako-notice")).toHaveTextContent("The profile is back to its default settings.");
    expect(callsOf(transport, "mako.reset_settings")).toHaveLength(1);
    expect(callsOf(transport, "mako.reset_settings")[0]?.params).toEqual({ id: idle.id });
    expect(bar()).not.toBeInTheDocument();
    expect(onChanged).toHaveBeenCalled();
    // The panel shows the profile as it is now: no separate power sets, the default values, no shader on.
    await waitFor(() => expect(screen.queryByRole("radiogroup", { name: "Settings set being edited" })).not.toBeInTheDocument());
    expect(within(field(/Flow scale/)).getByText("80%")).toBeInTheDocument();
    expect(await screen.findByTestId("mako-shaders-none")).toHaveTextContent("No effects are on.");
  });

  it("shows a refusal and keeps the panel as it was", async () => {
    const { user } = setup({
      game: idle,
      handlers: { "mako.reset_settings": () => Promise.reject(api.makeRpcError("mako_config_invalid", { reason: "rejected" })) },
    });
    await loaded();
    await user.click(screen.getByTestId("mako-reset"));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Reset to defaults" }));
    const failure = await screen.findByTestId("mako-reset-error");
    expect(failure).toHaveTextContent("The profile could not be reset");
    expect(screen.queryByTestId("mako-notice")).not.toBeInTheDocument();
    expect(screen.getByRole("radiogroup", { name: "Settings set being edited" })).toBeInTheDocument();
  });

  it("is worded in Traditional Chinese", async () => {
    const { user } = setup({ game: idle, language: "zh-TW" });
    await loaded();
    await user.click(screen.getByTestId("mako-reset"));
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("要將「thornveil-crown」重設為預設值嗎？");
    expect(dialog).toHaveTextContent("著色器");
  });
});

describe("keyboard", () => {
  it("operates a switch with Space", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    const toggle = screen.getByRole("switch", { name: "Smooth cadence" });
    toggle.focus();
    await user.keyboard(" ");
    expect(toggle).not.toBeChecked();
    await user.keyboard("{Enter}");
    expect(toggle).toBeChecked();
  });

  it("moves a segmented control with the arrow keys", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    const group = field(/Maximum multiplier/);
    within(group).getByRole("radio", { name: "3x" }).focus();
    await user.keyboard("{ArrowRight}");
    expect(within(group).getByRole("radio", { name: "4x" })).toBeChecked();
    expect(pending()).toHaveTextContent("1 change");
  });

  it("opens a drop-down with Enter and picks with the arrow keys", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    const box = screen.getByRole("button", { name: /^MAKO FG mode/ });
    box.focus();
    await user.keyboard("{Enter}");
    const list = await screen.findByRole("listbox", { name: "MAKO FG mode" });
    expect(within(list).getAllByRole("option").length).toBe(4);
    await user.keyboard("{ArrowDown}{Enter}");
    expect(pending()).toHaveTextContent("1 change");
  });

  it("reaches a slider by Tab (a native range input: the arrow keys are the browser's) and stages its value", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    const slider = screen.getByRole("slider", { name: "Flow scale" });
    expect(slider).toHaveAttribute("type", "range");
    expect(slider).toHaveAttribute("aria-valuetext", "85%");
    await user.tab({ shift: true });
    for (let guard = 0; guard < 80 && document.activeElement !== slider; guard += 1) await user.tab();
    expect(slider).toHaveFocus();
    fireEvent.change(slider, { target: { value: "0.9" } });
    expect(slider).toHaveAttribute("aria-valuetext", "90%");
    expect(pending()).toHaveTextContent("1 change");
  });

  it("edits a number by typing", async () => {
    const { user } = setup({ game: idle });
    await loaded();
    const input = screen.getByRole("spinbutton", { name: "Base FPS cap" });
    expect(within(field(/Base FPS cap/)).getByText("Off")).toBeInTheDocument();
    await typeInto(user, input, "90");
    expect(pending()).toHaveTextContent("1 change");
    expect(within(field(/Base FPS cap/)).queryByText("Off")).not.toBeInTheDocument();
  });
});

describe("languages", () => {
  const rawKey = /\b(?:setting|shader|shaders|mako|power|pending|tag|action)\.[A-Za-z_][\w.-]*/;

  it.each(["en", "zh-TW"] as const)("renders every text in %s without a missing key", async (language) => {
    const { user } = setup({ game: running, language });
    await loaded();
    await user.click(screen.getAllByRole("button", { name: /^(Spatial scaling|空間縮放)/ })[0] as HTMLElement);
    await user.click(screen.getAllByRole("button", { name: /^(HDR & compatibility|HDR 與相容性)/ })[0] as HTMLElement);
    await user.click(screen.getAllByRole("button", { name: /^(All effects…|所有效果…)/ })[0] as HTMLElement);
    expect(document.body.textContent).not.toMatch(rawKey);
    // A drop-down's options too.
    const select = screen.queryAllByRole("button", { expanded: false }).find((button) => button.getAttribute("aria-haspopup") === "listbox");
    if (select) {
      await user.click(select);
      expect(document.body.textContent).not.toMatch(rawKey);
    }
  });

  it("renders the non-managed and error states in Traditional Chinese", async () => {
    setup({ game: fixtureGame("local:1", "Test", { mako_managed: false }), language: "zh-TW" });
    expect(await screen.findByTestId("mako-not-managed")).toHaveTextContent("請先為這款遊戲啟用 MAKO");
    expect(document.body.textContent).not.toMatch(rawKey);
  });
});
