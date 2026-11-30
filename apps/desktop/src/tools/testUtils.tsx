// Helpers of the tests of the tools and settings pages (not part of the app).

import { render } from "@testing-library/react";
import type { ReactElement } from "react";
import { api, I18nProvider, ThemeProvider } from "@fgsa/ui";
import { ClientProvider } from "../client";
import { fixtureGame, fixtureGames } from "../dev-fixture";
import { devStatus, type AppStatus } from "../platform";
import { RouterProvider } from "../router";
import { ShellProvider, type ShellValue } from "../shell/ShellContext";
import { testTransport } from "../test/helpers";

export interface RenderOptions {
  transport?: api.MockTransport;
  language?: "en" | "zh-TW";
  summary?: api.ScanSummaryDto | null;
  status?: Partial<AppStatus>;
  rerunFirstRun?: () => void;
  games?: api.GameDto[];
}

/** Renders a page inside the client, language, theme, router and a fake shell. */
export function renderPage(element: ReactElement, options: RenderOptions = {}) {
  const transport = options.transport ?? testTransport(options.games ? { games: options.games } : {});
  const status: AppStatus = { ...devStatus, version: "test", ...options.status };
  const games = options.games ?? fixtureGames;
  const shell: ShellValue = {
    status,
    startup: { phase: "ready" } as unknown as ShellValue["startup"],
    summary: options.summary ?? null,
    rescan: async () => undefined,
    firstRun: false,
    completeFirstRun: () => undefined,
    rerunFirstRun: options.rerunFirstRun ?? (() => undefined),
    updateCounts: { components: 0, games: 0, total: 0 },
    titleOf: (id) => games.find((game) => game.id === id)?.display_title,
  };
  const view = render(
    <ClientProvider transport={transport}>
      <I18nProvider language={options.language ?? "en"}>
        <ThemeProvider theme="dark">
          <RouterProvider firstRun={false}>
            <ShellProvider value={shell}>{element}</ShellProvider>
          </RouterProvider>
        </ThemeProvider>
      </I18nProvider>
    </ClientProvider>,
  );
  return { ...view, transport };
}

/** A game that another tool's install was found in. */
export function foreignGame(id: string, title: string, foreign: Array<Partial<api.GameDto["foreign"][number]>>): api.GameDto {
  return fixtureGame(id, title, {
    status: { kind: "foreign_install", tool: "decky_framegen" } as unknown as api.GameDto["status"],
    foreign: foreign.map((entry) => ({
      tool: "decky_framegen",
      install: "opti_scaler",
      confidence: "high",
      proxy_dll: "dxgi.dll",
      dir: `/games/${title}`,
      ...entry,
    })),
  });
}

/** Resolves after the current queue of promises and timers. */
export const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

/** A test transport with some handlers replaced before the page is rendered (the page asks at once). */
export function transportWith(handlers: Partial<api.MockTransport["handlers"]>, games?: api.GameDto[]): api.MockTransport {
  const transport = testTransport(games ? { games } : {});
  Object.assign(transport.handlers, handlers);
  return transport;
}
