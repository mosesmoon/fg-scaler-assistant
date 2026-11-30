// Dev-only: the MAKO panel on its own inside a card-like frame, on the fake backend. Query:
// `lang` (en | zh-TW), `theme` (dark | light), `width` (px), `game` (a fixture game id).
import { createRoot } from "react-dom/client";
import { useMemo } from "react";
import { api, I18nProvider, ThemeProvider } from "@fgsa/ui";
import "@fgsa/ui/fonts.css";
import "@fgsa/ui/theme.css";
import "../../app.css";
import { ClientProvider } from "../../client";
import { createDevTransport, fixtureGames } from "../../dev-fixture";
import { MakoPanel } from "../../panels/MakoPanel";
import { RouterProvider } from "../../router";

function Harness() {
  const query = new URLSearchParams(window.location.search);
  const language = query.get("lang") === "zh-TW" ? "zh-TW" : "en";
  const theme = query.get("theme") === "light" ? "light" : "dark";
  const width = Number(query.get("width") ?? "1280");
  const gameId = query.get("game") ?? fixtureGames[0]?.id ?? "";
  const transport = useMemo<api.Transport>(() => createDevTransport({ scanDelayMs: 0 }), []);
  const game = fixtureGames.find((candidate) => candidate.id === gameId) ?? fixtureGames[0];
  if (!game) return null;
  return (
    <ClientProvider transport={transport}>
      <I18nProvider language={language}>
        <ThemeProvider theme={theme} backdrop>
          <RouterProvider firstRun={false}>
            <div style={{ width, padding: 16, boxSizing: "border-box" }}>
              <MakoPanel game={game} onChanged={() => undefined} />
            </div>
          </RouterProvider>
        </ThemeProvider>
      </I18nProvider>
    </ClientProvider>
  );
}

createRoot(document.getElementById("root") as HTMLElement).render(<Harness />);
