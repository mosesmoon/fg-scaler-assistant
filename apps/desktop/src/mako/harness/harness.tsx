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

/** `stage=pending` and `stage=error` play a few edits so a screenshot can show the pending bar. */
function playStage(stage: string | null) {
  if (!stage) return;
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
  const byLabel = <T extends HTMLElement>(selector: string, label: string) =>
    Array.from(document.querySelectorAll<T>(selector)).find((element) => element.getAttribute("aria-label") === label);
  void (async () => {
    for (let guard = 0; guard < 100 && !byLabel("input", "Target FPS"); guard += 1) await wait(20);
    await wait(150);
    byLabel("button", "Smooth cadence")?.click();
    byLabel("button", "Move down: Vibrance")?.click();
    const input = byLabel<HTMLInputElement>("input", "Target FPS");
    if (input) {
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
      setter?.call(input, stage === "error" ? "5000" : "60");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }
    if (stage === "error") {
      await wait(100);
      Array.from(document.querySelectorAll("button")).find((button) => button.textContent === "Apply")?.click();
    }
  })();
}

function Harness() {
  const query = new URLSearchParams(window.location.search);
  const language = query.get("lang") === "zh-TW" ? "zh-TW" : "en";
  const theme = query.get("theme") === "light" ? "light" : "dark";
  const width = Number(query.get("width") ?? "1280");
  const gameId = query.get("game") ?? fixtureGames[0]?.id ?? "";
  useMemo(() => playStage(query.get("stage")), []);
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
