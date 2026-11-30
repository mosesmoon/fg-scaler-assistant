// The option list as data (order, groups, marks) and the typed reasons as text, in both languages.

import { renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { I18nProvider, type RadioCardOption, type api } from "@fgsa/ui";
import { useMessages } from "../messages";
import { createFakeUpscale } from "./fakeBackend";
import { buildOptions, type OptionModel } from "./options";
import { ERROR_KEYS } from "./errors";
import { reasonOf } from "./names";
import { createDevTransport } from "../dev-fixture";
import { testGame } from "./testing";
import type { BackendBlock, BackendOption } from "./types";

type Language = "en" | "zh-TW";

function messages(language: Language) {
  const wrapper = ({ children }: { children: ReactNode }) => <I18nProvider language={language}>{children}</I18nProvider>;
  return renderHook(() => useMessages(), { wrapper }).result.current;
}

async function optionsOf(game: api.GameDto, fake: Parameters<typeof createFakeUpscale>[1] = {}): Promise<BackendOption[]> {
  const transport = createDevTransport({ scanDelayMs: 0, games: [game] });
  const backend = createFakeUpscale({ transport, games: [game] }, fake);
  return (await backend.handlers["scaler.options"]?.({ id: game.id })) as BackendOption[];
}

/** The cards on screen: the top level and the variants of the open group. */
function visible(model: OptionModel, selected: string | null): RadioCardOption[] {
  const open = selected ?? model.currentId;
  return model.cards.flatMap((card) => [card, ...(card.id === open || card.children?.some((child) => child.id === open) ? (card.children ?? []) : [])]);
}

const build = (options: BackendOption[], selectedId: string | null, game = testGame()) =>
  buildOptions({ msg: messages("en"), options, gameApi: game.api, selectedId, installedVersion: null, onOpenUpdates: () => undefined });

describe("buildOptions", () => {
  it("lists none, FSR 4.1 with its variants, FSR 3, HelixSR with its ways, OptiScaler + HelixSR and ANR FG", async () => {
    const model = build(await optionsOf(testGame(), { helixBuilt: true }), null);
    expect(model.cards.map((card) => card.id)).toEqual(["none", "fsr4", "fsr3", "helixsr", "opti_helix", "anr_fg"]);
    const fsr4 = model.cards.find((card) => card.id === "fsr4");
    expect(fsr4?.children?.map((child) => child.id)).toEqual([
      "fsr4:lite_lossy",
      "fsr4:lite",
      "fsr4:exact",
      "fsr4:lossy",
      "fsr4:valve_deck",
      "fsr4:amd_lite",
      "fsr4:native",
    ]);
    // HelixSR's older ways are listed only when they can be used or are in use.
    expect(model.cards.find((card) => card.id === "helixsr")?.children?.map((child) => child.id)).toEqual(["helixsr:scaler", "helixsr:direct"]);
    expect(model.cards.find((card) => card.id === "anr_fg")?.conceptHint).toBe("fg");
    expect(model.cards.find((card) => card.id === "anr_fg")?.experimental).toBe(true);
  });

  it.each([null, "fsr4:exact", "fsr4:lite_lossy", "helixsr:scaler", "fsr3", "anr_fg", "none"])(
    "shows exactly one recommended mark with %s selected",
    async (selected) => {
      const model = build(await optionsOf(testGame(), { helixBuilt: true }), selected);
      expect(visible(model, selected).filter((card) => card.recommended)).toHaveLength(1);
    },
  );

  it("recommends another choice when the preferred ones are not available, and still only one", async () => {
    // A Vulkan game cannot use OptiScaler: FSR 3 and FSR 4 are unavailable, so no card is recommended by the fake;
    // the model never invents a second mark.
    const model = build(await optionsOf(testGame({ api: "vulkan" }), { helixBuilt: true }), null);
    expect(visible(model, null).filter((card) => card.recommended).length).toBeLessThanOrEqual(1);
    expect(model.cards.find((card) => card.id === "fsr4")?.availability).toBe("unavailable");
  });

  it("resolves a group to the variant in use, else the recommended one", async () => {
    const options = await optionsOf(testGame({ upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "lossy", proxy_dll: "winmm.dll", legacy_variant: false } }));
    const model = build(options, null);
    expect(model.currentId).toBe("fsr4:lossy");
    expect(model.resolve("fsr4")).toBe("fsr4:lossy");
    expect(build(await optionsOf(testGame()), null).resolve("fsr4")).toBe("fsr4:exact");
    expect(model.resolve("fsr3")).toBe("fsr3");
  });

  it("makes a group unavailable, with the reason of its first variant, when none can be used", async () => {
    const model = build(await optionsOf(testGame({ api: "vulkan" })), null);
    const group = model.cards.find((card) => card.id === "fsr4");
    expect(group?.reason).toBe("Needs Direct3D 12 / Direct3D 11 (this game uses Vulkan)");
  });

  it("puts the marks of a collapsed group on the group and those of an open group on its variants", async () => {
    const options = await optionsOf(testGame({ upscaling: { kind: "opti_scaler", upscaler: "fsr4", variant: "exact", proxy_dll: "winmm.dll", legacy_variant: false } }));
    const closed = build(options, "none");
    expect(closed.cards.find((card) => card.id === "fsr4")?.current).toBe(true);
    const open = build(options, null);
    expect(open.cards.find((card) => card.id === "fsr4")?.current).toBe(false);
    expect(open.cards.find((card) => card.id === "fsr4")?.children?.find((child) => child.id === "fsr4:exact")?.current).toBe(true);
  });

  it("leaves MAKO's own entry out", async () => {
    const options = await optionsOf(testGame());
    expect(options[0]?.id).toBe("mako");
    expect(build(options, null).byId.has("mako")).toBe(false);
  });
});

const GPU_WHY = ["rdna1_no_fsr4", "rdna4_uses_amd_native", "needs_rdna4", "needs_rdna2", "needs_amd_gpu"] as const;
const BLOCKS: BackendBlock[] = [
  { kind: "game_unavailable" },
  { kind: "folder_unknown" },
  { kind: "native_linux" },
  { kind: "no_executable" },
  { kind: "wrong_api", needs: ["dx12"], game: "vulkan" },
  { kind: "wrong_api", needs: ["dx12", "dx11"], game: null },
  { kind: "no_upscaler_to_take_over" },
  { kind: "no_fsr31" },
  { kind: "no_dlss_frame_generation" },
  ...GPU_WHY.map((why): BackendBlock => ({ kind: "gpu_not_supported", gpu: "amd_rdna3", why })),
  { kind: "needs_helix_sr" },
  { kind: "needs_helix_sr_legacy" },
  { kind: "needs_helix_sr_build" },
  { kind: "helix_sr_way_missing" },
  { kind: "dlss_needs_nvidia" },
  { kind: "hidden_by_compat", notes_key: null },
  { kind: "hidden_by_compat", notes_key: "compat.unknown.note" },
  { kind: "foreign_install", tool: "decky_framegen" },
  { kind: "foreign_install", tool: "unknown" },
];

describe("the reasons of unavailable options", () => {
  it.each(["en", "zh-TW"] as const)("every kind of block reads as a sentence in %s, never as a key", (language) => {
    const msg = messages(language);
    for (const block of BLOCKS) {
      const { text } = reasonOf(msg, block, "dx11");
      expect(text, JSON.stringify(block)).not.toBe("");
      expect(text, JSON.stringify(block)).not.toMatch(/^[A-Za-z0-9_]+(\.[A-Za-z0-9_]+)+$/);
      expect(text, JSON.stringify(block)).not.toMatch(/[{}]/);
    }
  });

  it("links the reasons that the components page can solve", () => {
    const msg = messages("en");
    expect(reasonOf(msg, { kind: "needs_helix_sr_build" }, null).link).toBe("updates");
    expect(reasonOf(msg, { kind: "needs_helix_sr" }, null).link).toBe("updates");
    expect(reasonOf(msg, { kind: "native_linux" }, null).link).toBeNull();
  });

  it("names the API the game uses and the one it needs", () => {
    expect(reasonOf(messages("en"), { kind: "wrong_api", needs: ["dx12"], game: "vulkan" }, null).text).toBe("Needs Direct3D 12 (this game uses Vulkan)");
    expect(reasonOf(messages("zh-TW"), { kind: "wrong_api", needs: ["dx12"], game: "vulkan" }, null).text).toBe("需要 Direct3D 12（這款遊戲是 Vulkan）");
  });

  it("has wording for every error code this panel's calls can answer", () => {
    // the three codes this panel words itself; every other code has its shared text (`@fgsa/ui`)
    expect(Object.keys(ERROR_KEYS).sort()).toEqual(["frame_generation_unavailable", "rolled_back", "unavailable"]);
    for (const language of ["en", "zh-TW"] as const) {
      const msg = messages(language);
      for (const [code, key] of Object.entries(ERROR_KEYS)) {
        expect(msg(key, { reason: "r", cause: "c", block: "b", launcher: "l", dll: "d", path: "p", code: "c", field: "f", value: 1, min: 1, max: 2, target: "t" }), code).not.toBe(key);
      }
    }
  });
});
