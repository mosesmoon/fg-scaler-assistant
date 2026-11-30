import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { api, dictionaries } from "@fgsa/ui";
import { describe, expect, it } from "vitest";
import { errorText, hasMessage, own, setLanguagePreference, steamLanguageStore, translate, effectiveLanguage, languagePreferenceStore } from "./index";

// vitest runs with apps/decky as the working directory.
const srcDir = join(process.cwd(), "src");

/** `{name}` placeholders and `{count, plural, ...}` variables of a text. */
function placeholders(text: string): string[] {
  const names = new Set<string>();
  for (const match of text.matchAll(/\{(\w+)(?:,|\})/g)) if (match[1]) names.add(match[1]);
  return [...names].sort();
}

function sources(dir: string): string[] {
  const files: string[] = [];
  for (const entry of readdirSync(dir)) {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) files.push(...sources(path));
    else if (/\.(ts|tsx)$/.test(entry) && !/\.test\.tsx?$/.test(entry) && !path.includes("/test/") && !path.includes("/i18n/decky.")) files.push(path);
  }
  return files;
}

describe("the two languages", () => {
  const en = own.en;
  const zh = own["zh-TW"];

  it("have exactly the same keys", () => {
    expect(Object.keys(zh).sort()).toEqual(Object.keys(en).sort());
  });

  it("use the same {placeholders} in every text", () => {
    for (const key of Object.keys(en)) {
      expect(placeholders(zh[key] ?? ""), key).toEqual(placeholders(en[key] ?? ""));
    }
  });

  it("have no empty text", () => {
    for (const language of [en, zh]) for (const [key, text] of Object.entries(language)) expect(text.trim(), key).not.toBe("");
  });

  it("do not redefine a key that @fgsa/ui has", () => {
    for (const key of Object.keys(en)) {
      expect(dictionaries.en[key], key).toBeUndefined();
      expect(dictionaries["zh-TW"][key], key).toBeUndefined();
    }
  });

  it("use Taiwan wording: 補幀 and 升頻, never 影格生成 or simplified forms of the key terms", () => {
    const text = Object.values(zh).join("\n");
    expect(text).not.toContain("影格生成");
    expect(text).not.toContain("补帧");
    expect(text).not.toContain("升频");
  });
});

describe("every text the code asks for exists", () => {
  it("for each literal key in the source", () => {
    const missing: string[] = [];
    let checked = 0;
    const pattern = /\b(?:msg|t|translate)\(\s*"([a-z][A-Za-z0-9_.-]*)"|"(decky\.[A-Za-z0-9_.-]+)"/g;
    for (const file of sources(srcDir)) {
      const text = readFileSync(file, "utf-8");
      for (const match of text.matchAll(pattern)) {
        const key = match[1] ?? match[2];
        if (!key || !key.includes(".")) continue;
        checked += 1;
        for (const language of ["en", "zh-TW"] as const) if (!hasMessage(key, language)) missing.push(`${file.slice(srcDir.length + 1)}: ${key} (${language})`);
      }
    }
    expect(checked).toBeGreaterThan(100);
    expect(missing).toEqual([]);
  });

  it("for every error code the backend has, in both languages", () => {
    const generated = readFileSync(join(process.cwd(), "..", "..", "packages", "ui", "src", "api", "methods.generated.ts"), "utf-8");
    const block = /export type ErrorCode =([\s\S]*?);\n/.exec(generated)?.[1] ?? "";
    const codes = [...block.matchAll(/"([a-z_]+)"/g)].map((match) => match[1] as string);
    expect(codes.length).toBeGreaterThan(50);
    for (const code of [...codes, "backend_unavailable"]) {
      for (const language of ["en", "zh-TW"] as const) expect(hasMessage(`error.${code}`, language), `error.${code} ${language}`).toBe(true);
    }
  });

  it("for the dynamic families: backend names, families, API names, GPU reasons, plan titles, anti-cheat vendors", () => {
    const ids = ["mako", "fsr4_exact", "fsr4_lossy", "fsr4_lite", "fsr4_lite_lossy", "fsr4_native", "fsr4_valve_deck", "fsr4_amd_lite", "fsr3", "opti_helix", "helixsr_scaler", "helixsr_direct", "helixsr_optiscaler", "helixsr_dlss", "anr_fg"];
    const keys = [
      ...ids.map((id) => `backend.${id.replace(/^(fsr4|helixsr)_/, "$1:")}`),
      ...["fsr4", "fsr3", "helixsr", "opti_helix", "anr_fg"].map((family) => `decky.family.${family}`),
      ...["dx12", "dx11", "vulkan"].map((name) => `decky.api.${name}`),
      ...["rdna1_no_fsr4", "rdna4_uses_amd_native", "needs_rdna4", "needs_rdna2", "needs_amd_gpu"].map((why) => `decky.gpu.${why}`),
      ...["needs_helix_sr", "needs_helix_sr_legacy", "helix_sr_way_missing", "dlss_needs_nvidia", "hidden_by_compat", "foreign_install"].map((kind) => `decky.block.${kind}`),
      ...["install", "switch", "update"].flatMap((kind) => [`decky.plan.title.${kind}`, `decky.plan.ok.${kind}`]),
      ...["no_write_target", "steam_not_found", "dll_conflict", "write_failed"].map((kind) => `decky.launchFailure.${kind}`),
      ...["easy_anti_cheat", "battl_eye", "game_guard", "xigncode3", "equ8", "anti_cheat_expert", "ea_javelin", "punk_buster", "denuvo_anti_cheat", "mhyprot", "net_ease"].map((vendor) => `decky.anticheat.${vendor}`),
      ...["auto", "rx7000", "rx6000", "igpu_rdna2", "igpu_rdna3", "native", "dgpu", "igpu"].map((pack) => `decky.fsr4pack.${pack}`),
      ...["steam", "zh-TW", "en"].map((language) => `decky.language.${language}`),
      ...["host_architecture", "flatpak_steam", "system_package", "python_unavailable"].map((reason) => `decky.remotePlay.${reason}`),
      ...["mako-renderer", "anr-fg", "optiscaler", "optiscaler-nightly", "fsr4-dll", "fsr4-valve-deck", "helixsr"].map((name) => `component.${name}`),
      ...["release", "python", "numpy", "dxc", "build", "done"].map((stage) => `progress.helixsr.${stage}`),
      ...["fsr4_lossy_r2", "fsr4_lite_lossy"].map((key) => `decky.warning.${key}.name`),
    ];
    for (const key of keys) for (const language of ["en", "zh-TW"] as const) expect(hasMessage(key, language), `${key} ${language}`).toBe(true);
  });

  it("for the @fgsa/ui labels of the backend's own keys the panel shows (settings, power sets, upscaler hints)", () => {
    for (const key of ["setting.adaptive.option.true", "setting.mako_fg_mode.option.balanced", "power.handheld", "upscale.hint.selectDlss", "upscaleBlock.native_linux", "foreign.decky_framegen", "issue.files_replaced", "updateReason.newer_component", "unavailable.not_installed"]) {
      expect(hasMessage(key, "en"), key).toBe(true);
      expect(hasMessage(key, "zh-TW"), key).toBe(true);
    }
  });
});

describe("translating", () => {
  it("fills placeholders and plurals", () => {
    expect(translate("decky.plan.download", { count: 2, size: "9 MB" }, "en")).toBe("Download 2 files (9 MB)");
    expect(translate("decky.plan.download", { count: 1, size: "9 MB" }, "en")).toBe("Download 1 file (9 MB)");
    expect(translate("decky.plan.download", { count: 2, size: "9 MB" }, "zh-TW")).toBe("下載 2 個檔案（9 MB）");
  });

  it("falls back from the panel's files to @fgsa/ui and then to the key itself", () => {
    expect(translate("action.cancel", undefined, "en")).toBe("Cancel");
    expect(translate("no.such.key", undefined, "en")).toBe("no.such.key");
  });

  it("follows Steam's language by default and the chosen language when there is one", () => {
    steamLanguageStore.set("zh-TW");
    languagePreferenceStore.set("steam");
    expect(effectiveLanguage()).toBe("zh-TW");
    setLanguagePreference("en");
    expect(effectiveLanguage()).toBe("en");
    expect(localStorage.getItem("fgsa:language")).toBe("en");
    setLanguagePreference("steam");
    expect(localStorage.getItem("fgsa:language")).toBeNull();
    expect(effectiveLanguage()).toBe("zh-TW");
  });
});

describe("error messages", () => {
  const error = (code: string, params: Record<string, unknown> = {}) => new api.RpcCallError({ code, params, message_key: `error.${code}` }, "x");

  it("come from the message_key with the params as placeholders", () => {
    expect(errorText(error("launcher_must_close", { launcher: "heroic" }), "en")).toBe("Heroic has to be closed first.");
    expect(errorText(error("launcher_must_close", { launcher: "heroic" }), "zh-TW")).toContain("Heroic");
    expect(errorText(error("not_found", { kind: "game", id: "steam:1" }), "en")).toBe("game steam:1 was not found.");
  });

  it("never offer to close Steam", () => {
    expect(errorText(error("steam_must_close"), "en")).toContain("desktop app");
    expect(errorText(error("steam_must_close"), "zh-TW")).toContain("桌面版");
    expect(errorText(error("steam_must_close"), "en").toLowerCase()).not.toContain("close steam and");
  });

  it("read as the code when the key has no text", () => {
    expect(errorText(error("from_a_newer_build"), "en")).toBe("Something went wrong (from_a_newer_build)");
  });

  it("accept anything a call can reject with", () => {
    expect(errorText(new Error("boom"), "en")).toBe("An internal error occurred.");
  });
});
