import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { detectLanguage, matchLanguage } from "./detect";
import { en } from "./en";
import { I18nProvider, useI18n, useT } from "./I18nProvider";
import { createTranslator } from "./translator";
import { format } from "./translate";
import { zhTW } from "./zh-TW";

describe("dictionaries", () => {
  it("have exactly the same key set", () => {
    const enKeys = Object.keys(en).sort();
    const zhKeys = Object.keys(zhTW).sort();
    expect(zhKeys.filter((k) => !enKeys.includes(k))).toEqual([]);
    expect(enKeys.filter((k) => !zhKeys.includes(k))).toEqual([]);
    expect(zhKeys).toEqual(enKeys);
  });

  it("have no empty values and use the same placeholders in both languages", () => {
    const placeholders = (s: string) => [...s.matchAll(/\{(\w+)[,}]/g)].map((m) => m[1]).sort();
    for (const [key, value] of Object.entries(en)) {
      expect(value, key).not.toBe("");
      const zh = (zhTW as Record<string, string>)[key] as string;
      expect(zh, key).not.toBe("");
      expect(placeholders(zh), `placeholders of ${key}`).toEqual(placeholders(value));
    }
  });

  it("contain the backend-supplied setting and shader keys", () => {
    for (const key of [
      "setting.multiplier.label",
      "setting.multiplier.desc",
      "setting.section.fg.label",
      "setting.scaling_method.option.ls1-performance",
      "setting.adaptive.option.true",
      "shader.vibrance.label",
      "shader.vibrance.param.VibranceRGBBalance.label",
      "shader.nostalgia.param.Nostalgia_color_15.label",
    ]) {
      expect(en).toHaveProperty([key]);
      expect(zhTW).toHaveProperty([key]);
    }
  });

  it("uses Taiwan wording for the core product terms", () => {
    expect(zhTW["slot.fg"]).toBe("補幀");
    expect(zhTW["slot.sr"]).toBe("升頻");
    expect(zhTW["app.name"]).toBe("FG-Scaler 助手");
    const all = Object.values(zhTW).join("\n");
    for (const mainland of ["视", "设置", "配置文件", "显卡", "帧率", "补帧", "超分"]) {
      expect(all.includes(mainland), mainland).toBe(false);
    }
  });
});

describe("format", () => {
  it("interpolates {name} placeholders", () => {
    expect(format("Hello {name}", { name: "Ada" }, "en")).toBe("Hello Ada");
    expect(format("{a}{b}", { a: 1, b: 2 }, "en")).toBe("12");
  });

  it("leaves unknown placeholders visible", () => {
    expect(format("Hello {name}", {}, "en")).toBe("Hello {name}");
  });

  it("selects plurals with # and exact matches", () => {
    const m = "{count, plural, =0 {No games} one {# game} other {# games}}";
    expect(format(m, { count: 0 }, "en")).toBe("No games");
    expect(format(m, { count: 1 }, "en")).toBe("1 game");
    expect(format(m, { count: 5 }, "en")).toBe("5 games");
  });

  it("supports placeholders inside plural branches and text around them", () => {
    const m = "{n, plural, one {{who} has # file} other {{who} has # files}}.";
    expect(format(m, { n: 2, who: "Bo" }, "en")).toBe("Bo has 2 files.");
  });

  it("uses a single plural form for Chinese", () => {
    const m = "{count, plural, one {# 款} other {# 款遊戲}}";
    expect(format(m, { count: 1 }, "zh-TW")).toBe("1 款遊戲");
  });
});

describe("createTranslator", () => {
  it("translates and interpolates real keys in both languages", () => {
    expect(createTranslator("en").t("topbar.updateAll", { count: 3 })).toBe("Update all (3)");
    expect(createTranslator("zh-TW").t("topbar.updateAll", { count: 3 })).toBe("全部更新（3）");
    expect(createTranslator("en").t("banner.foreign", { count: 1 })).toBe("1 game is installed by another tool");
    expect(createTranslator("en").t("banner.foreign", { count: 4 })).toBe("4 games are installed by other tools");
  });

  it("falls back to English for a missing key and reports it once", () => {
    const onMissingKey = vi.fn();
    const tr = createTranslator("zh-TW", { onMissingKey });
    // "setting.zz" exists nowhere: the key itself comes back.
    expect(tr.td("setting.zz.label")).toBe("setting.zz.label");
    expect(tr.td("setting.zz.label")).toBe("setting.zz.label");
    expect(onMissingKey).toHaveBeenCalledTimes(1);
    expect(onMissingKey).toHaveBeenCalledWith("setting.zz.label", "zh-TW");
  });

  it("falls back to the English text when only the other language has the key", () => {
    // Simulate a gap in zh-TW by asking for a key present in English only.
    const onMissingKey = vi.fn();
    const tr = createTranslator("zh-TW", { onMissingKey });
    const dictionary = zhTW as Record<string, string>;
    const saved = dictionary["action.cancel"];
    delete dictionary["action.cancel"];
    try {
      expect(tr.t("action.cancel")).toBe("Cancel");
      expect(onMissingKey).toHaveBeenCalledWith("action.cancel", "zh-TW");
    } finally {
      dictionary["action.cancel"] = saved as string;
    }
  });

  it("warns on the console in development by default", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    createTranslator("en").td("no.such.key");
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
  });

  it("has() looks only at the language itself", () => {
    const tr = createTranslator("zh-TW");
    expect(tr.has("slot.fg")).toBe(true);
    expect(tr.has("nope")).toBe(false);
  });
});

describe("language detection", () => {
  it.each([
    ["zh-TW", "zh-TW"],
    ["zh_TW", "zh-TW"],
    ["zh_TW.UTF-8", "zh-TW"],
    ["zh-Hant", "zh-TW"],
    ["zh-Hant-TW", "zh-TW"],
    ["zh-HK", "zh-TW"],
    ["zh-MO", "zh-TW"],
    ["ZH-tw", "zh-TW"],
    ["en", "en"],
    ["en-US", "en"],
    ["en_GB", "en"],
    ["fr-FR", "en"],
    ["ja", "en"],
    ["zh-CN", "en"],
    ["zh-Hans", "en"],
    ["", "en"],
  ])("%s -> %s", (tag, expected) => {
    expect(detectLanguage(tag)).toBe(expected);
  });

  it("takes the first supported language of a list", () => {
    expect(detectLanguage(["fr", "zh-Hant-HK", "en"])).toBe("zh-TW");
    expect(detectLanguage(["de", "es"])).toBe("en");
    expect(detectLanguage([])).toBe("en");
  });

  it("matchLanguage returns undefined for unsupported tags", () => {
    expect(matchLanguage("de")).toBeUndefined();
    expect(matchLanguage(null)).toBeUndefined();
  });
});

describe("I18nProvider", () => {
  function Probe() {
    const t = useT();
    const { language } = useI18n();
    return (
      <p>
        {language}:{t("slot.fg")}
      </p>
    );
  }

  it("speaks English without a provider", () => {
    render(<Probe />);
    expect(screen.getByText("en:Frame gen")).toBeInTheDocument();
  });

  it("switches language through the provider", () => {
    const { rerender } = render(
      <I18nProvider language="zh-TW">
        <Probe />
      </I18nProvider>,
    );
    expect(screen.getByText("zh-TW:補幀")).toBeInTheDocument();
    rerender(
      <I18nProvider language="en">
        <Probe />
      </I18nProvider>,
    );
    expect(screen.getByText("en:Frame gen")).toBeInTheDocument();
  });
});
