// Every text key this area's code names exists in both languages, and dynamic keys have every value.

import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { dictionaries } from "@fgsa/ui";
import { messagesEn, messagesZhTW } from "../messages";

const here = __dirname;
const sources = [...readdirSync(here), ...readdirSync(join(here, "../pages")).map((name) => `../pages/${name}`)]
  .filter((name) => /\.(ts|tsx)$/.test(name) && !/\.test\./.test(name) && !name.includes("testkit"))
  .map((name) => readFileSync(join(here, name), "utf8"))
  .join("\n");

const PREFIX = /^(updates|firstrun)\./;

function has(key: string): { en: boolean; zh: boolean } {
  const ui = dictionaries as unknown as Record<string, Record<string, string>>;
  return {
    en: key in messagesEn || key in (ui.en ?? {}),
    zh: key in messagesZhTW || key in (ui["zh-TW"] ?? {}),
  };
}

describe("the area's texts", () => {
  it("defines every literal key the code uses, in both languages", () => {
    const keys = new Set([...sources.matchAll(/"((?:updates|firstrun)\.[A-Za-z0-9_.]+)"/g)].map((match) => match[1] ?? ""));
    expect(keys.size).toBeGreaterThan(100);
    const missing = [...keys].filter((key) => PREFIX.test(key) && (!has(key).en || !has(key).zh));
    expect(missing).toEqual([]);
  });

  it("defines every value of the keys built at run time", () => {
    const families: Record<string, string[]> = {
      "firstrun.state.": ["waiting", "running", "done", "failed", "discarded"],
      "firstrun.step.": ["welcome", "scan", "missing", "install", "done"],
      "firstrun.tool.": ["mako_assistant", "scaler_assistant"],
      "updates.all.phase.": ["components", "mako", "games"],
      "updates.all.reason.": ["game_running", "needs_confirmation", "game_unavailable", "unknown_game", "needs_download", "rolled_back", "launch", "engine", "download", "state", "unavailable", "other"],
      "updates.helix.layout.": ["legacy", "modern", "ngx"],
      "updates.helix.outcome.": ["up_to_date", "built", "hlx_not_built", "preset_k_not_built", "incomplete"],
      "updates.helix.problem.": ["not_helix_sr", "too_old", "not_built"],
      "updates.helix.problemBody.": ["not_helix_sr", "too_old", "not_built"],
      "updates.mako.config.": ["missing", "default_profile_present", "default_profile_absent", "unreadable"],
      "updates.mako.initial.": ["created", "already_exists", "validator_missing", "validator_failed", "rejected", "write_failed"],
      "updates.mako.kind.": ["native", "system_package", "decky_mako", "decky_multi_frame_gen", "decky_unknown", "none"],
      "updates.mako.plugin.": ["mako_decky", "decky_multi_frame_gen", "unknown"],
      "updates.mako.stage.": ["start", "download", "install", "configure"],
    };
    const missing: string[] = [];
    for (const [prefix, values] of Object.entries(families)) {
      for (const value of values) {
        const key = `${prefix}${value}`;
        if (!has(key).en || !has(key).zh) missing.push(key);
      }
    }
    expect(missing).toEqual([]);
  });

  it("does not repeat a key that @fgsa/ui already has", () => {
    const ui = dictionaries as unknown as Record<string, Record<string, string>>;
    const clashes = Object.keys(messagesEn).filter((key) => PREFIX.test(key) && key in (ui.en ?? {}));
    expect(clashes).toEqual([]);
  });
});
