// Every message key the details and logs panels use has a text in both languages.

import { describe, expect, it } from "vitest";
import { en, zhTW } from "@fgsa/ui";
import detailsEn from "../i18n/details.en";
import detailsZh from "../i18n/details.zh-TW";
import logsEn from "../i18n/logs.en";
import logsZh from "../i18n/logs.zh-TW";

const sources = {
  ...import.meta.glob("./*.tsx", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob("../panels/DetailsPanel.tsx", { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob("../panels/LogsPanel.tsx", { query: "?raw", import: "default", eager: true }),
} as Record<string, string>;

const own = (key: string) => key.startsWith("details.") || key.startsWith("logs.");
const ui = new Set([...Object.keys(en), ...Object.keys(zhTW)]);
const dictionaries = { en: { ...detailsEn, ...logsEn } as Record<string, string>, zh: { ...detailsZh, ...logsZh } as Record<string, string> };

const literalKeys = (): string[] => {
  const keys = new Set<string>();
  for (const [file, text] of Object.entries(sources)) {
    if (file.endsWith(".test.tsx") || file.endsWith("testkit.tsx") || file.endsWith("harness.tsx")) continue;
    for (const match of text.matchAll(/msg\(\s*"([a-zA-Z0-9_.:-]+)"/g)) keys.add(match[1] as string);
  }
  return [...keys];
};

/** The keys that are built from an enum at run time. */
const families: Record<string, string[]> = {
  "details.anticheat.": ["easy_anti_cheat", "battl_eye", "game_guard", "xigncode3", "equ8", "anti_cheat_expert", "ea_javelin", "punk_buster", "denuvo_anti_cheat", "mhyprot", "net_ease"],
  "details.apiName.": ["dx12", "dx11", "vulkan"],
  "details.platformName.": ["windows", "linux", "other", "unknown"],
  "details.folderOrigin.": ["launcher", "shortcut_exe", "shortcut_start_dir", "manual", "unknown"],
  "details.foreignKind.": ["opti_scaler", "helix_sr_drop_in", "helix_sr_scaler", "opti_helix", "anr_fg", "fsr4_injector", "unknown"],
  "details.launchKind.": ["steam_launch_options", "shortcut_launch_options", "heroic_config", "lutris_config"],
  "details.leftover.": ["stale_backup", "backup_differs", "backup_needs_restore", "empty_folder", "log", "orphaned_proxy", "orphaned_proxy_with_backup", "orphaned_proxy_with_config", "config_file", "tool_script", "previous_state_archive"],
  "details.opti.reason.": ["user", "installed", "listed", "vulkan", "taken", "default"],
  "details.opti.hint.": ["dxgi", "winmm", "version", "dbghelp", "winhttp", "wininet", "optiscaler"],
  "details.recording.": ["offHelp", "burstHelp", "ringHelp"],
  "details.danger.state.": ["todo", "running", "done", "failed", "skipped"],
  "details.hx.value.": ["off", "nvidia", "rcas", "auto", "on", "lanczos", "easu", "64", "32", "exact", "1:2", "1:4", "full", "fast"],
  "details.hx.Sharpening.": ["Sharpener", "Sharpness", "UseGameSlider"],
  "details.hx.Upscaling.": ["Int8", "UpscaleFilter", "DeepReuse", "NetworkResolution"],
  "details.hx.Compatibility.": ["WaveSize"],
};

describe("messages of the details and logs areas", () => {
  it("define every key the code uses, in both languages, unless @fgsa/ui has it", () => {
    const keys = literalKeys().filter(own);
    expect(keys.length).toBeGreaterThan(80);
    const missing: string[] = [];
    for (const key of keys) {
      if (ui.has(key)) continue;
      if (!(key in dictionaries.en)) missing.push(`en: ${key}`);
      if (!(key in dictionaries.zh)) missing.push(`zh-TW: ${key}`);
    }
    expect(missing).toEqual([]);
  });

  it("define the keys built from the backend's enums", () => {
    const missing: string[] = [];
    for (const [prefix, values] of Object.entries(families)) {
      for (const value of values) {
        const key = prefix + value;
        if (!(key in dictionaries.en)) missing.push(`en: ${key}`);
        if (!(key in dictionaries.zh)) missing.push(`zh-TW: ${key}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it("do not repeat a key of @fgsa/ui or an unrelated area", () => {
    const repeated = Object.keys(dictionaries.en).filter((key) => ui.has(key));
    expect(repeated).toEqual([]);
    expect(Object.keys(detailsEn).every((key) => key.startsWith("details."))).toBe(true);
    expect(Object.keys(logsEn).every((key) => key.startsWith("logs."))).toBe(true);
  });

  it("have a help line for every HelixSR setting that has a label", () => {
    for (const key of Object.keys(detailsEn).filter((name) => /^details\.hx\.[A-Z][A-Za-z]+\.[A-Za-z0-9]+$/.test(name))) {
      expect(detailsEn).toHaveProperty(`${key}.help`);
      expect(detailsZh).toHaveProperty(`${key}.help`);
    }
  });
});
