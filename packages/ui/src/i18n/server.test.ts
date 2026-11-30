// Every key the backend can send has a text in both languages: the error codes, the progress and
// log keys (both from the generated files), the backend ids, the HelixSR known issues and the
// frame generation setting labels; and the helpers word progress events and ids.

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { LOG_KEYS, PROGRESS_KEYS } from "../api/message-keys.generated";
import { en } from "./en";
import { enErrors } from "./errors.en";
import { enLabels } from "./labels.en";
import { enTasks } from "./tasks.en";
import { backendLabel, componentLabel, progressText } from "./server";
import { createTranslator } from "./translator";
import { zhTW } from "./zh-TW";

const dictionaries = { en: en as Record<string, string>, "zh-TW": zhTW as Record<string, string> };

/** The codes of `ErrorCode` in methods.generated.ts (a type, so it is read from the file). */
function errorCodes(): string[] {
  const generated = readFileSync(resolve(__dirname, "../api/methods.generated.ts"), "utf8");
  const block = /export type ErrorCode =([\s\S]*?);\n/.exec(generated)?.[1] ?? "";
  return [...block.matchAll(/"([a-z_0-9]+)"/g)].map((match) => match[1] as string);
}

/** Backend ids as `BackendId::as_str` writes them (crates/fgsa-service/src/combo.rs). */
const BACKEND_IDS = [
  "mako",
  "fsr4:exact",
  "fsr4:lossy",
  "fsr4:lite",
  "fsr4:lite_lossy",
  "fsr4:native",
  "fsr4:valve_deck",
  "fsr4:amd_lite",
  "fsr3",
  "opti_helix",
  "helixsr:scaler",
  "helixsr:direct",
  "helixsr:optiscaler",
  "helixsr:dlss",
  "anr_fg",
];

/** `HX_KNOWN_ISSUES` and `HX_KNOWN_ISSUE_3_4_0` (crates/fgsa-service/src/scaler_ops.rs). */
const KNOWN_ISSUES = [
  "menu_interpolated",
  "fast_camera_halo",
  "preset_k_overlay_freeze",
  "preset_k_deepreuse_hang",
  "fsr4_full_deepreuse_ghosting",
  "preset_k_foliage_sparkle",
  "hlx_dlss_crash_3_4_0",
];

/** The names `fg_label_key` maps HelixSR's frame generation settings to. */
const HX_FG_SETTINGS = ["quick_flow", "pause_in_menu", "multiplier", "dynamic", "target_fps", "max_generated_frames", "scene_change", "latency_pacing"];

describe.each(["en", "zh-TW"] as const)("backend keys in %s", (language) => {
  const dictionary = dictionaries[language];
  const missing = (keys: ReadonlyArray<string>) => keys.filter((key) => !dictionary[key]?.trim());

  it("every error code of ErrorCode, and the fallback", () => {
    const codes = errorCodes();
    expect(codes.length).toBeGreaterThan(50);
    expect(missing([...codes.map((code) => `error.${code}`), "error.fallback"])).toEqual([]);
  });

  it("every progress key and the generic one", () => {
    expect(PROGRESS_KEYS.length).toBeGreaterThan(30);
    expect(missing([...PROGRESS_KEYS, "progress.generic"])).toEqual([]);
  });

  it("every log key and the generic ones", () => {
    expect(LOG_KEYS.length).toBeGreaterThan(80);
    expect(missing([...LOG_KEYS, "log.generic.ok", "log.generic.failed"])).toEqual([]);
  });

  it("every backend id, known issue and frame generation setting label", () => {
    expect(missing(BACKEND_IDS.map((id) => `backend.${id}`))).toEqual([]);
    expect(missing(KNOWN_ISSUES.map((key) => `helixsr.known_issue.${key}`))).toEqual([]);
    expect(missing(HX_FG_SETTINGS.map((name) => `hx_fg.setting.${name}.label`))).toEqual([]);
  });
});

describe("the backend dictionaries", () => {
  it("define nothing the backend does not send (besides the fallbacks)", () => {
    const codes = new Set(errorCodes().map((code) => `error.${code}`));
    expect(Object.keys(enErrors).filter((key) => !codes.has(key) && key !== "error.fallback")).toEqual([]);
    const tasks = new Set<string>([...PROGRESS_KEYS, ...LOG_KEYS, "progress.generic", "log.generic.ok", "log.generic.failed"]);
    expect(Object.keys(enTasks).filter((key) => !tasks.has(key))).toEqual([]);
    const ids = new Set(BACKEND_IDS.map((id) => `backend.${id}`));
    expect(Object.keys(enLabels).filter((key) => key.startsWith("backend.") && !ids.has(key))).toEqual([]);
  });
});

describe("helpers", () => {
  const tr = createTranslator("en");
  const zh = createTranslator("zh-TW");

  it("word a progress event with its specific text, the item as a name", () => {
    expect(progressText(tr.td, tr.has, { text_key: "progress.scaler.repair.start" })).toBe("Repairing…");
    expect(progressText(tr.td, tr.has, { text_key: "progress.download", item: "mako-renderer" })).toBe("Downloading MAKO Renderer…");
    expect(progressText(zh.td, zh.has, { text_key: "progress.download", item: "optiscaler" })).toBe("正在下載 OptiScaler…");
    expect(progressText(tr.td, tr.has, { text_key: "progress.download", item: "something-new" })).toBe("Downloading something-new…");
  });

  it("fall back to the generic text for no event or an unknown key", () => {
    expect(progressText(tr.td, tr.has, null)).toBe("Working…");
    expect(progressText(tr.td, tr.has, { text_key: "progress.from.a.newer.build" })).toBe("Working…");
  });

  it("name backend ids and components, and keep an unknown one as it is", () => {
    expect(backendLabel(tr.td, tr.has, "fsr4:lite_lossy")).toBe("FSR 4.1 Lite Lossy");
    expect(backendLabel(zh.td, zh.has, "helixsr:direct")).toBe("HelixSR FSR 方式");
    expect(backendLabel(tr.td, tr.has, "fsr9:future")).toBe("fsr9:future");
    expect(componentLabel(tr.td, tr.has, "helixsr-legacy")).toBe("HelixSR 1.9.3");
  });
});
