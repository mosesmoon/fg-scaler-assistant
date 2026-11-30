// Development harness: renders the panel the way the expanded game card will, on the fake backend
// of this area. Open `/src/upscale/harness.html?scenario=mockup` in `npm run dev -w fgsa-desktop`.
// It is outside the app's build and only used to look at the panel and to take screenshots.

import { useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { api, I18nProvider, ThemeProvider, type ThemePreference } from "@fgsa/ui";
import "@fgsa/ui/fonts.css";
import "@fgsa/ui/theme.css";
import "../app.css";
import { ClientProvider } from "../client";
import { createDevTransport, fixtureGame } from "../dev-fixture";
import { UpscalePanel } from "../panels/UpscalePanel";
import { RouterProvider } from "../router";
import { createFakeUpscale, type FakeUpscaleOptions } from "./fakeBackend";

const query = new URLSearchParams(window.location.search);
const scenario = query.get("scenario") ?? "mockup";
const language = query.get("lang") === "zh-TW" ? "zh-TW" : "en";
const theme = (query.get("theme") ?? "dark") as ThemePreference;
const width = query.get("width") ? Number(query.get("width")) : "100%";

const MAKO_SLOT: api.GameDto["frame_generation"] = {
  kind: "mako",
  profile: "lantern-run",
  summary: { model: "mako_fg", adaptive: true, multiplier: 2, max_multiplier: 3, target_fps: 90, paused: false },
};
const FSR3_SLOT: api.GameDto["upscaling"] = { kind: "opti_scaler", upscaler: "fsr3", variant: null, proxy_dll: "winmm.dll", legacy_variant: false };

interface Scenario {
  game: api.GameDto;
  options: FakeUpscaleOptions;
}

function scenarioOf(name: string): Scenario {
  const base = fixtureGame("steam:900001", "Lantern Run", {
    api: "dx12",
    builtin_upscalers: ["dlss", "fsr31"],
    dlss_frame_generation: true,
    folder: "/games/Lantern Run",
  });
  switch (name) {
    case "fresh":
      return { game: base, options: {} };
    case "anticheat":
      return { game: { ...base, anti_cheat: ["easy_anti_cheat"] }, options: { lossless: true } };
    case "steam":
      return { game: { ...base, badges: [{ kind: "shortcut", source: "steam:900001", write_target: true, flatpak: false }] }, options: {} };
    case "helix":
      return {
        game: { ...base, frame_generation: MAKO_SLOT, mako_managed: true, upscaling: { kind: "helix_sr", install: "scaler" } },
        options: { helixBuilt: true, lossless: true },
      };
    case "anr":
      return { game: { ...base, frame_generation: MAKO_SLOT, mako_managed: true, upscaling: { kind: "anr_fg", proxy_dll: "dxgi.dll" } }, options: {} };
    case "repair":
      return {
        game: { ...base, upscaling: FSR3_SLOT, issues: ["files_replaced", "launch_option_missing"], status: { kind: "update_available", reason: "newer_component" } },
        options: {},
      };
    case "nomako":
      return { game: base, options: { makoInstalled: false } };
    default:
      return { game: { ...base, frame_generation: MAKO_SLOT, mako_managed: true, upscaling: FSR3_SLOT }, options: {} };
  }
}

function Harness() {
  const initial = scenarioOf(scenario);
  const [game, setGame] = useState<api.GameDto>({ ...initial.game, running: query.get("run") === "1" || initial.game.running });
  const [state] = useState(() => {
    const transport = createDevTransport({ scanDelayMs: 0, games: [initial.game] });
    const fake = createFakeUpscale({ transport, games: [initial.game] }, initial.options);
    Object.assign(transport.handlers, fake.handlers, fake.support);
    return { transport, fake };
  });

  const onChanged = useCallback(() => {
    const current = state.fake.stateOf(initial.game.id);
    setGame((previous) => ({
      ...previous,
      frame_generation: current.mako ? MAKO_SLOT : { kind: "off" },
    }));
  }, [state, initial.game.id]);

  // Open the states the screenshots need: select a card, press the plan bar's main button.
  useEffect(() => {
    const select = query.get("select");
    if (!select) return undefined;
    const timer = setTimeout(() => {
      const group = select.startsWith("fsr4:") ? "fsr4" : select.startsWith("helixsr:") ? "helixsr" : null;
      if (group) document.querySelector<HTMLElement>(`[data-fgsa-option="${group}"]`)?.click();
      setTimeout(() => {
        document.querySelector<HTMLElement>(`[data-fgsa-option="${select}"]`)?.click();
        if (query.get("confirm") === "1") {
          setTimeout(() => {
            const buttons = document.querySelectorAll<HTMLElement>(".fgsa-plan__buttons button");
            buttons[buttons.length - 1]?.click();
          }, 400);
        }
      }, 150);
    }, 400);
    return () => clearTimeout(timer);
  }, []);

  return (
    <ClientProvider transport={state.transport}>
      <I18nProvider language={language}>
        <ThemeProvider theme={theme} backdrop>
          <RouterProvider firstRun={false}>
            <main style={{ boxSizing: "border-box", width, margin: "0 auto", padding: 16 }}>
              <UpscalePanel game={game} onChanged={onChanged} />
            </main>
          </RouterProvider>
        </ThemeProvider>
      </I18nProvider>
    </ClientProvider>
  );
}

const container = document.getElementById("root");
if (container) createRoot(container).render(<Harness />);
