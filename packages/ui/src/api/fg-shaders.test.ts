import { describe, expect, it } from "vitest";
import { createTranslator } from "../i18n/translator";
import { api } from "../index";

const status = (patch: Partial<api.ResultOf<"mako.fg_shaders">>): api.ResultOf<"mako.fg_shaders"> => ({
  state: "not_prepared",
  completed_steps: 0,
  total_steps: 0,
  seconds: null,
  finished_at: null,
  error: null,
  ...patch,
});

describe("MAKO FG shader preparation, as the apps show it", () => {
  it("is available only for an installed Renderer with mako-cli of generation 5.5 or later", () => {
    const gate = { installed: true, cli: "/home/u/.local/bin/mako-cli" } as const;
    expect(api.fgShadersAvailable({ ...gate, generation: "v5_5" })).toBe(true);
    expect(api.fgShadersAvailable({ ...gate, generation: "v5_0" })).toBe(false);
    expect(api.fgShadersAvailable({ ...gate, generation: "v4_0" })).toBe(false);
    expect(api.fgShadersAvailable({ ...gate, generation: null })).toBe(false);
    expect(api.fgShadersAvailable({ installed: false, cli: null, generation: null })).toBe(false);
    expect(api.fgShadersAvailable({ installed: true, cli: null, generation: "v5_5" })).toBe(false);
    expect(api.fgShadersAvailable({ installed: false, cli: gate.cli, generation: "v5_5" })).toBe(false);
  });

  it("offers Retry after a failure, Prepare otherwise, and nothing while it runs", () => {
    expect(api.fgShadersAction("failed")).toBe("retry");
    expect(api.fgShadersAction("not_prepared")).toBe("prepare");
    expect(api.fgShadersAction("ready")).toBe("prepare");
    expect(api.fgShadersAction("unavailable")).toBe("prepare");
    expect(api.fgShadersAction("preparing")).toBeNull();
  });

  it.each([
    ["en", "ready", {}, "MAKO FG shaders: Ready"],
    ["en", "preparing", { completed_steps: 1, total_steps: 3 }, "MAKO FG shaders: Preparing (1 of 3)"],
    ["en", "not_prepared", {}, "MAKO FG shaders: Not prepared"],
    ["en", "failed", { error: "device lost" }, "MAKO FG shaders: Failed (device lost)"],
    ["en", "failed", { error: " " }, "MAKO FG shaders: Failed"],
    ["zh-TW", "ready", {}, "MAKO 補幀著色器：已準備好"],
    ["zh-TW", "preparing", { completed_steps: 1, total_steps: 3 }, "MAKO 補幀著色器：準備中（1／3）"],
    ["zh-TW", "not_prepared", {}, "MAKO 補幀著色器：尚未準備"],
    ["zh-TW", "failed", { error: "device lost" }, "MAKO 補幀著色器：失敗（device lost）"],
  ] as const)("words the line in %s for %s", (language, state, patch, text) => {
    const { td } = createTranslator(language);
    expect(api.fgShadersText(status({ state, ...patch }), td)).toBe(text);
  });
});
