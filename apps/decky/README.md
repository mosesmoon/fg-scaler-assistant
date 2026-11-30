# FG-Scaler Assistant for Decky Loader

Frame generation (MAKO) and upscaling (FSR 4.1, FSR 3, HelixSR, ANR FG) for each Steam, Heroic and Lutris game,
from the Quick Access menu in Steam's Game Mode (Steam Deck and similar handhelds). It uses the same program,
settings and downloads as the FG-Scaler Assistant desktop app. Source and issues:
<https://github.com/mosesmoon/fg-scaler-assistant>. Licence: GPL-3.0-or-later (see `LICENSE`, `CREDITS.md`).

The plugin contains no upscaler or frame generation files: components are downloaded only after you agree.
Things that need long explanations, a file picker or typing stay in the desktop app (Desktop Mode): Flatpak
setup, shader parameters, the HelixSR settings form, OptiScaler file names, taking over other tools' installs,
leftover cleanup, diagnostics and logs, adding game folders by hand, importing old data. In Game Mode Steam
cannot be closed, so a change that needs Steam closed tells you to use the desktop app and changes nothing.

## Pages

| Page | What it does |
|---|---|
| Games | The current game (running, else the library page open, else your last choice) with its two slots, what the running game has loaded, Repair / Update, "Use MAKO", the multiplier or target FPS, the upscaler (method and version) |
| MAKO | The game's MAKO settings, applied at once: settings set (base / battery / AC), mode, target FPS, Flow, MAKO FG mode, scaling, shaders on / off; "Show all MAKO settings" |
| Updates | "Update all", the components and their state, MAKO Renderer, "Download and build HelixSR" (a task that keeps running when the panel is closed) |
| Settings | Notification when a game starts, language (follows Steam), FSR 4.1 build, Remote Play for MAKO, HelixSR folder, versions, what the desktop app is for |

L1 / R1 switch pages when Steam passes the buttons on.

## How it is built

```
Quick Access panel (React, apps/decky/src)  --call("rpc", method, params)-->  main.py  --JSON-RPC lines-->  bin/fgsa-backend
                                            <--event "fgsa_event"-----------            <--"event" notifications--
```

* `main.py` is a thin adapter, standard library only. It starts `bin/fgsa-backend` as the deck user with a clean
  environment (`HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_RUNTIME_DIR`, `FGSA_7Z`), matches answers to
  requests by id (calls may overlap), forwards the backend's events, restarts a crashed backend on the next call
  (failing the calls that were waiting with `backend_unavailable`) and stops it cleanly on unload.
* `src/backend/transport.ts` is the transport of the typed client (`@fgsa/ui`'s `api.createClient`) over that bridge.
* `src/store/tasks.ts` keeps long tasks in a module-level store so a reopened panel shows their progress.
* Texts are in `src/i18n/decky.en.ts` and `decky.zh-TW.ts` (same keys); labels `@fgsa/ui` has are reused.

`rollup.config.js` writes out the plugin list of Decky's template (`@decky/rollup`) with esbuild doing the
TypeScript transform: the template's helper loads `@rollup/plugin-typescript`, which needs TypeScript 5, while the
workspace's hoisted TypeScript is 7. Type checking is `tsc --noEmit`, the first step of `npm run build`.

## Develop

From the repository root:

```
npm install
npm run typecheck -w fgsa-decky
npm test -w fgsa-decky                                  # vitest with a fake of @decky/ui and @decky/api
npm run build -w fgsa-decky                             # apps/decky/dist/index.js
python3 -m unittest discover -s apps/decky/tests -p "test_*.py"    # main.py against a fake backend
bash packaging/decky/build.sh --check                   # versions, files, main.py compiles, no local paths
bash packaging/decky/build.sh                           # the zip: dist/decky/FG-Scaler-Assistant-Decky-<version>.zip
```

Install the zip with Decky's "Install plugin from ZIP" (Developer settings), or unpack it into
`~/homebrew/plugins/`.

## Not tried on a real device

The tests cannot reach a real Decky Loader. The names taken from reference plugins (`Router.MainRunningApp`,
`SteamClient.GameSessions`, `ConfirmModal`, `showModal`, `openFilePicker`, `toaster`, the focus behaviour of the
tab row and L1 / R1, running the backend as the deck user) are listed in the task report as untested.
