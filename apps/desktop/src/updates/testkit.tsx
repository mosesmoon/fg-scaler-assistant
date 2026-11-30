// Helpers of this area's tests (not part of the app).

import type { ReactElement } from "react";
import { render } from "@testing-library/react";
import { api } from "@fgsa/ui";
import { fixtureGame, fixtureGames, type DevOptions } from "../dev-fixture";
import { RouterProvider } from "../router";
import { ShellProvider, type ShellValue } from "../shell/ShellContext";
import { clientWrapper, testStatus, testTransport } from "../test/helpers";

export { updatesDev, setMakoScenario } from "../dev-fixtures/updates";

/** Three games with an outdated install (one of them running) and the fixture's others. */
export function outdatedGames(): api.GameDto[] {
  const outdated = { kind: "update_available", reason: "newer_component" } as api.GameDto["status"];
  return [
    fixtureGame("steam:1", "Aurora Drift", { status: outdated }),
    fixtureGame("steam:2", "Brightwater", { status: outdated, running: true }),
    fixtureGame("heroic:epic:3", "Cinder Vale", { status: outdated }),
    ...fixtureGames.filter((game) => game.status.kind === "configured"),
  ];
}

/** A dev transport for these tests (no delays). */
export function transportFor(options: DevOptions = {}): api.MockTransport {
  const transport = testTransport({ settings: { first_run_done: true }, ...options });
  // The tools area's fixture answers `lossless.*` with "found, not set up in MAKO". These tests
  // were written against the page's fallback (`mako.status.lossless_scaling`), so take the
  // handlers out here; a test that needs them installs its own.
  delete (transport.handlers as Record<string, unknown>)["lossless.status"];
  delete (transport.handlers as Record<string, unknown>)["lossless.configure"];
  // Likewise the tools area's fixture reports an earlier import from the old tools; the basic
  // answer these tests expect is "nothing was imported".
  transport.handlers["app.migration"] = () => null;
  return transport;
}

export interface Rendered {
  hash?: string;
  language?: "en" | "zh-TW";
  shell?: Partial<ShellValue>;
}

/** The shell value the guide reads. */
export function shellValue(overrides: Partial<ShellValue> = {}): ShellValue {
  const launchers = [
    { launcher: "steam", found: true, games: 96 },
    { launcher: "heroic", found: true, games: 24 },
    { launcher: "lutris", found: true, games: 8 },
  ] as const;
  return {
    status: testStatus,
    startup: { phase: "ready" } as ShellValue["startup"],
    summary: {
      scanned: true,
      scanned_at: 0,
      counts: { all: 128, configured: 1, not_configured: 120, needs_attention: 2, running: 0, steam: 96, heroic: 24, lutris: 8 },
      launchers: [...launchers],
      foreign_games: 1,
      mako_installed: false,
      warnings: [],
      mako_sync: [],
    },
    rescan: async () => undefined,
    firstRun: true,
    completeFirstRun: () => undefined,
    rerunFirstRun: () => undefined,
    updateCounts: { components: 0, games: 0, total: 0 },
    titleOf: (id) => id,
    ...overrides,
  };
}

/** Renders a page inside the client, the language, the router and (optionally) the shell. */
export function renderPage(ui: ReactElement, transport: api.Transport, options: Rendered = {}) {
  window.location.hash = options.hash ?? "";
  const Wrapper = clientWrapper(transport, options.language ?? "en");
  return render(
    <Wrapper>
      <RouterProvider firstRun={false}>
        <ShellProvider value={shellValue(options.shell)}>{ui}</ShellProvider>
      </RouterProvider>
    </Wrapper>,
  );
}
