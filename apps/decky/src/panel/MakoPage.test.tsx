import { api } from "@fgsa/ui";
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { WRITE_DELAY_MS } from "../hooks/useMakoSettings";
import { callsTo, emptyPoll, installBackend, makeGame, makoGame, makoStatus, makoView } from "../test/fixtures";
import { Router } from "../test/fake-decky-ui";
import { ruleHolds, visibleFields } from "./MakoFields";
import { FG_SHADERS_POLL_MS } from "./MakoPage";
import { Panel, tabStore } from "./Panel";

const user = userEvent.setup();

function open(game = makoGame({ id: "steam:1001", display_title: "Beta Drive" }), extra: api.MockHandlers = {}) {
  Router.WindowStore.GamepadUIMainWindowInstance.m_history.location.pathname = `/library/app/${game.id.split(":")[1]}`;
  tabStore.set("mako");
  const transport = installBackend({
    "games.scan": () => ({}) as never,
    "games.list": () => [game],
    "scaler.options": () => [],
    "runtime.poll": () => emptyPoll(),
    "mako.status": () => makoStatus(),
    "mako.settings": () => makoView(),
    "mako.shaders": () => ({ available: true, catalogue: [{ id: "clarity", label_key: "shader.clarity.label", built_in: true, parameters: [] }, { id: "vibrance", label_key: "shader.vibrance.label", built_in: true, parameters: [] }], enabled: ["clarity", "vibrance"], values: {}, conf_path: null }),
    "mako.apply_settings": () => ({ profile: "test", power_set: "base", changed: [], needs_restart: false }),
    ...extra,
  });
  render(<Panel />);
  return transport;
}

describe("the MAKO page", () => {
  it("says the game does not use MAKO and offers the switch", async () => {
    const transport = open(makeGame({ id: "steam:1001", display_title: "Alpha Quest" }), {
      "mako.enable": () => ({ game: "steam:1001", profile: "p", profile_created: true, processes: [], executables: [], warnings: [], launch: {} as never, combo_warning: null }),
    });
    expect(await screen.findByText(/This game does not use MAKO/)).toBeInTheDocument();
    await user.click(screen.getByRole("switch", { name: "Use MAKO in this game" }));
    await waitFor(() => expect(callsTo(transport, "mako.enable")).toEqual([{ id: "steam:1001" }]));
  });

  it("shows the compact settings and not the rest", async () => {
    open();
    expect(await screen.findByLabelText("Mode")).toBeInTheDocument();
    expect(screen.getByLabelText("Multiplier")).toBeInTheDocument();
    expect(screen.getByLabelText("Flow scale")).toBeInTheDocument();
    expect(screen.getByLabelText("MAKO FG mode")).toBeInTheDocument();
    expect(screen.getByLabelText("Enable Scaling")).toBeInTheDocument();
    expect(screen.queryByLabelText("Base FPS cap")).toBeNull();
    expect(screen.queryByLabelText("Target FPS")).toBeNull(); // not adaptive
  });

  it("applies a change at once, with only the changed key", async () => {
    const transport = open();
    await user.selectOptions(await screen.findByLabelText("MAKO FG mode"), "Quality");
    await waitFor(() => expect(callsTo(transport, "mako.apply_settings")).toEqual([{ id: "steam:1001", power_set: "base", values: { mako_fg_mode: "quality" } }]));
    await user.selectOptions(screen.getByLabelText("Flow scale"), "50%");
    await waitFor(() => expect(callsTo(transport, "mako.apply_settings")[1]).toEqual({ id: "steam:1001", power_set: "base", values: { flow_scale: 0.5 } }));
  });

  it("shows a toggle as soon as it is flipped, then writes it", async () => {
    const transport = open();
    const toggle = await screen.findByRole("switch", { name: "Enable Scaling" });
    await user.click(toggle);
    await waitFor(() => expect(callsTo(transport, "mako.apply_settings")).toEqual([{ id: "steam:1001", power_set: "base", values: { scaling_enabled: true } }]));
  });

  it("reads the backend's values back after a write", async () => {
    let mode = "balanced";
    open(undefined, {
      "mako.settings": () => makoView({ mako_fg_mode: mode }),
      "mako.apply_settings": (params) => {
        mode = String(params.values.mako_fg_mode);
        return { profile: "test", power_set: "base", changed: ["mako_fg_mode"], needs_restart: false };
      },
    });
    const select = await screen.findByLabelText("MAKO FG mode");
    await user.selectOptions(select, "Quality");
    await waitFor(() => expect(screen.getByLabelText("MAKO FG mode")).toHaveDisplayValue("Quality"));
  });

  it("writes a slider once, after it stops moving", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const transport = open(undefined, { "mako.settings": () => makoView({ adaptive: true }) });
      const slider = await screen.findByLabelText("Target FPS");
      await act(async () => {
        slider.dispatchEvent(new Event("input", { bubbles: true }));
      });
      const { fireEvent } = await import("@testing-library/react");
      fireEvent.change(slider, { target: { value: "100" } });
      fireEvent.change(slider, { target: { value: "110" } });
      fireEvent.change(slider, { target: { value: "120" } });
      expect(callsTo(transport, "mako.apply_settings")).toHaveLength(0);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(WRITE_DELAY_MS + 50);
      });
      expect(callsTo(transport, "mako.apply_settings")).toEqual([{ id: "steam:1001", power_set: "base", values: { target_fps: 120 } }]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows every setting with 'Show all MAKO settings'", async () => {
    open();
    await user.click(await screen.findByRole("switch", { name: "Show all MAKO settings" }));
    expect(await screen.findByLabelText("Base FPS cap")).toBeInTheDocument();
    expect(screen.getByText("Pacing & limits")).toBeInTheDocument();
    expect(localStorage.getItem("fgsa:makoShowAll")).toBe("1");
  });

  it("lets the user pick the settings set and says which one MAKO uses now", async () => {
    const transport = open(undefined, {
      "mako.settings": (params) => makoView({}, { power_sets: ["base", "handheld", "docked"], power_set: params.power_set ?? "handheld", active_power: "handheld" }),
    });
    expect(await screen.findByText("MAKO is using: Handheld (battery)")).toBeInTheDocument();
    const docked = screen.getByRole("radio", { name: "Docked (AC)" });
    expect(screen.getByRole("radio", { name: "Handheld (battery)" })).toHaveAttribute("aria-checked", "true");
    await user.click(docked);
    await waitFor(() => expect(screen.getByRole("radio", { name: "Docked (AC)" })).toHaveAttribute("aria-checked", "true"));
    expect(callsTo(transport, "mako.settings").pop()).toEqual({ id: "steam:1001", power_set: "docked" });
    // a change is written to the set that is shown
    await user.selectOptions(screen.getByLabelText("MAKO FG mode"), "Quality");
    await waitFor(() => expect(callsTo(transport, "mako.apply_settings")[0]).toMatchObject({ power_set: "docked" }));
  });

  it("shows no set selector when the profile has one set", async () => {
    open();
    await screen.findByLabelText("Mode");
    expect(screen.queryByRole("radiogroup")).toBeNull();
  });

  it("turns the shaders off and on again, remembering the effects, and says parameters are a desktop feature", async () => {
    let enabled = ["clarity", "vibrance"];
    const transport = open(undefined, {
      "mako.shaders": () => ({ available: true, catalogue: [{ id: "clarity", label_key: "shader.clarity.label", built_in: true, parameters: [] }, { id: "vibrance", label_key: "shader.vibrance.label", built_in: true, parameters: [] }], enabled, values: {}, conf_path: null }),
      "mako.set_shaders": (params) => {
        enabled = params.enabled;
        return { available: true, catalogue: [], enabled, values: {}, conf_path: null };
      },
    });
    const toggle = await screen.findByRole("switch", { name: "Shaders" });
    expect(toggle).toBeChecked();
    expect(screen.getByText(/Clarity, Vibrance · Settings of each effect are in the desktop app/)).toBeInTheDocument();
    await user.click(toggle);
    await waitFor(() => expect(callsTo(transport, "mako.set_shaders")).toEqual([{ id: "steam:1001", enabled: [] }]));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Shaders" })).not.toBeChecked());
    await user.click(screen.getByRole("switch", { name: "Shaders" }));
    await waitFor(() => expect(callsTo(transport, "mako.set_shaders")[1]).toEqual({ id: "steam:1001", enabled: ["clarity", "vibrance"] }));
  });

  it("shows a backend error from a write in a dialog and keeps the real value", async () => {
    open(undefined, {
      "mako.apply_settings": () => {
        throw api.makeRpcError("setting_rejected", { reason: "out of range", field: "flow_scale" });
      },
    });
    await user.selectOptions(await screen.findByLabelText("Flow scale"), "50%");
    expect(await screen.findByText("MAKO did not accept the value for flow_scale (out of range). Nothing was changed.")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByLabelText("Flow scale")).toHaveDisplayValue("75%"));
  });

  it("notes that a setting takes effect at the next start", async () => {
    open(undefined, { "mako.apply_settings": () => ({ profile: "test", power_set: "base", changed: ["scaling_enabled"], needs_restart: true }) });
    await user.click(await screen.findByRole("switch", { name: "Enable Scaling" }));
    expect(await screen.findByText("Some changes take effect the next time the game starts.")).toBeInTheDocument();
  });
});

describe("MAKO FG shaders", () => {
  const current = { cli: "/home/u/.local/bin/mako-cli", version: "5.5.0", generation: "v5_5" as const };
  const record = (patch: Partial<api.ResultOf<"mako.fg_shaders">> = {}): api.ResultOf<"mako.fg_shaders"> => ({
    state: "not_prepared",
    completed_steps: 0,
    total_steps: 0,
    seconds: null,
    finished_at: null,
    error: null,
    ...patch,
  });

  it("is not shown below generation 5.5 or without mako-cli, and is not even read", async () => {
    for (const status of [makoStatus(), makoStatus({ cli: "/x/mako-cli" }), makoStatus({ ...current, cli: null })]) {
      const transport = open(undefined, { "mako.status": () => status });
      await screen.findByLabelText("Mode");
      expect(screen.queryByText(/MAKO FG shaders/)).toBeNull();
      expect(callsTo(transport, "mako.fg_shaders")).toHaveLength(0);
      cleanup();
    }
  });

  it("says Not prepared and starts the preparation with Prepare", async () => {
    let shaders = record();
    const transport = open(undefined, {
      "mako.status": () => makoStatus(current),
      "mako.fg_shaders": () => shaders,
      "mako.prepare_fg_shaders": () => {
        shaders = record({ state: "preparing", completed_steps: 1, total_steps: 4 });
        return { kind: "started" };
      },
    });
    expect(await screen.findByText("MAKO FG shaders: Not prepared")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Prepare" }));
    await waitFor(() => expect(callsTo(transport, "mako.prepare_fg_shaders")).toEqual([{}]));
    expect(await screen.findByText("MAKO FG shaders: Preparing (1 of 4)")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Prepare" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  });

  it("reads again every two seconds while it runs and ends on Ready", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let reads = 0;
      const transport = open(undefined, {
        "mako.status": () => makoStatus(current),
        "mako.fg_shaders": () => {
          reads += 1;
          return reads < 3 ? record({ state: "preparing", completed_steps: reads, total_steps: 3 }) : record({ state: "ready", completed_steps: 3, total_steps: 3 });
        },
      });
      expect(await screen.findByText("MAKO FG shaders: Preparing (1 of 3)")).toBeInTheDocument();
      expect(FG_SHADERS_POLL_MS).toBeGreaterThanOrEqual(2000);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(FG_SHADERS_POLL_MS + 50);
      });
      expect(await screen.findByText("MAKO FG shaders: Preparing (2 of 3)")).toBeInTheDocument();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(FG_SHADERS_POLL_MS + 50);
      });
      expect(await screen.findByText("MAKO FG shaders: Ready")).toBeInTheDocument();
      const settled = callsTo(transport, "mako.fg_shaders").length;
      await act(async () => {
        await vi.advanceTimersByTimeAsync(FG_SHADERS_POLL_MS * 3);
      });
      expect(callsTo(transport, "mako.fg_shaders")).toHaveLength(settled);
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows the reason of a failure with Retry", async () => {
    const transport = open(undefined, {
      "mako.status": () => makoStatus(current),
      "mako.fg_shaders": () => record({ state: "failed", error: "device lost" }),
      "mako.prepare_fg_shaders": () => ({ kind: "started" }),
    });
    expect(await screen.findByText("MAKO FG shaders: Failed (device lost)")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(callsTo(transport, "mako.prepare_fg_shaders")).toHaveLength(1));
  });

  it("says when the preparation could not be started", async () => {
    open(undefined, {
      "mako.status": () => makoStatus(current),
      "mako.fg_shaders": () => record(),
      "mako.prepare_fg_shaders": () => ({ kind: "needs_newer_renderer" }),
    });
    await user.click(await screen.findByRole("button", { name: "Prepare" }));
    expect(await screen.findByText("Preparing the MAKO FG shaders could not be started.")).toBeInTheDocument();
  });
});

describe("reset to defaults", () => {
  it("asks first and resets nothing on Cancel", async () => {
    const transport = open();
    await user.click(await screen.findByRole("button", { name: "Reset to defaults" }));
    const dialog = await screen.findByRole("dialog", { name: "Reset “test” to defaults?" });
    expect(dialog).toHaveTextContent("separate battery and mains settings");
    expect(dialog).toHaveTextContent("all shaders are switched off");
    expect(dialog).toHaveTextContent("Kept: the profile's name, the programs it applies to");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(callsTo(transport, "mako.reset_settings")).toHaveLength(0);
  });

  it("resets after OK, then reads the settings and the shaders again", async () => {
    let flow = 0.75;
    let enabled = ["clarity"];
    const transport = open(undefined, {
      "mako.settings": () => makoView({ flow_scale: flow }),
      "mako.shaders": () => ({ available: true, catalogue: [{ id: "clarity", label_key: "shader.clarity.label", built_in: true, parameters: [] }], enabled, values: {}, conf_path: null }),
      "mako.reset_settings": () => {
        flow = 1;
        enabled = [];
        return { profile: "test", changed: ["flow_scale"], power_sets_removed: false, shaders_cleared: true, needs_restart: false };
      },
    });
    await waitFor(() => expect(screen.getByLabelText("Flow scale")).toHaveDisplayValue("75%"));
    expect(await screen.findByRole("switch", { name: "Shaders" })).toBeChecked();
    await user.click(screen.getByRole("button", { name: "Reset to defaults" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Reset to defaults" }));
    await waitFor(() => expect(callsTo(transport, "mako.reset_settings")).toEqual([{ id: "steam:1001" }]));
    await waitFor(() => expect(screen.getByLabelText("Flow scale")).toHaveDisplayValue("100%"));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Shaders" })).not.toBeChecked());
  });

  it("drops a change that is still waiting to be written", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const transport = open(undefined, {
        "mako.settings": () => makoView({ adaptive: true }),
        "mako.reset_settings": () => ({ profile: "test", changed: [], power_sets_removed: false, shaders_cleared: false, needs_restart: false }),
      });
      const slider = await screen.findByLabelText("Target FPS");
      const { fireEvent } = await import("@testing-library/react");
      fireEvent.change(slider, { target: { value: "100" } });
      await user.click(screen.getByRole("button", { name: "Reset to defaults" }));
      await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Reset to defaults" }));
      await waitFor(() => expect(callsTo(transport, "mako.reset_settings")).toHaveLength(1));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(WRITE_DELAY_MS + 50);
      });
      expect(callsTo(transport, "mako.apply_settings")).toHaveLength(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a refusal in a dialog", async () => {
    open(undefined, { "mako.reset_settings": () => Promise.reject(api.makeRpcError("mako_config_invalid", { reason: "rejected" })) });
    await user.click(await screen.findByRole("button", { name: "Reset to defaults" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Reset to defaults" }));
    expect(await screen.findAllByRole("dialog")).not.toHaveLength(0);
  });
});

describe("the schema's rules", () => {
  const view = makoView();
  it("hide fields and sections the way the Rust rules do", () => {
    expect(visibleFields(view, "fg", { ...view.values, adaptive: false }).map((field) => field.id)).toContain("multiplier");
    expect(visibleFields(view, "fg", { ...view.values, adaptive: true }).map((field) => field.id)).toContain("adaptive_max_multiplier");
    expect(visibleFields(view, "fg", { ...view.values, adaptive: true }).map((field) => field.id)).not.toContain("multiplier");
    expect(visibleFields(view, "adaptive", { ...view.values, adaptive: false })).toEqual([]);
    expect(visibleFields(view, "adaptive", { ...view.values, adaptive: true }).map((field) => field.id)).toEqual(["target_fps"]);
  });

  it("evaluate every rule", () => {
    expect(ruleHolds("always", {})).toBe(true);
    expect(ruleHolds("fg_provisioned", {})).toBe(true);
    expect(ruleHolds("fg_provisioned", { frame_generation_provisioned: false })).toBe(false);
    expect(ruleHolds("mako_fg", { fg_model: "lsfg-quality" })).toBe(false);
    expect(ruleHolds("mako_fg", {})).toBe(true);
    expect(ruleHolds("not_match_refresh", { adaptive_target_refresh_rate: true })).toBe(false);
    expect(ruleHolds("not_auto_base_cap", { adaptive_auto_base_fps_cap: true })).toBe(false);
    expect(ruleHolds("dynamic_cadence", { dynamic_cadence_recovery: true })).toBe(true);
    expect(ruleHolds("scaling_on", { scaling_enabled: true })).toBe(true);
    expect(ruleHolds("scaling_on_not_native", { scaling_enabled: true, scaling_method: "native" })).toBe(false);
    expect(ruleHolds("scaling_on_not_native", { scaling_enabled: true, scaling_method: "mako" })).toBe(true);
    expect(ruleHolds("overlay_on", {})).toBe(false);
    expect(ruleHolds("overlay_on", { overlay: true })).toBe(true);
    expect(ruleHolds("overlay_bar", { overlay_style: "bar" })).toBe(true);
    expect(ruleHolds("overlay_bar", {})).toBe(false);
    expect(ruleHolds("overlay_not_bar", {})).toBe(true);
    expect(ruleHolds("overlay_not_bar", { overlay_style: "bar" })).toBe(false);
  });
});
