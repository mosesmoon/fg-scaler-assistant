# Upscaler variants — OptiScaler, FSR 4, HelixSR (upstream specification, T18)

Audience: engineers implementing `fgsa-scaler` (T27, T29, and the manifest/compat data of T17). Read from source on 2026-11-27/28; no release binary was downloaded and no upstream script was run. Release metadata comes from the GitHub API (`assets[].digest` is GitHub's SHA-256).

## 0. Sources and conventions

| Prefix | Repository (commit read) | Role |
| --- | --- | --- |
| `DF/` | xXJSONDeruloXx/Decky-Framegen @ `96eb17b0` (2026-07-26, release `v0.17`) | Origin of `fgmod`, the OptiScaler patch logic and the four stock FSR 4 variants. Assets in `defaults/assets/`. |
| `DMFG/` | MWGIH/DeckyMultiFrameGen @ `5bfa28f4` | Copy of DF's `main.py` as `py_modules/multifg/optiscaler.py` plus the added variants (`fsr4lite.py`, `fsr4overrides.py`), HelixSR-in-OptiScaler (`helix_opti.py`). |
| `DHSM/` | PeroTuncay/DeckyHelixSRManager @ `a08adf14` | HelixSR Manager plugin. |
| `HX/` | lonewolf0622/HelixSR (README, LICENSE only; source is closed) | HelixSR upstream. |
| `SA/` | scratchpad `scaler-assistant` (our Python tool) | Our current FSR 4 / HelixSR handling. |

Citation form `prefix/path:line`. Where `DF/defaults/assets/fgmod.sh` and `DMFG/assets/optiscaler/fgmod.sh` differ it is stated (only one line differs, line 261).

### 0.1 Findings that matter for the design

1. **Our pins are stale against upstream stable.** OptiScaler stable is now **v0.9.5** (2026-11-16); Decky Framegen v0.17, DMFG and `SA/` still pin **0.9.4**. 0.9.5 bundles FFX 2.4 SDK / FSR 4.1.2 with INT8 for RDNA2/APUs and an `Fsr4ForceEnableInt8` setting; this may make parts of the "Lite" and nightly stack unnecessary (section 1.1, open question 1).
2. **Two different upstream files are both called `amdxcffx64.dll`** (official 4.1.1 from tag `fsr-4-1-1`, and Valve's from tag `fsr-4-1-1-rdna2`). DF/DMFG save the Valve one under a different local name; both land in the game folder as `amdxcffx64.dll` (section 2.1).
3. **`OptiPatcher_rolling.asi` is a pinned mirror**, not the upstream `rolling` asset, which is replaced in place (section 1.2).
4. **HelixSR is closed-source freeware.** It may be redistributed only unmodified and complete, and the network it builds on the user's PC from NVIDIA's DLL must never be shared (`HX/LICENSE:9-19`). FG-Scaler must download the official zip on the device and run HelixSR's own setup (as DMFG does); it must not mirror or repack HelixSR.
5. **Latest HelixSR is v3.4.1** (2026-11-17), newer than the 1.8-3.3.x range `SA/packaging/upstream.json` was checked against.

## 1. OptiScaler

### 1.1 Stable release asset

| | Latest stable (upstream) | Pinned by Decky Framegen v0.17 / DMFG / `SA/` |
| --- | --- | --- |
| Tag | `v0.9.5`, published 2026-11-16T19:17:35Z | `v0.9.4`, published 2026-07-18T21:46:07Z |
| Asset | `Optiscaler_0.9.5-final.20261116.7z` | `Optiscaler_0.9.4-final.20260718._MM.7z` |
| URL | https://github.com/optiscaler/OptiScaler/releases/download/v0.9.5/Optiscaler_0.9.5-final.20261116.7z | https://github.com/optiscaler/OptiScaler/releases/download/v0.9.4/Optiscaler_0.9.4-final.20260718._MM.7z |
| Size (bytes) | 70 418 897 | 55 016 448 |
| SHA-256 | `77e3ed76bed04e1fb32bacb5a72799ff172f3da22ed5231c0cf3e84fe6761662` | `575cb4df866116093df75af607e37fd70e10f5163e0f23fd5c804142e80ef0ad` |
| Source of the value | `gh api repos/optiscaler/OptiScaler/releases/latest` | `DF/package.json` `remote_binary[0]`; `DMFG/assets/optiscaler/remote_binary.json:3-6`; `SA/scaler_assistant/components.py:61-75`; confirmed against `gh api …/releases/tags/v0.9.4` |

The archive is a `.7z` that needs a BCJ2-capable extractor: DF runs `7z x -y -o<dir> <archive>` with `LD_LIBRARY_PATH` emptied (`DF/main.py:359-381`); `SA/` searches `7zz`, `7zzs`, `7z`, `7za`, then `bsdtar` (`SA/scaler_assistant/components.py:136-151`, plan decision 8 bundles `7zzs`). 0.9.5's release notes call 0.9 "Maintenance Mode … as is" and state it bundles OptiScaler 0.9.5-final (signed), Fakenvapi 1.4.1, Nukem dlssg_to_fsr3 0.130, FFX 2.4 SDK with FSR 4.1.2 "(now with official RDNA2 and APU INT8 support)", FSR-FG 4.0.2 and XeSS 3.0.2 (https://api.github.com/repos/optiscaler/OptiScaler/releases/tags/v0.9.5, `body`). Whether the 0.9.5 archive uses BCJ2 like `…_MM.7z` was not checked.

Members of the 0.9.4 archive that tools copy (union of `DF` `SUPPORT_FILES`/`check_fgmod_path` and `SA` `members`): `OptiScaler.dll`, `OptiScaler.ini`, `fakenvapi.dll`, `fakenvapi.ini`, `dlssg_to_fsr3_amd_is_better.dll`, `amd_fidelityfx_dx12.dll`, `amd_fidelityfx_framegeneration_dx12.dll`, `amd_fidelityfx_upscaler_dx12.dll` (SHA-256 `d0dcccc74a43c44ba435b7a369b456e0970d8a4464e4bd683119b374f2c9fb46`, "archive-native" FSR 4.1.1 / FFX 2.3 SDK, `DF/main.py:70-78`), `amd_fidelityfx_vk.dll`, `libxess.dll`, `libxess_dx11.dll`, `libxess_fg.dll`, `libxell.dll`, directory `D3D12_Optiscaler/`, and `Licenses/…` (`DF/main.py:1051-1073`; `SA/components.py:67-72`). Treat the member list as derived: the archive was not listed.

### 1.2 Nightly / pre-release DLL and OptiPatcher (used by Decky Framegen)

Decky Framegen bundles seven `remote_binary` entries (`DF/package.json`, mirrored in `DMFG/assets/optiscaler/remote_binary.json`). The first is the upstream OptiScaler release; the other six are hosted in the plugin author's repository `xXJSONDeruloXx/OptiScaler-Bleeding-Edge` so the URL stays stable. Sizes and SHA-256 below were checked against the release API.

| File | URL (tag in `…/OptiScaler-Bleeding-Edge/releases/download/<tag>/`) | Size (bytes) | SHA-256 | Role |
| --- | --- | --- | --- | --- |
| `Optiscaler_0.9.4-final.20260718._MM.7z` | upstream `optiscaler/OptiScaler` `v0.9.4` | 55 016 448 | `575cb4df…ef0ad` | stock OptiScaler (section 1.1) |
| `amd_fidelityfx_upscaler_dx12.dll` | `opti-9-2-a` | 41 036 800 | `c7720bc16bede334f59a1a32cd22edbcbbb159685ed5240e61350a5fb0bc8a94` | FSR 4.0.2c INT8 "with RDNA2 fix"; the `rdna23-int8` upscaler. Release note: "4.0.2c fsr4 is optimized for non RDNA4" |
| `amdxcffx64.dll` | `fsr-4-1-1` | 66 830 768 | `a2b136b6affd35a49b141a936be935f7d5ddc8d8f9b8c9afbe62ff9ddb2538a0` | AMD's official FSR 4.1.1 DLL "with combat for fp8 AND int8 instructions … RDNA 3 and 4, not the rdna 2 variant from fakemichau" (release note) |
| `amdxc64.dll` | `fsr-4-1-1-rdna2` | 72 656 088 | `a0a0af61d475e30a70966b3459f3793df772faf8f26ae3261d10554ff592cbd5` | version `8.18.10.0474` (`DF/main.py:36-40`); used with the Valve build. Release note: "for linux, I don't think we need amdxc64.dll for reducing streaking" |
| `amdxcffx64.dll` (saved as `amdxcffx64_valve_2.3.0.2913.dll`) | `fsr-4-1-1-rdna2` | 65 657 608 | `4e7dc37aebea3a90e3d3cc43e24cb2b54176b2535315f20dbe63b3b7cfc56b1e` | Valve/newer FSR 4.1.1 `2.3.0.2913` for RDNA2 ("needed with opti 10 -pre or higher, with Fsr4ForceModel=2 in config") |
| `OptiScaler_0.10.0-pre1.20260622_135940.dll` | `fsr-4-1-1-rdna2` | 25 691 136 | `b374b19081cc066365d0c6da4808d768e16469b0cbdfc478b6e95999947d5364` | the "pre10" OptiScaler injector used with the Valve/Cyboman Lossy builds (copied into the game as the proxy DLL) |
| `OptiPatcher_rolling.asi` | `bins-for-optipatcher-rolling` | 75 264 | `88b9e1be3559737cd205fdf5f2c8550cf1923fb1def4c603e5bf03c3e84131b1` | OptiPatcher ASI plugin |

Other nightly source (AMD Lite variant, section 2.2): `optiscaler/OptiScaler-nightly`, pinned tag `nightly-20261108`, asset `OptiScaler_v10.0.0-pre1_20261108.7z`, 72 359 584 bytes, SHA-256 `e068504b84c892507602688bba357f7f66fad6a43c661ad60c15bb4947ac6417` (`DMFG/py_modules/multifg/fsr4lite.py:46-54`; confirmed by `gh api repos/optiscaler/OptiScaler-nightly/releases/tags/nightly-20261108`; marked pre-release). Nightlies are pruned after about three months (`fsr4lite.py:9-12`); the newest at the time of reading is `nightly-20261127` (asset names now carry a commit suffix, e.g. `OptiScaler_v10.0.0-pre1_20261127_a1e0e193.7z`).

**OptiPatcher.** Upstream `optiscaler/OptiPatcher` publishes a mutable tag `rolling` with asset `OptiPatcher.asi` (currently 120 320 bytes, SHA-256 `d4c154164c1bdb810f7662ec336f1b935bcea8e2ba9a7e3094a0e2bdd426a4c7`, updated 2026-11-26; https://api.github.com/repos/optiscaler/OptiPatcher/releases/tags/rolling). Decky Framegen pins an older build (base v0.39, commit `3c4a858c364a56c33219627cefe261782037a870`, built 2026-04-17) on the Bleeding-Edge mirror under the name `OptiPatcher_rolling.asi` precisely because the upstream asset changes (release body of `bins-for-optipatcher-rolling`). FG-Scaler should pin by SHA-256 as well. OptiPatcher is installed as `~/fgmod/plugins/OptiPatcher.asi` and needs `LoadAsiPlugins=true` in `OptiScaler.ini` (`DF/main.py:768-776,684-716`).

### 1.3 What is extracted and where files go

**Shared bundle `~/fgmod/`** (Decky Framegen `extract_static_optiscaler`, `DF/main.py:718-957`; DMFG variant `DMFG/py_modules/multifg/optiscaler.py:972-1213`). Rebuilt from scratch on every (re)install (`rmtree`), after SHA-256 verification of every input:

| Path in `~/fgmod/` | Content |
| --- | --- |
| everything from the OptiScaler `.7z` | extracted as is (OptiScaler.dll, OptiScaler.ini, fakenvapi.*, dlssg_to_fsr3_amd_is_better.dll, libxess*.dll, libxell.dll, amd_fidelityfx_*.dll, `D3D12_Optiscaler/`, …) |
| `renames/{dxgi,winmm,dbghelp,version,wininet,winhttp}.dll`, `renames/OptiScaler.asi` | byte copies of `OptiScaler.dll` under each proxy name (`DF/main.py:252-279`) |
| `fgmod`, `fgmod-uninstaller.sh`, `update-optiscaler-config.py` | copies of `defaults/assets/{fgmod.sh,fgmod-uninstaller.sh,update-optiscaler-config.py}`, mode 0755 (`:281-311`) |
| `plugins/OptiPatcher.asi` | pinned OptiPatcher (`:768-776`) |
| `OptiScaler.ini` | the archive's ini, edited once by `_modify_optiscaler_ini` (section 1.4) |
| `fsr4-rdna4/amd_fidelityfx_upscaler_dx12.dll` | copy of the archive-native upscaler |
| `fsr4-rdna3-4-official-411/{amd_fidelityfx_upscaler_dx12.dll, amdxcffx64.dll}` | archive-native upscaler + official 4.1.1 `amdxcffx64.dll` |
| `fsr4-rdna2-valve-411-pre10/{amd_fidelityfx_upscaler_dx12.dll, amdxcffx64.dll, amdxc64.dll, OptiScaler.dll, renames/*}` | archive-native upscaler + Valve DLLs + pre10 injector and its proxy copies |
| `fsr4-rdna2-3/amd_fidelityfx_upscaler_dx12.dll` | the 4.0.2c upscaler |
| root `amd_fidelityfx_upscaler_dx12.dll` (+ `amdxcffx64.dll`, `amdxc64.dll` for variants that have them) | the *selected default* variant, activated by `_activate_default_fsr4_variant` |
| `version.txt` | `0.9.4-final.20260718` (OptiScaler version string) |
| `install-manifest.json` | `{"schema_version":1,"installed_at","optiscaler":{asset_name,version,sha256,native_upscaler_sha256},"optipatcher":{…,"target_path":"plugins/OptiPatcher.asi"},"fsr4_variants":{<id>:{label,dir_name,path,sha256,source_asset_name,source_version,uses_archive_native,injector,config_overrides,extra_files}},"selected_default_variant","active_root_upscaler":{path,sha256,variant}}` (`DF/main.py:882-944`) |

An install is "complete" only if `~/fgmod` contains `OptiScaler.dll OptiScaler.ini dlssg_to_fsr3_amd_is_better.dll fakenvapi.dll fakenvapi.ini amd_fidelityfx_dx12.dll amd_fidelityfx_framegeneration_dx12.dll amd_fidelityfx_upscaler_dx12.dll amd_fidelityfx_vk.dll libxess.dll libxess_dx11.dll libxess_fg.dll libxell.dll fgmod fgmod-uninstaller.sh update-optiscaler-config.py install-manifest.json`, `plugins/OptiPatcher.asi` and each variant's directory, injector, `renames/dxgi.dll` and extras (`DF/main.py:1051-1107`). DMFG's lighter check (`DMFG/py_modules/multifg/backends.py:66-82`) requires only `OptiScaler.dll OptiScaler.ini fgmod`.

**Game folder** (the folder that holds the game's main `.exe`). Patch procedure (`DF/main.py:1121-1307`, DMFG `optiscaler.py:1378-1584`), in order:

1. Refuse if `~/fgmod/OptiScaler.dll` is missing; read the previous marker's `fsr4_variant` (interop.md section 1 describes the marker). If switching variant, every ini key the old variant set is reset (`CONFIG_RESET`: `Plugins.LoadCustomAmdxc64OnRdna2`→`false`; `FSR.Fsr4GpuSupport`, `FSR.Fsr4Model`, `FSR.Fsr4ForceModel`→`auto`; any other key→`auto`) (`DMFG optiscaler.py:64-70,1405-1410`).
2. "Already patched" = any of `FRAMEGEN_PATCH`, `OptiScaler.ini`, `fakenvapi.dll`, `fakenvapi.ini`, `dlssg_to_fsr3_amd_is_better.dll`, `D3D12_Optiscaler` exists in the folder (`PATCH_FINGERPRINT_FILES`, `DF/main.py:171-178`).
3. Back up pre-existing proxy DLLs `dxgi.dll winmm.dll dbghelp.dll version.dll wininet.dll winhttp.dll OptiScaler.asi` as `<name>.b` unless already patched or the file byte-equals `~/fgmod/renames/<name>` (`:326-338`).
4. (DMFG addition) before a first patch, move the game's own `nvngx.dll _nvngx.dll nvngx-wrapper.dll dlss-enabler.dll dlss-enabler-upscaler.dll OptiScaler.dll nvapi64.dll fakenvapi.dll dlssg_to_fsr3_amd_is_better.dll dlssg_to_fsr3_amd_is_better-3.0.dll` to `.b` unless they are managed copies or contain the bytes `OptiScaler` (`DMFG optiscaler.py:299-311,531-549`).
5. Back up the game's original `d3dcompiler_47.dll amd_fidelityfx_dx12.dll amd_fidelityfx_framegeneration_dx12.dll amd_fidelityfx_upscaler_dx12.dll amdxcffx64.dll amdxc64.dll amd_fidelityfx_vk.dll` as `.b` (DMFG adds `libxess.dll libxess_dx11.dll libxess_fg.dll libxell.dll`, `DMFG optiscaler.py:282-297`; upstream DF does not, `DF/main.py:180-188`). A copy that byte-equals a managed file is deleted instead when re-patching.
6. Delete stale patch files: proxy names, `nvngx.dll _nvngx.dll nvngx-wrapper.dll dlss-enabler.dll OptiScaler.dll`, variant extra files, `nvapi64.dll(.b)`, `nvngx.ini dlss-enabler-upscaler.dll fakenvapi.log OptiScaler.log dlssg_to_fsr3.log dlssg_to_fsr3_amd_is_better-3.0.dll` (`PATCH_CLEANUP_FILES`, `DF/main.py:158-169`).
7. Copy the injector under the chosen proxy name (`dll_name`, default `dxgi.dll`; allowed: `dxgi.dll winmm.dll dbghelp.dll version.dll wininet.dll winhttp.dll OptiScaler.asi`). Source preference: variant `renames/<dll_name>` > variant injector `OptiScaler.dll` > `~/fgmod/renames/<dll_name>` > `~/fgmod/OptiScaler.dll` (`DMFG optiscaler.py:1473-1485`).
8. `OptiScaler.ini`: **preserved if present** (`preserve_ini = True`), else copied from `~/fgmod/OptiScaler.ini`; then migrate `FGType`, force `UseHQFont=false`, apply the variant's `config_overrides` (section 1.4).
9. Copy `~/fgmod/plugins/` → `<game>/plugins/` and `~/fgmod/D3D12_Optiscaler/` → `<game>/D3D12_Optiscaler/` (merge).
10. Copy support files `libxess.dll libxess_dx11.dll libxess_fg.dll libxell.dll amd_fidelityfx_dx12.dll amd_fidelityfx_framegeneration_dx12.dll amd_fidelityfx_vk.dll dlssg_to_fsr3_amd_is_better.dll fakenvapi.dll fakenvapi.ini` (`SUPPORT_FILES`, `DF/main.py:195-206`), then the variant's `amd_fidelityfx_upscaler_dx12.dll` and each variant extra file.
11. DMFG only: keep the game's own XeSS/XeLL DLL if its PE file version is newer than ours (copy `<name>.b` back over `<name>`; the backup stays) (`DMFG optiscaler.py:342,1543-1558`).
12. Write the marker `FRAMEGEN_PATCH` (interop.md section 1) and set launch options (section 5).

### 1.4 `OptiScaler.ini` edits made by tools

| When | Key (section) | Value | Source |
| --- | --- | --- | --- |
| once, in `~/fgmod/OptiScaler.ini` | `FGInput`, `FGOutput` (`[FrameGen]`) | `auto` → `nukems` | `DF/main.py:684-716` |
| same | `Fsr4Update` | `auto` → `true` | same |
| same | `LoadAsiPlugins` | `auto` → `true` | same |
| same and per game | `UseHQFont` | `auto` → `false` (avoids an assertion on Proton) | `DF/main.py:663-682`; `fgmod.sh:311-313` |
| per game, legacy ini | `FGType=X` | replaced by `FGInput=X` + `FGOutput=X` (or dropped if `FGInput` exists) | `DF/main.py:619-661`; `fgmod.sh:387-404` |
| per game, variant | variant `config_overrides` (below) | upserted: replace the first matching `key=` in the section, else insert at section end, else append a new `[Section]` | `DMFG optiscaler.py:710-776`; `fgmod.sh:315-385` |
| at each `fgmod` launch | any `OptiScaler_<Section>_<Key>`, `<Section>_<Key>`, `<Key>` environment variable | replaces the value of an existing key (section name matched exactly, then with `-`/`.` removed; plain `<Key>` only if the key occurs exactly once in the file) | `DF/defaults/assets/update-optiscaler-config.py:6-110` |
| MAKO selected (DMFG) | `Enabled`, `FGInput`, `FGOutput` in `[FrameGen]` | `false`, `nofg`, `nofg` | `DMFG helix_opti.py:164-180` |
| diagnostics (DMFG) | `LogToFile`, `LogLevel`, `LogFileName` in `[Log]` | `true`, `2`, `Z:\…\OptiScaler.log` (off: `auto`,`auto`,`auto`) | `DMFG helix_opti.py:183-197` |

Value spelling for `Dx12Upscaler`: OptiScaler 0.9+ lists FSR 3.1/4 as `ffx`, older as `fsr31`; read the allowed values from the comment above the key (`DHSM/main.py:1771-1776`; `SA/scaler_assistant/optiscaler.py:199-205`). DF's README uses `Dx12Upscaler=fsr31` as an "upgrade to FSR4" example (`DF/README.md:58-72`).

## 2. FSR 4 variants

### 2.1 Overview

Common facts: every variant is a set of files copied next to the OptiScaler proxy DLL; all need a DirectX 12 game path through OptiScaler. The shared upscaler `amd_fidelityfx_upscaler_dx12.dll` from the 0.9.4 archive (`d0dcccc7…b46`) is the FSR 4.1.1 SDK build.

| Id (DF/DMFG) | UI label | Files in the game folder (beyond the proxy DLL, `OptiScaler.ini`, `plugins/`, `D3D12_Optiscaler/`, support files) | Injector | Applicability | Ini keys needed |
| --- | --- | --- | --- | --- | --- |
| `rdna2-valve-411-pre10` | "4.1.1 Valve RDNA2 Compatibility" (DMFG: the default on the Steam Deck) | upscaler `d0dcccc7…`, `amdxcffx64.dll` `4e7dc37a…`, `amdxc64.dll` `a0a0af61…` | pre10 `OptiScaler.dll` (`b374b190…`) | Steam Deck / RDNA2 (`DMFG/main.py:26-29`) | `FSR.Fsr4ForceModel=2`, `Plugins.LoadCustomAmdxc64OnRdna2=true` |
| `deck-lite-412` | "4.1.2 Lite (AMD)" | upscaler `d0dcccc7…`, `amdxcffx64.dll` `c33a287f…` (extracted from AMD's installer) | OptiScaler nightly `OptiScaler.dll` | handhelds AMD's own library picks Lite for (Van Gogh); DX12 games only, game must offer FSR 2/3.1, DLSS or XeSS (`DMFG/game_files.py:159-207`) | `FSR.Fsr4GpuSupport=4`, `FSR.Fsr4Model=3`, `FSR.Fsr4ForceModel=auto`, `Plugins.LoadCustomAmdxc64OnRdna2=false` |
| `cyboman-lossy` | "FSR 4.1.2 Lossy (Cyboman)" | Cyboman `lossy` upscaler (`d376cebf…`) + Valve `amdxcffx64.dll` + `amdxc64.dll` | pre10 injector | Steam Deck / RDNA2 iGPU, single-player only | as Valve variant |
| `cyboman-lite-lossy` | "FSR 4.1.2 Lite Lossy (Cyboman)" | Cyboman `4.1.2l-lossy` upscaler (`851b95d1…`) + AMD 4.1.2 `amdxcffx64.dll` | nightly injector | same, single-player only | as Lite variant |
| `rdna23-int8` | "4.0.2c / RDNA2-3 Compatibility" (DF default; DMFG "plain") | upscaler `c7720bc1…` (4.0.2c) only | stock 0.9.4 `OptiScaler.dll` | RDNA2/3; older fallback ("prefer the Valve 4.1.1 path for RDNA2", `DF/src/utils/constants.ts:64-67`) | none |
| `rdna4-native` | "4.1.1 / FFX 2.3 SDK" | archive-native upscaler only | stock | "Official FSR4 support is RDNA4 (FP8) and RDNA3 desktop GPUs (INT8)" (`constants.ts:69-72`); AMD native path | none (optional `FSR.Fsr4ForceEnableInt8=true` for unsupported INT8-capable GPUs) |
| `rdna34-official-411` | "4.1.1 Driver Override" | archive-native upscaler + official `amdxcffx64.dll` `a2b136b6…` | stock | RDNA3/4 fallback/testing path (`DF/README.md:81-88`) | none |

Defaults: DF `DEFAULT_FSR4_VARIANT = "rdna23-int8"` (`DF/main.py:58`); DMFG per-game choice map `deck→rdna2-valve-411-pre10`, `lite→deck-lite-412`, `lossy→cyboman-lossy`, `lite-lossy→cyboman-lite-lossy`, `plain→rdna23-int8` (`DMFG/main.py:271-285`), default `deck`, and `plain` for app id `4115450` (Phantom Blade Zero) (`DMFG/main.py:28-31,305-318`).

Diagnostics: "FSR 4.1.1 can fall back internally to FSR3 on unsupported hardware. Check the FSR4 watermark (`FSR4`, `FSR4-i8`, or `FSR3`)" using `FSR_Fsr4EnableWatermark=true` (`DF/README.md:79,88`).

### 2.2 Valve FSR 4.1.1 Deck build (`rdna2-valve-411-pre10`)

Definition: `DF/main.py:96-135` (DMFG copy: `optiscaler.py:114-146`).

| Item | Value |
| --- | --- |
| Local directory | `~/fgmod/fsr4-rdna2-valve-411-pre10/` |
| Upscaler | the archive-native `amd_fidelityfx_upscaler_dx12.dll`, SHA-256 `d0dcccc74a43c44ba435b7a369b456e0970d8a4464e4bd683119b374f2c9fb46` |
| `amdxcffx64.dll` | download `https://github.com/xXJSONDeruloXx/OptiScaler-Bleeding-Edge/releases/download/fsr-4-1-1-rdna2/amdxcffx64.dll`, 65 657 608 bytes, SHA-256 `4e7dc37aebea3a90e3d3cc43e24cb2b54176b2535315f20dbe63b3b7cfc56b1e`, stored locally as `amdxcffx64_valve_2.3.0.2913.dll` (version string `4.1.1-valve-2.3.0.2913`), copied into `fsr4-…/amdxcffx64.dll` |
| `amdxc64.dll` | `…/fsr-4-1-1-rdna2/amdxc64.dll`, 72 656 088 bytes, `a0a0af61d475e30a70966b3459f3793df772faf8f26ae3261d10554ff592cbd5`, version `8.18.10.0474` |
| Injector | `OptiScaler_0.10.0-pre1.20260622_135940.dll` (25 691 136 B, `b374b190…`) copied to `fsr4-…/OptiScaler.dll`; renamed proxy copies in `fsr4-…/renames/` |
| `OptiScaler.ini` | `FSR.Fsr4ForceModel=2` and `Plugins.LoadCustomAmdxc64OnRdna2=true` (the `FSR.`/`Plugins.` prefixes are INI sections) |
| GPU | RDNA2, in practice the Steam Deck; DMFG hard-codes it for the Deck and offers no choice (`DMFG/main.py:26-29`) |

### 2.3 AMD FSR 4.1.2 Lite (`deck-lite-412`), extracted from AMD's installer

Everything here is from `DMFG/py_modules/multifg/fsr4lite.py` (credited to Rayekkk/FSR4Injector's `fsr4_dll.py` method, BSD-3-Clause). **Nothing is re-hosted.** Using AMD's file means accepting AMD's EULA (`fsr4lite.py:8`, `EULA_URL` `https://www.amd.com/en/legal/eula/amd-software-eula.html`, line 44).

Source file: AMD Adrenalin 26.10.1 WHQL installer `https://drivers.amd.com/drivers/whql-amd-software-adrenalin-edition-26.10.1-win11-c.exe` (HTTP 200, `Accept-Ranges: bytes`, `Content-Length: 1782243424`, checked 2026-11-27 with a `Referer: https://www.amd.com/` and `User-Agent: Mozilla/5.0` header; both headers are sent by the recipe, `fsr4lite.py:99-104,158`). The target is the member `amdxcffx64.dll` = FSR 4.1.2 / FidelityFX 2.4.0.4370 (`fsr4lite.py:3-6,29-43`).

Recipe constants (`AMD_DLL`, `fsr4lite.py:29-43`):

| Constant | Value |
| --- | --- |
| `packed_offset` | 857 273 233 (absolute byte offset of an LZMA2 dictionary-reset chunk inside the installer's 7z) |
| `packed_size` | 44 843 008 bytes |
| `packed_sha256` | `820aeb5ad7e077e5a380551d9e604d0cae413c08c3576fa9002dfedf33b84be7` |
| `unpacked_offset` | 1 610 612 736 (chunk position in the block's decoded stream; the BCJ filter needs it) |
| `dict_size` | 2^24 |
| `dll_offset` | 124 861 144 (where the DLL starts, counted from the decoded chunk) |
| `dll_size` | 85 684 104 |
| `sha256` (final DLL) | `c33a287f3048bf02311cae430b6a977500b94ca7b315cd7bff751e6b03e483e3` |

Extraction (`fetch_amd_dll`, `decode_amd_dll`, `fsr4lite.py:107-164`):

1. If the cached `<cache>/amdxcffx64.dll` is a regular file of exactly `dll_size` bytes with the right SHA-256, stop ("cached"). Else, if FSR4 Injector already has a valid copy (`$DECKY_PLUGIN_RUNTIME_DIR/fsr4injector/amdxcffx64.dll`), copy it (source "fsr4injector").
2. Otherwise `curl -fL --retry 3 -A Mozilla/5.0 -r 857273233-857273233+44843008-1 -e https://www.amd.com/ -o <dest>.packed <url>` (an HTTP **Range** request of ~43 MB, not the whole 1.7 GB file).
3. Require the packed file size to be exactly 44 843 008 and its SHA-256 to equal `packed_sha256`; otherwise "AMD changed the installer".
4. Decode with a **raw LZMA** decompressor, filter chain `[X86 BCJ filter with start_offset = unpacked_offset mod 2^32, LZMA2 with dict_size 2^24]` (Python: `lzma.LZMADecompressor(FORMAT_RAW, filters=[{"id": FILTER_X86, "start_offset": …}, {"id": FILTER_LZMA2, "dict_size": 2**24}])`). Stream the packed file in 1 MiB chunks, skip the first `dll_offset` decoded bytes, then keep exactly `dll_size` bytes while hashing them.
5. Accept only if the SHA-256 equals `c33a287f…`; write to `<dest>.part` and rename; always delete the `.packed` file. An LZMA error means "AMD's installer doesn't match what was expected".

A Rust implementation needs an LZMA2 raw decoder with an x86 BCJ filter (e.g. `xz2`/`liblzma` raw filters, or `lzma-rs` if it supports BCJ). Because every constant is pinned, any installer change fails closed.

Companion injector: nightly `OptiScaler.dll` extracted with `7z e -y -o<tmp> <archive> OptiScaler.dll` (`extract_optiscaler_dll`, `:206-214`) from the pinned `nightly-20261108` archive (section 1.2) or, if that is gone, the newest `OptiScaler_*.7z` of `optiscaler/OptiScaler-nightly` (verified against GitHub's `digest` when present; `fetch_nightly`, `:178-203`).

Prepared folder (`prepare`, `:223-246`): `~/fgmod/fsr4-lite-412/{OptiScaler.dll, renames/*, amdxcffx64.dll, amd_fidelityfx_upscaler_dx12.dll (copy of the 0.9.4 archive-native one), source.txt}`; wiped by an OptiScaler reinstall and rebuilt before the next patch. Ini keys (`CONFIG`, `:57-64`): `FSR.Fsr4GpuSupport=4`, `FSR.Fsr4Model=3`, `FSR.Fsr4ForceModel=auto`, `Plugins.LoadCustomAmdxc64OnRdna2=false` (Proton does not let OptiScaler read the GPU family, so Lite must be forced; the Valve build's settings are switched back off).

Applicability: DX12 games only, and the game must ship an upscaler OptiScaler can take over (FSR 2/3.x, DLSS or XeSS) (`DMFG/py_modules/multifg/game_files.py:159-207`, `DMFG/main.py:288-302`). AMD's own library picks Lite for handheld chips such as Van Gogh (`fsr4lite.py:1-3`).

### 2.4 Cyboman `fsr4-shader-performance-overrides`

Project: https://github.com/zgauthier2000/fsr4-shader-performance-overrides (scripts GPL-2.0-or-later, modified AMD DLLs under AMD's notice). **Single-player only; never in online or anti-cheat games**; not for Radeon RX 9000; no build works on Radeon RX 5000 (RDNA 1) (README). Latest DLL release: `dll-2026-11-22` (published 2026-11-22T17:58:01Z); `SA/` pins the older `dll-2026-11-05`, DMFG pins `dll-2026-11-22`.

Eight archives per release (`.7z` ≈ 9-13 MB and `.zip` ≈ 100-118 MB hold identical files) plus `SHA256SUMS`. Each archive holds four folders, each with one `amd_fidelityfx_upscaler_dx12.dll`, plus `WHICH-SHOULD-I-CHOOSE.txt`, `NOTICE.md`, and `WARNING.txt` in the two lossy folders (README "Quick start"; `SA/components.py:93-100`):

| Folder | Network | Picture |
| --- | --- | --- |
| `exact` | FSR 4.1.2 | identical to AMD's, byte for byte (faster) |
| `lossy` | FSR 4.1.2, trained; runs the network every other frame | close to AMD's, not identical |
| `4.1.2l-exact` | FSR 4.1.2 Lite | identical to AMD's Lite |
| `4.1.2l-lossy` | FSR 4.1.2 Lite, lossy | close to Lite's |

Packs (`dll-2026-11-22`, URL prefix `https://github.com/zgauthier2000/fsr4-shader-performance-overrides/releases/download/dll-2026-11-22/`):

| Pack (archive) | For | `.7z` size | `.7z` SHA-256 |
| --- | --- | --- | --- |
| `fsr4.1.2-cyboman-rx7000-2026-11-22` | Radeon RX 7000, Steam Machine | 13 284 673 | `bcd719dca0bfb791aec8987bad796eceb65fc887b3d1d45a4969d7b55e6f195d` |
| `fsr4.1.2-cyboman-rx6000-2026-11-22` | Radeon RX 6000 | 9 877 271 | `4dfb9c0cec1267aae759ed787aaac70d5dd0ef1a8125fcb8cef259bcc24f0181` |
| `fsr4.1.2-igpu-cyboman-rdna3-2026-11-22` | RDNA 3/3.5 iGPUs (780M/880M/890M); GeForce, Intel Arc, others | 9 826 318 | `0443047f44cbfb9670dbc719e069df77be37cabcde02b76176d59f682d79091d` |
| `fsr4.1.2-igpu-cyboman-rdna2-2026-11-22` | Steam Deck, Radeon 680M and older iGPUs | 9 889 144 | `8dd65d22b20f968f0d6529716cbcd05b12ca93d8e543f1e878fc5e08bbb1099c` |

Per-DLL SHA-256 (from the release's `SHA256SUMS`, line format `<sha>␣␣<pack>/<folder>/amd_fidelityfx_upscaler_dx12.dll`):

| Pack | `exact` | `lossy` | `4.1.2l-exact` | `4.1.2l-lossy` |
| --- | --- | --- | --- | --- |
| rx7000 | `bc0d8dafcebc44f89b98febcd45442f02231f9a5d68f3265b364a04efb96b067` | `46786d7d55eae02888d8b999774de5c0a504ce643a492037ce22dc5b72ef5e15` | `07e549564506b74026ca5230b0af70fc33e49e6e2caed2d812a4eb8d1210affc` | `33c0c1c8bfc18d6c8cfcd9e2701edb72e661fbea096f93538d845616f305f6a4` |
| rx6000 | `08dfca86c15bb1d4e8d12740e68df6f054f12434f0d9d254a76387b86a621ea0` | `8d462f462efd681aa26b51d6d1217864d907679fa4e6ff4e9381aecdae2ad4fb` | `90e0117837dad1282ac4e788191a252314461e40b50f305648430028eb4d26f6` | `5f17b595b5abd9fbe19178f21912a4046bbe560929383ef889a43f7109110a43` |
| igpu-rdna3 | `d4502c7fce211f87d0121df13372c1970d3339ec541497e22251b2a20f82fdf4` | `4f96e82fa3334f958b7f9cd2aec36c056c1b51664ebb80593e3326680db966dd` | `23f6f431a31064f9e5f657216786f1148014b44b99be1252169eb34d24ab1ca8` | `29785bbb18e2f32a5574138b635ff7ace8dd3c4d1eebe469036d9e6e3343b8db` |
| igpu-rdna2 | `d30397318cbd0652dc4737b6be79242a5ae7eac3995870b28cf75cfc7cb4c4b1` | `d376cebf14d055f906ea3b17296fa7d59d52e2fc8626c488e63fd4197aa06433` | `b0bcbcac5b81b7b6cf1718f092bda066e00e5a4bba1f260c4c3931efa25a7c07` | `851b95d11dd007691f3743999f634e5ce20816843d6c2b63f31be0f65ed9f2a9` |

(Fetched from https://github.com/zgauthier2000/fsr4-shader-performance-overrides/releases/download/dll-2026-11-22/SHA256SUMS, a 2.7 KB text file.) The `rx7000/4.1.2l-lossy` DLL is a two-build file (72 MB) that picks its last pass by OS; the other three packs' `4.1.2l-lossy` are one build under three names (release notes). DLL sizes are not in `SHA256SUMS`; DMFG records 56 812 544 bytes for `igpu-rdna2/lossy` and 52 067 840 for `igpu-rdna2/4.1.2l-lossy` (`fsr4overrides.py:45-62`).

How DMFG uses them (`DMFG/py_modules/multifg/fsr4overrides.py`):

- Only the **`igpu-rdna2` pack** is used, only `lossy` and `4.1.2l-lossy` ("The archive's exact builds are left out: on the Steam Deck they're only a few percent faster than the Deck build and AMD Lite they match", `:36-37`). The pinned `.7z` is `fsr4.1.2-igpu-cyboman-rdna2-2026-11-22.7z` (`RELEASE`, `:25-34`).
- Fetch the `.7z` (SHA-256 checked), then extract one member with `7z x -y -o<tmp> <archive> <folder>/amd_fidelityfx_upscaler_dx12.dll` (`folder` = `lossy` or `4.1.2l-lossy`), require size and SHA-256 to match, and move it into the cache (`extract_upscaler`, `:126-145`).
- Build `~/fgmod/fsr4-cyboman-lossy/` from the prepared Valve folder (`OptiScaler.dll`, `amdxcffx64.dll`, `amdxc64.dll`, `renames/`) or `~/fgmod/fsr4-cyboman-lite-lossy/` from the prepared Lite folder (`OptiScaler.dll`, `amdxcffx64.dll`, `renames/`), swapping in Cyboman's upscaler and writing `source.txt` (`prepare_from`, `:180-223`; `DMFG/optiscaler.py:618-633`).
- OptiScaler.ini: the lossy build uses the Valve keys, the Lite Lossy build the Lite keys (`optiscaler.py:174-239`).

`exact` and `4.1.2l-exact` are **not used by any upstream tool we read**. A sensible mapping for FG-Scaler (inference, unverified): `exact` is a drop-in for `amd_fidelityfx_upscaler_dx12.dll` in a game that already runs FSR 4.1.1 through OptiScaler (README step 3: rename the original to `.orig`, copy over; version must be 4.1.1.2740), with no extra ini keys beyond the platform's own, and `4.1.2l-exact` needs the Lite ini keys of section 2.3. The README also documents a Linux "launch option instead of the DLL" mode (not read in detail; open question 3).

Pack choice by GPU (our own `SA/scaler_assistant/gpu.py:95-117`): RDNA 4 ⇒ none (AMD's own FSR 4 runs; the modified DLLs must not be used); AMD APU: RDNA 2 (gfx10.3) ⇒ `igpu-rdna2`, else `igpu-rdna3`; AMD discrete: gfx11 ⇒ `rx7000`, RDNA 2 ⇒ `rx6000`, else `igpu-rdna3`; non-AMD or unknown ⇒ `igpu-rdna3`. Radeon RX 5000 (RDNA 1): none works (black picture, upstream issue #43), refuse (`gpu.py:119-130`).

### 2.5 Stock OptiScaler FSR 4.0.2 (`rdna23-int8`)

Upscaler `amd_fidelityfx_upscaler_dx12.dll` from `…/OptiScaler-Bleeding-Edge/releases/download/opti-9-2-a/` (41 036 800 bytes, `c7720bc16bede334f59a1a32cd22edbcbbb159685ed5240e61350a5fb0bc8a94`), local dir `~/fgmod/fsr4-rdna2-3/`, version label `4.0.2c`; injector is the stock 0.9.4 `OptiScaler.dll`; no extra files, no ini overrides (`DF/main.py:61-69`). Label: "4.0.2c / RDNA2-3 compatibility". DMFG README calls it "stock OptiScaler 0.9.4 with FSR 4.0.2" and uses it as the "plain" per-game choice (`DMFG/README.md:15-19`, `main.py:28-30`).

### 2.6 AMD native FSR 4 for RDNA 4

RDNA 4 (RX 9000, gfx12) runs AMD's own FSR 4; **no modified DLL must be installed there** (`SA/scaler_assistant/gpu.py:95-117`; Cyboman README "Radeon RX 9000: not for these cards"). The OptiScaler route is the archive-native 4.1.1 SDK upscaler (`rdna4-native`, `~/fgmod/fsr4-rdna4/amd_fidelityfx_upscaler_dx12.dll`, `d0dcccc7…`, no extras, no ini overrides), described upstream as "Official FSR4 support is RDNA4 (FP8) and RDNA3 desktop GPUs (INT8)" (`DF/src/utils/constants.ts:69-72`; `DF/README.md:83`). With OptiScaler 0.9.4 `FSR.Fsr4ForceEnableInt8=true` (env `FSR_Fsr4ForceEnableInt8=true`) can force INT8 on unsupported INT8-capable GPUs and affects only this bundled upscaler (`DF/README.md:79`); `SA/` writes `FSR.Fsr4Update=true`, `FSR.Fsr4ForceEnableInt8=true|auto`, `FSR.UpscalerIndex=0` (`SA/scaler_assistant/optiscaler.py:213-238`). OptiScaler 0.9.5 documents `Fsr4ForceEnableInt8=3` to force the INT8 Lite model (release notes).

## 3. OptiScaler + HelixSR 1.9.3

HelixSR is set up as **OptiScaler's FSR 3.X upscaler**; it replaces nothing in the game. Source: `DMFG/py_modules/multifg/helix_opti.py` (adapted from the way HelixSR 1.5-1.8 installed into OptiScaler); prerequisites: OptiScaler already patched into the game (`OptiScaler.ini` present) and a **set-up** HelixSR 1.x release.

HelixSR files used (`helix_opti.py:14-23`, `helixsr.py:316-324`):

| Name | Meaning |
| --- | --- |
| `<~/HelixSR/v1.9.3>/amd_fidelityfx_dx12.dll` | HelixSR's DLL after `helixsr-setup.sh` has built the network into it (trailer magic `HXSRNET1`, last 32 bytes). Searched in `HelixSR-fsrfg/…`, `./…`, `fsr3-drop-in/amd_fidelityfx_dx12.dll`, `fsr3-drop-in/amd_fidelityfx_upscaler_dx12.dll` in that order; usable only if the network is embedded or `helixsr_weights.bin` **and** `helixsr_kernels.pak` sit beside it. |
| `helixsr_weights.bin`, `helixsr_kernels.pak` | separate network files of older releases (before 1.4), copied only when not embedded. |
| Game side: `<exe dir>/HelixSR-OptiScaler/helixsr.dll` and `helixsr_upscaler.dll` | two byte copies of the built DLL, written via `*.multifg-new` then renamed. |
| `<exe dir>/HelixSR-OptiScaler/multifg-helixsr.json` | record `{"helixsr": "<tag>", "previous": {"<Section>/<Key>": <old value or null>}}` (`indent=1`). |

`OptiScaler.ini` keys written (`settings()`, `:31-39`; paths as Wine sees them, `Z:` + path with `\`):

| Section | Key | Value |
| --- | --- | --- |
| `Libraries` | `FfxDx12Path` | `Z:\…\HelixSR-OptiScaler\helixsr.dll` (FSR 3.1 in one DLL) |
| `Libraries` | `FfxDx12SRPath` | `Z:\…\HelixSR-OptiScaler\helixsr_upscaler.dll` (FSR 3.1's separate upscaler DLL) |
| `FSR` | `Fsr4Update` | `false` (FSR 4 would take the FSR 3.1 upscaler's place) |
| `Upscalers` | `Dx12Upscaler` | `fsr31` |

Edit rules: replace the value of an existing `key=` inside the section, else insert the line at the start of the section (or create the section), preserving `\r\n` newlines (`ini_set`, `:63-72`). The previous value (or `null`) is stored once under `previous` so removal can restore it; removal restores a key only if its current value is still ours, otherwise leaves it, writes `auto` when there was no previous value, and deletes the mod directory (`uninstall`, `:213-231`). Status check `ini_ok` = all four keys equal the expected values (`:106-128`).

**Why 1.9.3.** HelixSR 2.0 changed the DLL layout (`HelixSR-fsrfg/`), and "from 2.0 HelixSR's DLL only runs inside its own OptiScaler build (HelixSR Scaler), and the OptiScaler Decky Framegen installs (0.9.4) falls back to FSR 2.1.2 with it. The plugin sets 1.9.3 up next to the newer release when needed" (`DMFG/README.md:151-153`; `helixsr.py:28-31`: "The newest HelixSR that runs inside a stock OptiScaler … HelixSR 2.0's DLL needs its own OptiScaler build, HelixSR Scaler 1.1.0 (its Dx12Upscaler=ffx)"). `opti_release()` picks a downloaded release whose major version is < 2, has no `HelixSR-fsrfg` folder, and is set up (`helixsr.py:316-324`); with none, the UI reports "OptiScaler needs HelixSR v1.9.3" (`DMFG/main.py:443-447`). Note `SA/` supports 1.8.0 and newer (`SA/scaler_assistant/helixsr.py:54`, `MIN_VERSION = (1, 8, 0)`).

## 4. HelixSR release assets

Repository https://github.com/lonewolf0622/HelixSR; tags `vX.Y.Z`; **licence: HelixSR Freeware License** (`HX/LICENSE`): free use; redistribution only unmodified, complete as an official release, free of charge; no modification or reverse engineering; setup scripts are covered by the same terms; the network files the setup builds from NVIDIA's DLL "must not be shared or redistributed" (`LICENSE:9-19`).

Asset naming (`gh api repos/lonewolf0622/HelixSR/releases`; DMFG's matcher `helixsr-\d[\w.\-]*\.zip`, ignoring names containing `scaler` or `desktop`, `helixsr.py:623-628`):

| | **v3.4.1** (latest stable, 2026-11-17T04:30:00Z) | **v1.9.3** (2026-10-16T14:22:56Z, stable) |
| --- | --- | --- |
| Main zip | `HelixSR-3.4.1.zip`, 294 792 182 B, `31ab3fcee0aa385712c123c6717dc579c60aeaeff40f705dbe91753f96ac46da` | `HelixSR-1.9.3.zip`, 136 076 974 B, `7094b7afd006ab56231c880fcd358f115b114ee0734baa19d497a3e42da0a1d1` |
| Scaler (separate) | none listed in this release | `HelixSR-Scaler-1.0.6.zip` (133 228 253 B, `1256a5c5…c650af`), `HelixSR-Scaler-1.0.6-linux.tar.gz` (132 259 214 B, `ddd28a2b…a667`) |
| Desktop app | `HelixSR.Desktop_1.6.1_amd64.AppImage` (82 811 384 B, `a2f3043c…b84c`), `…_amd64.deb` (4 476 984 B, `cf631233…2f8`), `…_x64-setup.exe` (4 906 963 B, `781b4326…2793`) | `HelixSR.Desktop_1.0.6_*` |
| Checksums | `SHA256SUMS.txt` (387 B) | `SHA256SUMS.txt` (578 B) |

Full digests for v1.9.3's other assets: `HelixSR-Scaler-1.0.6.zip` `1256a5c51ba0db804d60c5ad896a06a17134f8b130a68fabda41621e8dc650af`; `…linux.tar.gz` `ddd28a2b6f2bb125ba361a000bea21b0fb3b9a74a47e7f649f8857cea03ea667`. Pre-releases exist (`v3.2.1`, `v3.2.0`, `v3.0.0`, `v1.9.2`); releases 1.2.0-1.8.1 carry only the zip. Zip assets are fetched from `https://github.com/lonewolf0622/HelixSR/releases/download/<tag>/<asset>`; the digest is GitHub's. Release `v2.0.0` added `HelixSR-Scaler-1.1.0*`; `v3.4.0`/`v3.4.1` ship only the main zip and desktop app.

Version constraints and layouts that tools key on:

| Version | Layout / behaviour | Source |
| --- | --- | --- |
| < 1.8.0 | not supported by `SA/` | `SA/scaler_assistant/helixsr.py:54` |
| 1.8.x | FSR way, OptiScaler way and DLSS way | `SA/docs/features/en.md:144` |
| 1.9.0-1.9.3 | only the FSR way's files; the built DLL is `amd_fidelityfx_dx12.dll` in the release root; runs inside **stock** OptiScaler | same; `DMFG/py_modules/multifg/helixsr.py:28-31` |
| 2.0+ | DLL in `HelixSR-fsrfg/`; HelixSR Scaler (its own OptiScaler build); installer bridge `setup/helixsr_bridge.py`; the DLL no longer works in stock OptiScaler | `SA/scaler_assistant/helixsr.py:29-33`; `DMFG/README.md:151` |
| 3.0+ | `HelixSR/helixsr.dll` (HLX DLSS); FSR drop-in = `HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll` (built by setup from AMD's file; footer `HLXFSR4D`); no frame generation | `SA/scaler_assistant/helixsr.py:41-48` |
| 3.2.1+ | HLX FSR 4 Full; Preset K optional (`HelixSR/k`) | `DHSM/main.py:118-128` |
| 3.3+ | HLX FSR 4 shipped prebuilt (footer `HLXFSR4D` present), so the FSR drop-in needs no network build; `--preset-k` and `--vulkan` setup options | `DMFG/helixsr.py:34-44,248-262` |
| 3.4+ | HelixSR custom frame generation (2x-6x) via HelixSR Scaler; HelixSR Scaler 2.3.1 | `HX/README.md` "New in 3.4.x" |

`helixsr-setup.sh` (run in the extracted folder, with a clean environment) builds NVIDIA-derived network files on the user's machine and downloads a portable Python and NVIDIA's DLL; it can take long (DMFG tracks progress via `[helixsr-setup]` log lines, `helixsr.py:668-770`).

## 5. Decky Framegen `fgmod.sh` and `fgmod-uninstaller.sh`

`fgmod` (copy of `defaults/assets/fgmod.sh`) is a **launch-time** wrapper: it patches the game folder every launch, then `exec`s the game. Modern Decky Framegen (v0.17) patches from the plugin UI instead (section 1.3) and sets launch options with `WINEDLLOVERRIDES`; the script remains for the documented `~/fgmod/fgmod %command%` form and Heroic. All citations `DF/defaults/assets/fgmod.sh:<line>`.

| Action | Lines | Detail |
| --- | --- | --- |
| Logging | 3-4, 97-99 | `set -x`; output to `/tmp/fgmod-install.log`; `logger -t fgmod`. |
| Config | 17-22 | `fgmod_path=$HOME/fgmod`; `dll_name=${DLL:-dxgi.dll}`; `preserve_ini=${PRESERVE_INI:-true}`; `fsr4_variant=${FGMOD_FSR4_VARIANT:-}`. |
| Resolve game folder | 25-92 | one arg: dirname if `*.exe`, else the arg; several: first `*.exe` argument's dirname with launcher fix-ups for Cyberpunk 2077, Witcher 3, Baldur's Gate 3, Hitman 3/WoA, SYNCED, 2K, Darktide, Vermintide 2, Satisfactory, FFXIV; `lutris:rungameid/<id>` resolved via `lutris --list-games --json` + `jq` and `~/.config/lutris/games/<slug>-*.yml` `exe:`; fallback `$STEAM_COMPAT_INSTALL_PATH`; Unreal layout `<root>/Engine` ⇒ first `*/Binaries/Win64/*.exe` four levels down. Error if the folder is missing or not writable (94-95). |
| Choose variant | 142-200 | `FGMOD_FSR4_VARIANT` env > `selected_default_variant` of `~/fgmod/install-manifest.json` > `rdna23-int8`; known ids `rdna4-native`, `rdna34-official-411`, `rdna2-valve-411-pre10`, else `rdna23-int8` (DMFG's two Lite/Cyboman ids are unknown to `fgmod.sh`). |
| Back up proxies | 101-109, 238-251 | each of `dxgi winmm dbghelp version wininet winhttp .dll` and `OptiScaler.asi` that exists and has no `.b` ⇒ `mv` to `<name>.b`, unless the folder has a patch fingerprint (`FRAMEGEN_PATCH OptiScaler.ini fakenvapi.dll fakenvapi.ini dlssg_to_fsr3_amd_is_better.dll D3D12_Optiscaler`) or the file byte-equals `~/fgmod/renames/<name>`. |
| Remove old injectors | 111-126, 254-258 | delete proxies, `OptiScaler.dll amdxcffx64.dll amdxc64.dll nvngx.dll _nvngx.dll nvngx-wrapper.dll nvngx.ini dlss-enabler*.dll fakenvapi.log OptiScaler.log dlssg_to_fsr3.log dlssg_to_fsr3_amd_is_better-3.0.dll`. |
| Back up originals | 261-275 | `d3dcompiler_47.dll amd_fidelityfx_dx12.dll amd_fidelityfx_framegeneration_dx12.dll amd_fidelityfx_upscaler_dx12.dll amdxcffx64.dll amdxc64.dll amd_fidelityfx_vk.dll` ⇒ `.b` (DMFG's copy also lists `libxess.dll libxess_dx11.dll libxess_fg.dll libxell.dll`); if already patched and the file is a managed copy it is deleted instead. |
| Remove nvapi | 277-279 | delete `nvapi64.dll` and `nvapi64.dll.b`. |
| Install proxy | 281-294 | copy `variant/renames/<dll>`, else `variant/OptiScaler.dll`, else `~/fgmod/renames/<dll>`, else `~/fgmod/OptiScaler.dll` to `<game>/<dll_name>`. |
| `OptiScaler.ini` | 296-304 | keep an existing one when `preserve_ini=true`, else copy `~/fgmod/OptiScaler.ini`. |
| Env → ini | 306-309 | `python update-optiscaler-config.py <ini>` (see section 1.4). |
| Ini fix-ups | 311-313, 315-385, 387-404 | `UseHQFont=false`; variant overrides (`FSR.Fsr4ForceModel=2`, `Plugins.LoadCustomAmdxc64OnRdna2=true` for the Valve variant); `FGType` → `FGInput`/`FGOutput`. |
| Plugins and dirs | 406-422 | copy `~/fgmod/plugins` and `~/fgmod/D3D12_Optiscaler` into the game folder. |
| Libraries | 424-451 | copy `libxess*.dll libxell.dll amd_fidelityfx_dx12.dll amd_fidelityfx_framegeneration_dx12.dll amd_fidelityfx_vk.dll`, the variant's `amd_fidelityfx_upscaler_dx12.dll` and extras, `dlssg_to_fsr3_amd_is_better.dll`, `fakenvapi.dll`, `fakenvapi.ini`. |
| Launch | 458-492 | prints the launch hints `"$fgmod_path/fgmod" %COMMAND%` (Steam) and Heroic wrapper `"$fgmod_path/fgmod"`; with more than one argument: `export SteamDeck=0`, `export WINEDLLOVERRIDES="$WINEDLLOVERRIDES,<stem>=n,b"` (none for `.asi`), drops leading `--`, redirects its output to `/dev/null` and runs the command. A single argument = standalone mode (patch only). |

`fgmod.sh` does **not** write the `FRAMEGEN_PATCH` marker; only the plugin's `patch_game` does (interop.md section 1).

**Reversal.** `~/fgmod/fgmod-uninstaller.sh` (`DF/defaults/assets/fgmod-uninstaller.sh`): resolves the game folder the same way (17-96), refuses if it equals the script's own directory (95-96), `cd`s there, then (106-169): deletes `OptiScaler.dll`, proxies, `OptiScaler.ini`, `OptiScaler.log`, `dlssg_to_fsr3_amd_is_better.dll`, `dlssg_to_fsr3.ini/.log`, `nvapi64.dll`, `fakenvapi.ini/.log/.dll`, `nvngx.dll`, `nvngx.ini`, `amdxcffx64.dll`, `amdxc64.dll`, legacy `dlss-enabler*`/`nvngx-wrapper.dll`/`_nvngx.dll`; deletes `libxess*.dll`, `libxell.dll`, `amd_fidelityfx_*.dll` **only when a `.b` backup exists**; `rm -rf plugins D3D12_Optiscaler` (note: also removes a game's own `plugins/` directory); finally moves every `<name>.b` back (`dxgi winmm dbghelp version wininet winhttp .dll`, `OptiScaler.asi`, `d3dcompiler_47.dll`, the `amd_fidelityfx_*` set, `amdxcffx64.dll`, `amdxc64.dll`, `libxess*.dll`, `libxell.dll`) and removes itself (`fgmod-uninstaller.sh`). With extra arguments it then launches the game with `SteamDeck=0` and `WINEDLLOVERRIDES="…,dxgi=n,b"` (171-180). `~/fgmod/fgmod-remover.sh` only does `rm -rf ~/fgmod` (`fgmod-remover.sh:3-8`).

The plugin-side unpatch (`DF/main.py:1309-1377`, DMFG `optiscaler.py:1586-1654`) is the recommended model for FG-Scaler: delete injector, support, variant and legacy files; remove `plugins/` and `D3D12_Optiscaler/` **only if ours** (DF removes them unconditionally); restore each `.b` over its original name (deleting a non-backup copy first); delete `fgmod-uninstaller.sh`; delete the marker; set launch options back to `original_launch_options` from the marker.

## 6. Open questions / unverified

1. **OptiScaler 0.9.5 vs pins.** 0.9.5 stable (FFX 2.4, FSR 4.1.2, official RDNA2/APU INT8) supersedes the 0.9.4 pins. Not tested: whether the Valve/Lite/Cyboman stacks still need the pre10/nightly injector, whether 0.9.5's archive keeps the same member names (`amd_fidelityfx_upscaler_dx12.dll` SHA is certainly different), and what `Fsr4ForceEnableInt8` values mean beyond the release-note example (`=3` forces INT8 Lite). The manifest should carry `optiscaler.stable` and a per-version ini-key profile.
2. **Archive member list** of the OptiScaler 7z archives was not listed; section 1.1 is the union of what other tools copy. BCJ2 status of 0.9.5 unknown.
3. **Cyboman `exact` / `4.1.2l-exact` use and the "launch option instead of the DLL" mode** are documented upstream (README "Linux: a launch option instead of the DLL") but not read in detail and not used by any upstream tool we have; the mapping in section 2.4 is an inference.
4. **Section names** of `LoadAsiPlugins`, `Fsr4Update`, `UseHQFont` in `OptiScaler.ini` were not verified: DF edits them with section-agnostic regexes (`DF/main.py:684-716`); `SA/` uses `[FSR] Fsr4Update`. Use section-aware editing for new code and confirm names against a real 0.9.x/0.9.5 `OptiScaler.ini` (`[Upscalers]`, `[FrameGen]`, `[FSR]`, `[Plugins]`, `[Libraries]`, `[Log]` are confirmed by use in the sources above).
5. **`Dx12Upscaler` spelling.** DMFG's `helix_opti.settings` hard-codes `fsr31` while HelixSR Manager and `SA/` pick `ffx` or `fsr31` from the ini comment. Pick dynamically.
6. **Nightly pin lifetime.** `nightly-20261108` will disappear (about three months); `fetch_nightly` falls back to the newest nightly without an SHA-256 pin when GitHub shows none. FG-Scaler should decide whether to mirror (licence GPL-3.0, redistribution allowed) or to accept an unpinned fallback.
7. **HelixSR 3.4.x** is newer than any range tested by `SA/`; HelixSR Manager and DMFG handle 3.3.0 at most. 3.4 layout details (frame generation files) were not inspected.
8. **AMD Lite recipe drift.** If AMD re-publishes the 26.10.1 installer the `packed_sha256` check fails closed; a new driver needs new offsets (to be re-derived with FSR4 Injector's tooling).
9. **Variant ids differ between DF (`rdna…`) and DMFG additions (`deck-lite-412`, `cyboman-*`)**; the manifest should use one namespace and map legacy ids found in `FRAMEGEN_PATCH.fsr4_variant`.
