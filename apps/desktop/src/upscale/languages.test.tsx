// The panel and its dialogs in both languages: no message key shows as text and nothing warns
// about a missing translation.

import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { emitEvent, fsr3Slot, makoSlot, renderPanel, setup, testGame, type Language } from "./testing";

const KEY_LIKE = /\b(?:upscale|mako|reason|dialog|action|plan|work|issue|banner|tag|concept|power|status|slot|common|foreign|launcher|setting|helixsr|hx_fg|progress|error)\.[A-Za-z_][A-Za-z0-9_]*/;

function noKeysOnScreen() {
  const text = document.body.textContent ?? "";
  expect(text.match(KEY_LIKE)?.[0] ?? null).toBeNull();
  expect(text).not.toMatch(/[{}]/);
}

afterEach(() => vi.restoreAllMocks());

describe.each(["en", "zh-TW"] as const)("in %s", (language: Language) => {
  it("renders a game with everything on, and its confirmation dialogs, with real texts", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const user = userEvent.setup();
    const state = setup(
      testGame({
        frame_generation: makoSlot,
        upscaling: { kind: "helix_sr", install: "scaler" },
        anti_cheat: ["easy_anti_cheat"],
        issues: ["files_replaced", "outdated"],
        badges: [{ kind: "shortcut", source: "steam:700", write_target: true, flatpak: false }],
      }),
      { helixBuilt: true, lossless: true },
    );
    renderPanel(state, language);
    await screen.findByTestId("upscale-hxfg");
    await screen.findByRole("slider", { name: /FPS/ }).catch(() => screen.findAllByRole("radio"));
    noKeysOnScreen();

    // HelixSR frame generation on, next to MAKO: the warning reads properly too.
    const section = screen.getByTestId("upscale-hxfg");
    await user.click(within(section).getAllByRole("switch")[0] as HTMLElement);
    await screen.findByTestId("upscale-hxfg-combo");
    noKeysOnScreen();

    // Every dialog of the sequence: download, Lossy warning, anti-cheat, Steam.
    const fsr4 = (await screen.findAllByRole("radio")).find((radio) => radio.getAttribute("data-fgsa-option") === "fsr4") as HTMLElement;
    await user.click(fsr4);
    await user.click(document.querySelector<HTMLElement>('[data-fgsa-option="fsr4:lossy"]') as HTMLElement);
    const bar = await screen.findByRole("region", { name: language === "en" ? "Planned change" : "預計的變更" });
    noKeysOnScreen();
    const buttons = within(bar).getAllByRole("button");
    await user.click(buttons[buttons.length - 1] as HTMLElement);
    for (let step = 0; step < 4; step += 1) {
      const dialog = await screen.findByRole(step === 2 ? "alertdialog" : "dialog");
      noKeysOnScreen();
      const actions = within(dialog).getAllByRole("button").filter((button) => !button.classList.contains("fgsa-dialog__close"));
      // The last button is the action that goes on (Escape and Cancel are the other ways out).
      await user.click(actions[actions.length - 1] as HTMLElement);
      if (step === 3) break;
    }
    expect(warn.mock.calls.filter((call) => /missing|not found|key/i.test(String(call[0])))).toEqual([]);
  });

  it("renders the states around the list: running, live status, errors, removal", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const user = userEvent.setup();
    const state = setup(testGame({ running: true, upscaling: { kind: "anr_fg", proxy_dll: "dxgi.dll" }, frame_generation: makoSlot, issues: ["no_backup"] }), { lossless: false });
    renderPanel(state, language);
    await screen.findByTestId("upscale-running");
    await screen.findByRole("radio", { name: /ANR FG/ });
    emitEvent(state, {
      type: "runtime",
      mako: [],
      upscaler: [
        {
          game: "steam:700",
          backend: "anr_fg",
          status: {
            headline: { kind: "running_without" },
            tone: "warning",
            lines: [
              { kind: { kind: "dlss_loader" }, active: false },
              { kind: { kind: "helix_sr_scaler", name: "dxgi.dll" }, active: true },
              { kind: { kind: "wave_size", lanes: 64 }, active: true },
            ],
            notes: [
              { kind: "wave32", suggest_wave_size: 64 },
              { kind: "log_problem", problem: { kind: "red_frame", line: "frame 12 is red" } },
              { kind: "issue", issue: "game_updated" },
            ],
            pids: [1],
          },
        },
      ],
    });
    await screen.findByTestId("upscale-live");
    noKeysOnScreen();
    await user.click(await screen.findByRole("radio", { name: /^(None|不使用)/ }).catch(() => screen.getAllByRole("radio")[0] as HTMLElement));
    noKeysOnScreen();
    expect(warn.mock.calls.filter((call) => /missing|not found|key/i.test(String(call[0])))).toEqual([]);
  });

  it("renders the removal flow and the MAKO states with real texts", async () => {
    const user = userEvent.setup();
    const state = setup(testGame({ upscaling: fsr3Slot, frame_generation: { kind: "wrapper_without_profile" } }), { makoInstalled: false });
    renderPanel(state, language);
    await screen.findByTestId("upscale-import");
    noKeysOnScreen();
    await user.click(document.querySelector<HTMLElement>('[data-fgsa-option="none"]') as HTMLElement);
    const bar = await screen.findByRole("region", { name: language === "en" ? "Planned change" : "預計的變更" });
    const buttons = within(bar).getAllByRole("button");
    await user.click(buttons[buttons.length - 1] as HTMLElement);
    await screen.findByRole("alertdialog");
    noKeysOnScreen();
  });
});
