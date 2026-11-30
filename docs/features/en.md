# FG-Scaler Assistant: feature guide

English · [台灣正體中文](zh-TW.md) · [Back to the README](../../README.md)

FG-Scaler Assistant sets up two different things for each game and keeps them apart everywhere in the app:

- **Frame generation** inserts generated frames between real ones for a smoother picture. It runs outside the game as a Vulkan layer (MAKO) and does not change the game folder. In the app it is purple.
- **Upscaling** renders the game at a lower resolution and enlarges it with a better technique (FSR 4.1, FSR 3, HelixSR). It places files in the game folder, all of which can be undone. In the app it is blue.

This guide replaces the feature guides of MAKO Assistant and Scaler Assistant. It describes what the app does now; things that have not been tried on real hardware are marked **Unverified** or **Experimental**, as in the app. This is a pre-release; the state of each part is in the [verification checklist](../verification-checklist.zh-TW.md) (Traditional Chinese).

## First launch

A short guide opens the first time (and can be run again from Settings). It changes none of your games, and every step can be skipped with **Later**; whatever you skip is asked for when it is needed.

1. **Welcome.**
2. **Scan result.** Steam, Heroic and Lutris are scanned. You see how many games were found, your GPU, how many games can be upscaled, how many have another tool's install, and whether the state of MAKO Assistant or Scaler Assistant was imported (see "Migrating" in the README).
3. **What is missing.** Ticked by default for your GPU: MAKO Renderer, and OptiScaler with the FSR 4.1 DLL pack that fits your GPU. Optional: AMD FSR 4.1.2 Lite (you accept AMD's licence first) and ANR FG (Experimental). Lossless Scaling is only detected, never downloaded.
4. **Download.** Pressing the download button agrees to this one batch. Each file is checked against its size and SHA-256 before use. A failure of one item does not stop the others; retry later on the Updates page.
5. **Done.** Choose whether a card appears when a game starts, then start using the app.

HelixSR is not part of this guide; build it later on the Updates page (see "HelixSR").

## The games page

Every game from Steam (including non-Steam shortcuts), Heroic and Lutris has one card with its cover, name, launcher badge, graphics API (DX11, DX12, Vulkan), the upscalers the game has built in (DLSS, XeSS, FSR 2, FSR 3, FSR 3.1, DLSS frame generation), anti-cheat if any, and two slots: **Frame gen** and **Upscaling**. Press a slot to change it. The status line shows the most important state: Not set up, Set up, Update available, Needs repair, Installed by another tool, Installing, or Library not connected (for example an unplugged drive).

- Search by name (in any language) or App ID; filter by All, Set up, Not set up, Needs attention, Running, Installed by other tools; filter by launcher; sort by "Needs attention first" or by name.
- **Launch** starts the game through the launcher it really runs from.
- The **⋯** menu: Open game folder, View log, OptiScaler file name…, Remove all settings for this game.
- Press the arrow to expand the card. It has four tabs: **Frame generation & upscaling**, **MAKO settings**, **Details** and **Logs**.
- The top bar shows how launch settings would be written to each launcher right now (see "Games from Heroic and Lutris"), your GPU, "Update all" and a rescan button.
- A banner tells you about a launcher that could not be read, an interrupted install, another tool's installs, a missing MAKO Renderer, or that you are offline.

![The Frame generation and Upscaling columns of a game, with the plan of what a switch will do](../design/implemented/upscale-plan-en-dark.png)

## Turn on frame generation for a game

1. On the card, press the **Frame gen** slot (or open the **Frame generation & upscaling** tab).
2. Turn on **Use MAKO in this game**. It applies at once.
   - If MAKO Renderer is not installed, you are asked to download it first (see "MAKO Renderer" in "Updates").
   - If MAKO Renderer comes from a system package or is managed by a Decky plugin, it is used as it is and never changed.
3. The app finds the game's real executable, adds `mako-launch` to the game's launch options (keeping everything else), and creates a profile for this game from MAKO's default profile `mako`. The profile is checked with `mako-cli validate`; if MAKO rejects it, the change is undone.
   - If the default profile also matched the game's program, the program is taken out of the default profile.
   - If another game's profile also matches, you get a note and nothing is changed.
   - If the game's executable cannot be found, the column says so. Choosing it by hand is not available yet.
4. The column now offers:
   - **Frame generation model**: MAKO FG, LSFG Quality, LSFG Performance. The LSFG models need Lossless Scaling, which you buy on Steam; without it they are greyed out with the reason.
   - **Mode**: Fixed multiplier, or Adaptive with a target FPS (shown as "90 FPS · up to ×3").
   - Which settings set you are editing (see below), and **All MAKO settings**.

If a game already has `mako-launch` in its launch options but no profile, the card offers **Import settings**. If you turn MAKO off, only `mako-launch` is removed from the launch options (the rest stay) and the profile is kept, so you can **Re-enable** it later; to remove the profile too, use **Remove all settings for this game**.

## Choose and switch an upscaler

Open the **Upscaling** column. Options that the game, your GPU or the missing components rule out are listed greyed out with the reason underneath, not hidden (Settings can hide the ones your PC can never use). At most one option is marked **Recommended**: for built-in graphics (Steam Deck, ROG Ally Z1/Z2, Ryzen AI MAX) and Intel GPUs, FSR 4.1 Lite Lossy; on Radeon RX 9000, AMD native.

### The options

Every option except "None" needs a game that runs through Proton or Wine and has an upscaler OptiScaler or HelixSR can take over (DLSS, XeSS, FSR 2 or FSR 3.1), unless the table says otherwise.

| Option | The game needs | The GPU needs | In the game, select | Also |
|---|---|---|---|---|
| **FSR 4.1** (via OptiScaler): **Lite Lossy**, **Lite**, **Exact**, **Lossy** | Direct3D 12, 11 or Vulkan (11 and Vulkan go through OptiScaler's Direct3D 12 path and are tested less) | AMD: RX 7000, RX 6000, built-in RDNA 2 and 3 (the app picks the matching build, see Settings). Not RX 5000 (black picture). Not RX 9000 (AMD native is used instead). Others may work, untested | DLSS, FSR or XeSS | Modified AMD DLLs: single-player only. Exact matches AMD's picture byte for byte. Lite is AMD's smaller network, much faster, same picture as AMD's Lite. Lite Lossy is the fastest, close to Lite. Lossy is a little faster, with a slightly different picture. Lossy and Lite Lossy show their upstream notice (WARNING.txt) once |
| **FSR 4.1 Steam Deck build** (Valve FSR 4.1.1) | Direct3D 12 | AMD RDNA 2 graphics such as the Steam Deck's | DLSS, FSR or XeSS | **Unverified** |
| **FSR 4.1 AMD Lite** (FSR 4.1.2) | Direct3D 12 | AMD, mainly built-in RDNA 2 | DLSS, FSR or XeSS | **Unverified.** Extracted from AMD's driver installer on your PC, with OptiScaler nightly and OptiPatcher. You accept AMD's licence first, and the file has no published hash (you keep or discard it) |
| **AMD native FSR 4.1** | Direct3D 12, 11 or Vulkan | Radeon RX 9000 (RDNA 4) only | DLSS, FSR or XeSS | AMD's own FSR 4.1 in the driver |
| **FSR 3** (via OptiScaler) | Direct3D 12, 11 or Vulkan | Any | DLSS, FSR or XeSS | OptiScaler's FSR 3.1.5 |
| **HelixSR Scaler** · HLX DLSS or HLX FSR 4 | A game API HelixSR supports (the option says if yours does not fit); see "HelixSR" | AMD recommended | DLSS | Needs HelixSR built on your PC first |
| **HelixSR FSR way** | Direct3D 12 and a game FSR 3.1 DLL | AMD | AMD FSR | Replaces the game's FSR 3.1 DLL |
| **Older HelixSR 1.8.x ways** (OptiScaler way, DLSS way) | Direct3D 12 | The DLSS way needs an NVIDIA GPU | DLSS | Only with a HelixSR 1.8.x folder |
| **OptiScaler + HelixSR** (HelixSR 1.9.3) | Direct3D 12 | Any | DLSS, FSR or XeSS | **Unverified** |
| **ANR FG** | Direct3D 12 and DLSS frame generation | NVIDIA, AMD or Intel per upstream | Turn on DLSS frame generation | **Experimental**, closed-source beta, not tested by us. It is a frame generator, but it takes the upscaling slot because it brings its own OptiScaler |

Only one upscaling option can be in use at a time. A game that has another tool's install shows "Installed by …": take it over first.

### What to select in the game afterwards

The panel and the live status tell you what to select in the game's graphics settings: **DLSS, FSR or XeSS** for OptiScaler options, **DLSS** for HelixSR Scaler, **AMD FSR** for the HelixSR FSR way, and DLSS frame generation for ANR FG. Nothing loads until you do.

### What happens when you choose

Choosing a different option shows a plan before anything changes, for example: remove FSR 3 and put the game's original files back; download one file (9 MB); place FSR 4.1 Lite Lossy in the game folder; OptiScaler's file name is `winmm.dll`; the launch options do not change. Then press **Switch to …** or **Install …**.

The change runs as one transaction: the current upscaler is removed and the game's files put back, the new one is placed, launch options are written only if needed (a `WINEDLLOVERRIDES` entry), and copies are compared byte for byte. If any step fails, everything is undone and the card says so. Switching within the FSR family (FSR 4.1 builds, FSR 3) only swaps the DLL and edits `OptiScaler.ini`. You cannot switch while the game is running.

### One-time notices and anti-cheat

In this order, only those that apply: a game that is running (close it first); anti-cheat ("Changing game files can get an account banned in online play"; use single-player or offline); an experimental option (ANR FG); downloads (list, sizes, total, you press **Download and continue**); a first use of Lossy or Lite Lossy (the upstream notice, once per version; **Use Exact** is offered); HelixSR not built (the option is greyed out and points to the Updates page); and, if a launch option has to be written while Steam is running and unreachable, the question about closing Steam. All of them come before any game file is touched.

## Use frame generation and upscaling together

MAKO can be combined with any upscaler. They are independent: either can be turned on or removed first, and each removal only takes out its own parts (launch options included). Both slots on the card are always shown side by side.

HelixSR 3.4 frame generation and ANR FG are also frame generators. If you turn on either while MAKO has frame generation on, the app allows it but warns: **two frame generators are on at once, and the picture can look worse.** The advice is to turn off frame generation in MAKO's settings ("Enable frame generation") and keep only its scaling or shaders.

## HelixSR

HelixSR is a closed-source freeware upscaler. The app never mirrors it: it downloads the official release to your PC, runs HelixSR's own setup there, and the network built from NVIDIA's DLL stays on your PC. Do not share those files.

### Getting HelixSR (download and build)

On the **Updates** page press **Download and build HelixSR**. The steps are shown as they run: download the release and check it; third-party files (you are asked first); download them; build on this PC, which can take many minutes. You can leave the page; you are told when it finishes or needs an answer. HelixSR's own output is shown in English as it is. A build cannot be cancelled once started.

- **Release**: the newest by default; you can choose another from the list. Releases newer than the verified ones are marked.
- **Optional parts**: Preset K (HelixSR 3.2.1 or newer) and the Vulkan kernels of HLX DLSS (HelixSR 3.3 or newer). Both take much longer and are off by default. Without them those choices are greyed out with a pointer to the Updates page.
- **Third-party downloads** (you confirm the list; they go to your PC only): NVIDIA's DLSS DLL; NVIDIA's DLSS frame generation DLL and NGX core where needed; Microsoft's DirectX shader compiler 1.9.2607 and, for HelixSR 3.0 to 3.2, 1.9.2609; AMD's FSR 4 driver package for some versions; the native Linux shader compiler for the Vulkan kernels. The shader compilers run through Steam's Proton or Wine; a portable Python is fetched if the system one cannot unpack NVIDIA's package.
- If you decline, nothing is built; the release stays downloaded.
- Already have a HelixSR folder? In Settings (or the Updates page) enter its path and press **Use this folder**. It is only read. Known folders are searched automatically. HelixSR older than 1.8 is not supported.

The Decky plugin can also start this build (default options only).

### Versions and ways

| HelixSR | What the app offers |
|---|---|
| 1.8.x | Three ways: FSR way, OptiScaler way, DLSS way |
| 1.9.x | FSR way only |
| 2.0 | HelixSR Scaler and FSR way; frame generation for Direct3D 12 games with DLSS frame generation |
| 3.0 to 3.3 | HelixSR Scaler with **HLX DLSS** (Preset E, and Preset K if built) or **HLX FSR 4** (Lite, or Full where the GPU and game allow it), and the FSR way (HLX FSR 4) |
| 3.4.x | As 3.3, plus HelixSR's own frame generation. **Unverified** |

HelixSR Scaler is HelixSR's own OptiScaler build; you choose its upscaler (HLX DLSS · Preset E or K, HLX FSR 4 · Lite or Full) in the Upscaling column after installing, and changing it does not reinstall. HelixSR's known issues are shown under the options (for example, with Preset K the Steam overlay can freeze the game; with FSR 4 Full, DeepReuse can ghost). A HelixSR install made by HelixSR's own setup or app (through its bridge) is managed like any other install.

### HelixSR frame generation (3.4, Unverified)

With HelixSR Scaler installed in a Direct3D 12 game that has DLSS frame generation, the Upscaling column shows **HelixSR frame generation**: **Use HelixSR frame generation** replaces the game's DLSS frame generation with HelixSR's. Nothing is built or downloaded for it; its files come with the HelixSR Scaler package. After switching it on, enable DLSS frame generation in the game. The app writes the settings straight into `OptiScaler.ini`:

- **Multiplier** 2× to 6× (Automatic keeps the game's own setting); **Dynamic multiplier** with a **Target FPS** (10 to 600; Automatic follows the display's refresh rate); **Most generated frames** (1 to 5); **Scene change detection**; **Latency pacing**; **Pause in the menu**.
- **Unverified:** the app has never run this on real hardware. The provider name it writes, how the multiplier is encoded and the dynamic-multiplier keys are read from the release's files and may not work as described.
- Known issues of the version are listed beside the settings; the game's menus can be interpolated too, and fast camera movement can leave a halo.
- The app does not use HelixSR's bridge for the switch, because the bridge shipped with 3.4.1 cannot do it. The HelixSR 2.0 frame generation path still goes through the bridge.

### HelixSR settings

In the **Details** tab, HelixSR installs have a form for `helixsr.ini`: Sharpening (sharpener, strength, "Use the game's sharpness slider"), int8 network, the final scaling in ultra performance mode, network reuse and network resolution (3.4 and newer), and Wave size. "Default" leaves the line out so HelixSR uses its own. If the log says HelixSR runs with wave32 and your GPU is RDNA 3 or newer, a button sets **WaveSize = 64**. Settings the installed version does not read are marked.

## MAKO settings and shaders for a game

### MAKO settings

![The MAKO settings tab of a game: frame generation, adaptive mode, pacing and limits, shaders](../design/implemented/final/mako-en-dark.png)

The **MAKO settings** tab edits this game's own MAKO profile (never the default profile). It needs MAKO turned on for the game first. The options are those of MAKO's own app; each has a one-line help. Settings tagged **Restart** apply the next time the game starts, the others apply while it runs.

- **Frame generation**: Enable frame generation, model, mode, multiplier, MAKO FG mode (Quality, Balanced, Performance, Extra performance), Flow scale, Ultra performance, GPU headroom (5 to 20%, AMD GPUs).
- **Adaptive** (adaptive mode only): target FPS, match the display's refresh rate, base-FPS cap, real-frame priority, stable cadence, dynamic cadence recovery.
- **Pacing & limits**: base FPS cap, Gamescope VRR, pause by refresh rate.
- **Spatial scaling**: enable scaling, method (Native, MAKO Scaler, LS1 Quality, LS1 Performance), factor, sharpness, high-quality supersampling.
- **HDR & compatibility**: HDR quality, Mailbox presentation, swapchain image count (for games that hang or fail with frame generation on; use them only for such games).

If the profile has separate battery and AC sets (MAKO Renderer 4.5 and newer), choose **Base**, **Handheld (battery)** or **Docked (AC)**; the tab shows which set MAKO is using now. Changes are held until you press **Apply** (or **Discard changes**); the count of unsaved changes is shown, and they survive a rescan or a language change. Applying writes only this game's profile and checks it with `mako-cli validate`; if MAKO rejects it, the profile is restored and the reason shown. Options newer than your MAKO Renderer are hidden with a note.

### Shaders

The **Shaders (vkBasalt)** section lists 20 bundled effects: HDR look, Clarity, Levels, Vibrance, Colourfulness, Curves, Deband, Technicolor 2, DPX film look, Bleach bypass, Noir, Technicolor, Monochrome, Sepia, Film grain, Vignette, Cartoon, Nostalgia (retro), Chromatic aberration, Crop and stretch. Tick the ones you want, set each one's parameters (**Reset to defaults** per effect), and put them in order with the up and down buttons; effects run in that order. They are applied with the other settings and take effect the next time the game starts. The shader list is stored in the profile's vkBasalt `.conf`, not in `conf.toml`. Custom shaders and dragging to reorder are not available. The parameter names the app writes are inferred and **Unverified**.

## Updates

### The Updates page

Shows the version list in use (date, and whether it is online, a saved copy or built in), **Check for updates**, **Update all (N components, M games)**, and every component in groups:

- **Frame generation**: MAKO Renderer, ANR FG.
- **Upscaling**: OptiScaler, the FSR 4.1 DLL pack for your GPU, Valve's Steam Deck build, OptiScaler nightly, OptiPatcher, AMD FSR 4.1.2 Lite, HelixSR 1.9.3, HelixSR.
- **Build tools** and **Housekeeping** (remove downloads nothing uses; games keep their own copies).
- **Games with an older version**: update them from here.

Each row shows the installed and latest version and a status (Up to date, Update available, Not downloaded, Downloading, Building, Ready, Managed by system). Download buttons ask for your agreement every time and list files, sizes and total; downloading is never remembered. Checks cover size and SHA-256; a file that fails is deleted and nothing is installed. When upstream has a newer version than the list, it is shown for information only until the list is updated. Offline, the built-in list is used and downloads are unavailable. Games keep the copy they have until you update them.

### Update all

Update all downloads the outdated components, checks and unpacks them, updates MAKO Renderer, then updates the games that have an older install one by one. You agree once for the whole batch. A game that is running is skipped ("close the game, then update it"). Steam is closed only if some game's launch options need it, and you are asked first. The result shows updated, skipped (with reasons) and failed; failed games are put back as they were.

### MAKO Renderer

The Updates page shows who provides MAKO Renderer: installed by this app, a system package (`mako-renderer-bin`), a Decky plugin, or something of unknown origin. The last three are only used, never changed or overwritten; update them where they came from. If this app's install and a MAKO Decky plugin both exist, a conflict is shown: keep only one. Installing runs MAKO's own installer in your user folder and registers the Vulkan layer for your user (no root); it also creates MAKO's initial configuration (`conf.toml`) if there is none, and checks it. **Uninstall** removes it; **Also remove MAKO's configuration** is off by default, so your profiles survive. Games that still name the removed launcher are listed so you can turn MAKO off for them. **Unverified:** running MAKO's installer through this app has not been tried on real hardware.

## Repair a game, or remove everything

**Repair.** A game update, or Steam's "Verify integrity", can put the game's own files back, or something can remove the launch option the app added. The card then shows **Needs repair** with the reason. Press **Repair**: it asks nothing extra (it only restores your earlier choice), keeps the game's new files as a backup, puts the upscaler back and re-adds the launch option. If a download or closing Steam is needed, the usual questions appear. A path change of the game's executable is not damage; the MAKO profile is updated at the next rescan. If an install or removal was interrupted (for example the app was closed), a banner and **Tools > Interrupted installs** say so; nothing is deleted automatically.

**Update.** An older install shows **Update available** (for example 3.2.1 → 3.3.0) and an **Update** button.

**Remove.** Choose **None (the game's own upscaler)** in the Upscaling column, or turn MAKO off, to remove one thing. To remove everything for a game, use the ⋯ menu or the Details tab: **Remove all settings for this game**, then tick what to remove: the upscaler (every replaced file put back, `OptiScaler.ini` restored), MAKO frame generation (the wrapper taken out of the launch options; effective the next start), and **Also remove the MAKO profile** (off by default). Launch options you wrote yourself are kept; only what the app added is taken out. The upscaler cannot be removed while the game is running. The game itself is never touched.

## Take over another tool's install, and clean up leftovers

Decky Framegen, HelixSR Manager, HelixSR's own setup and DMFG leave files in game folders. The app recognises them: the card says **Installed by …**, and a banner and the Tools page list them.

- **Take over** (card, Details tab or Tools page) first shows what happens: the other tool's files are moved into a backup folder inside the game folder (`fgsa-takeover-backup`), settings it changed in `OptiScaler.ini` are put back, and its launch options are removed. It does not adopt the other tool's files: afterwards you set the game up here, and the app suggests the matching option. Files that cannot be shown to belong to that tool are left in place and listed.
- If an install is only partly recognised, you are told to remove it by hand with the tool that made it, and shown the exact text to remove from the launch options (with a Copy button). If a launch-option step is left for you, it is shown after the takeover.
- ANR FG, FSR 4 injector and installs without a record are always manual.

**Leftover files.** **Tools > Leftover files** (and a section in each game's Details tab) scans your games for files this app or another tool left behind: old backups, orphaned proxy DLLs, empty folders, logs, tool scripts. Nothing changes until you choose; chosen files go to the system **trash**, so you can get them back. Items that changed since the scan, or that are not safe to remove, are skipped; items larger than 64 MiB on another disk than the trash are left in place and listed so you can delete them yourself.

## Games from Heroic and Lutris

Heroic (Epic, GOG, Amazon, side-loaded; native or Flatpak) and Lutris games appear next to Steam games with a badge. Heroic covers are not available. Game folders are found through the launcher; if one is wrong or missing, enter the right folder in the **Details** tab (**Game folder**; it is kept until you forget it, and the games are scanned again).

A game in more than one launcher (for example a Heroic game you added to Steam) is one card with both badges joined by "+". Launch settings go to the entry the game really starts through, marked "writes here". In **Details > Where launch settings are written** you can pick another entry; what the app added moves with it.

Where launch settings are written:

| Launcher | Written to |
|---|---|
| Steam game | The game's launch options in `localconfig.vdf` |
| Non-Steam shortcut | The shortcut's launch options in `shortcuts.vdf` |
| Heroic | `GamesConfig/<game>.json`: a wrapper command and a `WINEDLLOVERRIDES` environment entry (global defaults are carried over first, so they are not lost) |
| Lutris | The game's `.yml`: `prefix_command` and a `WINEDLLOVERRIDES` entry in `env` (comments in the file are lost on the first write; a backup is made) |

How it is written (the top bar shows it for each launcher):

- **Steam not running:** written to the file, after a backup.
- **Steam running and reachable** (through Steam's local debugging port, for example when Decky Loader is installed): written live through the Steam client; no restart. **Unverified** for non-Steam shortcuts on a real Steam client.
- **Steam running and not reachable:** a dialog lists what is to be written; **Close Steam and apply**, or close it yourself and the app continues by itself. This happens before any game file is changed.
- **Heroic or Lutris running:** they rewrite their settings while open and can overwrite the change. You are asked to close them (including the tray icon); **the app never closes them for you** and continues when it sees them closed.

Frame recording (in the Details tab) is available for Steam games and shortcuts only.

## Live status and the game-start notice

### On the card

While a game runs, its card shows **Actual state** (checked every few seconds): what MAKO is really doing, and which upscaler DLLs the game really loaded (from the process's memory maps). Examples: "MAKO running: adaptive, target 120 (up to ×3)", "MAKO running (frame generation is off)", "MAKO loaded, waiting for the game", "OptiScaler loaded (winmm.dll)", "FSR 4.1 Lite installed … OptiScaler not loaded yet", "1 change needs a game restart", "MAKO did not load" with the hint to check the launch options in Details. Each line says what to do next. For HelixSR it also shows the wave size and problem lines of the log.

### The game-start notice

When you start a game while the app is open, a small card appears at the bottom right for about 10 seconds with the result per concept (loaded, waiting, or not loaded, and what to select in the game). It appears once per start, takes no focus and cannot be clicked (it has no buttons). If nothing has loaded 90 seconds after the start, it shows a warning instead. Turn it on or off, and show a test notice, in Settings.

- It needs X11 or XWayland. On a Wayland desktop the app restarts itself under XWayland; start it with `FGSA_NATIVE_WAYLAND=1` to stay on native Wayland (the notice is then unavailable).
- In Game Mode (Gamescope) it cannot be shown; the same information goes to the activity log, and the Decky plugin shows a toast.
- A game in native-Wayland exclusive fullscreen can cover it.
- **Unverified:** the notice window itself (placement, click-through, several monitors).

## The Decky plugin

The plugin puts the same program in the Quick Access menu of Game Mode (Steam Deck and similar). It uses the same settings, downloads and launch-option records as the desktop app, installs no upscaler files itself, and downloads components only after you agree. **Unverified:** it has not been run in a real Decky Loader; the Steam and Decky interface names it relies on, taken from reference plugins, are on the checklist.

### Pages

| Page | What it does |
|---|---|
| Games | The current game: the one running, else the library page that is open, else your last choice. Its two slots, what the running game has loaded, Repair or Update, **Use MAKO**, the multiplier or target FPS, the upscaler (method and version) |
| MAKO | The game's MAKO settings, applied at once: settings set (base, battery, AC), mode, target FPS, Flow, MAKO FG mode, scaling, shaders on or off; **Show all MAKO settings** |
| Updates | **Update all**, the components and their state, MAKO Renderer, **Download and build HelixSR** (keeps running when the panel is closed) |
| Settings | Notify when a game starts, language (follows Steam), FSR 4.1 build, Remote Play with MAKO, HelixSR folder, versions, and what the desktop app is for |

The confirmations are the same as on the desktop. L1 and R1 switch pages when Steam passes the buttons on. A game-start toast replaces the notice.

### What stays in the desktop app

Flatpak setup, shader parameters, the HelixSR settings form (`helixsr.ini`), OptiScaler file names, taking over other tools' installs, leftover cleanup, diagnostics and logs, adding a game folder by hand, and importing old data. Steam cannot be closed in Game Mode, so a change that needs Steam closed tells you to use the desktop app and changes nothing. Install the plugin from the ZIP as described in the README.

## Tools

The **Tools** page holds what you need rarely: Flatpak apps, Steam Remote Play, Diagnostics, Installs by other tools, Leftover files and Interrupted installs (the last three are described above).

### Flatpak apps

Lets MAKO work inside Flatpak launchers and emulators that MAKO supports (the app lists, among others, Steam, Heroic, Lutris, Bottles, Dolphin, PCSX2, RPCS3 and RetroArch when installed as Flatpaks). **Set up** installs MAKO's runtime extension (the files matching your MAKO Renderer version are downloaded if missing) and adds the permissions it needs; **Undo** removes only the permissions this app added, and the extension stays. It needs MAKO Renderer first.

### Steam Remote Play

**Enable Remote Play** replaces Steam's streaming client with MAKO's wrapper so games streamed from this PC can use MAKO; **Remove** puts Steam's own client back. It cannot be set up when Steam is a Flatpak or a system package, on other processors, or without Python; it cannot be changed while a stream runs; it tells you if a MAKO Decky plugin manages it. **Unverified:** the template has only been compared with DMFG's.

### Diagnostics

**Create report** writes a text report about MAKO (install, Vulkan layer owner, configuration check, GPU, Vulkan loader) to `~/.config/fg-scaler-assistant/diagnostics/`. If MAKO's diagnostics helper is not installed, a basic check by this app is made. **Read the report before you share it:** it can contain folder paths and the names of programs that were running, which may include your user name and your games.

## Settings

- **Language and theme**: Follow the system, 台灣正體中文 or English; Auto, Dark or Light.
- **Game-start notice**: on or off, and a test notice.
- **FSR 4.1 DLL build**: Automatic (by GPU) or one of RX 7000, RX 6000, built-in RDNA 3 and other GPUs, Steam Deck and built-in RDNA 2. Radeon RX 9000 always uses AMD's own and has nothing to choose. If a game crashes with the discrete-GPU build, try the integrated one, and the other way round.
- **HelixSR folder**: the folder in use, how it was found, and a place to give another one.
- **Unavailable options**: show them with the reason (default) or hide the ones this PC can never use.
- **Lossless Scaling**: whether it was found in Steam, and **Set up in MAKO** to point MAKO at your copy. The app never downloads it.
- **Launchers**: which are found, how many games each has, and how launch options are written now (information only).
- **Data and about**: where settings are stored, versions, licence (GPL-3.0-or-later), what was imported from the old tools, credits and the independent, unofficial notice. You can also run the first-time guide again.

## Troubleshooting

### OptiScaler file name

OptiScaler goes into the game folder under the name of a Windows DLL the game already loads. The app chooses the name in this order: your choice; the name of an existing OptiScaler install; the name the compatibility data lists for the game; `winmm.dll` for Vulkan games (dxgi.dll does not suit them); another free name if the usual one is taken; otherwise `dxgi.dll`. The plan always says which and why.

If the game stops loading, crashes after the install, or OptiScaler's menu never shows, change the name in **Details > OptiScaler file name** (or ⋯ > OptiScaler file name…) to the next one in this order and press **Use this name** (it reinstalls under the new name, and may ask to close Steam):

1. `dxgi.dll`: the default; every DirectX 11 and 12 game loads it.
2. `winmm.dll`: first fallback; helps when the game has its own dxgi.dll, another mod uses that name, or the game will not start with it.
3. `version.dll`: second fallback; good when the game starts through a launcher.
4. `dbghelp.dll`: loaded by games with crash reporters (many Unreal Engine games); also usually the one that works for Vulkan games.
5. `winhttp.dll`, 6. `wininet.dll`: last resorts, for games that go online at start.

`OptiScaler.asi` is only for games that already have an ASI loader. Names other than `dxgi.dll` and `d3d12.dll` need a `WINEDLLOVERRIDES` entry in the launch options; the app adds and later removes only that entry.

### "Not loaded"

- **"MAKO did not load":** check the game's launch options in Details (the `mako-launch` entry must be there, and the game must be started through the launcher the app writes to; use the **Launch** button). Make sure MAKO Renderer is installed (Updates) and that the game's profile exists (MAKO settings tab).
- **"… installed, not loaded yet":** select DLSS, FSR or XeSS (or what the hint says) in the game's graphics settings. It loads only then.
- **Nothing after 90 seconds:** open the Logs tab (`OptiScaler.log`, `helixsr.log`); problem lines are marked. Then try another OptiScaler file name.
- **HelixSR runs with wave32** on an RDNA 3 or newer GPU: use **Set WaveSize = 64** in Details.

### Steam or a launcher must be closed

Steam overwrites its settings when it closes and Heroic and Lutris rewrite theirs while open, so a launch-option change can be lost. The dialog tells you: **Close Steam and apply** (Steam is started again afterwards; games started from Steam stop), or close it yourself and the app continues. For Heroic and Lutris, close them completely including the tray icon; the app waits and never closes them.

### Other problems

- **"The change failed and was undone":** the game is as it was; see the log (activity drawer, or start the app with `FGSA_LOG=info`). If the message says it could not be fully undone, use **Repair** on the card.
- **Cannot switch the upscaler:** the game is running; close it. Cannot start another change: wait for the current one.
- **FSR 4.1 shows a black picture on Radeon RX 5000:** that is why it is greyed out; use FSR 3 or HelixSR.
- **Online game banned or kicked:** modified DLLs and anti-cheat do not mix; remove the upscaler (see above) and play offline or single-player.
- **A game with several entries writes to the wrong one:** change it under Details > Where launch settings are written.
- **Offline:** the built-in version list is used; downloads wait until you are online.
