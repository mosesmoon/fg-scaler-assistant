# HelixSR 3.4 (3.4.1): release layout, bridge contract and frame generation (upstream specification, T44)

Status: derived by reading the official release `HelixSR-3.4.1.zip` (294 792 182 B, SHA-256
`31ab3fcee0aa385712c123c6717dc579c60aeaeff40f705dbe91753f96ac46da`, listed in `scaler-variants.md` section 4), extracted and
read only. Nothing from it was run, copied or quoted beyond identifiers, option names, file names and a few template
lines. Citations are `file:line` relative to the release root `HelixSR-3.4.1/` (`BR` = `setup/helixsr_bridge.py`, `ST` =
`setup/helixsr_setup.py`, `SH` = `helixsr-setup.sh`, `INI` = `helixsr-scaler/OptiScaler.ini`, `SL` =
`helixsr-scaler/setup_linux.sh`, `RM` = `README.md`). Where the files contradict each other, both readings are given;
section 9 lists what only running the release could settle.

**Headline finding (design question, see section 10).** HelixSR 3.4's own frame generation ("HelixSR custom frame
generation", 2x-6x) is shipped inside HelixSR Scaler's package and is switched on by `OptiScaler.ini [FrameGen]`
alone. The release's own `setup/helixsr_bridge.py` and setup scripts do not implement that contract: they still carry the
3.0-3.3 frame-generation logic (a built `helixsr-fg` folder, provider name `HelixFG`) and treat a release without
`setup/fg` as "without frame generation". The bridge's `scaler-fg` / `--fg` therefore cannot switch 3.4's frame generation
on (section 6.4). So frame generation for 3.4 no longer goes through the bridge.

## 1. What a 3.4.1 release contains

Top level (`find` of the extracted zip, 118 files): `README.md`, `LICENSE`, `SOURCE.md`, `THIRD_PARTY_NOTICES.md`,
`helixsr-setup.{sh,ps1,bat}`, `helixsr-uninstall.{sh,ps1,bat}`, and the folders

| Folder / file | Content (as shipped) |
| --- | --- |
| `HelixSR/helixsr.dll`, `HelixSR/helixsr.ini` | HLX DLSS code only (13 250 048 B; last 32 bytes zero: no `HXSRNET1` network footer until the setup built it; version marker `HelixSR 3.4.1` in the first 4 MiB). RM:158-160, `ST:221,235-271`. |
| `HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll`, `HLX-FSR4/HLX-FSR4-built.txt` | HLX FSR 4, shipped built: footer `HLXFSR4D` at -24 bytes (checked on the file). `HLX-FSR4-built.txt:1-2`, RM:7-9. |
| `helixsr-scaler/` | HelixSR Scaler 2.3.1 (GPL-3.0; `OptiScaler.dll` carries `HelixSR Scaler v2.3.1`; `SOURCE.md:11-16`): `OptiScaler.dll`, `OptiScaler.ini`, `OptiScaler/` folder, `HelixSR-Scaler-package.txt` (its file list, 34 lines), `setup_linux.sh`, two READMEs, `Licenses/`. |
| `helixsr-scaler/OptiScaler/custom/HelixSR-FG/dlssg/{nvngx_dlssg.dll,helixsr.ini}` | **New in 3.4.0**: HelixSR's frame generation (a custom `dlssg` provider folder). `HelixSR-Scaler-package.txt:19-20`, RM:40-44. |
| `helixsr-scaler/OptiScaler/custom/HLX FSR 4 Full/ffx/{amd_fidelityfx_upscaler_dx12.dll,hlx_fsr4.ini}` | HLX FSR 4 Full as **one file** (22 876 979 B, footer `HLXFULL2` at -24, no `HLX FSR 4 (` marker, no AMD DLL next to it). Package list :16-17, RM:53-56. |
| `helixsr-scaler/OptiScaler/custom/HLX FSR 4/ffx_vk/amd_fidelityfx_upscaler_vk.dll` | HLX FSR 4 for Vulkan (3.3). Package list :18. |
| `helixsr-scaler/OptiScaler/amd_fidelityfx_upscaler_dx12.dll` (+ `.amd.dll`) | HLX FSR 4 as OptiScaler's FFX upscaler (footer `HLXFSR4D`), AMD's FSR 4.1.2 next to it. README.txt:6-8. |
| `helixsr-scaler/OptiScaler/streamline/sl.*.dll` | NVIDIA Streamline 2.14.16 plugins (MIT) that HelixSR Scaler uses in place of a game's older Streamline (the route to 6x). RM:20-22, `THIRD_PARTY_NOTICES.md:229-232`. |
| `setup/` | `helixsr_setup.py`, `helixsr_bridge.py`, `helixsr_games.py`, `helixsr_install.py`, `preset-k/` (builder data for Preset K), `lib/` (network builder; includes `setup_vk_shaders.py`), `kernels/`. **No `setup/fg/` and no `setup/hlxfsr4/`.** |

Differences from the 3.3 handling already in the code:

* Layout is unchanged from 3.0: `HelixSR/helixsr.dll` + `HLX-FSR4/` + `helixsr-scaler/` + `setup/helixsr_bridge.py` (the
  "ngx" layout; `BR:218-224,254-256`). Version is read the same way (`\0HelixSR x.y.z\0` in the DLL, `BR:788-793`).
* Same as 3.3: HLX FSR 4 ships built and without its builder (`ST:582-588`, `SH:170`), Preset K builder present
  (`setup/preset-k/out_lo.bin`, `BR:1467`), Vulkan option present (`ST:851-865`).
* New: custom frame generation in HelixSR Scaler's folder (section 5); HLX FSR 4 Full single file; HelixSR Scaler 2.3.1;
  `[HelixSR] DeepReuse` and `PauseFGInMenu` in `OptiScaler.ini` (section 7); `helixsr.ini [Upscaling] DeepReuse` and
  `NetworkResolution` in the template (`HelixSR/helixsr.ini:4-15`); faster Vulkan-shader build and "setup no longer says
  Preset K is ready when only HLX DLSS is built" (RM:35-36).
* The settings template `HelixSR/helixsr.ini` has `[Upscaling] Int8, NetworkResolution, DeepReuse`, `[Sharpening]
  Sharpener, Sharpness` (no `UseGameSlider`), `[Compatibility] WaveSize`, `[Log] Enabled` (`HelixSR/helixsr.ini:4-29`).

## 2. Setup (`setup/helixsr_setup.py`)

Arguments (`ST:3-5,33`, main `ST:692-722`): `RELEASE_DIR`, `--dlss DLL`, `--dlssg DLL` (repeatable; only used by an absent
`setup/fg`), `--yes`, `--dxc DXC`, `--keep DIR`, `--no-wave64`, `--no-fp32`, `--no-fp32h`, `--no-fp32b`,
`--no-speed-shaders`, `--no-fg`, `--fg-only`, `--status`, `--dxc-dir DIR`, `--dxc2609-dir DIR`, `--wine WINE`,
`--wineprefix PFX`, `--amd DLL`, `--no-hlx`, `--preset-k`, `--vulkan`, `--dxc-vk DXC`, `--no-cache`, `--separate-files`.
`--rebuild` is only read inside `build_hlx` (`ST:586,589`); the shell wrapper maps its own `--rebuild` to `--no-cache`
(`SH:58`).

`--status` prints one line `network=N fg=N hlx=N k=N` (`ST:703-707`; `N` is 0 or 1; documented in `ST:33`).

* `network` = the DLL's 32-byte footer `HXSRNET1` is valid (`ST:431-441`).
* `fg` = `not fg_module().fg_ready(...)` where `fg_module` imports `setup/fg/fg_setup.py`; any exception gives 0
  (`ST:423-428,442-446`). The 3.4.1 release has no `setup/fg/`, so **`fg=0` always** (reading; unverified by running).
* `hlx` = every HLX FSR 4 DLL carries `HLXFSR4D` data, **or the release has no `setup/hlxfsr4/hlx`** (`ST:705`). In 3.4.1
  the builder is absent, so **`hlx=1` always**.
* `k` = `HelixSR/k/{helixsr.dll,helixsr.ini,helixsr_modelk_kernels.pak,helixsr_modelk_weights.bin}` exist and are non-empty
  (`ST:357-364`; note `helixsr.ini` is in `K_FILES`, the bridge/our code require only the other three, `BR:942`).

Exit codes (`ST:684-688,722,563-566`; `SH:190`): 0 done; 3 frame generation not built (`build_fg`), unreachable in 3.4.1
because `build_fg` returns 0 when `setup/fg/fg_setup.py` is absent (`ST:452-453`); 4 HLX FSR 4 not built (only returned
when `--dxc-dir` was passed, `hlx_exit`, and only reachable when the builder exists: not in 3.4.1); 5 Preset K not built;
1 any other `SystemExit(message)` (the wrapper tolerates 1 only with `--fg-only`). With `--fg-only` the setup skips the
network and runs only HLX FSR 4, Preset K and frame generation (`ST:715-722`).

What the network build does and downloads for 3.4.1:

| Step | Third-party download | Source | Consent |
| --- | --- | --- | --- |
| Network (always) | NVIDIA DLSS 310.7.0 `nvngx_dlss.dll`, SHA-256 `be6e434a...6ee6e` | `raw.githubusercontent.com/NVIDIA/DLSS/v310.7.0/lib/Windows_x86_64/rel/nvngx_dlss.dll`, licence `github.com/NVIDIA/DLSS/blob/v310.7.0/LICENSE.txt` (`ST:41-43`) | the setup asks `Download it now? [Y/n]` unless `--yes` or `--dlss` (`ST:46-52,725`) |
| Shader compiler (always) | Microsoft DXC v1.9.2607 (Windows build, run through Wine on Linux) | `github.com/microsoft/DirectXShaderCompiler/releases/download/v1.9.2607/dxc_2026_07_29.zip` (`SH:29-30`); the app passes `--dxc` | by the wrapper / the app's toolchain, not by the Python |
| `--vulkan` on Linux (optional) | native Linux DXC 1.9.2609 (optional: falls back to the Windows DXC) | `.../v1.9.2609/linux_dxc_2026_09_28.x86_x64.tar.gz` (`ST:498-526`) | automatic inside `--vulkan` |
| Python/numpy (wrapper only) | portable Python (python-build-standalone) and numpy from PyPI | `SH:27-28,106-114` | wrapper's own prompt |
| HLX FSR 4 | **none in 3.4.1**: no builder (`ST:585-588`), DXC 1.9.2609 for Windows is fetched only if `setup/hlxfsr4` exists (`SH:170`, `ST:545-559`); AMD's driver package is not downloaded (`ST:610-612` unreachable) | | |
| Frame generation | **none in 3.4.1** (no `setup/fg`; 3.0-3.3 era builds downloaded NVIDIA DLSS Frame Generation 310.3 and the NGX core, `ST:17-20`) | | |
| Preset K (optional) | none extra (same DLSS DLL; `--fg-only` path calls the same download, `ST:720`) | | |

Consequences for the consent gate: for 3.4.1 only NVIDIA's DLSS DLL (and the compiler/runtime tools) are downloaded; no AMD
download and no frame-generation download. The release's `THIRD_PARTY_NOTICES.md:240-246` lists DXC 1.9.2607 and 1.9.2609,
Python and numpy as the tools the setup fetches (both DXC releases are listed there although 3.4.1 needs 2609 only for the
optional Linux Vulkan build).

Rebuild conditions as the setup itself sees them (`SH:142`): a build is due when `network=0`, or `hlx=0`, or `fg=0` while
the wrapper has frame generation enabled (`HAS_FG`, `SH:67-68,127`: with no `setup/fg` the wrapper forces `FG=1`), or Preset K
is wanted and not ready. For 3.4.1 only `network`, Preset K and (with `--vulkan`) the Vulkan record matter; `--vulkan` on an
already built network needs the network built again (it is part of it, `ST:851-865`; recorded as `vulkan` in
`helixsr_setup.json`, `ST:875-877`).

## 3. Bridge (`setup/helixsr_bridge.py`)

Call: `python3 -I helixsr_bridge.py RELEASE_DIR COMMAND [--option value]...` (`BR:5`); every option takes exactly one
value, `--folder` may repeat, a bare flag is an error (`BR:1709-1722`). Answer: one JSON object on stdout with `protocol`
(1), `ok`, `messages`, and `error` / `trace` on failure; exit code 0 on success, 1 otherwise (`BR:1725-1744`, `BR:68`).
Commands (`BR:35-56`, table `BR:1696-1699`): `status`, `games [--folder DIR]...`, `install --game DIR [--way
auto|scaler|fsr] [--scaler DIR --scaler-version V] [--scaler-name NAME] [--fg on|off] [--anticheat-ok ...]`,
`scaler-fg --game DIR --on true|false`, `remove --game DIR`, `settings-get --game DIR`, `settings-set --game DIR --values
JSON`, `reset-settings --game DIR [--scaler DIR]`, `log --game DIR`, `rollback --game DIR`.

Differences from what the code passes today: none in the argument names. `--anticheat-ok` is parsed and ignored (`BR:45`).
`--fg` is validated only for the scaler way (`BR:1504-1506`). The release carries `HelixSR-previous.zip` handling for
`rollback` (`BR:981-1174`), which the Rust command set does not use.

`status` answers `version`, `network_ready`, `fg_ready`, `fg_reason`, `fg_available` (is `setup/fg/fg_setup.py` there:
**false in 3.4.1**, `BR:1463`), `hlx_ready`, `k_available`, `k_ready`, `release` (`BR:1455-1470`).

Pairing: the ngx layout needs HelixSR Scaler 2.0.0 or newer (`SCALER_FOR_NGX`, `BR:743-744,766-776`); 3.4.1 ships 2.3.1. The
dedicated-FG-loader check applies only when the release has `HelixSR/helixsr_fg.dll` (`BR:777-785`), which 3.4.1 does not.

`install --way scaler` (`BR:862-976`, `BR:1498-1524`):

1. requires the network built (`BR:878-879`, `network_ready` through `--status`, `BR:127-151`: `network=N fg=N`, 120 s limit, run
   with `-I`);
2. copies **every file of `HelixSR-Scaler-package.txt`** except the README/setup files, `!! ` lines and paths under
   `HelixSR/`, `HelixSR-fsrfg/`, `HelixSR-Scaler-backup/` (`BR:187,805-820,924-925`), `OptiScaler.dll` under the chosen
   name; so `OptiScaler/custom/HelixSR-FG/dlssg/*`, `custom/HLX FSR 4*/…`, `OptiScaler/streamline/*` and `OptiScaler.ini`
   all go into the game and into the record `HelixSR-Scaler.files`;
3. puts `HelixSR/helixsr.dll`, Preset K (`HelixSR/k/…` when built), HLX FSR 4 (already in the package) and the record with
   `# layout=ngx` (`BR:938-958`);
4. an update keeps the game's `OptiScaler.ini` (`BR:887,959-960`) and moves a 2.0 install (`HelixSR-fsrfg`) to `HelixSR`
   (`BR:895-900,928-938`); a 3.3 install is the same layout, a plain update;
5. `write_scaler_defaults`: where `OptiScaler.ini` leaves them on auto, ngx layout sets `[Upscalers] Dx12Upscaler = dlss`
   (`ffx` also becomes `dlss`), `[DLSS] HelixSR = true`, `[Plugins] LoadAsiPlugins = true` (`BR:674-697`);
6. frame generation: `fg_files = put_fg(release, t)` is **empty** for 3.4.1 (`BR:563-588`, because `fg_dir` is None, `BR:307-320`),
   so `fg_want` becomes False and `write_scaler_fg(t, False)` runs: it drops the old `[HelixSR] FrameGeneration` /
   `FGPresent` lines and `fg_clear`s the choice only when `FGNvngxReplacement` is one of `helixfg`, `nukems`, `helixsr`
   (`BR:471-473,626-632,635-671`); message `frame generation is not set up: HelixSR Scaler installed for upscaling only`
   (`BR:963-964`). `--fg on` is therefore ignored for 3.4.1.

`remove` reads the record, deletes every listed file, the made files (`BR:200-205`), restores `HelixSR-Scaler-backup/`
and prunes folders left empty, including the parents of listed files (`BR:823-859`). It does not know any 3.4 specific file
beyond the record, which already lists `OptiScaler/custom/HelixSR-FG/dlssg/*` (they came from the package).

Settings through the bridge: `settings-get/-set` for HelixSR Scaler accept only `HelixSR.WaveSize` (`auto|64|32`) and
`HelixSR.QuickFlow` (`off|fast|fastest`; aliases `on/true/1/quickflow` = fast, `false/0/best` = off); `HelixSR.FGPreset` is
**retired** (accepted and ignored, `BR:77-88,1214-1228`). Any other name, including `Int8`, `DeepReuse` and `PauseFGInMenu`,
is `unknown setting` (`BR:1219-1220`), so those must be edited in `OptiScaler.ini` directly. The FSR-way settings
(`helixsr.ini`) accept `Sharpening.Sharpener|Sharpness|UseGameSlider` and `Compatibility.WaveSize` only (`BR:70-75,1433-1450`).

`game_json` fields relevant to frame generation (`BR:1288-1325`): `frame_generation` ('on'/'off'), `fg_possible` (the game has
`sl.dlss_g.dll` outside HelixSR's and OptiScaler's folders, `BR:1059-1089`), `fg_other` (`[FrameGen]` picks another
provider), `fg_installed`, `fg_unsupported` (helixsr.log says no 32-lane waves, `BR:598-609`), `scaler_missing`, `scaler_seen`,
`scaler_layout` ('ngx' for 3.x), `previous`, `game_fg`.

## 4. Install layouts the bridge recognises (`BR:211-224`, `BR:226-237`)

| Layout (`layout(t)`) | HelixSR folder in the game | DLL | Record marker |
| --- | --- | --- | --- |
| `ngx` | `HelixSR/` | `HelixSR/helixsr.dll` | `# layout=ngx` in `HelixSR-Scaler.files` and the DLL listed (releases 3.0-3.4) |
| `new` | `HelixSR-fsrfg/` | `HelixSR-fsrfg/amd_fidelityfx_dx12.dll` | none (HelixSR 2.0); an update moves it to `HelixSR/` |
| `old` | `HelixSR/` | `HelixSR/helixsr.dll` | record lists the DLL without `# layout=ngx` (HelixSR Desktop 1.0 and 1.x); frame generation parked in `helixsr-fg.off`, own switch `[HelixSR] FrameGeneration`; an update moves it to the release's layout (`BR:895-900`) |

Also recognised and removable: the earlier DLSS loader and the setup scripts' OptiScaler way (`BR:33-34,1233-1242`).

## 5. Frame generation in 3.4 (HelixSR custom frame generation)

Stated by the release: "HelixSR custom frame generation (new). 2x up to 6x (one to five generated frames per real one)
... It ships in HelixSR Scaler's folder (`OptiScaler/custom/HelixSR-FG`) and works in games with DLSS Frame Generation: set
`FGInput=nvngxfg` in OptiScaler.ini (HelixSR Scaler points `FGNvngxReplacement` at it already). Settings in
`OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini`" (RM:40-44; tested in Final Fantasy VII Rebirth, 4x, BC-250, Linux).

* **Prerequisites.** (a) DirectX 12 game with DLSS Frame Generation (Streamline's `sl.dlss_g.dll`): INI:31-33 "switch it on in
  the game; the game's Streamline presents HelixSR's frames", INI:104 "DirectX 12 only"; the bridge's own detection of
  "the game has DLSS Frame Generation" is `sl.dlss_g.dll` in a folder other than HelixSR's, OptiScaler's or the backup
  (`BR:1056-1089`; `nvngx_dlssg.dll` also counts as the game's own FG, but only `sl.dlss_g.dll` is `DLSSG_FILE`). (b) HelixSR
  Scaler installed (its package carries the FG files; RM:41-42). (c) **Nothing to build and nothing to download for it** in
  3.4.1 (section 2): the files come with the package and are copied into every HelixSR Scaler install (section 3 step 2).
  README line 169-170 ("Frame generation needs more files: install it with the setup or HelixSR Desktop") and line 12
  ("This release has no HelixSR frame generation") are stale text of the 3.x era and contradict RM:40-44; see section 9.
* **Files in a game** (Scaler way, recorded in `HelixSR-Scaler.files`; paths relative to the `.exe` folder):
  `OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll` (1 256 448 B) and `OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini`
  (618 B), plus Streamline 2.14.16 in `OptiScaler/streamline/` (`HelixSR-Scaler-package.txt:19-20,26-30`). The other layouts
  (`new`, `old`) are 2.0/1.x installs and keep their own `helixsr-fg` folders; they never contain the 3.4 files.
* **On/off.** `OptiScaler.ini [FrameGen] FGInput`: `nvngxfg` = on, `auto` or `nofg` = off (documented values `INI:77-86`;
  default `auto` = `nofg`). `[FrameGen] FGNvngxReplacement = HelixSR-FG` (INI:95-108: "the name of a folder in the 'custom'
  folder that has a 'dlssg' folder with an nvngx_dlssg replacement dll"); the shipped template already has this value
  (INI:108), `FGInput=auto` (INI:86), `Enabled=auto` ("With dlssg FG Input, auto follows the game's DLSS FG setting",
  INI:72-75). `FGOutput` stays `auto` (INI:88-93). `RM:40-44` says only `FGInput=nvngxfg` is needed because the provider is
  pre-set; an update that keeps the user's old `OptiScaler.ini` keeps whatever provider that file had (3.3 wrote
  `HelixFG`, 2.0 `HelixSR`; `BR:635-671`), so a writer must also set the provider to `HelixSR-FG`.
  **How the provider value is resolved** (strings in `helixsr-scaler/OptiScaler.dll`, read not run, supplied by the project
  owner's review): `Custom DLSSG from custom\%s\dlssg` and `ResolveFGNvngx FGNvngxReplacement={} isn't a replacement or a
  folder with dlssg in {}`. So `FGNvngxReplacement` takes either a built-in replacement name or the NAME OF A FOLDER under
  `OptiScaler/custom/` that contains `dlssg/`; the package ships `OptiScaler/custom/HelixSR-FG/dlssg/`, so
  `FGNvngxReplacement=HelixSR-FG` selects it. `HelixSR` is also a built-in name in the same DLL (`FGInput = nvngxfg,
  FGNvngxReplacement = HelixSR`), so it is accepted on read. The same DLL has `SetHelixSRFg HelixSR Scaler: HelixSR frame
  generation switched off in the menu (FGInput, FGNvngxReplacement auto)`: **the in-game menu's "off" sets both keys to
  `auto`**. Reading therefore treats `FGInput` on `auto`/`nofg` as off whatever the provider says, and `nvngxfg` with the
  provider on `auto` as off; switching on always writes both keys. Because the value names a folder, the gate checks that the
  folder `OptiScaler/custom/HelixSR-FG/dlssg/` with its `nvngx_dlssg.dll` is in the game.
* **Multiplier and dynamic multi frame generation** (RM:20-27; INI:358-388):
  * `[DLSSG] OverrideInterpolationCount` (INI:369-371: "For overriding game's value sent to SL ... Default (auto) is no
    override"); the neighbouring `InterpolationCount` documents `1 = 2X | 2 = 3X | 3 = 4X | 4 = 5X | 5 = 6X` (INI:361-364).
    RM:21-22 names the override as the setting to pick the multiplier. So the multiplier 2-6 is `OverrideInterpolationCount`
    = 1-5 (the encoding of the override is assumed equal to `InterpolationCount`: unverified). `auto` = the game's own
    setting.
  * Dynamic MFG: `[DLSSG] OverrideForceDMFG = true` plus `[DLSSG] FramerateTargetDMFG = <fps>` (RM:23-26; INI:373-377,384-388;
    off by default, target `0.0` = the monitor's refresh rate, the menu allows up to 600). INI:373-377 states "Requires
    Streamline 2.11" and "Requires Nvidia Blackwell or any AMD/Intel (Nvngx FG)". With a non-zero `FramerateTargetDMFG` the
    multiplier cannot be adjusted by hand (INI:384-388). `ForceDMFG` (INI:378-381) is OptiScaler's own DLSSG output, not this path.
  * Cap: `custom/HelixSR-FG/dlssg/helixsr.ini [DlssFrameGeneration] MaxGeneratedFrames = 5` (default 5; 1-5 = 2x-6x; "how many
    the game uses: the game's own setting, or OptiScaler.ini [DLSSG] OverrideInterpolationCount (Dynamic MFG: [DLSSG]
    OverrideForceDMFG = true)", `custom/HelixSR-FG/dlssg/helixsr.ini:2-9`).
  * Quality / latency (same file, read when the game starts): `SceneChange = on|off` (default on; off = never pauses),
    `LatencyPacing = on|off` (default on) (`custom/HelixSR-FG/dlssg/helixsr.ini:4-5,7-9`, RM:26-30).
  * HelixSR Scaler setting `[HelixSR] PauseFGInMenu = true|false` (default auto = false): frame generation off while the menu is
    open (INI:18-19, RM:33-34).
  * `[HelixSR] QuickFlow = off|fast|fastest` (default auto = off = "Best") is documented as "Frame generation quality (NVIDIA's
    full frame generation)" and copied by HelixSR Scaler to `helixsr.ini [DlssFrameGeneration] QuickFlow` (INI:36-40;
    `BR:79-82`). It belongs to the 3.0-3.3 NVIDIA-based frame generation; whether the 3.4 custom FG reads it is not stated
    (section 9).
* **Known issues stated upstream** (RM:60-67): the HelixSR Scaler menu (Insert) is interpolated too while open and fast camera
  turns can leave a faint halo around characters; a game can freeze at startup with Preset K when the Steam overlay is on; Preset K
  with `DeepReuse` 1:2/1:4 had one GPU hang on a BC-250 at 1440p; HLX FSR 4 Full with 1:2/1:4 ghosts; Preset K can sparkle on foliage.
  Fixed in 3.4.1: frame generation no longer reported unavailable on GPUs without native 16-bit math (RM:28-30). Not from the
  release but from `SP/upstream/DeckyHelixSRManager/README.md`: a crash with HelixSR 3.4.0 through HelixSR Scaler in one game
  (HLX DLSS memory fault, not frame generation).
* **Retired / stale names in the shipped files** (do not write them for 3.4): the provider names `HelixFG` (bridge
  `BR:470,472`, a file from HelixSR Scaler's 3.x package that 3.4.1 no longer ships) and `HelixSR` (`SL:562,570,587`, `INI:85,105`,
  the built-in provider that needs `HelixSR-fsrfg\amd_fidelityfx_dx12.dll`); the `[HelixSR] FrameGeneration` and `FGPresent`
  switches (removed by the bridge, `BR:473,653-654`); `HelixSR.FGPreset` and "Preset C" (`BR:79-85`).

## 6. How the release's own tools behave with 3.4 frame generation (static reading)

1. `SL:417-439` (HelixSR Scaler's setup script) copies a `helixsr-fg` folder only if it contains `nvexec64.dll`, `_nvngx.dll` and
   `nvngx_dlssg.dll` (the 3.0-3.3 NVIDIA-based layout): never true in 3.4.1; the package files, including
   `custom/HelixSR-FG`, are copied by the generic loop (`SL:510-516`). It wires frame generation as `FGNvngxReplacement=HelixSR`
   only when it found such files (`SL:557-587`).
2. `helixsr_install.py` (the release's text front end) treats a release without `setup/fg` as "without HelixSR frame
   generation": it says nothing about it and filters the bridge's frame-generation messages (`setup/helixsr_install.py:35,226,242,
   266-269,305`).
3. `fg_dir(release)` is always None (`BR:307-320`, `--status` gives `fg=0`), so `put_fg` returns `[]`, `fg_installed` is false for
   a 3.4 game (it looks for `OptiScaler/HelixFG.dll` or a `HelixSR/helixsr-fg` DLL folder, `BR:504-513`), and `fg_choice`
   returns `other` once `[FrameGen]` has `FGInput = nvngxfg` with `FGNvngxReplacement = HelixSR-FG` because that name is not
   in `FG_PROVIDERS` (`BR:471,486-495`).
4. `scaler-fg --on true`: `scaler_set_fg` requires `fg_installed` and otherwise `fg_dir(release)`; with both missing it
   raises `frame generation is not set up: use Set up frame generation first` (`BR:729-731`). `scaler-fg --on false` runs
   `write_scaler_fg(t, False)`, which clears `FGInput` only for the providers in `FG_PROVIDERS`: a 3.4 choice (`HelixSR-FG`)
   is left untouched, i.e. **the bridge can neither switch 3.4 frame generation on nor off**. If a future bridge made it
   installed, it would write `FGNvngxReplacement = HelixFG` (`BR:470,656`), which does not exist in 3.4.1's package.
5. `reset-settings` for a Scaler install copies the package's `OptiScaler.ini` over the game's and then calls
   `write_scaler_fg(t, True|False)` depending on `fg_installed` (`BR:1633-1652`): with 3.4.1 that is `False`, which leaves the
   template's `FGNvngxReplacement=HelixSR-FG`, `FGInput=auto` as shipped (frame generation off).
6. An update from 3.3 (or 2.0) with frame generation on (`FGInput=nvngxfg`, provider `HelixFG`/`HelixSR`) ends with both keys back
   to `auto` (`fg_clear`, `BR:626-632,953,962`), i.e. off, and with the provider no longer set to `HelixSR-FG` (the kept
   `OptiScaler.ini` is the old one, `BR:959-960`).
7. HelixSR Desktop 1.6.1 (the `.deb` of the same v3.4.1 release, unpacked and read, not run) ships its own
   `bridge/helixsr_bridge.py`, and it is OLDER in behaviour than the zip's copy: provider name `HelixSR`, frame generation
   detected by the 2.0-style `helixsr-fg` folder (`nvexec64.dll`, NVIDIA's files), no reference to `custom/HelixSR-FG`, no
   multiplier or dynamic settings. So neither shipped bridge can switch 3.4's frame generation and the Desktop app is not a
   fix.

## 7. Settings of 3.4

HelixSR Scaler's own file, `OptiScaler.ini`, section `[HelixSR]` (`INI:2-40`; `auto` = default; a restart of the game applies
them; HelixSR Scaler copies them to `HelixSR/helixsr.ini` when the game starts, `INI:4-6`, README-Linux.txt:39-41):

| Key | Allowed | Default | Since |
| --- | --- | --- | --- |
| `Int8` | `auto`, `on`, `off` | auto | 1.9 (`INI:10-12`) |
| `DeepReuse` | `auto`, `exact`, `1:2`, `1:4` | auto = exact (or what `HelixSR/helixsr.ini` says) | 3.4.1 in `OptiScaler.ini` (RM:31-32, `INI:14-16`); 3.4.0 in `helixsr.ini [Upscaling]` only (RM:45-47) |
| `PauseFGInMenu` | `true`, `false` | auto = false | HelixSR Scaler 2.3.1 / 3.4.1 (RM:33-34, `INI:18-19`) |
| `VulkanComputeQueue` | `true`, `false` | auto = false | (`INI:21-25`) |
| `WaveSize` | `auto`, `64`, `32` | auto = 32 | (`INI:27-29`) |
| `QuickFlow` | `auto`, `off`, `fast`, `fastest` | auto = off | (`INI:36-40`) |
| `DlssModel` (not in the 3.4.1 template; read by the existing code) | auto/`k` | auto | 3.2.1 |

`HelixSR/helixsr.ini` (FSR drop-in and the file HelixSR itself reads, `HelixSR/helixsr.ini:1-29`): `[Upscaling] Int8 =
auto|on|off`, `NetworkResolution = full|fast`, `DeepReuse = exact|1:2|1:4` (default exact; not at Ultra Performance, not in the
Vulkan build, RM:45-47); `[Sharpening] Sharpener = off|nvidia|rcas`, `Sharpness = 0.0-1.0`; `[Compatibility] WaveSize =
auto|32|64`; `[Log] Enabled = true`. Preset K's `HelixSR/k/helixsr.ini` follows the same keys (RM:98-100). HLX FSR 4 Full:
`custom/HLX FSR 4 Full/ffx/hlx_fsr4.ini [HLX] DeepReuse = exact|1:2|1:4` (default exact), `Int8 = 1`, `OwnRuntime`, `OwnKernels`
(`hlx_fsr4.ini:1-20`). Frame-generation keys: section 5.

Upscaler choice keys (`[Upscalers]` `Dx11Upscaler`, `Dx12Upscaler`, `VulkanUpscaler`; custom folder names such as `HLX FSR 4
Full`; `[FSR] UpscalerIndex`) are unchanged from 3.3 (`INI:45-65`).

## 8. HLX FSR 4 Full and the FSR drop-in

HLX FSR 4 Full is now one file per game: `OptiScaler/custom/HLX FSR 4 Full/ffx/amd_fidelityfx_upscaler_dx12.dll` with
`hlx_fsr4.ini`, selected by `Dx12Upscaler = HLX FSR 4 Full`; no AMD FSR DLL next to it (RM:53-56). It carries footer `HLXFULL2`
(not `HLXFSR4D`) and no `HLX FSR 4 (` marker, so file checks written for HLX FSR 4 do not match it. It is available for every
RDNA card (RX 5300/5500 and RDNA 2-3 INT8; RX 5000/7000 untested), RM:53-56. The FSR drop-in is `HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll`
(unchanged: RM:173-182); the zip ships it built, so the drop-in needs no network build (`can_install` for the Fsr way depends
on `hlx_built`, which is true in the shipped file).

## 9. Unverified (only running the release would settle)

General caveat for everything below and above: none of it was exercised on real hardware; upstream states tests on a
BC-250 (Linux) only, an RX 6700 for Preset K and HLX FSR 4 Full, and no Steam Deck or NVIDIA result for frame generation.

Settled by the DLL's own strings (no longer unverified): that `FGNvngxReplacement=HelixSR-FG` selects the shipped provider
(section 5, "How the provider value is resolved"), and that the menu's "off" sets both `[FrameGen]` keys to `auto`.

1. Whether switching on needs anything besides `[FrameGen] FGInput = nvngxfg` with the provider (`Enabled`, `FGOutput`,
   `[DLSSG]` settings). RM:43 says only the input; the menu (Insert) is also said to pick frame generation (RM:21-22).
2. **The value encoding of `[DLSSG] OverrideInterpolationCount`** (1-5 = 2x-6x assumed from `InterpolationCount`,
   INI:361-371); whether `0` means off; whether the override is capped by `MaxGeneratedFrames`; what `MaxGeneratedFrames`
   below 5 does when the game's own setting asks for more.
3. **Dynamic MFG**: the allowed `FramerateTargetDMFG` range in the file (README: menu targets up to 600; the ini says `0.0` =
   monitor's refresh rate; the code accepts 10 - 600, the 10 coming from the XeFG section's wording); the Streamline / GPU
   requirements stated in INI:373-377 versus the Streamline 2.14.16 HelixSR Scaler brings (RM:20-22); which of
   `OverrideForceDMFG` (game's own DLSSG) and `ForceDMFG` (OptiScaler's output) applies to this provider.
4. Whether `[HelixSR] QuickFlow` and the bridge's `QuickFlow` aliases still affect 3.4's frame generation (the text calls it
   NVIDIA's full frame generation; INI:36-40).
5. `--status` printing `fg=0` always and `hlx=1` always in 3.4.1 (derived from code, `ST:423-446,705`); exit code 3 never occurring.
6. The zip bridge's `scaler-fg --on true` raising the "not set up" error and `--fg on` being ignored for 3.4.1 (derived from
   code, section 6); settled for HelixSR Desktop 1.6.1's bridge (section 6 item 7): it cannot either.
7. That `HelixSR-Scaler-package.txt` is what the bridge copies (the list is read at `BR:805-820`; the files exist on disk), and
   that `remove` takes the frame generation files out again (follows from the record, `BR:823-859`).
8. `Frame generation is no longer reported as unavailable on GPUs without native 16-bit math`: the `fg_unsupported` log line
   (`BR:598-609`, Vega/Polaris) may now be stale for 3.4.1.
9. `README.md:12` ("This release has no HelixSR frame generation") versus `README.md:40-44` and `THIRD_PARTY_NOTICES.md:6,142`
   (frame generation ships in `OptiScaler/custom/HelixSR-FG`): read as stale text in line 12.
10. Settings added for 3.4 whose minimum release is inferred from the README's "New in" lists: `VulkanComputeQueue` (3.4.0),
    `NetworkResolution` (3.4.0; present in the 3.4.1 template, introduction unknown), `PauseFGInMenu` and `[HelixSR]
    DeepReuse` (3.4.1). The 3.4.1 template lacks `Sharpening.UseGameSlider` and `Upscaling.UpscaleFilter`; they are not treated as
    retired (nothing says so).

In the code, every setting whose encoding or effect is listed above carries `verified: false` in `hxscaler::HX_SETTINGS`
(`OverrideInterpolationCount`, `OverrideForceDMFG`, `FramerateTargetDMFG`, `MaxGeneratedFrames`, `QuickFlow`).

## 10. Design decision (option A, ruled by the coordinator)

The task brief assumed that 3.4 frame generation goes through the bridge (`--fg`, `scaler-fg`) and is gated on "frame generation
built". For 3.4.1 it does not: nothing is built, nothing is downloaded, the files come with HelixSR Scaler's package, and neither
shipped bridge (the zip's, nor HelixSR Desktop 1.6.1's older one) can switch it (section 6). Decision:

* For HelixSR 3.4 and newer ([`FrameGenKind::Custom`]) frame generation is switched and configured by writing `OptiScaler.ini`
  directly through `fgsa_scaler::ini` (atomic write, no backup, every other line untouched; `hxscaler::set_fg`,
  `hxscaler::write_fg_config`), never through `scaler-fg`. Install, update and remove keep going through the bridge. For 2.0
  ([`FrameGenKind::Dlssg`]) the bridge path is unchanged.
* Provider written: `FGNvngxReplacement=HelixSR-FG` (template and README value, and the name of the folder the files live in);
  on read `HelixSR-FG`, `HelixSR` and `HelixFG` (any case) are HelixSR's. Switching on writes both `FGInput=nvngxfg` and the
  provider; off sets `FGInput` back to the template's `auto` and leaves the provider (and only when HelixSR's choice is the one
  on). The existing 2.0 reader accepts the same names.
* Gating for 3.4: HelixSR Scaler (3.x record) installed in the game; the game has DLSS Frame Generation (`GameLayout::dlss_fg`);
  `OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll` is in the game. There is no "built" condition and no extra consent.
  The files-missing case reuses `FgBlock::NotBuilt` (no new variant, so the service crate's exhaustive match keeps compiling).
* An update returns `HxOutcome::fg_before` / `fg_after`; an update that was not asked for a state keeps frame generation on
  where the game has DLSS Frame Generation (written after the installer ran, which clears the older provider's choice).
* Typed settings: `hxscaler::HX_SETTINGS` (file, section, key, allowed values, default, minimum version, `verified`),
  `FgConfig` (multiplier 2-6 stored as `OverrideInterpolationCount = multiplier - 1`, dynamic and target frame rate, cap,
  `SceneChange`, `LatencyPacing`, `PauseFGInMenu`) with validation and tolerant reads; `hxsettings::SETTINGS_34` adds `DeepReuse`
  and `NetworkResolution` to `helixsr.ini`'s table.
