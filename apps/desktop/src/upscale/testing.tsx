// Helpers for the tests of the upscaling panel (not part of the app).

import type { ReactNode } from "react";
import { act, render } from "@testing-library/react";
import { vi, type Mock } from "vitest";
import { api, I18nProvider, ThemeProvider } from "@fgsa/ui";
import { ClientProvider } from "../client";
import { createDevTransport, fixtureGame } from "../dev-fixture";
import { UpscalePanel } from "../panels/UpscalePanel";
import { RouterProvider } from "../router";
import { createFakeUpscale, type FakeUpscale, type FakeUpscaleOptions } from "./fakeBackend";

export type Language = "en" | "zh-TW";

/** A game of the tests: Direct3D 12, DLSS and DLSS frame generation, nothing installed. */
export function testGame(overrides: Partial<api.GameDto> = {}, id = "steam:700"): api.GameDto {
  return fixtureGame(id, "Lantern Run", {
    api: "dx12",
    builtin_upscalers: ["dlss", "fsr31"],
    dlss_frame_generation: true,
    folder: "/games/Lantern Run",
    ...overrides,
  });
}

/** A game with MAKO on. */
export const makoSlot: api.GameDto["frame_generation"] = {
  kind: "mako",
  profile: "lantern-run",
  summary: { model: "mako_fg", adaptive: false, multiplier: 2, max_multiplier: 3, target_fps: 90, paused: false },
};

/** An OptiScaler FSR 3 install in the card's slot. */
export const fsr3Slot: api.GameDto["upscaling"] = { kind: "opti_scaler", upscaler: "fsr3", variant: null, proxy_dll: "winmm.dll", legacy_variant: false };

export interface Setup {
  transport: api.MockTransport;
  fake: FakeUpscale;
  game: api.GameDto;
  onChanged: Mock<() => void>;
  /** The methods called so far, in order. */
  called: (method: string) => Array<{ method: string; params: unknown }>;
}

/** The fake backend for one game, with every handler of the panel in place. */
export function setup(game: api.GameDto = testGame(), options: FakeUpscaleOptions = {}): Setup {
  const transport = createDevTransport({ scanDelayMs: 0, games: [game] });
  const fake = createFakeUpscale({ transport, games: [game] }, options);
  Object.assign(transport.handlers, fake.handlers, fake.support);
  return { transport, fake, game, onChanged: vi.fn(), called: (method) => transport.calls.filter((call) => call.method === method) };
}

/** Sends an event of the backend (a `runtime` event, say) the way the transport does, inside `act`. */
export function emitEvent(state: Setup, event: api.Event): void {
  act(() => state.transport.emit(event));
}

/** Renders the panel inside the providers it needs. */
export function renderPanel(state: Setup, language: Language = "en", extra?: ReactNode) {
  window.location.hash = "";
  return render(
    <ClientProvider transport={state.transport}>
      <I18nProvider language={language}>
        <ThemeProvider theme="dark">
          <RouterProvider firstRun={false}>
            <UpscalePanel game={state.game} onChanged={state.onChanged} />
            {extra}
          </RouterProvider>
        </ThemeProvider>
      </I18nProvider>
    </ClientProvider>,
  );
}
