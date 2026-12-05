import { describe, expect, it } from "vitest";
import { makoSchema } from "../dev-fixtures/mako";
import { evaluateRule, fgModelOf, type MakoRule, type MakoValues } from "./rules";
import { effectiveEdits, shownValues, visibleFieldIds } from "./staging";

describe("evaluateRule", () => {
  const table: Array<[MakoRule, MakoValues, boolean]> = [
    ["always", {}, true],
    ["fg_provisioned", {}, true],
    ["fg_provisioned", { frame_generation_provisioned: true }, true],
    ["fg_provisioned", { frame_generation_provisioned: false }, false],
    ["adaptive", {}, false],
    ["adaptive", { adaptive: true }, true],
    ["adaptive", { adaptive: false }, false],
    ["not_adaptive", {}, true],
    ["not_adaptive", { adaptive: true }, false],
    ["mako_fg", {}, true],
    ["mako_fg", { frame_generation_model: "mako-fg" }, true],
    ["mako_fg", { frame_generation_model: "lossless-scaling" }, false],
    ["mako_fg", { frame_generation_model: "lossless-scaling", performance_mode: true }, false],
    ["mako_fg", { fg_model: "lsfg-quality" }, false],
    ["mako_fg", { fg_model: "mako-fg", frame_generation_model: "lossless-scaling" }, true],
    ["not_match_refresh", {}, true],
    ["not_match_refresh", { adaptive_target_refresh_rate: true }, false],
    ["not_auto_base_cap", {}, true],
    ["not_auto_base_cap", { adaptive_auto_base_fps_cap: true }, false],
    ["dynamic_cadence", {}, false],
    ["dynamic_cadence", { dynamic_cadence_recovery: true }, true],
    ["scaling_on", {}, false],
    ["scaling_on", { scaling_enabled: true }, true],
    ["scaling_on_not_native", { scaling_enabled: true, scaling_method: "native" }, false],
    ["scaling_on_not_native", { scaling_enabled: true, scaling_method: "mako" }, true],
    ["scaling_on_not_native", { scaling_enabled: false, scaling_method: "mako" }, false],
    ["overlay_on", {}, false],
    ["overlay_on", { overlay: true }, true],
    ["overlay_bar", { overlay_style: "bar" }, true],
    ["overlay_bar", { overlay_style: "rectangle" }, false],
    ["overlay_bar", {}, false],
    ["overlay_not_bar", {}, true],
    ["overlay_not_bar", { overlay_style: "fps-only" }, true],
    ["overlay_not_bar", { overlay_style: "bar" }, false],
  ];
  it.each(table)("%s with %j is %s", (rule, values, expected) => {
    expect(evaluateRule(rule, values)).toBe(expected);
  });

  it("treats a rule it does not know as true, so a newer field stays visible", () => {
    expect(evaluateRule("some_future_rule", {})).toBe(true);
  });

  it("derives the model picker from the two profile keys", () => {
    expect(fgModelOf({})).toBe("mako-fg");
    expect(fgModelOf({ frame_generation_model: "lossless-scaling" })).toBe("lsfg-quality");
    expect(fgModelOf({ frame_generation_model: "lossless-scaling", performance_mode: true })).toBe("lsfg-performance");
  });
});

describe("staging helpers", () => {
  it("shows a paused multiplier as 0 and derives the picker", () => {
    const shown = shownValues({ frame_generation_enabled: false, multiplier: 3, adaptive_max_multiplier: 4 }, makoSchema);
    expect(shown["multiplier"]).toBe(0);
    expect(shown["adaptive_max_multiplier"]).toBe(0);
    expect(shown["fg_model"]).toBe("mako-fg");
  });

  it("shows the real multiplier while generation runs", () => {
    expect(shownValues({ frame_generation_enabled: true, multiplier: 3 }, makoSchema)["multiplier"]).toBe(3);
  });

  it("shows the adaptive-only fields and hides the fixed-mode ones for adaptive", () => {
    const adaptive = visibleFieldIds(makoSchema, { adaptive: true });
    expect(adaptive.has("target_fps")).toBe(true);
    expect(adaptive.has("adaptive_max_multiplier")).toBe(true);
    expect(adaptive.has("multiplier")).toBe(false);
    const fixed = visibleFieldIds(makoSchema, { adaptive: false });
    expect(fixed.has("target_fps")).toBe(false);
    expect(fixed.has("multiplier")).toBe(true);
  });

  it("shows the MAKO FG mode only with the MAKO FG model", () => {
    expect(visibleFieldIds(makoSchema, { fg_model: "mako-fg" }).has("mako_fg_mode")).toBe(true);
    expect(visibleFieldIds(makoSchema, { fg_model: "lsfg-quality" }).has("mako_fg_mode")).toBe(false);
  });

  it("counts only visible edits that differ from the saved values", () => {
    const base = shownValues({ adaptive: true, target_fps: 90, flow_scale: 0.8 }, makoSchema);
    const edits = { target_fps: 60, flow_scale: 0.8, adaptive_max_multiplier: 4 };
    expect(effectiveEdits(makoSchema, base, edits)).toEqual({ target_fps: 60, adaptive_max_multiplier: 4 });
    // Back to fixed mode: the adaptive-only edits stay in the state but are neither counted nor sent.
    expect(effectiveEdits(makoSchema, base, { ...edits, adaptive: false })).toEqual({ adaptive: false });
  });
});
