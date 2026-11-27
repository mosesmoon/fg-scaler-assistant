# Recognising installs made by other tools (upstream specification, T18)

Audience: engineers implementing `fgsa-scaler/src/foreign.rs`, `leftovers.rs` (T29) and the shortcut resolver of `fgsa-steam` / `fgsa-launchers`.
Read from source on 2026-11-27/28. Nothing was executed. "Marker" = a file, directory name or launch-option fragment that a tool leaves behind.

## 0. Sources and conventions

| Prefix | Repository (commit read) |
| --- | --- |
| `DF/` | xXJSONDeruloXx/Decky-Framegen @ `96eb17b0` (release `v0.17`) |
| `DHSM/` | PeroTuncay/DeckyHelixSRManager @ `a08adf14` |
| `HX/` | lonewolf0622/HelixSR (README and LICENSE only; the setup/installer sources are closed) |
| `MAKO/` | eugeniosegala/MAKO @ `a3e27935` |
| `DMFG/` | MWGIH/DeckyMultiFrameGen @ `5bfa28f4` |
| `SA/`, `MA/` | our own Python tools (scratchpad copies of `scaler-assistant` and `mako-assistant`) |

Citation form `prefix/path:line`. "Exe folder" = the folder holding the game's main `.exe` (where proxy DLLs go).

### 0.1 Quick recognition table

Evidence is listed strongest first. A folder can carry several tools' markers; classify by the strongest marker present and report conflicts rather than guessing.

| Tool | Strongest game-folder evidence | Weaker evidence |
| --- | --- | --- |
| Decky Framegen / DMFG-OptiScaler | `FRAMEGEN_PATCH` JSON file in the exe folder (found with a recursive search under the install root) | `OptiScaler.ini` + proxy DLL containing the bytes `OptiScaler`; `<name>.b` backups; `D3D12_Optiscaler/` directory; launch option `WINEDLLOVERRIDES=<stem>=n,b SteamDeck=0` or `…/fgmod/fgmod` |
| HelixSR drop-in (official setup, HelixSR Manager, DMFG, Scaler Assistant) | `helixsr-install.json` next to the replaced DLL **and** `<name>.original.dll` | a DLL containing `HelixSR <x.y.z>` / `HLX FSR 4 (`; `helixsr.ini`, `helixsr.log`, `HLX_FSR.log` |
| HelixSR Scaler (HelixSR 2.0+ official) | `HelixSR-Scaler.files` in the exe folder | `HelixSR-Scaler-backup/`, `HelixSR-fsrfg/`, `HelixSR/helixsr.dll`, `[HelixSR]` section in `OptiScaler.ini`, `HelixSR-Scaler-remove.sh` |
| HelixSR in OptiScaler, by HelixSR Manager | `HelixSR/helixsr-decky-optiscaler.json` next to `OptiScaler.ini` | `OptiScaler.ini.helixsr-backup` |
| HelixSR in OptiScaler, by official setup 1.7+ / HelixSR NGX way | `HelixSR/helixsr-install.json` with `route` = `optiscaler`/`dlss` (no `previous`), or with `previous` (NGX written by Manager) | `HelixSR/nvngx.dll` |
| HelixSR in OptiScaler, by DMFG | `HelixSR-OptiScaler/multifg-helixsr.json` | `HelixSR-OptiScaler/helixsr.dll`, `helixsr_upscaler.dll` |
| ANR FG | `OptiScaler/nr_fg_install.json` | `OptiScaler/custom/Apex Neural Rendering FG/` |
| MAKO (any manager) | **nothing in the game folder**; launch option `…/mako-run %command%` or `…/mako-launch %command%` | Heroic wrapper path, Lutris command prefix, EmuDeck/Flatpak shortcut target `mako-run` |
| Scaler Assistant (our predecessor) | `ScalerAssistant/scaler-install.json` next to the exe | `ScalerAssistant/backup/`, `ScalerAssistant/README.txt` |

## 1. Decky Framegen (OptiScaler via `~/fgmod`)

### 1.1 Markers

| Marker | Where | Format / meaning | Source |
| --- | --- | --- | --- |
| `FRAMEGEN_PATCH` | in the exe folder (`target_dir`); found by `install_root.rglob("FRAMEGEN_PATCH")` | JSON object, `indent=2`: `appid` (string), `game_name`, `dll_name` (proxy), `target_dir`, `original_launch_options`, `backed_up_files` (list of names that have a `.b`), `optiscaler_version`, `fsr4_variant`, `fsr4_variant_label`, `fsr4_upscaler_sha256`, `managed_files` = `[{"path","sha256","kind":"fsr4-upscaler","variant"}]`, `patched_at` (ISO-8601 UTC). DMFG adds `file_stamps` = `{<name>: [size, mtime_ns]}` for watched files. | `DF/main.py:1554-1612`; `DMFG/py_modules/multifg/optiscaler.py:1859-1899,1901-1910` |
| `<name>.b` | exe folder | the game's own file moved aside before patching. Names: proxies `dxgi.dll winmm.dll dbghelp.dll version.dll wininet.dll winhttp.dll OptiScaler.asi`; originals `d3dcompiler_47.dll amd_fidelityfx_dx12.dll amd_fidelityfx_framegeneration_dx12.dll amd_fidelityfx_upscaler_dx12.dll amdxcffx64.dll amdxc64.dll amd_fidelityfx_vk.dll` (+ DMFG: `libxess.dll libxess_dx11.dll libxess_fg.dll libxell.dll`, and `nvngx.dll _nvngx.dll nvngx-wrapper.dll dlss-enabler.dll dlss-enabler-upscaler.dll OptiScaler.dll nvapi64.dll fakenvapi.dll dlssg_to_fsr3_amd_is_better.dll dlssg_to_fsr3_amd_is_better-3.0.dll`). A `.b` is never overwritten; the first backup wins. | `DF/main.py:137-145,180-188`; `DMFG optiscaler.py:240-320,531-549` |
| Proxy DLL | exe folder, one of the proxy names | an OptiScaler build (contains the bytes `OptiScaler`). Allowed names: `dxgi.dll winmm.dll dbghelp.dll version.dll wininet.dll winhttp.dll OptiScaler.asi`. | `DF/main.py:137-147` |
| Files copied in | exe folder | `OptiScaler.ini`, `fakenvapi.dll/.ini`, `dlssg_to_fsr3_amd_is_better.dll`, `libxess*.dll`, `libxell.dll`, `amd_fidelityfx_*.dll`, variant extras (`amdxcffx64.dll`, `amdxc64.dll`), directories `plugins/` (with `OptiPatcher.asi`) and `D3D12_Optiscaler/`. Logs: `OptiScaler.log`, `fakenvapi.log`, `dlssg_to_fsr3.log`. | `DF/main.py:171-178,195-206` |
| Legacy files | exe folder | `dlssg_to_fsr3.ini/.log`, `nvapi64.dll(.b)`, `fakenvapi.log`, `dlss-enabler*.dll/.log`, `nvngx.ini`, `nvngx-wrapper.dll`, `_nvngx.dll`, `dlssg_to_fsr3_amd_is_better-3.0.dll`, `OptiScaler.asi/.ini/.log` | `DF/main.py:227-241` |
| `fgmod-uninstaller.sh` | exe folder (older flow) | self-removing uninstaller; removed by unpatch if present | `DF/main.py:1309-1377` |

### 1.2 Launch-option fragments

- Plugin-written: `WINEDLLOVERRIDES=<stem>=n,b SteamDeck=0 %command%` (stem = proxy name without `.dll`), or `SteamDeck=0 %command%` for `OptiScaler.asi` (`DF/main.py:1614-1618`).
- Legacy wrapper form: `~/fgmod/fgmod %COMMAND%` / `%command%`, optionally with env-var settings in front (`FrameGen_Enabled=true FGInput=fsrfg FGOutput=xefg ~/fgmod/fgmod %command%`, `Dx12Upscaler=fsr31 ~/fgmod/fgmod %command%`) (`DF/README.md:68-72`); unpatch form `~/fgmod/fgmod-uninstaller.sh %command%` (`DF/README.md:36`).
- Recognition (`_is_managed_launch_options`): whitespace-normalised options contain `WINEDLLOVERRIDES=<base>=n,b` for any proxy name except `.asi`, or contain the substring `fgmod/fgmod` (`DF/main.py:1620-1632`; DMFG `optiscaler.py:1994-2006`). The marker's `original_launch_options` is the true pre-patch value (it is never a managed value) and is what unpatch restores (`DF/main.py:1774-1868`).
- Heroic: wrapper `"$HOME/fgmod/fgmod"`; Lutris is resolved by `lutris:rungameid/<id>` (printed in `fgmod.sh:459-460`).

### 1.3 State files and directories kept by the tool

| Path | Content | Source |
| --- | --- | --- |
| `~/fgmod/` | shared bundle (OptiScaler extracted, `renames/`, `plugins/OptiPatcher.asi`, `fsr4-*` variant dirs, `fgmod`, `fgmod-uninstaller.sh`, `update-optiscaler-config.py`, `version.txt`, `install-manifest.json`) - see scaler-variants.md 1.3 | `DF/main.py:718-957` |
| `~/fgmod/install-manifest.json` | `schema_version 1`, `optiscaler{asset_name,version,sha256,native_upscaler_sha256}`, `optipatcher`, `fsr4_variants{…}`, `selected_default_variant`, `active_root_upscaler{path,sha256,variant}`, `installed_at`, `updated_at` | `DF/main.py:882-944,985-1015` |
| `/tmp/fgmod-install.log`, `/tmp/fgmod-uninstaller.log` | script logs | `fgmod.sh:4`, `fgmod-uninstaller.sh:4` |
| Decky plugin folder `~/homebrew/plugins/Decky-Framegen/` | the plugin itself (name per `plugin.json`; path convention of Decky Loader, not verified here) | n/a |

The plugin stores **no per-game settings elsewhere**: the marker in the game folder is the record.

### 1.4 Safe removal or take-over

Remove (model: plugin `unpatch_game`, `DF/main.py:1870-1913`, `_manual_unpatch_directory_impl` `:1309-1377`):

1. Refuse while the game runs. Read the marker; `target_dir` = marker's `target_dir` (fallback: marker's folder).
2. Delete the injector, proxy DLLs, support files, variant extra files and legacy files listed in 1.1 (`INJECTOR_FILENAMES + SUPPORT_FILES + VARIANT_EXTRA_FILENAMES + FSR4 upscaler`, then `LEGACY_FILES`).
3. Remove `plugins/` and `D3D12_Optiscaler/` (upstream does so unconditionally; FG-Scaler should delete only entries it can prove are OptiScaler's: `plugins/OptiPatcher.asi`, empty directory afterwards).
4. For every `<name>.b`: delete a non-backup file of the same name if present, then rename `.b` back. Never touch a `.b` whose original name is not in the restore list.
5. Delete `fgmod-uninstaller.sh` (if any) and the marker.
6. Set launch options to the marker's `original_launch_options` **only if** they currently equal the managed value; otherwise remove just the managed fragment (`WINEDLLOVERRIDES=<stem>=n,b`, `SteamDeck=0`, `~/fgmod/fgmod`) and keep the rest.

Take over (adopt): if the marker is valid, the proxy DLL named in `dll_name` exists and `OptiScaler.ini` exists, FG-Scaler may treat the install as its own "OptiScaler" install: import `dll_name`, `fsr4_variant`, `original_launch_options` from the marker into its state, keep the `.b` set as the backup ledger, and re-patch with the same proxy name (DMFG does exactly this on re-patch, `DF/main.py:1774-1868`). Keep writing `FRAMEGEN_PATCH` in the same format (including DMFG's optional `file_stamps`) so Decky Framegen and DMFG still recognise it. Never adopt when the proxy file is missing ("Marker found but <dll> is missing. Reinstall recommended", `DF/main.py:1763-1768`). `~/fgmod/` may be shared with the Decky plugin: do not delete or rewrite it unless FG-Scaler created it (`install-manifest.json` missing or pins differ ⇒ use our own bundle directory).

## 2. DeckyHelixSRManager

### 2.1 Markers in the game folder (HelixSR 1.x-3.x, "direct" = FSR drop-in)

| Marker | Meaning | Source |
| --- | --- | --- |
| `<stem>.original.dll` next to the DLL HelixSR replaced (`amd_fidelityfx_upscaler_dx12.dll` or `amd_fidelityfx_dx12.dll`) | the game's own DLL | `DHSM/main.py:1-15,406-408` |
| `helixsr-install.json` in the same folder as the replaced DLL | JSON `indent=1`: `{"helixsr": "<version>", "files": ["<dll name>"]}`; HLX FSR 4 additionally `"upscaler": "HLX FSR 4"`, `"route": "direct"`. Written compatibly with the official `helixsr-install`, "so either tool can undo the other's install". | `DHSM/main.py:52,1930-1966` |
| `<stem>.helixsr-disabled.dll` | a disabled install: HelixSR's DLL parked while the game's own DLL is back in place (enable/disable toggles by renaming) | `DHSM/main.py:1969-1990` |
| `helixsr.ini`, `helixsr.log`, `HLX_FSR.log`, `helixsr_weights.bin`, `helixsr_kernels.pak` | settings, logs and (releases before 1.4.0) the separate network files, removed on uninstall; a `helixsr.ini` identical to the shipped one is removed, an edited one kept | `DHSM/main.py:36-49,1994-2018` |
| DLL content | HelixSR DLL: bytes `HelixSR <x.y.z>`; with network: last 8 of the final 32 bytes = `HXSRNET1`; HLX FSR 4: bytes `HLX FSR 4 (` and footer `HLXFSR4D` 24 bytes from the end | `DHSM/main.py:316-366,396-404`; `SA/scaler_assistant/helixsr.py:56-134` |

### 2.2 "OptiScaler way"

| Marker | Format | Source |
| --- | --- | --- |
| folder `HelixSR/` next to `OptiScaler.ini` | holds the copies below | `DHSM/main.py:68` (`OPTI_SUBDIR`) |
| `HelixSR/helixsr-decky-optiscaler.json` | `{"previous": {"<Section>/<Key>": <old value or null>}, "set": {"<Section>/<Key>": "<value>"}, "helixsr": "<version>"}`, `indent=1`. Keys involved: `Upscalers/Dx12Upscaler`, `Libraries/FfxDx12Path`, `Libraries/FfxDx12SRPath`, `FSR/UpscalerIndex` (set to `0` when the key exists). | `DHSM/main.py:2020-2097` |
| `HelixSR/amd_fidelityfx_dx12.dll`, `HelixSR/amd_fidelityfx_upscaler_dx12.dll` | copies of HelixSR's built DLL | same |
| `HelixSR/amd_fidelityfx_dx12.original.dll`, `HelixSR/amd_fidelityfx_framegeneration_dx12.dll`, `HelixSR/helixsr.ini`, `HelixSR/amd_fidelityfx_upscaler_dx12.amd.dll` (`FSR4_COPY_NAME`) | frame-generation forwarding, settings, AMD's FSR 4 kept selectable next to HelixSR (`helixsr.ini` `[Forwarding] UpscalerDll`) | same; `DHSM/main.py:57-60,96` |
| `OptiScaler.ini.helixsr-backup` | one-time copy of the ini before the first change | `DHSM/main.py:2078-2083` |
| NGX variant (HelixSR 1.5+): `HelixSR/nvngx.dll`, `HelixSR/helixsr-install.json` = `{"helixsr": "<v>", "previous": {"Dx12Upscaler": …, "NvngxPath": …}}` with ini keys `Upscalers/Dx12Upscaler=dlss`, `Libraries/NvngxPath=Z:\…\HelixSR\nvngx.dll` | `DHSM/main.py:2272-2321` |
| Official-setup record (HelixSR 1.7+ own setup, OptiScaler way) | `HelixSR/helixsr-install.json` with `route` ∈ {`optiscaler`,`dlss`} and **no** `previous`; the plugin only displays it ("leaves managing it to that setup") | `DHSM/main.py:1797-1802` |

Launch options added by the NGX way: `PROTON_FORCE_NVAPI=1 DXVK_NVAPI_GPU_ARCH=AD100 DXVK_NVAPI_ALLOW_OTHER_DRIVERS=1` (`DHSM/main.py:55-61`). The direct way needs none. OptiScaler's own launch option (`WINEDLLOVERRIDES=<stem>=n,b`) is unchanged.

### 2.3 State kept by the plugin

| Path | Content | Source |
| --- | --- | --- |
| `<DECKY_PLUGIN_SETTINGS_DIR>/settings.json` | JSON; key `helix_dir` overrides the release folder (default `~/HelixSR`) | `DHSM/main.py:93-110` |
| `<DECKY_PLUGIN_SETTINGS_DIR>/releases.json` | release-list cache | `DHSM/main.py:47` |
| `~/HelixSR/<tag>/` | one extracted official release per tag (e.g. `v1.9.3`), plus `.helixsr-manager-download.json`, `.helixsr-manager-build.sh` | `DHSM/main.py:66-67,105-120` |
| `<DECKY_PLUGIN_RUNTIME_DIR>/setup/{status.json,exit-code,tmp/}` | running-setup tracking | `DHSM/main.py:36-39` |

DMFG reuses the **same `~/HelixSR/<tag>/` folder**, so either plugin sees the other's downloads (`DMFG/py_modules/multifg/helixsr.py:1-6`).

### 2.4 Safe removal or take-over

- Direct: uninstall = if `<stem>.original.dll` exists and the current DLL is HelixSR (content check above), delete the HelixSR DLL and rename `.original.dll` back, then delete `helixsr-install.json`, `helixsr.log`, `HLX_FSR.log`, network files and an unmodified `helixsr.ini`. Refuse when the file in place is *not* HelixSR (the game was updated; "left in place") or when no `.original.dll` exists (`DHSM/main.py:1994-2018`). Disabled install: delete the `*.helixsr-disabled.dll`.
- OptiScaler way: restore only ini keys whose current value still equals what the record says it set; write `auto` for keys with no previous value; then delete the `HelixSR/` folder (`DHSM/main.py:2362-2381`). **Do not remove** a `HelixSR/` folder that has no marker of ours ("There's already a folder named HelixSR next to OptiScaler.ini that this plugin didn't create", `DHSM/main.py:2035`; same guard for the NGX way at `:2281`).
- Take-over: all direct-way records are the official format; FG-Scaler may adopt them. For the OptiScaler way adopt only FG-Scaler-format records; leave the Manager's `helixsr-decky-optiscaler.json` alone or migrate it explicitly (convert to `HelixSR-OptiScaler/` format is **not** attempted by any tool).

## 3. HelixSR's own setup and installer

Closed source; the facts below come from tools that interoperate with it (`SA/`, DMFG, DHSM).

| Marker | Where | Meaning | Source |
| --- | --- | --- | --- |
| `helixsr-install.json` + `*.original.dll` | direct installs (see 2.1) | official `helixsr-install` record: `{"helixsr", "files": [...], optional "route","upscaler","installed_by","chosen"}` | `SA/scaler_assistant/installer.py:103-114,327-339,354-373`; `DHSM/main.py:1962-1965` |
| `HelixSR/backup/` | older ways (1.x OptiScaler/DLSS ways) | the game's files HelixSR moved aside | `SA/installer.py:1-30`; `DMFG leftovers.py:98-119` |
| `HelixSR-Scaler.files` | exe folder, HelixSR 2.0+ official installer | text record: `# HelixSR Scaler, installed by <who>`, `# version=<x.y.z>`, optional `# layout=ngx`, `name=<OptiScaler DLL name, default dxgi.dll>`, then one relative path per line for every file installed | `SA/installer.py:236-262`; `DHSM/main.py:2153-2166` |
| `HelixSR-Scaler-backup/` | exe folder | the game's files Scaler replaced, relative layout preserved; restored by moving each file back to `<exe>/<relative path>` | `SA/installer.py:292-299`; `DMFG leftovers.py:15,98-119` |
| `HelixSR-Scaler-remove.sh`, `HelixSR-previous.zip`, `OptiScaler.log` | exe folder | made by the installer/Scaler; deleted on removal | `SA/installer.py:226-230`; `DMFG leftovers.py:16` |
| `HelixSR-fsrfg/` (2.0 layout) or `HelixSR/` (3.0 layout: `helixsr.dll`, `helixsr.log`, `helixsr.ini`, `k/`, `helixsr-fg/`) | exe folder | HelixSR Scaler's files; `OptiScaler/` subfolder holds its own FidelityFX/XeSS DLLs and `custom/` providers | `SA/games.py:50-54`, `SA/installer.py:226-233`; `SA/hxscaler.py:1-30` |
| `OptiScaler.ini` with `[HelixSR]` section (`DlssModel=auto\|k`, `DeepReuse`) | exe folder | HelixSR Scaler's ini | `SA/hxscaler.py:3-15`; `DHSM/main.py:1805-1812`; `HX/README.md:77,177` |
| Proxy DLL (`dxgi.dll` by default) | exe folder | OptiScaler build whose bytes contain `HelixSR Scaler v<x.y.z>` | `SA/helixsr.py:50-52` |

Launch options: none for `dxgi.dll`; for any other proxy name `WINEDLLOVERRIDES="<stem>=n,b"` (`DHSM/main.py:2169-2175`; `DMFG/py_modules/multifg/helix_bridge.py:scaler_launch_options`). HelixSR Scaler needs `dxgi=n,b` under Proton in practice, so DMFG always adds it (`helix_bridge.py:70-76`).

Release folder and setup state: `~/HelixSR/<tag>/` (official zip extracted; contains `helixsr-setup.sh`, `setup/helixsr_install.py`, `setup/helixsr_bridge.py` for 2.0+, the built `amd_fidelityfx_dx12.dll` or `HelixSR-fsrfg/…` or `HelixSR/helixsr.dll`, `helixsr_setup.json` after the build); portable Python `~/.local/share/HelixSR/python/bin/python3` (`DMFG helixsr.py:100-110,236-240`).

Safe removal/take-over: prefer HelixSR's own installer (`python <release>/setup/helixsr_bridge.py <release> uninstall <game folder>` for 2.0+, run with `-I` and a clean environment; JSON on the last output line) because it knows the file list; fall back to the record-driven removal of `SA/installer.py:280-306` (delete the files listed in `HelixSR-Scaler.files` plus the made files, move `HelixSR-Scaler-backup/**` back, delete the record, prune empty folders) (`DMFG/py_modules/multifg/helix_bridge.py:1-30`). Never delete files merely because they sit in `HelixSR-Scaler-backup/`: they are the game's originals and must go back.

## 4. MAKO Decky

### 4.1 Markers

- **Game folder: none.** MAKO writes nothing into game directories (verified: `MAKO/engine/scripts/mako-installer` and `installation.py` touch only `~/.local`, `~/.config/mako-render`, Steam client, Flatpak overrides).
- **Launch options**: `~/.local/bin/mako-run %command%` (Decky wrapper) or `~/.local/bin/mako-launch %command%` (standalone launcher); the wrapper may be quoted, an absolute `/home/<user>/…` path, or follow environment assignments (`MAKO_RECORD_FRAMES=1 …`) (`MAKO/plugin/docs/LAUNCHERS.md:72-76`; `MAKO/engine/README.md:62-69`). Recognition regex for FG-Scaler: any `\S*/?mako-(run|launch)` token directly before `%command%` (`DMFG/main.py:155`; `MA/mako_assistant/launch_options.py:20-21`).
- **Non-Steam**: Heroic game setting Wrapper = absolute path of `mako-run`/`mako-launch` (no arguments); Lutris per-game Command prefix; EmuDeck / Flatpak shortcut `Target` = wrapper (`"/home/deck/.local/bin/mako-run" "/usr/bin/flatpak"`) (`LAUNCHERS.md:13-78`).
- **Flatpak**: per-app overrides (filesystem `~/.config/mako-render`, `…/mako-run`, `~/.config/vkBasalt`, WSI dir; env set from the 13-variable list) (mako.md section 8).
- **Home state**: `~/.config/mako-render/{conf.toml, profile-metadata.json, profile-wrapper-settings.json, runtime-state/, vkbasalt/, native-remote-play.json, present-diagnostics.log*}`, `~/.local/share/mako-render/**`, `~/.local/bin/{mako-run,mako-diagnostics}`, plugin folder `~/homebrew/plugins/Mako/` (`MAKO/engine/scripts/mako-installer:13`). Full inventory and format: mako.md sections 2, 3, 6.
- Steam client: the Remote Play override replaces `~/.local/share/Steam/ubuntu12_64/streaming_client` and leaves `streaming_client.mako-original(.sha256)` (mako.md 9.1). Treat as MAKO-owned; remove only through `mako-remote-play remove`.

### 4.2 Safe removal or take-over

- Remove from a game: delete the wrapper token from the launch options (keep env assignments and game args); for Heroic/Lutris clear only that wrapper field when it equals a MAKO path; **do not** delete profiles.
- Never edit or regenerate `mako-run`: Decky regenerates it from `conf.toml` and its sidecars, and the wrapper carries a format marker (mako.md 2.4.2).
- Take over: with owner `standalone` or none, FG-Scaler may install/manage MAKO (mako.md section 4). With owner `decky` (MAKO Decky or DMFG) or a system package, use but do not overwrite; warn if both MAKO Decky and DMFG are installed ("both manage the same MAKO Renderer install", `DMFG/README.md:81-82`).

## 5. Decky MultiFrameGen (DMFG)

### 5.1 Markers in game folders

DMFG patches with the **same logic and files as Decky Framegen** (a copy of its `main.py`), so section 1 applies (marker `FRAMEGEN_PATCH` with extra `file_stamps`, `<name>.b`, `OptiScaler.ini`, etc.). Differences and additions:

| Marker | Format / meaning | Source |
| --- | --- | --- |
| `FRAMEGEN_PATCH` `fsr4_variant` values | the four DF ids plus `deck-lite-412`, `cyboman-lossy`, `cyboman-lite-lossy` | `DMFG/py_modules/multifg/optiscaler.py:78-239` |
| extra `.b` names | `libxess*.dll`, `libxell.dll`, `nvngx.dll`, `_nvngx.dll`, `nvngx-wrapper.dll`, `dlss-enabler*.dll`, `OptiScaler.dll`, `nvapi64.dll`, `fakenvapi.dll`, `dlssg_to_fsr3_amd_is_better*.dll` | `optiscaler.py:282-320` |
| `HelixSR-OptiScaler/` folder next to `OptiScaler.ini` | `helixsr.dll`, `helixsr_upscaler.dll` (both copies of HelixSR's built DLL), optional `helixsr_weights.bin`/`helixsr_kernels.pak`, `multifg-helixsr.json` = `{"helixsr": "<tag>", "previous": {"<Section>/<Key>": value\|null}}` (`indent=1`); ini keys set: `Libraries/FfxDx12Path`, `Libraries/FfxDx12SRPath`, `FSR/Fsr4Update=false`, `Upscalers/Dx12Upscaler=fsr31` | `DMFG/py_modules/multifg/helix_opti.py:14-39,131-161` |
| `OptiScaler/nr_fg_install.json` | ANR FG record (anrfg.md) | `DMFG/py_modules/multifg/anrfg.py:27,164-173` |
| FSR4 Injector (deferred feature): shim `amdxc64.dll` plus AMD's `amdxcffx64.dll` placed where the game's `amd_fidelityfx_*_dx12.dll` loads them; launch option `WINEDLLOVERRIDES=amdxc64=n,b` (optionally `FSR_WATERMARK=1`); manifest `fsr4injector-manifest.json` in DMFG's settings dir | `DMFG/README.md:72-75`; `DMFG/py_modules/multifg/fsr4injector.py:35-36,278-304` (exact placement unverified) |

### 5.2 Launch-option fragments

DMFG composes: `WINEDLLOVERRIDES=<…>` assignment(s) first, then `[ '<mako runner>' ] %command%` with the rest of the user's options kept, e.g. `WINEDLLOVERRIDES=dxgi=n,b SteamDeck=0 '/home/deck/.local/bin/mako-run' %command% -dx12` (`DMFG/main.py:150-196`; OptiScaler's own options go in front of a non-Steam shortcut's launch line instead of replacing it, `main.py:324-338`). Backend choice strings stored per game: `none`, `optiscaler`, `helixsr`, `mako`, `optiscaler+mako`, `helixsr+mako`, `optiscaler+helixsr`, `optiscaler+helixsr+mako`, `fsr4injector`, `fsr4injector+mako`, `anrfg` (`DMFG/py_modules/multifg/backends.py:12-29`).

### 5.3 State kept by the plugin

| Path | Content | Source |
| --- | --- | --- |
| `<DECKY_PLUGIN_SETTINGS_DIR>/settings.json` | JSON, `indent=1`, sorted keys; `games[<appid>]` = `{backend, opti_dll, opti_fsr4, opti_plain, anr_dir, fsr4_watermark, folder (user-picked folder for non-Steam games), direct_args}`; root `test_builds` | `DMFG/py_modules/multifg/settings.py:1-73`; `DMFG/main.py` `game_value` uses |
| `<DECKY_PLUGIN_RUNTIME_DIR>/mako/bin/` | downloaded MAKO archives | `DMFG/py_modules/multifg/mako_payload.py:16-55` |
| `<runtime>/optiscaler-bin/` (+ `fsr4-lite/`, `fsr4-overrides/`) | downloaded OptiScaler/FSR 4 files | `optiscaler.py:400-428`, `fsr4lite.py`, `fsr4overrides.py` |
| `<runtime>/anrfg/package/` | unpacked ANR FG package | `anrfg.py:34-36` |
| `<runtime>/fsr4injector/`, `github-api-cache.json`, `helixsr-releases.json`, `helixsr-settings.json`, `helixsr-job.json` | other caches | `DMFG/main.py:34-37`; `helixsr.py:52-58` |
| `~/fgmod/`, `~/HelixSR/<tag>/`, MAKO payload under `~/.local` | shared with the original plugins | sections 1-4 |

Decky Loader's convention places settings in `~/homebrew/settings/<plugin name>/` and runtime data in `~/homebrew/data/<plugin name>/` (not verified in these sources; the code only uses `DECKY_PLUGIN_SETTINGS_DIR` / `DECKY_PLUGIN_RUNTIME_DIR`). Plugin folder: `~/homebrew/plugins/Decky MultiFrameGen/`.

### 5.4 Safe removal or take-over

DMFG's own model (`_clear_game`, `DMFG/main.py:198-246`) removes everything that is not part of the new choice, in this order: ANR FG (its uninstaller), FSR4 Injector, HelixSR-in-OptiScaler, OptiScaler (unpatch + restore launch options), HelixSR (its own installer; remove `WINEDLLOVERRIDES` for the Scaler way), then the leftover sweep (section 6), then MAKO's launcher token. FG-Scaler should reproduce the order and, for conflicting add-ons, remove first and install second; two proxy-DLL based add-ons never coexist.

Taking over a DMFG game: read `FRAMEGEN_PATCH` (section 1.4), the `HelixSR-OptiScaler` record and `OptiScaler/nr_fg_install.json`; DMFG's per-game `settings.json` is useful only as a hint (`opti_dll`, `opti_fsr4`, `folder`) and must never be written by FG-Scaler. If DMFG itself is still installed and enabled, warn that two managers will fight over launch options (DMFG re-patches games after Steam updates: `refresh_after_game_update`, `optiscaler.py:1948-1986`).

## 6. DMFG leftover-file detection (`py_modules/multifg/leftovers.py`)

Purpose: after another tool's own removal missed files (unknown install, patch whose DLL disappeared, older HelixSR) clean the exe folder; used when a game is set to a choice that contains neither OptiScaler nor HelixSR (and ANR FG is not installed there) (`DMFG/main.py:241-246`; `leftovers.py:1-6`). The folder is the same exe folder the patcher would target (`DMFG/main.py:391-397`).

### 6.1 Pattern lists (`leftovers.py:13-23`)

| Name | Content |
| --- | --- |
| `SCALER_BACKUP` | `HelixSR-Scaler-backup` |
| `SCALER_RECORDS` | `HelixSR-Scaler.files`, `HelixSR-Scaler-remove.sh`, `helixsr.ini` |
| `HELIX_DIRS` | `HelixSR-fsrfg`, `HelixSR` |
| `OPTI_OWN_FILES` (only OptiScaler/Decky Framegen puts these in a game) | `OptiScaler.ini`, `OptiScaler.log`, `FRAMEGEN_PATCH`, `fgmod-uninstaller.sh` |
| `OPTI_FILES` | `OPTI_OWN_FILES` + `nvngx.ini`, `fakenvapi.ini`, `fakenvapi.log`, `dlssg_to_fsr3.log` (a game may ship these itself) |
| `OPTI_DIRS` | `D3D12_Optiscaler` |
| `PROXIES` | `dxgi.dll winmm.dll dbghelp.dll version.dll wininet.dll winhttp.dll OptiScaler.asi d3d12.dll nvngx.dll OptiScaler.dll` |
| restorable backups | `RESTORABLE_BACKUP_FILES` (section 1.1 `.b` names, DMFG's long list) plus `nvapi64.dll` |

### 6.2 Algorithm and when deletion is safe (`sweep`, `leftovers.py:44-95`)

1. `restore_helix_backups(dir)` first: move every file under `HelixSR-Scaler-backup/` and `HelixSR/backup/` back to `<dir>/<relative path>` (creating folders, replacing existing), delete those folders; rename every `*.original.dll` to `<name>.dll` (replacing). These are the game's own files going **back** - always safe, and run even after HelixSR's own removal (`:98-119`).
2. `opti_was_here(dir)` is the gate for everything below. True when any of: an `OPTI_OWN_FILES` file exists; an `OPTI_DIRS` directory exists; a `PROXIES` file exists whose bytes contain `OptiScaler`; or any `<name>.b` exists for a restorable name or `nvapi64.dll` (`:33-41`). Files a game can ship itself (AMD FidelityFX DLLs, XeSS, `nvngx.ini`, …) are **only** touched behind this gate, because a game (Crimson Desert) ships the same FidelityFX/XeSS DLLs Decky Framegen copies in and lost them to an unconditional sweep (module docstring, `:5-6`).
3. If gated in (`_sweep_opti`, `:64-95`):
   a. delete every `PROXIES` file whose bytes contain `OptiScaler` (Decky Framegen's or HelixSR Scaler's build, never a game's own `dxgi.dll`);
   b. if `~/fgmod` exists: delete each support/FSR4/variant-extra file **only if** it has no `.b` backup **and** it byte-equals a managed copy in `~/fgmod` (`_is_managed_support_file`) - a file identical to ours with no backup was not the game's;
   c. rename every restorable `<name>.b` back over `<name>` (the `.b` is the game's original);
   d. delete `OPTI_FILES` and remove `OPTI_DIRS` recursively.
4. Always (regardless of the gate): delete `SCALER_RECORDS` files and remove `HELIX_DIRS` directories (`:53-60`). Note `helixsr.ini` and a folder called `HelixSR` are removed even without proof; FG-Scaler should require a HelixSR marker (`HelixSR-Scaler.files`, `helixsr-install.json`, `HelixSR/helixsr.dll`, or a HelixSR DLL signature) before deleting them.
5. Returns the list of names changed for the log/toast.

Safety rules for FG-Scaler (stricter than DMFG where noted): never delete a file whose `.b` backup is absent unless it byte-equals one of our managed copies or contains `OptiScaler`/`HelixSR` signature bytes; never delete `plugins/` unless it contains only `OptiPatcher.asi`; always restore backups **before** deleting; skip the game while it runs; show the planned list and require confirmation (the plan's "殘留檔掃描與清理"); keep every deleted non-empty file's name in the log.

## 7. DMFG non-Steam shortcut resolution (`py_modules/multifg/shortcuts.py`)

Goal: map a non-Steam shortcut in Steam to the game's folder. All reads are size-capped: `shortcuts.vdf` 8 MiB, JSON 16 MiB, Lutris YAML 128 KiB, Lutris DB 256 MiB (`:16-17`).

### 7.1 `shortcuts.vdf`

Locations: every Steam root candidate `home/.local/share/Steam`, `home/.steam/steam`, `home/.steam/root`, `home/.var/app/com.valvesoftware.Steam/home/.local/share/Steam`, `…/home/.steam/steam` (`DMFG/py_modules/multifg/steam_library.py:17-30`), then `userdata/*/config/shortcuts.vdf`; files de-duplicated by `resolve()` (`shortcuts.py:106-135`).

Format: Steam's binary KeyValues: type byte `0x00` nested map, `0x01` NUL-terminated string, `0x02` int32 little-endian, `0x07` uint64 little-endian, `0x08` end of map; keys NUL-terminated; unknown type ⇒ error (`:65-99`). The root map holds `shortcuts` → map of index → entry. Fields read (key names compared case-insensitively):

| VDF key | Used as | Notes |
| --- | --- | --- |
| `appid` | shortcut app id | int32 masked `& 0xFFFFFFFF` to unsigned; entries with 0 or duplicate ids skipped; stored as decimal text |
| `appname` | name | stripped |
| `exe` | executable | surrounding `"` and spaces stripped (`_unquote`) |
| `startdir` | start directory | quotes stripped |
| `launchoptions` | launch options | raw string |
| (steam root) | `steam_root` | the root the file was found under |

(`:106-135`). Non-Steam appids are 32-bit values with the high bit set; keep them as unsigned decimal.

### 7.2 Resolution (`resolve`, `:368-391`)

1. `launcher(sc)`: if `exe` basename (lower-case) is in `CLIENT_EXES` (`battle.net.exe`, `battle.net launcher.exe`, `eadesktop.exe`, `ealauncher.exe`, `origin.exe`, `upc.exe`, `ubisoftconnect.exe`, `uplay.exe`, `epicgameslauncher.exe`, `galaxyclient.exe`, `amazon games.exe`, `amazon games ui.exe`, `itch.exe`, `playnite.desktopapp.exe`, `playnite.fullscreenapp.exe`, `rockstarservice.exe`) it is a store client; else search `exe + " " + launchoptions` (lower-case) for the first of `LAUNCH_HINTS`: `heroic://`→Heroic, `heroic`→Heroic, `lutris:rungame`→Lutris, `lutris`→Lutris, `legendary launch`→Legendary, `bottles-cli run`→Bottles, `bottles`→Bottles (`:21-32,150-178`).
2. If `exe` ends with `.exe`, is a file and is **not** a store client: folder = `game_root(dirname(exe))`, source `shortcut`; if that folder is a Digital Extremes `…/Downloaded/Public` without a `*.x64.exe`, try `evolution_folder`.
3. Else (not a client) try `evolution_folder(sc)` (Digital Extremes games in the shortcut's own Proton prefix: scan `drive_c/users/steamuser/AppData/Local/*/Downloaded/Public`, plus `user.reg`/`system.reg` paths of the form `"X:\\…"`, converted with `Z:\→/` and `C:\→<prefix drive_c>/`, choosing a `Public` folder that has `*.x64.exe`, preferring one whose name matches the shortcut's) (`:308-365`).
4. Else if `startdir` is an existing directory that contains at least one `.exe` and none of those are store clients: folder = `game_root(startdir)`, source `shortcut`.
5. Else if launcher is **Heroic**: parse `heroic://launch…` from `exe + " " + launchoptions` (regex `heroic://launch[^\s"']*`): `appName=<id>` query, else the last of ≥2 path parts (`heroic://launch/<runner>/<id>`) (`:183-197`); then `heroic_folder`.
6. Else if launcher is **Lutris**: parse `lutris:rungameid/(\d+)` or `lutris:rungame/([\w.-]+)`; `lutris_folder`.
7. Result `{folder or None, source ∈ {shortcut, heroic, lutris, None}, launcher}`; the folder is `normpath`'d. A user-picked folder always wins (`record`, `:394-404`). A shortcut is listed in the picker if it has a folder or a recognised launcher (`listed`, `:407-411`).

`game_root(folder)` (`:158-168`): for `…/downloaded/public/tools` return the parent (`Public`); for an Unreal layout `<game>/<project>/Binaries/Win64|WinGDK|Win32` return `<game>` (three levels up); else the folder itself.

### 7.3 Heroic lookup (`heroic_folder`, `:200-233`)

Config dirs: `~/.config/heroic`, `~/.var/app/com.heroicgameslauncher.hgl/config/heroic`. For each, in order:

- Epic: `legendaryConfig/legendary/installed.json` → object keyed by app name → `install_path` (must be an existing directory);
- `gog_store/installed.json`, `nile_config/nile/installed.json`, `nile_config/installed.json`: JSON object with `installed` list (or a list, or a dict whose values are entries); match an entry whose `appName`, `id` or `app_name` equals the id; folder from `install_path`, `installPath` or `path` (existing directory);
- side-loaded: `sideload_apps/library.json` → `games[]` with `app_name == id`; folder = dirname of `install.executable` (must be a file).

Then legendary's own `~/.config/legendary/installed.json` and `~/.var/app/com.heroicgameslauncher.hgl/config/legendary/installed.json` (object keyed by app name → `install_path`).

### 7.4 Lutris lookup (`lutris_folder`, `_lutris_row`, `_lutris_exe`, `:242-297`)

1. Databases: `~/.local/share/lutris/pga.db`, `~/.var/app/net.lutris.Lutris/data/lutris/pga.db`; opened read-only (`file:…?mode=ro`, `PRAGMA query_only = ON`, timeout 0.2 s), size ≤ 256 MiB. Query `SELECT directory, configpath FROM games WHERE id = ?` for `rungameid`, else `… WHERE slug = ? ORDER BY id DESC`.
2. Game config YAML: `configpath` (a bare name, no `/`) + `.yml` in `~/.config/lutris/games`, `~/.local/share/lutris/games`, `~/.var/app/net.lutris.Lutris/config/lutris/games`, `~/.var/app/net.lutris.Lutris/data/lutris/games`. Fields extracted with `(?m)^\s*<key>:\s*['"]?(.+?)['"]?\s*$`: `exe` (must end with `.exe`), and for a relative exe the bases `directory` (from DB), `working_dir`, `prefix`; first existing file wins ⇒ folder = its dirname.
3. Fallback: the DB `directory` if it exists and contains `.exe` files.

(`fgmod.sh` has a different, weaker Lutris lookup through `lutris --list-games --json` + `jq` and the first `exe:` line of `~/.config/lutris/games/<slug>-*.yml`, `fgmod.sh:52-85`; DMFG's is preferred.)

### 7.5 Using the result

The patch target within the folder is chosen as in Decky Framegen: running `.exe` first, else the best-scored candidate (`DF/main.py:1476-1546`); for a store-client shortcut or a wrong guess the user must choose the folder (DMFG: "Choose game folder", stored as `games[appid].folder`, `DMFG/README.md:40-42`). Launch options of a non-Steam shortcut can be what actually starts the game (`run com.heroicgameslauncher.hgl … heroic://launch/…`); add fragments **in front of** the existing line instead of replacing it (`DMFG/main.py:324-338`).

## 8. Scaler Assistant records (our predecessor, for import and coexistence)

| Marker | Format | Source |
| --- | --- | --- |
| `ScalerAssistant/scaler-install.json` next to the exe | JSON `indent=1`: `tool: "Scaler Assistant"`, `installed_by`, `upscaler` (`fsr4`\|`fsr3`), `variant`, `optiscaler` (proxy DLL name), `optiscaler_version`, `source`, `files` (`{name: sha256}`), `ini` (`"created"`\|`"edited"`), `moved` (names moved into the backup), `created` (extra files it created, e.g. `fakenvapi.dll/.ini`) | `SA/scaler_assistant/installer.py:700-775,308-380` |
| `ScalerAssistant/{amd_fidelityfx_dx12.dll, amd_fidelityfx_upscaler_dx12.dll, amd_fidelityfx_framegeneration_dx12.dll, amd_fidelityfx_vk.dll, README.txt}` | the FFX DLLs OptiScaler is pointed at via `Libraries/FfxDx12Path`, `FfxDx12SRPath`, `FfxDx12FGPath`, `FfxVkPath` | `installer.py:62-69`; `SA/optiscaler.py:213-238` |
| `ScalerAssistant/backup/` | game files OptiScaler replaced (restored on removal) | `installer.py:44,761-775` |
| `HelixSR/helixsr-install.json` with `installed_by`, `chosen`, `optiscaler` | HelixSR OptiScaler/DLSS ways written by Scaler Assistant in HelixSR's own format | `installer.py:322-357` |
| App state | `state.json` of the old tools (imported by T-plan "舊資料") | plan |

FG-Scaler keeps reading and writing `scaler-install.json` so games stay interoperable with Scaler Assistant 1.x (plan decision "遊戲內的安裝紀錄維持互通").

## 9. Open questions / unverified

1. **Decky plugin folder names and data directories** (`~/homebrew/plugins/<name>`, `~/homebrew/settings/<name>`, `~/homebrew/data/<name>`) follow Decky Loader convention; only `~/homebrew/plugins/Mako/plugin.json` is confirmed by upstream code (`mako-installer:13`). Use detection by files, not by plugin folder, where possible.
2. **Real HelixSR installer records.** `helixsr-install.json` field set differs by version and tool (`files`, `route`, `upscaler`, `installed_by`, `chosen`, `previous`). Only the keys cited above were read; HelixSR's own scripts are closed and were not inspected.
3. **FSR4 Injector placement rules** (deferred to v1.1) were read only at the call-site level.
4. **DMFG leftover sweep deletes `HelixSR`/`helixsr.ini` unconditionally** and DF's unpatch removes `plugins/` unconditionally; FG-Scaler's stricter rules in 1.4 and 6.2 are a design choice, not upstream behaviour.
5. **ANR FG real installer** backup layout is unknown (anrfg.md 3.3); until verified treat `OptiScaler/nr_fg_install.json` as opaque and remove only through Apex's `uninstall.sh`.
6. **Concurrent managers.** If MAKO Decky, DMFG, Decky Framegen and HelixSR Manager are all installed, their launch-option handling is not coordinated; DMFG re-patches games after Steam updates. FG-Scaler should detect running Decky plugins (`~/homebrew/plugins/*/plugin.json`) and warn rather than fight.
7. The Lutris/Heroic config paths are those DMFG reads; other layouts (Heroic via Flatpak with non-default `XDG_CONFIG_HOME`, Lutris `games/` in custom dirs) were not investigated.
