// Dev-only page for the details and logs panels while the games page is still a placeholder.
// `npm run dev -w fgsa-desktop`, then open /src/details/harness.html with these optional query
// parameters: `lang=en|zh-TW`, `theme=dark|light`, `game=<id>`, `tab=details|logs`, `width=<px>`.
// It is not part of the build (the production inputs are index.html and overlay.html).

import { StrictMode, useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider, Segmented, ThemeProvider } from "@fgsa/ui";
import "@fgsa/ui/fonts.css";
import "@fgsa/ui/theme.css";
import "../app.css";
import { ClientProvider, useClient } from "../client";
import { createDevTransport } from "../dev-fixture";
import { DetailsPanel } from "../panels/DetailsPanel";
import { LogsPanel } from "../panels/LogsPanel";
import type { GameDto } from "../panels/types";
import { devGames } from "./devGames";

const query = new URLSearchParams(window.location.search);
const language = query.get("lang") === "zh-TW" ? "zh-TW" : "en";
const theme = query.get("theme") === "light" ? "light" : "dark";
const width = Number(query.get("width") ?? "1180");

const transport = createDevTransport({ scanDelayMs: 300, games: structuredClone(devGames) });
const stubs = transport.handlers as Record<string, (params: never) => unknown>;
// Methods other areas own: simple stand-ins so every block of the panel can be seen here.
stubs["tools.leftovers"] ??= ((params: { id: string }) =>
  params.id === "steam:9100001"
    ? [
        { path: "/home/player/.steam/steamapps/common/Lantern Drift/winmm.dll.b", tool: "decky_framegen", safe_to_delete: true, kind: "stale_backup", original: null },
        { path: "/home/player/.steam/steamapps/common/Lantern Drift/fgmod-old", tool: "decky_framegen", safe_to_delete: true, kind: "tool_script", original: null },
        { path: "/home/player/.steam/steamapps/common/Lantern Drift/dxgi.dll", tool: "unknown", safe_to_delete: false, kind: "orphaned_proxy", original: null },
      ]
    : []) as never;
stubs["tools.remove_leftovers"] ??= ((params: { paths: string[] }) => ({ removed: params.paths, skipped: [], too_large: [] })) as never;
stubs["tools.takeover"] ??= ((params: { id: string }) => ({
  game: params.id,
  tool: "decky_framegen",
  moved: [["/games/winmm.dll", "/games/fgsa-takeover-backup/winmm.dll"]],
  ini_restored: ["FGInput"],
  launch_removed: [],
  manual_steps: [{ kind: "remove_launch_fragment", text: "~/fgmod/fgmod %command%" }],
  left_in_place: [],
  suggested: "fsr4:lite_lossy",
})) as never;
stubs["scaler.uninstall"] ??= ((params: { id: string }) => ({ game: params.id, backend: "fsr4:lite_lossy", restored: ["a", "b"], left_in_place: [], launch: [], steam_restarted: false })) as never;
stubs["mako.disable"] ??= ((params: { id: string }) => ({ game: params.id, launch: [], profile_removed: null })) as never;
stubs["scaler.info"] ??= ((params: { id: string }) => ({
  game: params.id,
  backend: null,
  proxy_dll: null,
  version: "3.4.1",
  issues: [],
  update: null,
  hx_upscaler: null,
  hx_upscalers: [],
  frame_generation: null,
  unverified: params.id === "steam:9100002",
  anr_model_size: null,
})) as never;

function Harness() {
  const client = useClient();
  const [id, setId] = useState(query.get("game") ?? devGames[0]?.id ?? "");
  const [tab, setTab] = useState<"details" | "logs">(query.get("tab") === "logs" ? "logs" : "details");
  const [game, setGame] = useState<GameDto | null>(null);
  const refetch = useCallback(async () => {
    setGame(await client.call("games.get", { id }));
  }, [client, id]);
  useEffect(() => {
    void refetch();
  }, [refetch]);
  return (
    <div style={{ boxSizing: "border-box", width, maxWidth: "100%", margin: "0 auto", padding: 16 }}>
      <div style={{ display: "flex", flexWrap: "wrap", gap: 12, marginBottom: 12 }}>
        <Segmented
          variant="crystal"
          label="Game"
          value={id}
          onChange={setId}
          options={devGames.map((entry) => ({ value: entry.id, label: entry.display_title }))}
        />
        <Segmented
          variant="crystal"
          label="Tab"
          value={tab}
          onChange={setTab}
          options={[
            { value: "details", label: "Details" },
            { value: "logs", label: "Logs" },
          ]}
        />
      </div>
      {game ? tab === "details" ? <DetailsPanel game={game} onChanged={() => void refetch()} /> : <LogsPanel game={game} onChanged={() => void refetch()} /> : null}
    </div>
  );
}

const container = document.getElementById("root");
if (container) {
  createRoot(container).render(
    <StrictMode>
      <ClientProvider transport={transport}>
        <I18nProvider language={language}>
          <ThemeProvider theme={theme} backdrop>
            <Harness />
          </ThemeProvider>
        </I18nProvider>
      </ClientProvider>
    </StrictMode>,
  );
}

