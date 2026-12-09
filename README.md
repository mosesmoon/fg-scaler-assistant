# FG-Scaler Assistant

English · [台灣正體中文](README.zh-TW.md)

![The games page: every game from Steam, Heroic and Lutris with its frame generation and upscaling choice](docs/screenshots/en/01-games.png)

## What it is

FG-Scaler Assistant is a Linux desktop app, plus a Decky Loader plugin for Steam's Game Mode, that sets up **frame generation** (extra generated frames for a smoother picture) and **upscaling** (rendering at a lower resolution and enlarging it) for each of your games. It finds the games in Steam, Heroic and Lutris, installs and updates the upstream tools that do the work, and puts every file back exactly as it was when you remove them.

It brings two earlier tools, MAKO Assistant (frame generation) and Scaler Assistant (upscaling), together in one program and one window.

## Who it is for

Linux gamers who run Windows games through Proton or Wine, on a desktop or on a handheld such as the Steam Deck, and who want better frame rates without editing DLL files, `OptiScaler.ini` or launch options by hand. You do not need to know what a launch option or a Vulkan layer is; the details are in each game's Details tab for those who do.

## Status

**Version 2.0.0 is the first release under this name; it continues the version numbers of MAKO Assistant (1.x), which it replaces.** The features described here are built and covered by automated tests on test data, but large parts have not been tried on real hardware or in a real Decky Loader: installing MAKO Renderer through its own installer, HelixSR through its real bridge, HelixSR 3.4 frame generation, Valve's Steam Deck build, AMD FSR 4.1.2 Lite, ANR FG, the game-start notice, the Decky plugin and the packages. The app marks these as **Unverified** or **Experimental**. What still has to be checked on real hardware is listed in [docs/verification-checklist.zh-TW.md](docs/verification-checklist.zh-TW.md) (Traditional Chinese).

## Screenshots

Version 2.0.0, dark theme. The games and paths shown are invented sample data.

| | | |
|---|---|---|
| ![A game's frame generation and upscaling columns, with the fix for a repeated `%command%`](docs/screenshots/en/02-frame-generation-and-upscaling.png)<br>A game's frame generation and upscaling columns, with the fix for a repeated `%command%` | ![The notice shown before a lossy FSR 4.1 build is used](docs/screenshots/en/03-fsr4-warning.png)<br>The notice shown before a lossy FSR 4.1 build is used | ![A game's MAKO settings: frame generation, adaptive mode, shaders](docs/screenshots/en/04-mako-settings.png)<br>A game's MAKO settings: frame generation, adaptive mode, shaders |
| ![A game's Details tab: paths, launch options and HelixSR settings](docs/screenshots/en/05-details.png)<br>A game's Details tab: paths, launch options and HelixSR settings | ![Taking over an install made by another tool](docs/screenshots/en/06-take-over.png)<br>Taking over an install made by another tool | ![Components and updates](docs/screenshots/en/07-updates.png)<br>Components and updates |
| ![Tools: Flatpak apps, Steam Remote Play, diagnostics, clean-up](docs/screenshots/en/08-tools.png)<br>Tools: Flatpak apps, Steam Remote Play, diagnostics, clean-up | ![Settings: language, theme, FSR 4.1 build, launchers](docs/screenshots/en/09-settings.png)<br>Settings: language, theme, FSR 4.1 build, launchers | ![The first-run guide](docs/screenshots/en/10-first-run.png)<br>The first-run guide |

The Decky plugin's panel: the game's upscaling choice on the Games page, and its frame generation settings on the MAKO page. These two are rendered from the plugin's own code with stand-ins for Steam's controls, not captured in Game Mode, so the real panel uses Steam's look.

<p>
  <img src="docs/screenshots/en/11-decky-upscaling.png" alt="Decky panel, Games page: MAKO switch and the upscaling method and build of the game" width="300">
  <img src="docs/screenshots/en/12-decky-frame-generation.png" alt="Decky panel, MAKO page: frame generation settings of the game" width="300">
</p>

## Features

The full guide is in [docs/features/en.md](docs/features/en.md).

### Frame generation (MAKO / MAKO FG)

- Turn **MAKO** on or off per game with one switch. The app installs MAKO Renderer for you, adds `mako-launch` to the game's launch options without touching the rest, and creates the game's own MAKO profile.
- Choose the model (MAKO FG, or the LSFG models if you own Lossless Scaling), fixed multiplier or adaptive target FPS, spatial scaling and shaders; separate settings for battery and for AC power where MAKO supports them.
- Flatpak launchers and emulators, Steam Remote Play and a diagnostics report.
- Frame generation can also come from the upscaling column: HelixSR 3.4 frame generation (Unverified) and ANR FG (Experimental).

### Upscaling

One upscaler per game, chosen from a list that shows why an option is unavailable instead of hiding it:

- **OptiScaler** with **FSR 4.1** (Lite Lossy, Lite, Exact, Lossy, the Steam Deck build, AMD Lite, or AMD's own on Radeon RX 9000) or **FSR 3**
- **HelixSR** (HelixSR Scaler with HLX DLSS or HLX FSR 4, the FSR way, and the older 1.8.x ways)
- **OptiScaler + HelixSR** (HelixSR 1.9.3)
- **ANR FG** (Experimental)

Install, switch, update, repair and remove are each one action; see "Safety" below.

### Game detection

Steam (including non-Steam shortcuts), Heroic (Epic, GOG, Amazon, side-loaded) and Lutris. A game that appears in more than one launcher is merged into one entry, and its launch settings are written to the entry the game really starts through. While a game runs, its card shows what actually loaded, not only what is configured.

### Downloads and updates

A version list kept in this repository says which version of each upstream package to use. Nothing is downloaded until you agree, and every file is checked against its size and SHA-256 first. "Update all" refreshes the components and the games that use an older copy in one go. If another tool (Decky Framegen, HelixSR Manager, MAKO Decky and others) installed something in a game, you can take it over.

### Decky plugin

The same program in the Quick Access menu of Game Mode: the current game, MAKO on or off, the upscaler, MAKO settings, updates, and a toast when a game starts. Long explanations, file pickers and rare tasks stay in the desktop app.

## Install

Download the packages from the [GitHub Releases page](https://github.com/mosesmoon/fg-scaler-assistant/releases). Releases 1.0.1 to 1.3.0 there belong to the old Python "MAKO Assistant", whose code now lives on the `legacy-python` branch. You can also build the packages yourself (see "Build from source"). `<version>` in the file names below is the release version, for example `2.0.0`.

| Package | File | Notes |
|---|---|---|
| AppImage | `FG-Scaler_Assistant-<version>-x86_64.AppImage` | Needs FUSE 2, or run it with `--appimage-extract-and-run` |
| Single-file installer | `FG-Scaler_Assistant-<version>-x86_64.bin` | No root, no FUSE; installs into `~/.local` |
| Flatpak | `FG-Scaler_Assistant-<version>-x86_64.flatpak` | Runtime from Flathub; almost no sandbox, see below |
| AUR | `fg-scaler-assistant-bin` | Not on the AUR yet; the recipe is in `packaging/aur/` |
| Decky plugin | `FG-Scaler-Assistant-Decky-<version>.zip` | For Steam Deck Game Mode |

The `.AppImage` and `.bin` builds come with a `.sha256` file.

**AppImage**

```bash
chmod +x FG-Scaler_Assistant-*-x86_64.AppImage
./FG-Scaler_Assistant-*-x86_64.AppImage
```

**Single-file installer (`.bin`)**

```bash
sh FG-Scaler_Assistant-<version>-x86_64.bin              # install, or upgrade in place
sh FG-Scaler_Assistant-<version>-x86_64.bin --uninstall  # remove the program; settings and downloads stay
sh FG-Scaler_Assistant-<version>-x86_64.bin --self-test  # check the file, install nothing
sh FG-Scaler_Assistant-<version>-x86_64.bin --prefix DIR # install under DIR instead of ~/.local
```

It installs the program, a `fg-scaler-assistant` command and a menu entry. If WebKitGTK 4.1 is missing it tells you which package to install; it installs nothing else itself.

**Flatpak**

```bash
flatpak install --user FG-Scaler_Assistant-<version>-x86_64.flatpak
flatpak run io.github.mosesmoon.FGScalerAssistant
```

The app edits Steam's and MAKO's files and watches host processes, so the Flatpak has broad file access and runs host commands through `flatpak-spawn --host`; there is no real isolation. Game folders outside the usual places need `flatpak override --user --filesystem=PATH io.github.mosesmoon.FGScalerAssistant`.

**AUR** (once the package is on the AUR)

```bash
yay -S fg-scaler-assistant-bin
```

**Decky plugin**

Install Decky Loader on the Steam Deck, enable developer mode in its settings, then use "Install plugin from ZIP" with `FG-Scaler-Assistant-Decky-<version>.zip` (or unpack it into `~/homebrew/plugins/`). It has not been tried in a real Decky Loader yet.

## Requirements

- Linux on x86_64 with the system **WebKitGTK 4.1**: `webkit2gtk-4.1` (Arch, Manjaro, SteamOS), `webkit2gtk4.1` (Fedora, Nobara, Bazzite), `libwebkit2gtk-4.1-0` (Debian, Ubuntu, Mint).
- At least one of Steam, Heroic or Lutris with a game installed. Upscalers are for Windows games running through **Proton or Wine**; the app does not offer them for native Linux games.
- A Vulkan-capable GPU for MAKO. For upscaling, an AMD GPU gives the most choices:
  - The FSR 4.1 builds (Lite Lossy, Lite, Exact, Lossy) are made for Radeon RX 7000, RX 6000 and Radeon integrated graphics including the Steam Deck. Other GPUs may work, but their authors have not tested them.
  - Radeon RX 5000 (RDNA 1) shows a black picture with FSR 4.1, so the app greys it out; FSR 3 and HelixSR remain.
  - Radeon RX 9000 (RDNA 4) uses AMD's own FSR 4.1 in the driver and never the modified builds.
  - The HelixSR DLSS way works only on NVIDIA GPUs.
- Building HelixSR on your PC needs Proton or Wine; the app fetches the other tools it needs after you agree.
- Steam Deck: the desktop app runs in Desktop Mode; Game Mode uses the Decky plugin.

## Migrating from MAKO Assistant and Scaler Assistant

You can install this next to the old tools. On first start it reads, once, `~/.config/mako-assistant/state.json` and `~/.config/scaler-assistant/state.json` (and Scaler Assistant's former `helixsr-assistant` file) and imports the language, theme, game-start notice, HelixSR folder, FSR 4.1 build choice, each game's MAKO setup, OptiScaler file names and accepted warnings. The old files are only read, never changed. The result is shown in Settings, and the Tools page can import again. Scaler Assistant's downloads (`~/.local/share/scaler-assistant`) are found and used where they are, not copied.

Installs made by the old tools are recognised, because the files in the game folder (`ScalerAssistant/`, `scaler-install.json`, HelixSR's records) keep the same format. Use one tool at a time on a given game, and preferably only this one: it adds choices (the Steam Deck build, AMD Lite, OptiScaler + HelixSR) that the Python tools do not understand. Installs by Decky Framegen, HelixSR Manager, MAKO Decky and DMFG are recognised too and can be taken over.

## Build from source

You need Rust (stable, edition 2024), Node.js 22 and, for the desktop app, the WebKitGTK 4.1, GTK 3 and libsoup 3 development packages (Debian or Ubuntu: `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev librsvg2-dev pkg-config build-essential`) and a `7z` command.

```bash
git clone https://github.com/mosesmoon/fg-scaler-assistant.git
cd fg-scaler-assistant
npm install
cargo test --workspace                         # Rust tests
npm run typecheck && npm test                  # front-end tests
npm run tauri -- dev                           # run the desktop app from source

bash packaging/appimage/build.sh               # dist/...AppImage (needs appimagetool and squashfs-tools)
bash packaging/bin/build.sh                    # dist/...bin
bash packaging/flatpak/build.sh                # dist/flatpak/...flatpak (needs flatpak-builder)
bash packaging/decky/build.sh                  # dist/decky/...zip
bash packaging/bin/build.sh --check            # offline checks only (every build script has --check)
cargo run -p xtask -- validate-manifest        # check manifest/manifest.json
```

The packaging scripts download only the static 7-Zip from the URL in `manifest/manifest.json`, checked against its SHA-256. More in [packaging/README.md](packaging/README.md).

## Data locations

| Location | What is there |
|---|---|
| `~/.config/fg-scaler-assistant/state.json` | This app's settings and records |
| `~/.config/fg-scaler-assistant/diagnostics/` | MAKO diagnostics reports |
| `~/.local/share/fg-scaler-assistant/` | Downloaded components (`components/`), HelixSR (`helixsr/`) with its build tools, caches |
| `~/.config/mako-render/conf.toml`, `profile-metadata.json` | MAKO's own configuration and game profiles |
| `<Steam>/userdata/<id>/config/localconfig.vdf`, `shortcuts.vdf` | Steam launch options (backed up first) |
| `~/.config/heroic/GamesConfig/<game>.json` | Heroic per-game launch settings (Flatpak: under `~/.var/app/com.heroicgameslauncher.hgl/`) |
| `~/.config/lutris/games/<game>.yml` | Lutris per-game launch settings |
| `<game folder>/ScalerAssistant/` | Upscaler install: DLLs, install record, `backup/` of the game's own files |
| `<game folder>`: `OptiScaler.ini`, `OptiScaler.log`, `helixsr.ini`, `helixsr.log` | Upscaler settings and logs |
| `<game folder>/fgsa-takeover-backup/` | What was moved away when you took over another tool's install |
| `*.fgsa.bak` | Backup of a file this app edited, next to that file |
| `~/homebrew/plugins/FG-Scaler-Assistant/` | The Decky plugin |

Start the app with `FGSA_LOG=info` (or `debug`) to print more to the terminal. Other switches: `FGSA_NATIVE_WAYLAND=1` (see Known limits) and `FGSA_7Z` (the path of a 7-Zip to use).

## Safety

- **Backups and exact restore.** A file is backed up (`.fgsa.bak`) before it is edited, and written atomically. Files an upscaler replaces are moved to a `backup/` folder, copies are compared byte for byte, and removing puts every file back. Automated tests on test game folders confirm that install followed by remove gives identical files; testing on real games is on the checklist. A change that fails half-way is undone.
- **Launch options.** Only the fragment this app added is inserted and, later, removed; everything you wrote stays.
- **Confirmations.** You are asked before downloads, before a variant whose picture differs from AMD's (Lossy, Lite Lossy; on first use), for games with anti-cheat, for experimental features, for third-party downloads and before Steam is closed. Steam is closed only if you say so and a launch option cannot be written live; Heroic and Lutris are never closed for you.
- **Nothing is downloaded without your consent.** The consent is not remembered; a batch (first-time setup, Update all) is asked once. Every file is checked against its size and SHA-256. One file, AMD FSR 4.1.2 Lite extracted from AMD's driver installer, has no published hash; you are asked to keep or discard it.
- **Anti-cheat.** Upscalers place modified DLLs in the game folder. In online games, anti-cheat can treat that as cheating and ban the account. Use them in single-player or offline mode.
- **A running game.** The upscaler of a game that is running is never changed.

What is downloaded, and from whom:

| What | From |
|---|---|
| MAKO Renderer (and, for Flatpak, MAKO's Flatpak files) | GitHub Releases of `eugeniosegala/MAKO` |
| OptiScaler (0.9.4), OptiScaler nightly | GitHub Releases of `optiscaler/OptiScaler` and `optiscaler/OptiScaler-nightly` |
| FSR 4.1 DLL builds | GitHub Releases of `zgauthier2000/fsr4-shader-performance-overrides` |
| Valve's Steam Deck FSR 4.1.1 files, OptiPatcher | GitHub Releases of `xXJSONDeruloXx/OptiScaler-Bleeding-Edge` |
| AMD FSR 4.1.2 Lite | AMD's driver installer on `drivers.amd.com`, after you accept AMD's licence |
| HelixSR (3.4.1; 1.9.3 for OptiScaler + HelixSR) | GitHub Releases of `lonewolf0622/HelixSR`, to your PC only |
| For building HelixSR: NVIDIA's DLSS files, Microsoft's DirectX shader compiler, a portable Python, and for some versions AMD's FSR 4 driver package | Their makers (NVIDIA, Microsoft, `astral-sh/python-build-standalone`, AMD), after a separate confirmation |
| ANR FG | GitHub Releases of `apex-compute/ANR` |
| 7-Zip (bundled in the packages) | GitHub Releases of `ip7z/7zip` |
| The version list and game compatibility data | This repository (`raw.githubusercontent.com/mosesmoon/fg-scaler-assistant`), small files; a built-in copy is used offline |

HelixSR is closed-source freeware: it is downloaded and built on your PC only, and its files are never shared or mirrored. Lossless Scaling is only detected, never downloaded.

## Known limits

- Large parts are not yet verified on real hardware: see Status and the checklist.
- Not built: choosing a game's executable by hand, custom shaders, reordering shaders by dragging (use the up and down buttons), cancelling a download. The first-time setup does not offer HelixSR, and the Decky plugin builds HelixSR with default options only.
- MAKO can run together with HelixSR 3.4 frame generation or ANR FG; the app allows it and warns, because the picture can get worse.
- The game-start notice needs X11 or XWayland. Under Game Mode (Gamescope) the Decky plugin shows a toast instead. A game in native-Wayland exclusive fullscreen can cover it.
- On a Wayland desktop the app restarts itself under XWayland so the notice can sit over games; the window can look slightly blurred with fractional scaling. `FGSA_NATIVE_WAYLAND=1` turns this off, and the notice with it.
- Lutris game files lose their comments the first time this app writes them (a backup is made first).
- Heroic and Lutris must be closed, including the tray icon, while their settings are written.
- The app is available in Traditional Chinese (Taiwan) and English.

## Documentation

- [Feature guide](docs/features/en.md) ([繁體中文](docs/features/zh-TW.md))
- [Verification checklist for real hardware](docs/verification-checklist.zh-TW.md) (Traditional Chinese)
- [Packaging notes](packaging/README.md) and the [Decky plugin](apps/decky/README.md)
- [Design document](docs/design/UIUX.md) and [upstream research](docs/upstream/mako.md)

## Licence and independence

FG-Scaler Assistant is free software under the **GPL-3.0-or-later**; see [LICENSE](LICENSE). It is an **independent, unofficial tool**. It is not affiliated with or endorsed by MAKO, OptiScaler, AMD, NVIDIA, HelixSR, Apex, Valve, Heroic, Lutris or any other project it works with, and it does not contain their files: they are downloaded at your request. Their own licences apply to what they provide.

## Credits

See [CREDITS.md](CREDITS.md) for the upstream projects this builds on and the licence of each.
