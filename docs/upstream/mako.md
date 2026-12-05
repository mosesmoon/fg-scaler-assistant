# MAKO Renderer — upstream specification (T18)

Audience: engineers implementing `fgsa-mako` (T25, T33, T35 and later) who cannot see the upstream source.
Everything below was read from source on 2026-11-27. Nothing was executed and no release binary was downloaded.

## 0. Sources and conventions

| Prefix in citations | Repository (commit read) | Notes |
| --- | --- | --- |
| `MAKO/` | https://github.com/eugeniosegala/MAKO @ `a3e27935` (2026-11-26) | Authoritative. `engine/` is the Renderer, `plugin/` is MAKO Decky. |
| `DMFG/` | MWGIH/DeckyMultiFrameGen @ `5bfa28f4` (2026-11-24) | Vendors MAKO Decky's backend in `py_modules/mako_plugin/`. It differs from `MAKO/plugin/` only in archive/manifest path lookups (`installation.py`, `constants.py`, `flatpak_service.py`, `package_paths.py`). |
| `MA/` | scratchpad copy of `mako-assistant` | Our own Python tool (conf.toml reader/writer, launch-option regex). |

Citation form is `prefix/path:line` (ranges as `a-b`). Release and API facts are cited by URL.

### 0.1 Findings that change the plan's assumptions

1. **MAKO 5.0.0 ships its own installer.** The `linux.tar.xz` archive contains `Install MAKO Renderer` (a copy of `bin/mako-installer`), a per-file SHA-256 manifest and the whole payload. It installs into `~/.local` (`MAKO_INSTALL_PREFIX` overrides) and can run non-interactively (`MAKO_INSTALLER_ASSUME_YES=1`, `MAKO_INSTALLER_NO_LAUNCH=1`): `MAKO/engine/scripts/mako-installer:3-16,142-143,452`. T33 may either re-implement it (section 2.2) or drive it.
2. **`mako-launch` is not generated.** It is a static bash script shipped in the tarball (`bin/mako-launch`, 681 lines, `MAKO/engine/scripts/mako-launch`). The *generated* wrapper is Decky's `~/.local/bin/mako-run` (format marker `# mako-wrapper-format: 86`, `MAKO/plugin/py_modules/mako_plugin/wrapper_generation.py:75-76`, `MAKO/plugin/shared_config.py:20`). The plan's "how `mako-launch` is generated" therefore has no answer other than "copy it from the tarball"; section 2.4 documents both scripts.
3. **There is no single "Flatpak bundle" file.** The Flatpak asset is `MAKO-Renderer-v5.0.0-flatpaks.tar.xz`, a tarball of four `.flatpak` files (one per Freedesktop runtime branch) plus a GUI installer script (sections 1 and 8).
4. **`mako-cli` has no `--version`.** The version must come from state files, the payload manifest, pacman, or the build string embedded in the layer library (section 4).
5. **`gh api repos/eugeniosegala/MAKO/releases/latest` returns `plugin-v5.0.0`, not the renderer.** Renderer releases are tagged `render-v*`; list releases and filter by tag prefix (section 1).
6. **Defaults differ between engine and Decky** (`target_fps` 120 vs 90, `adaptive_auto_base_fps_cap` false vs true, `target_fps` range 10-1000 vs 30-240). The engine (`mako-cli validate`) is authoritative for acceptance; Decky narrows (section 6).

## 1. Release assets (renderer 5.0.0)

Tag naming: `render-v<X.Y.Z>` for the Renderer, `plugin-v<X.Y.Z>` for MAKO Decky; they are released as a matched pair, Renderer first (`MAKO/HOW_TO_RELEASE.md:3`). Current renderer: **`render-v5.0.0`**, published 2026-11-12T17:33:19Z, source commit `61f9dc4dca37bdd46bf3c7d0c833ee5301bc8e9b` (`MAKO/plugin/package.json:97`). Earlier renderer tags: `render-v4.6.0`, `render-v4.5.0`, `render-v4.0.0`, `render-v3.3.0` (https://api.github.com/repos/eugeniosegala/MAKO/releases).

Asset URL pattern: `https://github.com/eugeniosegala/MAKO/releases/download/render-v${V}/<asset>`.

| Asset (v5.0.0) | Size (bytes) | SHA-256 (GitHub `digest`) |
| --- | --- | --- |
| `MAKO-Renderer-v5.0.0-linux.tar.xz` (native payload + installer) | 8 734 820 | `c59eda9681aab614474fc74a99194fe6445190fcea500eed89367e09b299fb9f` |
| `MAKO-Renderer-v5.0.0-flatpaks.tar.xz` (four Flatpak extensions) | 156 694 940 | `683037a3643fae40b02e7d2ce2ba443c1b2c70191707aa284fe46a9adb009ff5` |
| `mako-renderer-bin-5.0.0-1-x86_64.pkg.tar.zst` (Arch system package) | 12 393 248 | `acad8403f68914e3d5a7ae4227f3ff47472f2523de553af2423e5ff3a36934f1` |

Source of the values: `gh api repos/eugeniosegala/MAKO/releases/tags/render-v5.0.0` (`assets[].digest`, `assets[].size`). The same three hashes are pinned in `MAKO/plugin/package.json:90-112` (`remote_binary[0]`, written by `MAKO/plugin/scripts/pin-renderer-release.mjs:117-128`) and copied into `DMFG/assets/mako/renderer.json`. The Arch recipe pins the tarball hash at `MAKO/engine/dist/arch/PKGBUILD:74-75`. **No `SHA256SUMS` asset is published for renderer releases**; per-file hashes live inside the tarball (`MAKO-Renderer-install-manifest.txt`, section 2.1). `payload_sha256hash` (the hash of that manifest) is an optional field Decky understands (`MAKO/plugin/py_modules/mako_plugin/installation.py:80-84,290-295,501-506`) but it is **not** present in the 5.0.0 `package.json`.

Other facts worth pinning in `manifest.json`:

| Field | Value | Source |
| --- | --- | --- |
| `host_architectures` | `["x86_64"]` only (aarch64/Armada unsupported) | `MAKO/plugin/package.json:100-102`, `installation.py:537-554` |
| Flatpak runtime branches | `23.08`, `24.08`, `25.08`, `26.08` | `MAKO/plugin/shared_flatpak_runtimes.py:4-9` |
| Bundled vkBasalt fork | tag `mako-v0.3.2.10-24`, asset `vkBasalt-mako-v0.3.2.10-24-linux-x86.tar.xz`, sha256 `3ac7a8cd41697c4aa055ed020b0c41be9eacae821e43591912e48f0def3a1acb` (already inside the tarball; no separate download) | `MAKO/engine/vkbasalt-release.json`, https://api.github.com/repos/eugeniosegala/vkBasalt/releases/tags/mako-v0.3.2.10-24 |
| MAKO FG | runtime + model V1.24 ship inside the tarball; licence `LicenseRef-MAKO-FG` ("free for non-commercial use") | `MAKO/engine/dist/arch/PKGBUILD:19`, release notes of `render-v5.0.0` |
| Renderer licence | GPL-3.0-or-later | `MAKO/engine/dist/arch/PKGBUILD:19` |

Resolving "latest renderer": `GET /repos/eugeniosegala/MAKO/releases?per_page=30`, keep entries whose `tag_name` starts with `render-v`, drop `draft`/`prerelease`, take the highest version. Verify the tarball's SHA-256 against `assets[].digest` and against our manifest before extracting.

## 2. Tarball and native install

### 2.1 Tarball layout (`MAKO-Renderer-v<V>-linux.tar.xz`)

Derived from the packaging script (`MAKO/engine/scripts/package-local.sh:347-445,666`, `MAKO/engine/CMakeLists.txt:18-28,105-108`, install rules in `engine/mako-*/CMakeLists.txt`) and from the installer's fixed path list (`mako-installer:30-95`). **The archive itself was not listed (binary download forbidden). Treat the inventory as authoritative for required files and unverified for incidental ones (icons, docs).** The archive is created with `tar -C <stage> -cJf out .`, so members carry a leading `./` (stripped in `installation.py:341,924`).

Archive root (not part of the managed payload):

| Path | What it is |
| --- | --- |
| `Install MAKO Renderer` | Copy of `scripts/mako-installer` (`package-local.sh:414-415`); the file the user double-clicks. |
| `README.txt` | `dist/MAKO-Renderer-README.txt` (`package-local.sh:416-428`). |
| `MAKO-Renderer-version.txt` | Version string plus newline (`package-local.sh:429`). The installer reads it (`mako-installer:377-380`). |
| `MAKO-Renderer-install-manifest.txt` | `sha256sum` lines (`<64 hex>␣␣<relative path>`) for every file under `bin lib [lib32] share`, `LC_ALL=C` sorted (`package-local.sh:430-445`). |

Managed payload (every file in the manifest; paths relative to the install prefix, default `~/.local`):

| Path | What it is |
| --- | --- |
| `bin/mako-cli` | Validation/inspection CLI (section 5). |
| `bin/mako-diagnostics` | Log filter, bash (section 9.3). |
| `bin/mako-installer` | The installer/uninstaller itself. |
| `bin/mako-launch` | Static launcher (section 2.4). |
| `bin/mako-remote-play` | Remote Play override CLI, python3 (section 9.1). |
| `bin/mako-ui` | Qt 6 configuration UI. |
| `bin/mako-vrr-lease` | Gamescope VRR lease helper (`CMakeLists.txt:105-108`). |
| `bin/mako-shader-tool` | **Optional.** vkBasalt parameter-discovery tool taken from the pinned vkBasalt release (`MAKO/engine/scripts/manage-vkbasalt-release.py:35,331-332`). |
| `lib/libmako-render.so`, `lib/libmako-render-scaling.so` | 64-bit Vulkan layers (frame generation + combined; spatial scaling). |
| `lib/vkbasalt/libvkbasalt.so` | Bundled 64-bit vkBasalt. |
| `lib/mako-fg/mako-fg-host`, `lib/mako-fg/version.json`, `lib/mako-fg/model/{weights.bin,ops.spv,transport.spv,mixture.spv}` | MAKO FG program and model (`MAKO/plugin/py_modules/mako_plugin/constants.py:129-135`). |
| `lib32/libmako-render.so`, `lib32/libmako-render-scaling.so`, `lib32/vkbasalt/libvkbasalt.so` | 32-bit counterparts. Present in release archives; absent in `--64-bit-only` dev builds (`package-local.sh:308-332`). |
| `share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json`, `…VkLayer_MAKO_render.x86.json`, `…VkLayer_MAKO_spatial_scaling.json`, `…VkLayer_MAKO_spatial_scaling.x86.json` | "Public" implicit-layer manifests; `library_path` = `../../../lib[32]/…` (`package-local.sh:522-531,557-565,574-605`). |
| `share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json` (+ `.x86.json`) | "Private" manifests; `library_path` = `../../../../lib[32]/libmako-render.so`. |
| `share/mako-render/vulkan/spatial_scaling.d/VkLayer_MAKO_spatial_scaling.json` (+ `.x86.json`) | Private scaling-layer manifests. |
| `share/mako-render/vulkan/vkbasalt.d/vkBasalt.json` (+ `vkBasalt.x86.json`) | Private vkBasalt manifests, `library_path` `../../../../lib[32]/vkbasalt/libvkbasalt.so` (`manage-vkbasalt-release.py:285-318`). |
| `share/mako-render/vkbasalt-shaders/*` | 23 files: `BleachBypass.fx Cartoon.fx ChromaticAberration.fx Clarity.fx Colourfulness.fx CropStretch.fx Curves.fx DPX.fx FakeHDR.fx FilmGrain.fx LevelsPlus.fx Monochrome.fx Noir.fx Nostalgia.fx Sepia.fx Technicolor.fx Technicolor2.fx Vibrance.fx Vignette.fx ReShade.fxh SOURCE.md LICENSE-SweetFX LICENSE-Colourfulness` (`constants.py:34-58`; `mako-installer:61-83`). |
| `share/mako-render/mako_remote_play/{__init__,remote_play_core,remote_play_launch,managed_files}.py`, `libmako-remote-play-sdr.so` | Remote Play helper package (`mako-installer:34-38`). |
| `share/applications/io.github.eugeniosegala.mako.desktop`, `…mako.uninstaller.desktop` | Desktop entries; the installer rewrites their single `Exec=` line (`mako-installer:411-412`). |
| `share/icons/hicolor/{16,24,32,48,64,128,256}x…/apps/io.github.eugeniosegala.mako.png` | Icons (`MAKO/engine/mako-ui/CMakeLists.txt:130-137`). |
| `share/doc/mako-render/**` | Licences, `ASSET_PROVENANCE.md`, `THIRD_PARTY_NOTICES.md`, `mako-fg/`, `vkbasalt/{LICENSE,RESHade-LICENSE.md,SOURCE,MAKO-PIN.json}` (`package-local.sh:366-385`). |

Not in the tarball (created by Decky at install time, or at first run): `mako-run`, `installed-engine.json`, `gamescope_wsi_compatibility.d/`, `mangohud.d/`, `~/.config/mako-render/*`.

The **Flatpak tarball** contains `org.freedesktop.Platform.VulkanLayer.makorender-{23.08,24.08,25.08,26.08}.flatpak` and `Install MAKO Flatpak Extensions` (`MAKO/engine/scripts/package-flatpaks.sh:506-517`; file names `MAKO/plugin/py_modules/mako_plugin/constants.py:259-280`; installer `MAKO/engine/scripts/mako-install-flatpaks:101,113`).

### 2.2 Install procedure A: standalone installer (recommended to port; authoritative)

Source for everything in this subsection: `MAKO/engine/scripts/mako-installer`.

Inputs and fixed paths (`:5-16`): `install_prefix=${MAKO_INSTALL_PREFIX:-$HOME/.local}`; state dir `$prefix/share/mako-render/installer`; ownership ledger `$prefix/share/mako-render/installer/installed-files.sha256`; active-renderer file `$prefix/share/mako-render/active-renderer.json`; config dir `${XDG_CONFIG_HOME:-$HOME/.config}/mako-render`; payload manifest `<archive-dir>/MAKO-Renderer-install-manifest.txt`; version file `<archive-dir>/MAKO-Renderer-version.txt`; Decky marker `$HOME/homebrew/plugins/Mako/plugin.json`.

Ordered steps (`install_payload`, `:367-462`):

1. **Lock.** Open `$prefix/.mako-render-install.lock` (append mode; must be a regular, non-symlink file with link count 1; `chmod 0600`) and `flock -n` it. Failure text: "Another MAKO Renderer installation or removal is in progress" (`:464-476`). Decky uses the same lock file (`installation.py:137-155`), so the two installers serialise.
2. Require the manifest and version file next to the script, else fail ("Open 'Install MAKO Renderer' from the extracted MAKO Renderer archive") (`:369-370`).
3. If `$HOME/homebrew/plugins/Mako/plugin.json` exists, ask for confirmation (installing replaces the shared Renderer); declining exits 0 (`:306-311,372-374`).
4. Read the version: whitespace stripped, must match `^[0-9A-Za-z][0-9A-Za-z._+-]*$` (`:376-380`).
5. Validate every manifest line: 64 hex characters, two spaces, a relative path that is not absolute and contains no `..` segment; an empty manifest is an error. Validate the old ledger too if present (`:161-191,382-385`).
6. Confirm with the user (skipped when `MAKO_INSTALLER_ASSUME_YES=1`) (`:387-389`).
7. Create staging dir `$prefix/.mako-install-XXXXXX`. For each manifest entry: copy `<archive-dir>/<path>` to `staging/payload/<path>` with `cp -p` and require its SHA-256 to equal the manifest hash (`:395-409`). **Nothing in the live tree is touched until every file verifies.**
8. Rewrite the two desktop entries inside staging: the single `Exec=` line becomes `Exec="<prefix>/bin/mako-ui"` and `Exec="<prefix>/bin/mako-installer" --uninstall`, with backslash, double quote, backtick, `$` escaped and `%` doubled (`:208-251,411-412`). A file without exactly one `Exec=` line is a hard error. **No Vulkan manifest is rewritten**: the shipped relative `library_path` values already resolve inside `<prefix>`.
9. Write the new ownership ledger `installed-files.sha256`: one `<sha256 of the staged file>␣␣<path>` line per manifest entry (`:253-267,413`), and the new `active-renderer.json` (section 2.7) (`:269-277,414`).
10. For every manifest entry plus the ledger and active-renderer file, create a per-destination backup dir `.mako-install-XXXXXX` next to the destination, copy any existing file there as `previous` and the staged file as `replacement` (`:350-365,416-433`). Files in the *old* ledger but not in the new manifest are queued for deletion only if their on-disk hash still equals the old ledger hash (`:420-431`).
11. Commit: for each destination `mv -fT replacement destination` (or `rm -f` for queued deletions) (`:435-443`). On any failure `finish_install` restores every `previous` in reverse order and removes staging; if restoring itself fails the backup dirs are retained and a distinct error is shown (`:320-348`).
12. Release the lock, show the launch option `"<prefix>/bin/mako-launch" %command%`, and (unless `MAKO_INSTALLER_NO_LAUNCH=1`) start `bin/mako-ui` (`:445-461`).

What the installer **does not** do: create `conf.toml` or `launcher.conf`; create `~/.local/bin/mako-run`; write `installed-engine.json`; stage WSI or MangoHud manifests. The public Vulkan manifests do land in `<prefix>/share/vulkan/implicit_layer.d` because they are in the manifest (default prefix: `~/.local/share/vulkan/implicit_layer.d`). `conf.toml` is created lazily by the Renderer layer or UI on first use (`MAKO/engine/mako-common/src/configuration/config.cpp:812-814`; content in section 2.6).

Host checks: the installer performs **no** architecture check; the archive is x86_64-only and the calling tool must refuse other hosts. Decky's rule: reject unless the detected native architecture is in `host_architectures`; the Armada marker `/usr/libexec/armada/device-env` or the ELF machine of `/proc/1/exe` (62 = x86_64, 183 = aarch64) decides the native ISA (`MAKO/plugin/py_modules/mako_plugin/host_environment.py:34-94`, `installation.py:537-569`). The Rust code should read `/proc/1/exe` `e_machine` and require 62.

Manual alternative documented upstream: `tar -xJf MAKO-Renderer-v<V>-linux.tar.xz -C ~/.local` (`MAKO/engine/README.md:46-50`). **Avoid it**: it also unpacks the archive-root files into `~/.local`, writes no ledger or active-renderer state, and cannot roll back.

### 2.3 Install procedure B: Decky-managed (MAKO Decky and DMFG)

Used when a Decky plugin owns the Renderer. The layout differs from A: libraries go under `~/.local/share/mako-render/lib[32]`, not `~/.local/lib[32]`. Sources: `MAKO/plugin/py_modules/mako_plugin/installation.py`, `constants.py`, `base_service.py`.

Destination map (`constants.py:21-60`, `installation.py:728-793`; all under `$HOME`):

| Archive member | Decky destination |
| --- | --- |
| `lib/libmako-render.so`, `lib/libmako-render-scaling.so` | `.local/share/mako-render/lib/` |
| `lib32/…` | `.local/share/mako-render/lib32/` |
| `lib/vkbasalt/libvkbasalt.so` (+ lib32) | `.local/share/mako-render/lib[32]/vkbasalt/` |
| `lib/mako-fg/*` | `.local/share/mako-render/lib/mako-fg/` |
| `share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json` (+ `.x86`) | `.local/share/mako-render/vulkan/implicit_layer.d/` (rewritten, below) |
| `share/vulkan/implicit_layer.d/VkLayer_MAKO_spatial_scaling.json` (+ `.x86`) | `.local/share/mako-render/vulkan/spatial_scaling.d/` (rewritten) |
| `share/mako-render/vulkan/vkbasalt.d/vkBasalt.json` (+ `.x86`) | `.local/share/mako-render/vulkan/vkbasalt.d/` (rewritten) |
| `share/mako-render/vkbasalt-shaders/*` | `.local/share/mako-render/vkbasalt-shaders/` |
| `bin/mako-cli`, `bin/mako-shader-tool`, `bin/mako-vrr-lease` | `.local/share/mako-render/bin/` (`CLI_DIR`) |
| `bin/mako-installer`, `bin/mako-remote-play`, uninstaller `.desktop`, `share/mako-render/mako_remote_play/*` | `.local/bin/`, `.local/share/applications/`, `.local/share/mako-render/mako_remote_play/` (optional members, `installation.py:766-782`) |

Procedure (`_install_locked`, `:270-334`), inside the lock and a rollback transaction over every managed path plus `conf.toml` (`managed_install_transaction`, `managed_files.py:117-186`):

1. Validate the archive: SHA-256 equals `package.json` `sha256hash`; if `payload_sha256hash` is declared, the SHA-256 of `MAKO-Renderer-install-manifest.txt` inside the archive must equal it (`:277-295`). Reject unsupported host architecture (`:278`).
2. `mkdir -p` all destination dirs (`base_service.py:141-153`).
3. Extract only members named in the inventory into a staging dir under `~/.local/share/mako-render/.mako-install-*` (not `/tmp`; FEX/Armada issue), never using archive member names as output paths (`:901-940`). Required members must all exist; the 32-bit set is all-or-nothing (library, manifest, scaling library, scaling manifest, vkBasalt library, vkBasalt manifest) (`:942-977`).
4. Validate binaries: every layer `.so` must contain the byte string `MAKO Renderer: render layer active; identity=VK_LAYER_MAKO_render; build=` (scaling layer: `identity=VK_LAYER_MAKO_spatial_scaling`) and the string `MAKO_PROFILE_FALLBACK`; every vkBasalt `.so` must contain `vkBasalt_GetInstanceProcAddr` and `vkBasalt_GetDeviceProcAddr` (`:979-1005,1091-1118`; markers `constants.py:188-199`).
5. Copy files. For the Vulkan manifests, rewrite the JSON (`_copy_and_fix_json_file`, `:1120-1161`): parse, require a string `layer.library_path`, then set `layer.name`, `layer.description`, `layer.library_path`, `layer.library_arch`, `layer.enable_environment`, `layer.disable_environment`; write `json.dumps(indent=2)+"\n"`, mode 0644. Values (`:1007-1072`):

   | Manifest | `library_path` | `library_arch` | `name` | enable / disable env |
   | --- | --- | --- | --- | --- |
   | `VkLayer_MAKO_render.json` | `../../lib/libmako-render.so` | `"64"` | `VK_LAYER_MAKO_render` | `{"ENABLE_MAKO":"1"}` / `{"DISABLE_MAKO":"1"}` |
   | `VkLayer_MAKO_render.x86.json` | `../../lib32/libmako-render.so` | `"32"` | same | same |
   | `VkLayer_MAKO_spatial_scaling.json` | `../../lib/libmako-render-scaling.so` | `"64"` | `VK_LAYER_MAKO_spatial_scaling` | `ENABLE_MAKO_SPATIAL_SCALING` / `DISABLE_MAKO_SPATIAL_SCALING` |
   | `…spatial_scaling.x86.json` | `../../lib32/libmako-render-scaling.so` | `"32"` | same | same |
   | `vkBasalt.json` | `../../lib/vkbasalt/libvkbasalt.so` | `"64"` | `VK_LAYER_VKBASALT_post_processing` | `ENABLE_VKBASALT` / `DISABLE_VKBASALT` |
   | `vkBasalt.x86.json` | `../../lib32/vkbasalt/libvkbasalt.so` | `"32"` | same | same |

   The relative paths resolve from `~/.local/share/mako-render/vulkan/<dir>/` to `~/.local/share/mako-render/lib[32]/…`. Non-manifest files use `copy_managed_file_atomically`, mode 0755 for `mako-cli`, `mako-vrr-lease`, `mako-shader-tool`, `mako-fg-host`, `mako-installer`, `mako-remote-play`, else 0644 (`:809-818`). If the archive has no 32-bit set, stale 32-bit files from earlier installs are deleted (`:1081-1089`).
6. **Register the public manifest** (`_register_layer_manifests`, `:1163-1184`): re-write the private render manifests into `~/.local/share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json` (+ `.x86.json`) with an **absolute** `library_path` = `~/.local/share/mako-render/lib[32]/libmako-render.so`. Delete any public spatial-scaling manifests (Decky uses its private ones).
7. **Gamescope WSI compatibility manifest** (`:1186-1260`; only when the active library exists). Read `/usr/share/vulkan/implicit_layer.d/VkLayer_FROG_gamescope_wsi.x86_64.json` and require `layer.name == "VK_LAYER_FROG_gamescope_wsi_x86_64"`, `type == "GLOBAL"`, an absolute existing `library_path`, `library_arch` absent or `"64"`, `enable_environment == {"ENABLE_GAMESCOPE_WSI":"1"}`, `disable_environment == {"DISABLE_GAMESCOPE_WSI":"1"}`. If valid: copy the host `.so` to `~/.local/share/mako-render/vulkan/gamescope_wsi_compatibility.d/libVkLayer_FROG_gamescope_wsi_x86_64.so` (0755), rewrite `library_path` to that copy, write `VkLayer_FROG_gamescope_wsi.x86_64.json` (`indent=4`). On any failure delete both destination files and log a warning (fail closed).
8. **Guarded post-process manifests** (`refresh_guarded_postprocess_manifests_if_needed`, `:1262-1385`). For MangoHud only: take `/usr/share/vulkan/implicit_layer.d/MangoHud.x86_64.json` / `MangoHud.x86.json`; require `name` `VK_LAYER_MANGOHUD_overlay_x86_64` / `…_x86`, `type GLOBAL`, `library_arch` absent or the expected value, `enable_environment == {"MANGOHUD":"1"}`, `disable_environment == {"DISABLE_MANGOHUD":"1"}`, non-empty `library_path` (existing if absolute); stamp `library_arch` ("64"/"32") and write into `~/.local/share/mako-render/vulkan/mangohud.d/` (`indent=2`). Missing or invalid ⇒ delete the staged copy. vkBasalt is never taken from the host; a vkBasalt manifest whose bundled library is missing is deleted.
9. **conf.toml** (`_create_config_file`, `:1387-1452`): refuse if the existing file is not owner-writable. If present, parse and merge (keep user values, add schema defaults, refresh `dll` from detection); on parse failure replace it with defaults. If absent, write defaults (section 2.6). Mode 0644, atomic.
10. **Wrapper** `~/.local/bin/mako-run` (0755), generated from the current profiles (`:1454-1489`; section 2.4.2).
11. **Diagnostics helper** `mako-diagnostics` copied from the Decky bundle to `~/.local/bin/` (0755) (`:1491-1527`).
12. Write `installed-engine.json` and `active-renderer.json` (section 2.7).

### 2.4 Launchers

#### 2.4.1 `mako-launch` (static; what FG-Scaler should use)

Not generated. Copy `bin/mako-launch` from the tarball (standalone: `<prefix>/bin/mako-launch`; system package: `/usr/bin/mako-launch`). Behaviour (`MAKO/engine/scripts/mako-launch`):

| Step | Lines | Behaviour |
| --- | --- | --- |
| Usage / args | 5-43, 169-192 | `mako-launch [--] COMMAND [ARG…]`; no command ⇒ exit 2; `--check-mangohud` prints `{"available": bool}`. |
| Launcher settings | 194-307 | Reads `${MAKO_LAUNCH_CONFIG}`, else `$XDG_CONFIG_HOME/mako-render/launcher.conf`, else `$HOME/.config/mako-render/launcher.conf`, else `/etc/mako-render/launcher.conf`. Format: `key=value` lines, `#` comments, never sourced. Keys, each at most once: `version` (must be `1`, mandatory), `disable_hdr_exposure`, `disable_steam_overlay`, `enable_zink`, `force_alsa_audio` (all `0`/`1`). Any violation ⇒ file ignored with a warning, defaults used. Writer: `MAKO/engine/mako-common/src/configuration/launch.cpp:97-114` (writes `version=1` then the four keys, no spaces). Defaults: `disable_hdr_exposure=1`, `disable_steam_overlay=1`, `enable_zink=0`, `force_alsa_audio=0`. |
| Zink | 309-322 | `__GLX_VENDOR_LIBRARY_NAME=mesa`, `MESA_LOADER_DRIVER_OVERRIDE=zink`, `GALLIUM_DRIVER=zink`, `RADV_DEBUG+=nodisplaydcc`, `MAKO_GAMESCOPE_COMPOSITE_FORCE=1`. |
| ALSA | 323-333 | `SDL_AUDIODRIVER=alsa`; append `winepulse.drv=d;winealsa.drv=b` to `WINEDLLOVERRIDES`. |
| vkBasalt / MangoHud | 336-366, 437-573 | Opt-in through the caller's env: `ENABLE_VKBASALT=0\|1` (+ optional `VKBASALT_CONFIG_FILE`) or `MANGOHUD=1` (+ `MAKO_MANGOHUD_REAL_FRAMES=1`); the two are mutually exclusive (exit 2). Enabled vkBasalt sets `VK_INSTANCE_LAYERS=VK_LAYER_MAKO_render:VK_LAYER_VKBASALT_post_processing[:…]`, appends the private `vkbasalt.d` dir to the layer path, and sets `VKBASALT_CONFIG_RELOAD=1` when a config file is given. MangoHud manifests are validated by an embedded python3 snippet and staged in `~/.cache/mako-render/mangohud/` (`:49-167`). |
| Competing layers | 368-389 | `DISABLE_LSFG=1`, `DISABLE_LSFGVK=1` unless `MAKO_ALLOW_COMPETING_LAYERS=1`. |
| Layer path | 396-404, 574-575 | `mako_install_prefix` = parent of the script's directory; `VK_IMPLICIT_LAYER_PATH=<prefix>/share/mako-render/vulkan/implicit_layer.d` (fallbacks: `$XDG_DATA_HOME/mako-render/vulkan/implicit_layer.d`, then `<prefix>/share/vulkan/implicit_layer.d`); `VK_ADD_IMPLICIT_LAYER_PATH` unset. **This is why `/usr/bin/mako-launch` uses the system payload and `~/.local/bin/mako-launch` the user payload.** |
| Steam overlay | 406-435, 577-617 | With `disable_steam_overlay=1`: `DISABLE_VK_LAYER_VALVE_steam_overlay_1=1`, remove `gameoverlayrenderer.so` from `LD_PRELOAD`, strip Steam overlay layers from `VK_INSTANCE_LAYERS`. |
| Misc exports | 638-668 | `DISABLE_GAMESCOPE_WSI=1`; `MAKO_DISABLE_HDR_EXPOSURE=<launcher value>`; `DXVK_HDR=1` only when HDR exposure is enabled; `ENABLE_MAKO=1` (unset when `VK_INSTANCE_LAYERS` already names the layer); `WINE_DISABLE_VK_CHILD_WINDOW_RENDERING_HACK=1` unless the caller set it or `DISABLE_MAKO=1`. |
| VRR helper | 670-679 | Under Gamescope (`GAMESCOPE_WAYLAND_DISPLAY` set and `WAYLAND_DISPLAY` unset or equal) starts `<dir>/mako-vrr-lease --start $$ <token>`. |
| Exec | 681 | `exec "$@"`. |

The script is shipped verbatim; the Rust code must not regenerate it. Verify it with the per-file hash in `MAKO-Renderer-install-manifest.txt` and treat any difference as "modified".

#### 2.4.2 `mako-run` (generated by Decky; only needed to recognise or coexist)

`generate_script_content` / `generate_profile_script_content` (`wrapper_generation.py:1082-1151`) assemble a `#!/bin/bash` file: line 2 `# mako-wrapper-format: 86`, line 3 `# development presentation diagnostics default: disabled`, then (multi-profile form) `# Current profile: <name>`, then a host guard (`# mako-host-compatibility: aarch64-passthrough-v1`; on aarch64/Armada it `exec`s the command untouched), per-profile configuration lines, `layer_environment_lines` (roughly 470 generated lines of layer, WSI, MangoHud, vkBasalt and overlay logic), profile selection (`export MAKO_PROFILE_FALLBACK=<profile>` unless the caller already set `MAKO_PROFILE`), the VRR lease block, and finally `exec "$@"` (`:1020-1065`). A wrapper is current when the format marker, host marker, diagnostics marker and every `REQUIRED_WRAPPER_EXPORTS` substring are present (`is_current_wrapper`, `:81-117,167-180`). Decky regenerates it from `conf.toml` and the sidecars on every change. FG-Scaler must **not** write or modify `mako-run`; detect it (section 4) and avoid touching games whose launch options already reference it (interop.md section 4).

### 2.5 Locking

One lock file `<prefix>/.mako-render-install.lock` (default `~/.local/.mako-render-install.lock`), `flock` exclusive non-blocking, mode `0600`, regular file, link count 1, `O_NOFOLLOW`. Decky additionally `fchown`s it to the user because Decky may run as root (`installation.py:137-155`; `mako-installer:464-476`). Remote Play uses a separate lock `~/.config/mako-render/native-remote-play.lock` (`remote_play_core.py:63-65,165-183`). Both installers hold the lock across file replacement and Remote Play restoration.

### 2.6 Initial `conf.toml` and the default profile

- **Standalone (A)**: the installer writes nothing. On first use `WatchedConfig` (inside a game process) or the UI creates the file when missing (`MAKO/engine/mako-common/src/configuration/config.cpp:812-814`) with a **sample** (`config.cpp:26-76`): `version = 2`; `[global]` with `allow_fp16 = true` (a commented `dll`); one profile `"4x FG / 85% [Performance]"` matching `vkcube`/`vkcubepp` (`multiplier = 4`, `flow_scale = 0.85`, `performance_mode = true`, `target_fps = 120`, …); one `"2x FG / 100%"` matching `GenshinImpact.exe` with a sample `gpu`. FG-Scaler should write its own file before the first launch rather than rely on this sample.
- **Decky (B)**: `ConfigurationManager.generate_toml_content(get_defaults_with_dll_detection())` (`config_schema.py:380-386`, `installation.py:1428-1433`). Output shape (`config_schema.py:408-437`):

  ```toml
  version = 2
  current_profile = "mako"

  [global]
  dll = "<detected Lossless.dll>"   # only when non-empty
  allow_fp16 = true

  [[profile]]
  name = "mako"
  # active_in omitted when empty; then every renderer field of section 6.3 in schema order
  frame_generation_model = "mako-fg"
  ```

  The built-in default profile name is `mako` (`shared_config.py:17`); it has no `active_in` and is selected by the wrapper's `MAKO_PROFILE_FALLBACK`. A `mako-launch` user must give each game's profile an `active_in` match or export `MAKO_PROFILE=<name>`; a game that matches nothing runs **without** MAKO (`MAKO/engine/docs/CONFIGURATION-REFERENCE.md:11`, `MAKO/engine/mako-common/src/configuration/detection.cpp:80-95`).
- Engine rules on read: `version` must be integer `2` (else "unsupported configuration version", `config.cpp:721-725`); unknown keys are inert and dropped on the next UI save (`CONFIGURATION-REFERENCE.md:7`). Decky also migrates `version = 1` files (`config_schema.py:439-462`).
- Location: `MAKO_CONFIG` env, else `$XDG_CONFIG_HOME/mako-render/conf.toml`, else `$HOME/.config/mako-render/conf.toml`, else `/etc/mako-render/conf.toml` (`config.cpp:899-914`). Decky resolves home through `DECKY_USER_HOME` (`base_service.py:42-56`); FG-Scaler must use the real user's home.

### 2.7 State files

| File | Writer | Format |
| --- | --- | --- |
| `~/.local/share/mako-render/active-renderer.json` | standalone and Decky | JSON object. Standalone (`mako-installer:269-277`, printf-formatted, 2-space indent, trailing newline, mode 0644): `{"schema_version": 1, "owner": "standalone", "version": "<V>", "payload_sha256hash": "<sha256 of MAKO-Renderer-install-manifest.txt>"}`. Decky (`installation.py:597-613`): `{"schema_version":1,"owner":"decky","version":"<V>","sha256hash":"<archive sha256>","payload_sha256hash":"<optional>"}` via `json.dumps(indent=2)`. Valid when `schema_version == 1`, `owner` ∈ {`decky`,`standalone`}, `version` a non-empty string, hashes (if present) 64-hex; a `standalone` record is ignored when `installer/installed-files.sha256` is absent (`:615-649`). **It can be stale**: the installer says it "cannot establish ownership for file removal" (`mako-installer:478-480`). |
| `~/.local/share/mako-render/installed-engine.json` | Decky only | `{"archive","version","sha256hash","architectures":["64","32"],"host_architectures":["x86_64"]}` (`installation.py:511-528,585-595`). |
| `~/.local/share/mako-render/installer/installed-files.sha256` | standalone only | ownership ledger in `sha256sum` format (section 2.2 step 9). |
| `~/.local/share/mako-render/flatpak-runtimes.json` | Decky | `{"schema_version":1,"runtimes":{"<branch>":{"commit","bundle_sha256"}}}` (`flatpak_service.py:585-643`). |
| `~/.config/mako-render/native-remote-play.json` | Remote Play | section 9.1. |

## 3. Uninstall

### 3.1 Standalone `mako-installer --uninstall [--purge-configuration]` (`mako-installer:503-605`)

1. Take the lock. If the prefix is `~/.local` and `~/.local/share/mako-render/lib/libmako-render.so` exists, run `python3` to decide whether the *private* manifest `~/.local/share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json` resolves to that Decky library (`private_manifest_selects_decky`, `:478-501`). If it does, Decky owns those paths (`active_decky=1`).
2. Require the ledger (`installed-files.sha256`) unless a Decky payload is present at the default prefix; otherwise fail "No MAKO Renderer installation managed by this installer was found".
3. Confirm (the message differs when Decky is installed).
4. Restore Remote Play first: run `<prefix>/bin/mako-remote-play restore-before-uninstall`. If the helper is missing but any of `~/.config/mako-render/native-remote-play.json`, `~/.local/share/Steam/ubuntu12_64/streaming_client.mako-original`, `…mako-original.sha256` exist, **abort** ("Remove the Remote Play override before uninstalling this older Renderer") (`:528-539`).
5. For each ledger line: skip paths Decky owns (`active_decky`); otherwise remove the file only if its SHA-256 equals the ledger hash (else keep it and print "preserving modified file"); prune now-empty parent directories up to, but not including, the first path component (`remove_empty_parent_directories`, `:290-304`).
6. Default prefix: additionally `rm -f` every path in the fixed Decky list (3.3) that was not preserved. Custom prefix: delete `active-renderer.json`.
7. Delete the ledger; `rmdir` `lib32` always, and `bin lib share` only for custom prefixes (the per-user roots of `~/.local` are kept).
8. Ask (or obey `--purge-configuration`) whether to `rm -rf ~/.config/mako-render`. Declining keeps profiles. **FG-Scaler must keep this default and never purge silently.**

### 3.2 Decky `uninstall_locked` (`installation.py:1829-1886`)

Reads the standalone ledger (validated: 64-hex, no absolute path, no `..`, non-empty) and removes ledger files whose hash still matches; then removes every Decky-managed path (`_renderer_file_inventory().managed_paths()`); then prunes empty dirs below the first component of `~/.local` and `rmdir`s `lib32`. Profiles, `conf.toml` and `~/.config/mako-render` are untouched (`cleanup_on_uninstall`, `:1888-1894`). Removing the Decky *plugin* leaves the Renderer in place.

### 3.3 Inventory of files removed (default prefix `~/.local`)

The fixed list shared by both implementations (`mako-installer:30-95`, `constants.py:216-254`):

```
bin/mako-installer  bin/mako-remote-play  bin/mako-run  bin/mako-diagnostics
share/applications/io.github.eugeniosegala.mako.uninstaller.desktop
share/mako-render/mako_remote_play/{__init__,remote_play_core,remote_play_launch,managed_files}.py
share/mako-render/mako_remote_play/libmako-remote-play-sdr.so
share/mako-render/lib/{libmako-render.so,libmako-render-scaling.so,vkbasalt/libvkbasalt.so}   (+ lib32 equivalents)
share/mako-render/lib/mako-fg/{mako-fg-host,version.json,model/weights.bin,model/ops.spv,model/transport.spv,model/mixture.spv}
share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render{,.x86}.json
share/mako-render/vulkan/spatial_scaling.d/VkLayer_MAKO_spatial_scaling{,.x86}.json
share/mako-render/vulkan/gamescope_wsi_compatibility.d/{VkLayer_FROG_gamescope_wsi.x86_64.json,libVkLayer_FROG_gamescope_wsi_x86_64.so}
share/mako-render/vulkan/mangohud.d/{MangoHud.x86_64.json,MangoHud.x86.json}
share/mako-render/vulkan/vkbasalt.d/{vkBasalt.json,vkBasalt.x86.json}
share/mako-render/vkbasalt-shaders/<23 files>
share/mako-render/bin/{mako-cli,mako-shader-tool,mako-vrr-lease}
share/mako-render/{installed-engine.json,active-renderer.json}
share/vulkan/implicit_layer.d/VkLayer_MAKO_render{,.x86}.json  VkLayer_MAKO_spatial_scaling{,.x86}.json
```

Plus, for a standalone payload, every other ledger entry (`~/.local/bin/{mako-cli,mako-launch,mako-ui,mako-vrr-lease,…}`, `~/.local/lib/**`, `~/.local/lib32/**`, icons, docs).
Never removed by uninstall: `~/.config/mako-render/**` (profiles, `profile-metadata.json`, `runtime-state/`, `present-diagnostics.log*`, `vkbasalt/`), `~/.local/share/mako-render/captures/`, Flatpak extensions and per-app Flatpak overrides (section 8).

## 4. Version detection and install ownership

There is **no** `mako-cli --version`: the global options are only `--lang` and `-h/--help` (`MAKO/engine/mako-cli/src/arguments.cpp:18-63`, `main.cpp:52-205`).

Version sources, in the order FG-Scaler should try them:

| # | Source | Yields | Notes |
| --- | --- | --- | --- |
| 1 | `~/.local/share/mako-render/active-renderer.json` | `owner`, `version`, hashes | Valid only per section 2.7; may be stale. |
| 2 | `~/.local/share/mako-render/installed-engine.json` | Decky payload `version`, archive `sha256hash` | Decky only; trust only while the private manifest still selects the Decky library. |
| 3 | hash of `MAKO-Renderer-install-manifest.txt` vs `active-renderer.json:payload_sha256hash` | exact payload identity | A rebuilt payload with the same version label differs; Decky uses this to force an update (`installation.py:1614-1620`). |
| 4 | System package | `pacman -Q mako-renderer-bin`, or file `/usr/share/doc/mako-renderer-bin/MAKO-Renderer-version.txt` | `SYSTEM_RENDERER_VERSION_FILE` (`installation.py:67`). The package also installs `/usr/share/doc/mako-renderer-bin/MAKO-Renderer-install-manifest.txt` (`PKGBUILD:191-192`). |
| 5 | Layer binary string | `build=<version>` after the marker `MAKO Renderer: render layer active; identity=VK_LAYER_MAKO_render; build=` | Works for any install including unmanaged copies; the packager checks the string equals `VERSION` (`package-local.sh:644-648`). Read the 64-bit `libmako-render.so` (a few MB) and search for the marker bytes; take the following version token. |
| 6 | `MAKO-Renderer-version.txt` | version | Present only when the archive root was extracted into the prefix (manual `tar -C ~/.local`) or in the system doc dir. |

Classifying an install:

| Kind | Positive markers |
| --- | --- |
| System package | `pacman -Q mako-renderer-bin` succeeds; `/usr/bin/mako-launch`, `/usr/lib/libmako-render.so`, `/usr/share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json`, `/usr/share/doc/mako-renderer-bin/MAKO-Renderer-version.txt` (`PKGBUILD:78-143,191-192`). `bin/mako-installer` is deliberately **not** installed (`PKGBUILD:95-98`). |
| Standalone user-local | `~/.local/share/mako-render/installer/installed-files.sha256` exists and is valid; `active-renderer.json` `owner:"standalone"`; `~/.local/lib/libmako-render.so`; `~/.local/bin/mako-launch`. |
| MAKO Decky-managed | `~/.local/share/mako-render/installed-engine.json`; `~/.local/share/mako-render/lib/libmako-render.so`; `~/.local/bin/mako-run`; `~/homebrew/plugins/Mako/plugin.json` (`mako-installer:13`); `active-renderer.json` `owner:"decky"`. |
| DMFG-managed | Identical Decky markers (DMFG vendors the same installer; the archive comes from `$DECKY_PLUGIN_RUNTIME_DIR/mako/bin/`, `DMFG/py_modules/mako_plugin/package_paths.py`, `DMFG/py_modules/multifg/mako_payload.py:16-55`). It is distinguished only by the plugin folder `~/homebrew/plugins/Decky MultiFrameGen/` (plugin `name` in `DMFG/plugin.json`). DMFG's README says to enable only one of MAKO Decky and DMFG. |

**Who owns the shared layer manifest.** Both user-local installers write the *same* private manifest path `~/.local/share/mako-render/vulkan/implicit_layer.d/VkLayer_MAKO_render.json` and the same public path `~/.local/share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json`; the last installer wins. Ownership is decided by resolving `layer.library_path` (relative paths against the manifest's directory, then `resolve()`): equal to `~/.local/share/mako-render/lib/libmako-render.so` ⇒ **decky**; equal to `~/.local/lib/libmako-render.so` ⇒ **standalone**; anything else ⇒ unknown (`MAKO/plugin/py_modules/mako_plugin/layer_manifests.py:9-35`, `installation.py:651-659`; the same test in shell at `mako-installer:478-501`). The system package is separate: `/usr/bin/mako-launch` derives its layer path from its own location (`/usr/share/mako-render/vulkan/implicit_layer.d`, `mako-launch:396-404`), so it never uses the user-local manifest; Decky's `mako-run` always uses `~/.local/share/mako-render/vulkan/implicit_layer.d`.

Rule for FG-Scaler (plan decision "only use, never overwrite"): if a **system package** or a **Decky/DMFG-owned** payload is detected, do not install or update over it; report the conflict. If the user-local owner is **standalone** (or nothing is installed), FG-Scaler may manage it with procedure A. If the owner is unknown, do not write.

The Arch package's own coexistence text ("Pick one owner per user… Nothing is deleted automatically", `MAKO/engine/dist/arch/mako-renderer-bin.install:84-97`) is a good model for the UI message.

## 5. `mako-cli`

Location: `~/.local/bin/mako-cli` (standalone), `~/.local/share/mako-render/bin/mako-cli` (Decky), `/usr/bin/mako-cli` (system) (`MA/mako_assistant/mako_config.py:34-41`; `installation.py:219`).

Commands (`MAKO/engine/mako-cli/src/main.cpp:52-205,838-859`): `validate`, `benchmark`, `debug`, `inspect-dll`, `quality-regression`, `spatial-quality-regression`, `spatial-profile`, `synchronization-validation-canary`, `combined-quality-regression`. Global: `--lang <en|pt-BR|pt-PT|es>`, `-h/--help`. An unknown command or option prints usage on stderr and exits 1.

| Command | Contract |
| --- | --- |
| `mako-cli validate [-c\|--config PATH]` | Loads the file (default `findConfigurationFile()`, i.e. honours `MAKO_CONFIG`). Missing file ⇒ localized message on **stderr**, exit **1**. Parse/validation error ⇒ `<validation_failed text><what()>` on stderr, exit **1**. Success ⇒ success text on **stderr**, exit **0** (`MAKO/engine/mako-cli/src/tools/validate.cpp:14-33`). Nothing goes to stdout; use the exit code only. Validation is the `ConfigFile(path)` constructor (version check, per-profile ranges, power tables). |
| `mako-cli inspect-dll --dll PATH [--ls1 ls1\|ls1-performance [--sharpness F]] [--lsfg [--no-fp16]]` | Emits one JSON object on stdout: `schema_version` (int, must be 1) and `compatible` (bool). The exit code must be `0` when compatible and `1` otherwise; anything else counts as "unknown" (`MAKO/plugin/py_modules/mako_plugin/dll_detection.py:106-129`). Decky caches results for 5 minutes keyed by DLL and CLI file identity, uses a 15 s timeout, and strips `LD_LIBRARY_PATH` from the child. |
| `mako-cli benchmark …` and the rest | Not needed by FG-Scaler. |

## 6. `conf.toml` schema (renderer 5.x, `version = 2`)

Sources: engine parser `MAKO/engine/mako-common/src/configuration/config.cpp` and `config.hpp:232-308`; reference `MAKO/engine/docs/CONFIGURATION-REFERENCE.md`; Decky schema `MAKO/plugin/shared_config.py:213-560` and `config_schema.py:163-362`; restart boundaries `MAKO/engine/docs/RUNTIME-TRANSITIONS.md:13-14,61-74`.

### 6.1 File shape

```toml
version = 2                     # integer, mandatory
current_profile = "mako"        # optional string (root key)
[global]
dll = "/abs/path/Lossless.dll"  # optional
allow_fp16 = true
[[profile]]                     # array of tables; one per profile
name = "My game"
active_in = ["Game.exe"]        # string or array of strings
# ...fields...
[profile.handheld]              # optional, but handheld and docked must both exist
# ...overrides...
[profile.docked]
# ...overrides...
```

Decky serialises `active_in` as a single string when there is one entry, else as an array; empty ⇒ key omitted. Strings are JSON-quoted, booleans lower-case; `gpu` is omitted when empty in the base table but written as `gpu = ""` inside power tables (`config_schema.py:416-436`). The engine's own writer always emits `[global]` and `dll` only when set (`config.cpp:758-798`).

### 6.2 Global section

| Key | Type | Default | Range | Restart | Notes |
| --- | --- | --- | --- | --- | --- |
| `dll` | string | `""` (auto-detect) | absolute path to `Lossless.dll` | yes (backend) | Only LSFG models and LS1 need it (section 11). |
| `allow_fp16` | bool | `true` | none | yes (captured at process start) | `false` selects FP32; LS1 is always FP32 (`CONFIGURATION-REFERENCE.md:59-62`). |

### 6.3 Profile fields

"Restart" = needs a new game process; "private" = applies live after a private resource swap (500 ms coalescing, may hitch once); "extent" = applies when swapchain extents are recreated; "live" otherwise (`RUNTIME-TRANSITIONS.md`). Engine range = enforced by `mako-cli validate`/the layer (`config.hpp:278-308`, `config.cpp:200-307`); the Decky UI range is narrower. Defaults: engine (`config.hpp:232-275`) with the Decky schema default in parentheses where it differs (`shared_config.py:213-560`).

| Key | Type | Default | Allowed | Applies |
| --- | --- | --- | --- | --- |
| `name` | string | `"Profile"` | Decky rejects names containing tab, newline, CR, single or double quote, backslash, `/`, `$`, pipe, `&`, `;`, parentheses, `<`, `>`, braces, brackets, backtick, `*` or `?`, and the names `global`/`profile`; whitespace runs become `-` (`config_schema.py:517-524`) | n/a |
| `active_in` | string/array | none | executable name, process name or path suffix (exact match first, then `ends_with`; `detection.cpp:50-72`) | live |
| `gpu` | string | unset | GPU name, `vendor:device`, or PCI bus id | restart |
| `frame_generation_provisioned` | bool | true | none | restart |
| `frame_generation_enabled` | bool | true | `false` = UI "0x" (live pause) | live |
| `frame_generation_model` | string | `mako-fg` | `mako-fg`, `lossless-scaling` | restart |
| `mako_fg_mode` | string | `balanced` | `quality`, `balanced`, `performance`, `extra-performance` | private |
| `multiplier` | int | 2 | 2-5 | live |
| `adaptive` | bool | false | none | live |
| `adaptive_max_multiplier` | int | 3 | 2-5 | live |
| `target_fps` | int | **120** (Decky **90**) | **10-1000** (Decky 30-240) | live |
| `adaptive_target_refresh_rate` | bool | false | none | live |
| `adaptive_auto_base_fps_cap` | bool | **false** (Decky **true**) | none | live |
| `adaptive_fractional_real_frame_priority` | string | `auto` | `auto`, `low`, `medium`, `high`, `very-high` | live |
| `adaptive_stable_cadence` | bool | true | none | live |
| `gamescope_vrr_mode` | string | `follow-steam` | `follow-steam`, `on`, `off` | live |
| `base_fps_cap` | int | 0 | **0-1000** (Decky 0-240, UI max 120) | live |
| `frame_generation_refresh_threshold` | int | 0 | 0 or **1-1000** (Decky 0 or 30-240) | live |
| `dynamic_cadence_recovery` | bool | false | enabling forces `adaptive_auto_base_fps_cap=false`, priority `auto`, `base_fps_cap=0`, `gpu_headroom_percent=0` (`config.cpp:700-706`; `config_schema.py:355-361`) | live |
| `dynamic_cadence_probe_interval_seconds` | float | 2.0 | 0.1-3.0 | live |
| `gpu_headroom_percent` | int | 0 | 0, 5, 10, 15, 20 | live (FG active) |
| `flow_scale` | float | 0.8 | 0.25-1.0 | private |
| `performance_mode` | bool | false | the lighter LSFG model ("LSFG Performance") | private |
| `ultra_performance` | bool | false | none | restart |
| `scaling_enabled` | bool | false | none | restart |
| `scaling_method` | string | `mako` | `native`, `mako`, `ls1`, `ls1-performance` | private |
| `scaling_factor` | float | 1.5 | 1.0-2.0 | extent |
| `scaling_sharpness` | float | 0.8 | 0.0-1.0 | private |
| `scaling_supersampling` | bool | false | none | extent |
| `hdr_quality` | string | `performance` | `quality`, `balanced`, `performance` | private |
| `swapchain_image_count_compatibility` | bool | false | none | restart |
| `mailbox_presentation_compatibility` | bool | false | none | restart |
| `pacing` | string | `none` | only `none` | n/a |

Model picker in the UI: `MAKO FG` = `frame_generation_model="mako-fg"`; `LSFG Quality` = `lossless-scaling` + `performance_mode=false`; `LSFG Performance` = `lossless-scaling` + `performance_mode=true` (`MA/mako_assistant/mako_settings.py:36-48,306-312`; `CONFIGURATION-REFERENCE.md:156-158`).

**Fields Decky stores outside `conf.toml`** (Decky "script" fields; kept in `~/.config/mako-render/profile-wrapper-settings.json` and turned into exports by `mako-run`): `disable_mako`, `disable_hdr_exposure`, `gamescope_wsi_compatibility`, `external_vulkan_layer` (`""`, `mangohud`, `vkbasalt`), `mangohud_count_real_frames`, `vkbasalt_sharpening` (`none|cas|dls`, default `cas`), `vkbasalt_sharpness` (0-1, default 0.5), `vkbasalt_dls_denoise` (0-1, default 0.2), `vkbasalt_antialiasing` (`none|fxaa|smaa`), `vkbasalt_shader` (colon-separated ids), `vkbasalt_manage_custom_shaders`, `disable_steamdeck_mode`, `disable_steam_overlay` (default true), `enable_zink`, `force_alsa_audio` (`config_schema_generated.py:11-60,188-228`; `config_schema.py:78-84`; `profile_storage.py:135-170,518-579`). The file is `{"version":1,"profiles":{<name>:{<script fields>}}}` written `json.dumps(indent=2, sort_keys=True)` (`profile_storage.py:557-579`; version constant `configuration.py:59`). With `mako-launch` the equivalent switches are `launcher.conf` (global, not per profile) and caller environment variables (section 2.4.1). Never write these into `conf.toml`: the engine drops unknown keys on the next UI save.

### 6.4 Power tables

`[profile.handheld]` and `[profile.docked]`: both must exist if either does (error "power profiles require handheld and docked tables", `config.cpp:733-745`); they inherit omitted values from the enclosing profile; they may not contain `name`, `active_in`, `handheld`, `docked` (error "power profile identity must remain shared", `:746-751`). `dll`, `allow_fp16` and launcher settings are shared. Selection: a present battery with every supply offline ⇒ handheld; any mains/USB supply online ⇒ docked; anything else ⇒ base (`config.cpp:921-962`; mirrored in `MA/mako_assistant/mako_settings.py:195-228`). Decky writes both tables in full (`config_schema.py:429-436`).

### 6.5 `profile-metadata.json` (Decky sidecar; safe to read and write)

Path `~/.config/mako-render/profile-metadata.json`:

```json
{"version": 1, "profiles": {"<profile name>": {"display_name": "…", "kind": "default|game|process|manual", "steam_app_id": "123"|null, "captured_processes": ["Game.exe"]}}}
```

Written `indent=2, sort_keys=True` (`profile_storage.py:63-83,628-692`; `shared_config.py:21-31`; version constant `configuration.py:60`). Defaults when the file is absent: `display_name` = "Default" for `mako`, else the profile name; `kind` = `default` / `process` (has `active_in`) / `manual`. `captured_processes` are the automatically detected names; other `active_in` entries are user aliases and must be preserved (`MA/mako_assistant/mako_config.py:1-12`). An unsupported `version` is an error (`profile_storage.py:658-662`).

### 6.6 `runtime-state/*.json` (read-only for FG-Scaler)

Directory `~/.config/mako-render/runtime-state/`: one `<…>.json` per live layer context plus `<…>.json.lock` (a liveness `flock`). Reader rules (`MAKO/plugin/py_modules/mako_plugin/runtime_state.py`):

- The file must be a regular, non-symlink file of at most 64 KiB (`:26-27,366-381`), a UTF-8 JSON object with `schema_version == 5`.
- Top-level fields: `pid` (int ≥ 0), `process_start_ticks` (int, field 22 of `/proc/<pid>/stat`), `context` (int), `role` (`frame-generation` | `spatial-scaling`), `updated_unix_ms`, `state_revision`, `phase` (`active|debouncing|preparing|draining|failed|swapchain-recreation|process-restart`), `reason` (string), `pending` (`frame_generation_private`, `spatial_private`, `swapchain_recreation`, `process_restart`, all bool), `applied_generated_capacity` (int), `frame_generation_active` (bool), `frame_generation_unavailable` (null or `{"reason": str}`), `spatial_scaling` (`active`, `activation_supported`, `inactive_reason`, `constraint_reason`, `source_width/height`, `presentation_width/height`, `gamescope_target_width/height`, `requested_method`, `active_method`, `effective_factor`, `pipeline` ∈ `inactive|pre-frame-generation|post-frame-generation`, `supersampling_active`, `fallback_reason`, `non_supersampling_factor_ceiling`), `gpu_headroom_state` (string, default `unavailable`), `requested` and `applied` profile snapshots (`name`, `gpu`, `multiplier`, the profile fields of 6.3, plus `effective_flow_scale`, `effective_performance_mode`, `required_generated_capacity`), `error` (null or string) (`:87-182,298-344`).
- **Liveness**: the file counts only if `/proc/<pid>/stat` field 22 equals `process_start_ticks`. If the PID is not visible (Flatpak PID namespace) accept the file when its sibling `<file>.lock` can **not** be `flock`ed non-blocking (i.e. the publisher holds it) (`:383-421`). The layer leaves stale files behind after exit.
- Aggregate phase priority: failed > process-restart > swapchain-recreation > draining > preparing > debouncing > active > inactive (`:44-53`).

## 7. vkBasalt shaders

Bundled sources are installed to `~/.local/share/mako-render/vkbasalt-shaders/*.fx` (standalone and Decky; 19 effect files plus `ReShade.fxh`, list in 2.1). Decky additionally copies the same sources into `~/.config/mako-render/vkbasalt/shaders/` (`base_service.py:127-130`; `configuration.py:269-278`) and writes absolute paths from there into vkBasalt configs; the standalone Qt UI writes paths under its own shader directory (`MAKO/engine/mako-common/src/configuration/vkbasalt.cpp:478-492`).

### 7.1 How a profile enables shaders

Decky: per-profile wrapper settings `external_vulkan_layer = "vkbasalt"` plus `vkbasalt_shader`, `vkbasalt_sharpening`, `vkbasalt_antialiasing`. At launch the wrapper (or the caller of `mako-launch`) sets `ENABLE_VKBASALT=1`, `VKBASALT_CONFIG_FILE=<profile config>`, `VKBASALT_CONFIG_RELOAD=1`; the layer order is `VK_LAYER_MAKO_render` then `VK_LAYER_VKBASALT_post_processing` (`mako-launch:471-499`; `wrapper_generation.py:612-635`). MangoHud and vkBasalt are mutually exclusive.

Config file per profile (`profile_storage.py:179-203`): the `mako` default profile merges into the global `${XDG_CONFIG_HOME:-~/.config}/vkBasalt/vkBasalt.conf` (`base_service.py:122-125`); every other profile uses `~/.config/mako-render/vkbasalt/steam-<appid>.conf` when `steam_app_id` is a decimal string, else `profile-<first 12 hex of sha256(profile name)>.conf`. The selection-following copy used by Remote Play is `~/.config/mako-render/vkbasalt/current-profile.conf` (`configuration.py:173-188`).

### 7.2 Shader ids and effect aliases

`vkbasalt_shader` is `none` or a unique, colon-separated list of ids from `hdr_look clarity levels_plus vibrance colourfulness curves deband technicolor2 dpx bleach_bypass noir technicolor monochrome sepia film_grain vignette cartoon nostalgia chromatic_aberration crop_stretch`, and/or `custom/<Name>` with `Name` matching `[A-Za-z][A-Za-z0-9_]{0,127}` (`shared_config.py:141-184`; `config_schema.py:338-354`). Ids map to vkBasalt effect aliases (`profile_storage.py:209-230`; `vkbasalt.cpp:49-68`) and aliases to files (`profile_storage.py:399-419`):

| id | alias | file |
| --- | --- | --- |
| `vibrance` | `makoVibrance` | `Vibrance.fx` |
| `curves` | `makoCurves` | `Curves.fx` |
| `deband` | `makoDeband` | none listed (open question 4) |
| `technicolor` | `makoTechnicolor` | `Technicolor.fx` |
| `sepia` | `makoSepia` | `Sepia.fx` |
| `monochrome` | `makoMonochrome` | `Monochrome.fx` |
| `vignette` | `makoVignette` | `Vignette.fx` |
| `hdr_look` | `makoHDRLook` | `FakeHDR.fx` |
| `colourfulness` | `makoColourfulness` | `Colourfulness.fx` |
| `technicolor2` | `makoTechnicolor2` | `Technicolor2.fx` |
| `dpx` | `makoDPX` | `DPX.fx` |
| `bleach_bypass` | `makoBleachBypass` | `BleachBypass.fx` |
| `noir` | `makoNoir` | `Noir.fx` |
| `film_grain` | `makoFilmGrain` | `FilmGrain.fx` |
| `cartoon` | `makoCartoon` | `Cartoon.fx` |
| `nostalgia` | `makoNostalgia` | `Nostalgia.fx` |
| `chromatic_aberration` | `makoChromaticAberration` | `ChromaticAberration.fx` |
| `crop_stretch` | `makoCropStretch` | `CropStretch.fx` |
| `clarity` | `makoClarity` | `Clarity.fx` |
| `levels_plus` | `makoLevelsPlus` | `LevelsPlus.fx` |

### 7.3 Parameter / config file format (vkBasalt `.conf`)

Plain `key = value` lines. `#` starts a comment only when preceded by whitespace and outside double quotes; values may be double-quoted with `\\` and `\"` escapes. Lines are parsed with `^(\s*[A-Za-z][A-Za-z0-9_]*\s*=\s*)(.*)$` (`profile_storage.py:206-307`). A new file starts as:

```
# MAKO Decky merges its visible controls; other settings are preserved.
effects = 
enableOnLaunch = True
toggleKey = Home
```

(`_MERGED_HEADER`, `:241-244,428-434`). Merge rules (`merge_vkbasalt_config_content`, `:386-466`): keep every line the user wrote; in the `effects` line replace the UI-owned entries (`cas dls fxaa smaa`, all `mako*` aliases, custom names MAKO manages) by the selected effects in the order **[antialiasing] [shader aliases…] [sharpening]**, keeping unrelated entries and the position of the first controlled entry; set or insert `makoXxx = "<abs path>/<File>.fx"` for every bundled alias; add `casSharpness = %.2f` (CAS) or `dlsSharpness = %.2f` and `dlsDenoise = %.2f` (DLS). `makoReloadGeneration = <n>` is incremented modulo 2^64 by "refresh" (`:468-485`).

Custom shaders: `<Name> = "<absolute path>.fx"` where `Name` is `Custom<stem, alphanumerics only, ≤100 chars>` with a numeric suffix on collision (`add_custom_shader_content`, `:360-383`). The shader file must be a readable regular `.fx` with no control characters or `"` in its path, and is referenced in place so sibling includes keep working. Removal deletes the `<Name>` line, every `makoShader_<hex(name)>_` parameter line, and the name from `effects` (`:488-510`).

Per-effect parameters are **discovered by running** `mako-shader-tool <config path>` (env `VKBASALT_LOG_LEVEL=none`, `VKBASALT_LOG_FILE=stderr`, `LD_LIBRARY_PATH` restored from `LD_LIBRARY_PATH_ORIG`, timeout 30 s, stdout ≤ 4 MiB). It prints JSON `{"schema":1,"effects":[{"id","name","path","error","parameters":[{"key","label","description","category","type":"bool|int|uint|float","default","value","min","max","step","items":[…],"resettable"?,"presentation"?:{"widget","group","label","component","count"}}]}]}` (`shader_parameters.py:47-144`). Key syntax: `makoShader_<hex(utf8 effect id)>_<hex(utf8 parameter name)>_<decimal index>`, regex `makoShader_(?:[0-9a-f]{2})+_(?:[0-9a-f]{2})+_(?:0|[1-9][0-9]*)` (`:44`). Validation before writing (`validate_changes`, `:147-183`): at most 1024 changes; the key must be known; `null` means "reset to default" (rejected when `resettable == false`); values finite; non-float types integral; `bool` ∈ {0,1}; `int` within int32, `uint` within uint32; within the declared `min`/`max` (floats compared as float32); a choice index below `len(items)`. Written as `key = <int>` or `key = <float with %.9g>`, or `key = default` for a reset. An existing line for the key is replaced in place and new keys are appended (`update_shader_parameters`, `profile_storage.py:731-749`; accepted value regex `-?[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?` or the literal `default`).

## 8. Flatpak game support

Sources: `MAKO/plugin/py_modules/mako_plugin/flatpak_service.py`, `MAKO/engine/docs/FLATPAK-GUIDE.md`, `MAKO/engine/scripts/mako-install-flatpaks`.

### 8.1 Runtime extension

Extension id `org.freedesktop.Platform.VulkanLayer.makorender`, ref `…/x86_64/<branch>` with branch ∈ {23.08, 24.08, 25.08, 26.08}; mount `/usr/lib/extensions/vulkan/makorender`; layer manifests at `/usr/lib/extensions/vulkan/makorender/share/vulkan/implicit_layer.d` (`constants.py:259-280`). Bundle file `org.freedesktop.Platform.VulkanLayer.makorender-<branch>.flatpak` (inside the `…-flatpaks.tar.xz`). The manifests inside use absolute library paths `/usr/lib/extensions/vulkan/makorender/lib64/libmako-render.so` and `…/lib/i386-linux-gnu/…` (`package-flatpaks.sh:238-241` and the verification block after it).

Branch for an app: `flatpak info --show-runtime <app>`; if it is `org.freedesktop.Platform/<arch>/<branch>` with a supported branch, use it. Otherwise read `flatpak info --show-metadata <runtime>` and take `version=`/`versions=` (`;`-separated) of the section `[Extension org.freedesktop.Platform.VulkanLayer]` that is supported; else stop (`flatpak_service.py:269-340`; guide lines 28-37).

Install, refresh, remove (always `--user`; the child env has `LD_LIBRARY_PATH` deleted and `/usr/bin:/usr/local/bin:/bin` prepended to `PATH`, `:244-261`):

- check installed: `flatpak info --user <ext-id>` (`:342-351`);
- install: `flatpak install --user --noninteractive [--reinstall] <bundle path>` (`--reinstall` when already installed) (`:473-481`); then record `{commit (flatpak info --user --show-commit), bundle_sha256}` in `~/.local/share/mako-render/flatpak-runtimes.json` (`:612-643`);
- stale check: `flatpak list --user --runtime --columns=application,branch,active`, compare the commit prefix and bundle hash with the record (`:645-677`);
- uninstall: `flatpak uninstall --user --noninteractive <ext-id>` (`:688-704`).
- Renderer updates do **not** update extensions automatically (the extension id is stable); refresh every installed branch whenever the native Renderer is installed or updated (`:504-563`).

### 8.2 Per-app overrides

`set_app_override(app_id)` requires: supported host, flatpak present, a resolvable runtime branch, the matching extension installed, and `~/.local/bin/mako-run` to exist (Decky-specific; FG-Scaler, which uses `mako-launch`, must not copy that last check). Then, as `flatpak override --user <arg> <app_id>`:

Filesystem (`:1064-1070`): `--filesystem=<~/.config/mako-render>:rw`; `--filesystem=<dll dir>:ro` (default `~/.local/share/Steam/steamapps/common`, or the parent directory of `[global] dll`); `--filesystem=<~/.local/bin/mako-run>:ro`; `--filesystem=<~/.local/share/mako-render/vulkan/gamescope_wsi_compatibility.d>:ro`; `--filesystem=<~/.config/vkBasalt>:rw`.

Environment for **direct** Flatpak apps (all except Heroic `com.heroicgameslauncher.hgl` and Lutris `net.lutris.Lutris`, `shared_config.py:35-38`) (`:1100-1119`):

```
--env=MAKO_CONFIG=<~/.config/mako-render>/conf.toml   --env=ENABLE_MAKO=1
--env=DISABLE_LSFG=1   --env=DISABLE_LSFGVK=1
--env=DISABLE_GAMESCOPE_WSI=1   --unset-env=ENABLE_GAMESCOPE_WSI
--env=MAKO_DISABLE_HDR_EXPOSURE=1   --unset-env=DXVK_HDR
--unset-env=VKBASALT_CONFIG_FILE   --unset-env=ENABLE_VKBASALT   --env=DISABLE_VKBASALT=1
--env=VK_IMPLICIT_LAYER_PATH=/usr/lib/extensions/vulkan/makorender/share/vulkan/implicit_layer.d
--unset-env=VK_ADD_IMPLICIT_LAYER_PATH
```

For Heroic and Lutris (activation lives in the per-game wrapper) only `--unset-env=<var>` is applied for the 13-variable set `_LAYER_ENVIRONMENT_VARIABLES` = `MAKO_CONFIG ENABLE_MAKO DISABLE_LSFG DISABLE_LSFGVK DISABLE_GAMESCOPE_WSI ENABLE_GAMESCOPE_WSI MAKO_DISABLE_HDR_EXPOSURE DXVK_HDR VK_IMPLICIT_LAYER_PATH VK_ADD_IMPLICIT_LAYER_PATH VKBASALT_CONFIG_FILE ENABLE_VKBASALT DISABLE_VKBASALT` (`flatpak_service.py:64-77,1082-1088`). The standalone guide's manual equivalent (no wrapper file) additionally sets `WINE_DISABLE_VK_CHILD_WINDOW_RENDERING_HACK=1` (`FLATPAK-GUIDE.md:52-87`).

Status detection reads `flatpak override --user --show <app>`, treats `~/…` and absolute spellings of a path as equal, and treats an entry beginning with `!` as denied (`:760-902,984-1016`).

### 8.3 Undo

`remove_app_override` (`:1142-1200`): `--nofilesystem=<path>` for the five paths above, then `--unset-env=<var>` for each of the 13 variables. This leaves persisted *unset* entries rather than a full reset; upstream explicitly warns **against** `flatpak override --reset` because it also removes unrelated overrides (`FLATPAK-GUIDE.md:188`). On an unsupported (aarch64) host Decky removes MAKO-owned overrides it finds (`disable_incompatible_host_overrides`, `:904-982`). Disable for one launch: `flatpak run --env=DISABLE_MAKO=1 <app>`; persistently: `flatpak override --user --env=DISABLE_MAKO=1 <app>`, undone by `--unset-env=DISABLE_MAKO` (`FLATPAK-GUIDE.md:166-188`). Gamescope VRR for Flatpak: host helper `~/.local/bin/mako-vrr-lease --watch-flatpak` (`FLATPAK-GUIDE.md:190-198`).

## 9. Remote Play, frame recording, diagnostics

### 9.1 Native Steam Remote Play override

Source references in this section are to MAKO tag `render-v5.5.0` (Renderer 5.5.0; upstream PR #124, the fix for issue #123), `MAKO/engine/scripts/mako_remote_play/remote_play_core.py` unless another file is named. 5.5.0 changed the CLI; the 5.0.0 behaviour is kept for the Renderers that still ship the 5.0.0 core (see "What FG-Scaler does" below).

Requirements: native x86_64 Steam (not Flatpak Steam), system `python3` ≥ 3.11 (checked by running `/usr/bin/python3 -I -c "import fcntl, hashlib, tomllib; assert hasattr(hashlib,'file_digest')"`; for the Steam Runtime entry point the same command runs through the host loader, see below), Renderer installed (`MAKO/plugin/docs/REMOTE-PLAY.md:3`; `:419-429`). Recommended integration: call the shipped CLI `~/.local/bin/mako-remote-play {status|install|remove|refresh|restore-before-uninstall} [--launcher PATH] [--config PATH]`. It prints one JSON object on stdout (`success, error, message, installed, managed, available, running, pids, profile_name, frame_generation_active, conflict, steam_updated`, plus `configuration_path`; `steam_updated` is new in 5.5.0) and exits 0 iff `success` (`MAKO/engine/scripts/mako-remote-play:18-44`; `remote_play_core.py:22-35`). The default launcher is `<script dir>/mako-launch`. The Qt app runs `refresh` when it starts and from its Refresh button (`MAKO/engine/mako-ui/rsc/UI.qml:32,1679-1682`); Decky does the same check when the plugin loads (`REMOTE-PLAY.md:26`).

Mechanism (`remote_play_core.py`): replaces Steam's `streaming_client` with a generated wrapper (marker `# MAKO_NATIVE_REMOTE_PLAY_OVERRIDE_V3` within the first 256 bytes) and keeps the original as `streaming_client.mako-original` beside it (original mode, owner = user) with its SHA-256 in `streaming_client.mako-original.sha256`. State file `~/.config/mako-render/native-remote-play.json` = `{"version":3,"enabled":true,"wrapper_sha256":"<64hex>","launcher_path":"<abs>/mako-launch|mako-run","configuration_path":"<abs>/conf.toml"}` (at most 4 KiB, mode 0600; unchanged in 5.5.0, still version 3); lock `~/.config/mako-render/native-remote-play.lock`; it also writes `~/.config/mako-render/vkbasalt/current-profile.conf`. `install` fails if backup/checksum/state files already exist, if the experimental manifest `~/.local/share/vulkan/implicit_layer.d/VkLayer_MAKO_native_remote_play.json` exists, if any stream is running, or if the client is not an x86_64 ELF (`install_locked` `:431-483`, `_check_client_installable` `:208-218`). `remove` restores the backup over the wrapper only when the wrapper's hash still equals the recorded one; if Steam already replaced the client it deletes the stale backup instead (`_remove_locked` `:547-579`). A leftover backup with a client that is not a verified Steam update ⇒ status `conflict:true`, message "Steam client changed or an earlier override backup exists…" (`:288-290`). Streams run with `MAKO_FOLLOW_CURRENT_PROFILE=1` and SDR output through `share/mako-render/mako_remote_play/libmako-remote-play-sdr.so` (`remote_play_launch.py:38,247`, unchanged). Uninstalling the Renderer must restore first (3.1 step 4).

**What 5.5.0 changed** (`git diff render-v5.0.0 render-v5.5.0`; only `remote_play_core.py` of the Python module, `remote_play_launch.py` and `managed_files.py` are byte-identical):

1. *Two client directories* (`:47-48,122-143`). `CLIENT_DIRECTORIES = ("steamrt64", "ubuntu12_64")`. Current Steam starts Remote Play from `~/.local/share/Steam/steamrt64/streaming_client` inside the Steam Runtime container, which has no Python; older Steam uses `~/.local/share/Steam/ubuntu12_64/streaming_client`. The managed client is chosen by `_select_client`: the first directory that has a `.mako-original` or `.mako-original.sha256` file (an existing override keeps being managed where it is); otherwise `_preferred_client`: the first directory whose client is a native x86-64 executable or already carries the marker, falling back to `ubuntu12_64`. A long-lived service chooses again before a fresh install (`:441-445`).
2. *Container entry point* (`:64-94,389-398`). A client in `steamrt64` (`containerized`, `:145`) gets `CONTAINER_LAUNCH_PROLOGUE` (a POSIX `sh` script, first line `#!/bin/sh`, marker on line 2, then a Python string literal `''':'` that hides it) in front of the unchanged template; `wrapper_sha256` is the hash of that whole text. The shell starts the host Python through the host x86-64 loader, `/run/host/lib64/ld-linux-x86-64.so.2 --library-path /run/host/usr/lib/x86_64-linux-gnu:/run/host/usr/lib64:/run/host/usr/lib /run/host/usr/bin/python3 -I "$0" "$@"`, only after `-I -c <import check>` succeeded there; else it tries `/usr/bin/python3 -I`; else, if `streaming_client.mako-original` hashes to the value in `streaming_client.mako-original.sha256`, it prints `MAKO Renderer: Remote Play passthrough: host Python unavailable` to stderr and `exec`s the original without MAKO ("a verified original client can stream without MAKO if the runtime can't start system Python"); a checksum mismatch exits 126 with `... original validation failed: checksum mismatch`. The activation check mirrors this: for a containerized client `_check_interpreter` runs `[HOST_LOADER, "--library-path", ":".join(HOST_LIBRARIES), "/usr/bin/python3", "-I", "-c", check]` (`:419-429`, constants `:52-62`).
3. *Running-stream detection* (`:231-253`). Besides `python*` executables it also looks at `ld-linux*` ones (cmdline `LOADER --library-path DIRS PYTHON -I SCRIPT ...`: the first three words are dropped) and ignores a leading `-I` before the script word, so a stream started through the container entry point blocks mutations.
4. *Steam replaced the client* (`:186-206,283-290`, new status field `steam_updated`). `conflict && _steam_updated()`: the wrapper is gone, the client and the saved original are native x86-64 executables owned by the user and neither setuid nor setgid, the state file is valid, and SHA-256(original) equals the recorded checksum and differs from SHA-256(client). A copy of the saved original (a manual restore) does not qualify. The message then reads "Steam updated its streaming client. Close any streams, then refresh Remote Play to reapply the override." Hashes of the two large files are cached per file identity (device, inode, size, mtime, ctime) so status polls only `stat` them (`:157-170`).
5. *Reapply and move* (`install_locked` `:431-483`, `refresh_installed_payload` `:581-608`, `_reapply_locked` `:610-641`, `_remove_locked` `:547-579`). `refresh` on an installed wrapper whose client is no longer the preferred one moves the override to the preferred client; `refresh` without a wrapper reapplies after a Steam update (only for `_steam_updated()`, under the lock, rechecked there because Decky and Qt can both refresh); `install` after a Steam update reapplies too. `_reapply_locked(target)` first runs every check that can refuse, before the current entry point changes: the saved original verifies and the state is valid (the old launcher and configuration paths are kept), an installed wrapper still hashes to the recorded value, the target has no `.mako-original` files unless it is the same directory, the target client passes `_check_client_installable`, no stream runs, the launcher and SDR helper pass `_check_launcher`, the interpreter passes `_check_interpreter` for the target. Then it removes the old override (original put back over the wrapper, or the stale backup of a replaced client deleted; checksum and state removed) and installs at the target with the saved paths. If that second step fails, upstream reports "Remote Play override was removed but could not be reapplied in <dir>: <error>" and does not roll back. `restore_before_uninstall` and `remove` work in whichever directory the override is in.

**What FG-Scaler does** (`crates/fgsa-mako/src/remote_play.rs`, `crates/fgsa-service/src/mako_extra.rs`): items 1 to 5 apply only when the installed Renderer ships the 5.5.0 core (`share/mako-render/mako_remote_play/remote_play_core.py` mentions `CONTAINER_CLIENT_DIRECTORY`); that is how it knows the CLI beside our files understands `steamrt64`. For an older Renderer the legacy client is used and a replaced wrapper stays a conflict to remove by hand, as before. Where upstream is unconditional (an existing override is always managed where it is; running-stream detection) FG-Scaler follows upstream for every Renderer. Differences in how reapply is done: the new wrapper, backup, checksum, profile cache and state are written first and the old wrapper is retired afterwards (so a stream never finds the override missing), and a failing step rolls everything back instead of leaving the override removed; the profile cache and state keep the ownership recorded by `enable`, so `disable` still restores exactly what existed before the first `enable`. FG-Scaler reapplies on request (`remote_play.reapply`, or enabling again after a Steam update), not on its own at start-up.

### 9.2 Frame recording toggle

Opt-in per launch by environment: `MAKO_RECORD_FRAMES=1` (burst) or `=ring` (rolling), plus optional `MAKO_RECORD_FRAMES_DELAY` (default 5 s), `_SECONDS` (burst default 3, max 10; ring default 10, max 60), `_RING_GB` (default one quarter of RAM, at least 4), `_MAX_GB` (40), `_KEEP_GB` (100) (`MAKO/engine/docs/MAKO-FG.md:44-57`). Armed games write `~/.local/share/mako-render/captures/armed.<pid>` (key=value lines `process`, `mode`, `seconds`, `delay`; refreshed every 2 s; live if mtime ≤ 5 s; stale after 60 s). A request is the atomic creation of `captures/request` (content `requested=<unix time>`); results appear in `captures/<DATE-TIME-PROCESS>/recording.json` and `captures/last-status` (`MAKO/plugin/py_modules/mako_plugin/frame_recording.py:23-98`). The in-game trigger is L3+R3, which Decky polls via evdev (`EVIOCGKEY`, buttons `0x13D`/`0x13E`) only while an armed game runs (`:101-193`). FG-Scaler without Decky can (a) add or remove `MAKO_RECORD_FRAMES=…` before `mako-launch` in the launch options (that presence is the toggle) and (b) write `captures/request` itself.

### 9.3 `mako-diagnostics`

`~/.local/bin/mako-diagnostics` is a bash script, byte-identical in the tarball (`MAKO/scripts/mako-diagnostics`) and in DMFG (`DMFG/bin/mako-diagnostics`; compared with `diff` on 2026-11-27). Invocation: `mako-diagnostics [--log PATH] [--session latest|previous|oldest|previous-two|all] [--lines N] [--list] [PRESET…]`; presets `hdr config scaling adaptive recovery performance lifecycle startup layers errors all` (default `all`); `--lines` default 800 (positive integer); exit 2 on option errors, exit 1 when no log is found (`MAKO/scripts/mako-diagnostics:16-130,189-197`).

It does **not** collect hardware information; it filters existing logs. Source log: the Renderer's present-diagnostics log `~/.config/mako-render/present-diagnostics.log` (rotated to `.1` … `.9`, ten sessions) if it exists, else the newer of `~/.steam/steam/logs/console-linux.txt` and `~/.var/app/com.valvesoftware.Steam/.steam/steam/logs/console-linux.txt` (`:5-14`). Selection is regex-based: `MAKO Renderer:`/`mako:` prefixed lines, Vulkan-loader layer lines, Wayland protocol errors, `MAKO Decky: Gamescope WSI skipped`, and so on, plus up to 96 earlier identity/state context records (`:214-260`). To enable logging for a run, set `MAKO_PRESENT_DIAGNOSTICS=1` (optionally `MAKO_PRESENT_DIAGNOSTICS_THRESHOLD_MS=25`, `MAKO_PRESENT_DIAGNOSTICS_LOG=<path>`) before `mako-launch` in the launch options (`MAKO/engine/docs/COLLECT_DIAGNOSTICS.md:9-30`). Typical use: `mako-diagnostics --lines 5000 all > report.txt 2>&1`; the report names its source in a `MAKO Renderer diagnostics source:` line. The user should review it for personal data before upload (`COLLECT_DIAGNOSTICS.md:73`).

## 10. Launch-option wrapper rules

1. **Standard form.** `~/.local/bin/mako-launch %command%`. This exact spelling is what MAKO UI and the installer README use (`MAKO/engine/README.md:62-69`; `package-local.sh:422`). Use the absolute path for the system package (`/usr/bin/mako-launch`) so a user-local copy cannot shadow it (`MAKO/engine/dist/arch/mako-renderer-bin.install:99-119`); a custom prefix uses `<prefix>/bin/mako-launch`.
2. **Position.** The wrapper must sit **immediately before `%command%`**, with environment assignments in front of it so they are exported to the game through `mako-launch`: `FOO=1 BAR=2 ~/.local/bin/mako-launch %command% -gameargs`. Arguments after `%command%` are the game's (`MA/mako_assistant/launch_options.py:1-6`; `mako-launch:14-15`). DMFG puts `WINEDLLOVERRIDES=…` assignments first, then `'<runner>' %command%` (`DMFG/main.py:150-185`).
3. **Without `%command%`** (bare arguments such as `-dx11`): write `mako-launch %command% -dx11`, because Steam would otherwise append the bare arguments to the wrapper (`MA/mako_assistant/launch_options.py:28-39`).
4. **Recognition regex (ours).** Any spelling: `(?:(?<=\s)|^)(?:\S*/)?mako-launch(?:\s+--)?\s+(?=%command%)`, with the looser `…mako-launch(?=\s|$)` for hand-edited forms (`MA/mako_assistant/launch_options.py:20-21`). DMFG recognises both `mako-run` and `mako-launch`, quoted or not (`DMFG/main.py:153`). Removal deletes the wrapper token; if the remainder is exactly `%command%` the option becomes empty (`launch_options.py:42-48`; `DMFG/main.py:155-165`).
5. **Direct command and non-Steam.** `mako-launch "/path/to/program" args` (no `%command%`). Heroic: set the game's Wrapper to the absolute path with empty Arguments (do not type `%command%`). Lutris: per-game Command prefix (not global, not Pre-launch script). EmuDeck and manual Flatpak shortcuts follow `MAKO/plugin/docs/LAUNCHERS.md` (which uses `mako-run`) plus the Flatpak preparation in section 8 (`MAKO/engine/README.md:76-84`; `LAUNCHERS.md:13-78`).
6. **Selecting a profile.** `MAKO_PROFILE="<name>" mako-launch %command%` is a hard override; `MAKO_CONFIG=<path>` selects another file; `DISABLE_MAKO=1` bypasses MAKO (`CONFIGURATION-REFERENCE.md:124-130`). Without any of them the profile must match through `active_in`.
7. **Do not combine** `mako-launch` and `mako-run` in one command line (two independent layer-path managers). If a game already has `mako-run`, treat it as MAKO Decky-managed (interop.md).
8. **With other add-ons** (see interop.md and scaler-variants.md): OptiScaler's `WINEDLLOVERRIDES=dxgi=n,b SteamDeck=0` fragment goes *before* the wrapper, e.g. `WINEDLLOVERRIDES=dxgi=n,b SteamDeck=0 ~/.local/bin/mako-launch %command%`. MAKO FG and OptiScaler/HelixSR frame generation must not run together; DMFG turns OptiScaler's FG off (`FrameGen.Enabled=false`, `FGInput=nofg`, `FGOutput=nofg`) when MAKO is selected (`DMFG/py_modules/multifg/helix_opti.py:164-180`).

## 11. Lossless Scaling dependency

Needed **only** for (a) the optional LSFG frame-generation models (`frame_generation_model = "lossless-scaling"`, shown as "LSFG Quality/Performance") and (b) LS1 scaling (`scaling_method` ∈ `ls1`, `ls1-performance`). **MAKO FG, MAKO Scaler, native scaling and shaders do not need it** (`CONFIGURATION-REFERENCE.md:61`; `MAKO/engine/dist/MAKO-Renderer-README.txt`). The archive never contains `Lossless.dll`; MAKO neither downloads nor alters it. A failed LSFG start falls back to MAKO FG (`CONFIGURATION-REFERENCE.md:158`). LS1 and DirectX LSFG models additionally need `libvkd3d-shader.so.1` (optional dependencies `vkd3d`/`lib32-vkd3d` in the Arch package, `PKGBUILD:55-62`).

Locating the DLL (`MAKO/plugin/py_modules/mako_plugin/dll_detection.py:135-196`; constants `constants.py:292-296`): the file is `Lossless Scaling/Lossless.dll` under a `steamapps/common` directory. Order:

1. **A saved path wins.** A non-empty `[global] dll` is authoritative: if the file exists it is detected (source `configuration`), otherwise "not found"; no fallback to other copies.
2. `$MAKO_DLL_PATH` if it names a file.
3. `$XDG_DATA_HOME/Steam/steamapps/common/Lossless Scaling/Lossless.dll`.
4. `~/.local/share/Steam/steamapps/common/Lossless Scaling/Lossless.dll`.
5. Every Steam library: the candidate roots (`$XDG_DATA_HOME/Steam`, `~/.local/share/Steam`, `~/.steam/root`, `~/.steam/steam`, `~/.var/app/com.valvesoftware.Steam/.local/share/Steam`) that exist, plus every `"path"` entry of each root's `steamapps/libraryfolders.vdf` (regex `"path"\s*"([^"]+)"`, `\\` → `/`, must exist and contain `steamapps`), each checked as `<library>/steamapps/common/Lossless Scaling/Lossless.dll` (`:281-354`).

The Steam app id of Lossless Scaling is `993090` (`DMFG/py_modules/multifg/steam_library.py:11`). Compatibility is checked with `mako-cli inspect-dll` (section 5). The default public Steam branch is recommended; betas are not validated (`MAKO-Renderer-README.txt`). Flatpak apps need the DLL's directory shared read-only (section 8.2).

## 12. Open questions / unverified

1. **Tarball inventory not listed.** The archive was not downloaded, so section 2.1 is reconstructed from build scripts and fixed path lists. Confirm member names (especially icons and `share/doc/**`) once in CI with `tar -tJf` against `MAKO-Renderer-install-manifest.txt`.
2. **`bin/mako-shader-tool` in 5.0.0** depends on whether the pinned vkBasalt release asset carries it (`OPTIONAL_SOURCE_PATHS`, `manage-vkbasalt-release.py:35`). Not checked against the asset.
3. **Both user-local installers at once.** Standalone puts libraries in `~/.local/lib`, Decky in `~/.local/share/mako-render/lib`, yet both write the same public and private manifests (last writer wins). How the Vulkan loader behaves when the other tree's `mako-launch` runs while the public manifest points elsewhere was inferred from the scripts, not tested.
4. **`deband` shader.** The alias `makoDeband` exists but `Deband.fx` is in neither `VKBASALT_SHADER_ASSET_FILENAMES` nor the alias-to-file map; it is probably vkBasalt's built-in `deband` effect. Unverified.
5. **Defaults and ranges diverge** between engine and Decky (section 6.3). FG-Scaler must choose explicitly: write only values the engine accepts, and decide whether new profiles mimic MAKO UI (engine defaults) or Decky (`target_fps` 90, `adaptive_auto_base_fps_cap` true). `MA/` already accepts 10-1000 for `target_fps` and caps, matching the engine.
6. `payload_sha256hash` is absent from the 5.0.0 pin. To detect a rebuilt payload of the same version, hash the archive's manifest ourselves and store it in our own state.
7. **Remote Play** on Flatpak Steam or aarch64 is unsupported upstream; not investigated further.
8. The DMFG `package.json` says `1.9.6` while the project README and PLAN say `1.2.0`; the vendored MAKO backend is from tag `plugin-v5.0.0` according to `DMFG/CREDITS.md`. This does not affect the document.
