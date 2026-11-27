# ANR FG (Apex Neural Rendering) — upstream specification (T18)

Audience: engineers implementing the experimental ANR FG backend in `fgsa-scaler` (plan: "ANR FG 是閉源 beta：只用它自己的安裝程式；介面清楚標示為實驗性、未經測試").
Read from source on 2026-11-27/28. The package itself was **not** downloaded, so everything about the inside of the zip and the behaviour of Apex's own `install.sh`/`uninstall.sh` is second-hand (from the public README and from DMFG's code and test fixtures) and marked as such.

## 0. Sources and conventions

| Prefix | Source | Notes |
| --- | --- | --- |
| `ANR/` | https://github.com/apex-compute/ANR @ `57a139a1` (2026-11-15) | Public repo: README, `record/` (nr-record, a sibling tool). **Source of ANR FG itself is not published** ("Source code: coming soon", `ANR/README.md:15`). |
| `DMFG/` | MWGIH/DeckyMultiFrameGen @ `5bfa28f4` | The only tool that automates ANR FG: `py_modules/multifg/anrfg.py`, `main.py`, tests `tests/test_anrfg.py`. |
| Release URLs | https://github.com/apex-compute/ANR/releases | Metadata from `gh api repos/apex-compute/ANR/releases/…`. |

Status words: **verified** = read in upstream public text or API; **second-hand** = inferred from DMFG code/fixtures; **unverified** = nothing read.

## 1. Release assets and checksums

Tags are `FG-V.B<N>` (beta number). Latest at the time of reading: **`FG-V.B20`**, published 2026-11-19T12:40:35Z, not a pre-release (previous: `FG-V.B19`, `FG-V.B18`, … `FG-V.B11`). The "version" string used by tools is the tag without the `FG-` prefix (`V.B20`) (`DMFG/py_modules/multifg/anrfg.py:24-25,62-65`).

Asset URL pattern: `https://github.com/apex-compute/ANR/releases/download/FG-V.B<N>/<asset>`.

| Asset (V.B20) | Size (bytes) | SHA-256 | Purpose |
| --- | --- | --- | --- |
| `anr-fg-V.B20-full.zip` | 11 729 994 | `999e8b08ac177749880d75018bbe02f6d184730bbd3bb13b68633860bf491598` | "for games without OptiScaler": ANR FG **plus Apex's own OptiScaler build**. **This is the package DMFG uses.** |
| `anr-fg-V.B20-addon.zip` | 4 130 422 | `750885d982b0e58e815004da698999f3b85f20c84a28c33cc15ae54e555f70ae` | "for games that already use OptiScaler" (not used by any tool we read; contents unverified) |
| `anr-fg-V.B20-full-optiscaler-source.zip` | 132 984 683 | `53f27524e9027a36232264bfb1f60ced2257d61e4f969a6fa6b04991bafbf1a1` | OptiScaler's source (GPL-3.0), published with each release |
| `nr-record-1.2-windows.zip` / `nr-record-1.2-linux.tar.gz` | 8 169 253 / 9 042 493 | `fc562c45e4c03eb2641060f4e04a0791b8e4b7942f1bbb01d13e75346f9c8c1b` / `4388dc8ab63c635416bcc7619df48a41b3d675ced869a176b82e39a929d22a2c` | the recorder/compare tool (separate product; section 8) |
| `nr-record-1.2-SHA256SUMS.txt`, `SHA256SUMS.txt` | 185 / 283 | n/a | checksum lists |

`SHA256SUMS.txt` of the release lists exactly the three `anr-fg-V.B20-*.zip` files with the hashes above (fetched from https://github.com/apex-compute/ANR/releases/download/FG-V.B20/SHA256SUMS.txt; identical to the API `digest` values). Test kits (`anr-fg-V.B19-kit-*`) are published only on some releases and are not needed.

Verification rule used by DMFG: take `assets[].digest` (`sha256:<hex>`) from the API if present and compare after download; if the API listing cannot be read, fall back to the URL `…/FG-<version>/anr-fg-<version>-full.zip` with **no** checksum (`anrfg.py:58-77,136-137`). FG-Scaler should require a checksum: take it from `SHA256SUMS.txt` or the API digest and store it in `manifest.json`.

Beta releases appear every 1-3 days, so the manifest should track the version the compat data was last checked against and treat unknown newer versions as "untested".

## 2. Package contents (second-hand)

DMFG unpacks the zip into `<runtime>/anrfg/package/` and requires these files (`anrfg.py:52-54,141-143`):

| Path in the package | Role |
| --- | --- |
| `install.sh` | Linux/Proton installer, run as `sh install.sh "<folder of the game's .exe>"` (README step 2, `ANR/README.md:23-26`). |
| `uninstall.sh` | Matching remover, `sh uninstall.sh "<same folder>"` (`README.md:29`). |
| `game/dxgi.dll` | Apex's OptiScaler build, shipped already named as the default proxy DLL. |
| `nr_fg_package.json` | Package record. DMFG reads `version` and `built_at`; its test fixture is `{"product": "ANR FG Beta", "version": "V.B14", "kind": "full"}` (`anrfg.py:42-50,81-84`; `DMFG/tests/test_anrfg.py:46`). |
| `game/OptiScaler.ini` | Apex's OptiScaler configuration (fixture: `[FrameGen]` / `FGInput=nvngxfg`). |
| `game/OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini` | ANR FG's own settings template (section 5). |
| `install.cmd`, `uninstall.cmd` | Windows equivalents (README); not used on Linux. |

The zip may have a single top-level folder; DMFG's extractor drops it, refuses paths outside the target and keeps exec bits (`DMFG/py_modules/multifg/helixsr.py:643-665`, called from `anrfg.py:140`). Do the same.

The ANR FG DLL itself is the "dlssg" provider that OptiScaler loads from `OptiScaler/custom/Apex Neural Rendering FG/dlssg/nvngx_dlssg.dll` (README text: `forward = ..\..\Apex Neural Rendering FG\dlssg\nvngx_dlssg.dll`, `ANR/README.md:62`; DMFG ignores that path when scanning a game for its own DLSS-FG DLL, `DMFG/py_modules/multifg/game_files.py:62-63`).

## 3. Installing into a game

### 3.1 Preconditions

- The game must offer **DLSS frame generation** (DirectX 12): ANR FG replaces it. DMFG treats a game as eligible when its folder tree (depth ≤ 8, ignoring `*.b`, `*.original.dll`, and OptiScaler's own `OptiScaler/custom/**` provider folder) contains `nvngx_dlssg.dll` or `sl.dlss_g.dll` (`game_files.py:14-66,33-38`; "DLSS frame generation" label at `:23-24`). In the game, the user must switch frame generation on (the NVIDIA option where several are offered) (`ANR/README.md:26-27`).
- Close the game; the target is the folder with the game's main `.exe` (DMFG reuses its OptiScaler target guesser, `DMFG/main.py:450-458`).
- Other add-ons that occupy the same slot must be removed first: ANR FG brings its own OptiScaler as a proxy DLL (`dxgi.dll`, or `winmm.dll` in Vulkan games), "in the same slot as OptiScaler and HelixSR Scaler" (`DMFG/main.py:204-211`). DMFG's `_clear_game` uninstalls ANR before switching to another choice, and installing ANR clears OptiScaler/HelixSR/FSR4-injector installs first (`main.py:198-246`). See interop.md for the markers of those tools.

### 3.2 Invocation of the package's own installer

DMFG (`anrfg.py:179-195`):

1. Check `ready()` (section 2 files present) and that the target is a directory.
2. Run `sh <package>/install.sh <target>` with: environment copy where `LD_LIBRARY_PATH` is replaced by `LD_LIBRARY_PATH_ORIG` or emptied (`_env`, `:256-259`), `stdin=/dev/null`, captured stdout+stderr, **timeout 180 s**, under a global lock.
3. Success = exit code 0. The message shown is the last non-empty output line.
4. After success read the record `OptiScaler/nr_fg_install.json` in the target to learn the proxy name, and build the launch option (section 4).

An update is "run `install.sh` again with the new package": the installer keeps the game's existing `nr_fg.ini` (comment on `_anr_refresh_games`, `DMFG/main.py:479-488`; fixture `INSTALL` uses `[ -e "$cfg" ] || cp …`, `tests/test_anrfg.py:17-22`).

### 3.3 What the installer changes (second-hand; exact behaviour unverified)

Per DMFG's README and docstrings: "its own install.sh and uninstall.sh put it into a game's .exe folder and take it out (they back up and restore the proxy DLL and OptiScaler.ini there)" (`anrfg.py:5-7`; `DMFG/README.md:77-78`). The test fixture (a stand-in for the real scripts, written to describe the same effects) does the following (`tests/test_anrfg.py:12-34`):

| Effect | Path in the game's `.exe` folder |
| --- | --- |
| directory created | `OptiScaler/custom/Apex Neural Rendering FG/dlssg/` |
| record written once | `OptiScaler/nr_fg_install.json` = `{"originals": {}, "proxy": "dxgi.dll"}` |
| ANR settings (kept if present) | `OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini` |
| OptiScaler proxy | `dxgi.dll` (or the name in `proxy`), copied from `game/dxgi.dll` |
| OptiScaler config | `OptiScaler.ini`, copied from `game/OptiScaler.ini` |

`originals` is a map the real installer fills with the backups it made (name and location of those backups are **unverified**; by analogy nr-record's own installer keeps the original ini under `OptiScaler/nr_record_backup/OptiScaler.ini` and never overwrites it on a second install, `ANR/record/capture/install.sh:18-20`, but ANR FG's real script may differ). The uninstall fixture deletes the proxy, `OptiScaler.ini` and the whole `OptiScaler/` directory and refuses when `OptiScaler/nr_fg_install.json` is absent ("no install of ours") (`tests/test_anrfg.py:23-30`); the real uninstaller restores the backed-up proxy DLL and `OptiScaler.ini`.

**Implementation rule:** never emulate the installer; always call the package's `install.sh`/`uninstall.sh`, and treat `OptiScaler/nr_fg_install.json` as the ownership record. Before calling, snapshot the target folder's file list (names, sizes) so a failed or surprising install can be reported; after calling, re-read the record.

## 4. Required launch options

The installer prints the line to use. Upstream text: `WINEDLLOVERRIDES="dxgi=n,b" %command%`, or `winmm=n,b` in Vulkan games (`ANR/README.md:25-26`; same wording in the release notes of `FG-V.B20`). DMFG derives it from the record instead of parsing output: `WINEDLLOVERRIDES="<proxy stem>=n,b"` where `proxy` defaults to `dxgi.dll` (`anrfg.py:168-177`), and prepends it to the existing launch options keeping everything else (`_with_overrides`: remove any `WINEDLLOVERRIDES=…` assignment, put `WINEDLLOVERRIDES="…" ` first and make sure `%command%` follows) (`DMFG/main.py:171-178`). The assignment must be quoted exactly as `WINEDLLOVERRIDES="dxgi=n,b"`. Removal strips the whole `WINEDLLOVERRIDES=…` assignment (`_without_overrides`, `DMFG/main.py:166-168`), which assumes ANR FG was the only user of that variable. FG-Scaler should instead remove only the `<stem>=n,b` entry it added and keep the user's other overrides (our own `SA/scaler_assistant/launch_options.py` already implements that, with an add/remove record).

Do **not** set `SteamDeck=0` (that belongs to Decky Framegen). ANR FG and MAKO can coexist only in the sense that MAKO is a Vulkan layer after the game; ANR FG itself must be the only frame generator inside the game (DMFG's backend table forbids combining ANR FG with OptiScaler or HelixSR and does not offer ANR+MAKO, `DMFG/py_modules/multifg/backends.py:28-29`).

## 5. Model-size setting

| Item | Value | Source |
| --- | --- | --- |
| File | `<game .exe folder>/OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg.ini` | `DMFG anrfg.py:28` |
| Format | flat `key = value` lines, **no sections**, `;` comment lines | `anrfg.py:227-236` and fixture `"; ANR FG\nbuild = user\npath = auto\nmodel_size = large\nmax_generated = 5\n"` (`tests/test_anrfg.py:41`) |
| Key | `model_size` | `anrfg.py:209,215` |
| Allowed values | `auto`, `large`, `small` | `MODEL_SIZES`, `anrfg.py:29` |
| Default in the fixture | `large` (real default unverified) | fixture |
| Other keys seen (fixture; meaning unverified) | `build = user`, `path = auto`, `max_generated = 5` | fixture |

Read: first line matching `\s*model_size\s*=\s*(\S*)` (`anrfg.py:227-236`). Write (`_set_ini_value`, `:239-253`): replace the first line matching `\s*model_size\s*=` with `model_size = <value>`, else append `model_size = <value>`; rewrite the file joined with `\n` plus a trailing newline; refuse values outside the allowed set; refuse when the file is missing (game not installed). The game reads it at its next start (docstring of `anr_model_size`, `DMFG/main.py:1118-1120`). FG-Scaler should preserve other lines, comments and line endings rather than rewriting the file from a split-lines list.

## 6. Detecting that ANR FG is installed in a game

| Check | Meaning | Source |
| --- | --- | --- |
| `<exe folder>/OptiScaler/nr_fg_install.json` exists | installed by ANR FG's installer; the only check DMFG uses | `anrfg.py:164-166` |
| `proxy` field of that JSON | the proxy DLL name (`dxgi.dll` default) and therefore the `WINEDLLOVERRIDES` stem | `anrfg.py:168-173` |
| `<exe folder>/OptiScaler/custom/Apex Neural Rendering FG/dlssg/nr_fg-*.log` | logs; the newest by mtime is what to attach to bug reports | `anrfg.py:217-224`; `ANR/README.md:43-44` |
| `OptiScaler/nr_fg_install.json` is a *different* tool's | nr-record uses `OptiScaler/custom/nr-record/` and `OptiScaler/nr_record_backup/`, not this record | `ANR/record/capture/install.sh:17-19` |

DMFG additionally remembers the folder per game in its own settings (`games[appid].anr_dir`) and only trusts it if the record file still exists (`DMFG/main.py:450-464`). The installed package version inside a game is **not** recorded in any file DMFG reads (unverified: `nr_fg_install.json` might carry one); the plugin-side version comes from `nr_fg_package.json` of the unpacked package (`anrfg.py:42-50`).

Also treat an `OptiScaler.ini` plus a proxy DLL **without** `nr_fg_install.json` as someone else's OptiScaler (Decky Framegen, HelixSR Scaler), not ANR FG; see interop.md.

## 7. Uninstall and update

- Uninstall: `sh <package>/uninstall.sh <target>` under the same environment, timeout 180 s; precondition `OptiScaler/nr_fg_install.json` exists, else report "not installed" (`anrfg.py:197-205`). Afterwards remove the `WINEDLLOVERRIDES` entry from the launch options and forget the recorded folder. If the package was deleted from disk the uninstaller is gone: DMFG then refuses ("install it under Backends to take it out"); FG-Scaler must keep the package until every game is clean, and refuse to remove the package while any game is still patched (`anrfg.py:152-160`).
- Update: download the new release, replace `<runtime>/anrfg/package/` atomically (extract to `package.partial`, check `install.sh`, `uninstall.sh`, `game/dxgi.dll` exist, then swap) (`anrfg.py:117-150`), then re-run `install.sh` for each game that has the record.

## 8. Related public tool: nr-record

Separate product in the same repo (source published): records a game's frame-generation or upscaler inputs for offline comparison (`ANR/README.md:49-90`). It requires the `anr-fg-full` package (OptiScaler) and works by copying `OptiScaler/custom/nr-record/` and setting `FGNvngxReplacement=nr-record` in `OptiScaler.ini` (original kept in `OptiScaler/nr_record_backup/`); `forward` in `nr-record/dlssg/nr_record.ini` points back to ANR FG (`..\..\Apex Neural Rendering FG\dlssg\nvngx_dlssg.dll`) or `nvidia`. Out of scope for FG-Scaler v1, but its markers are useful for recognition (`OptiScaler/custom/nr-record/`, `OptiScaler/nr_record_backup/`) and its `install.sh` (45 lines, `ANR/record/capture/install.sh`) is the only public example of Apex's installer style.

## 9. Known limits and cautions

1. **Closed-source beta; no licence stated** for ANR FG (`DMFG/CREDITS.md` row "Apex Neural Rendering"). Apex's bundled OptiScaler is GPL-3.0 with source attached to each release. Do not redistribute the package; download from the release at the user's request.
2. **Untested on the Steam Deck** by DMFG ("Not yet tested on the Steam Deck", `DMFG/README.md:23-25`). Upstream lists AMD Radeon RX 5000, 6000, 7000, 9000 and Steam Deck as supported GPUs, plus NVIDIA RTX 20-50 / GTX 16 and Intel Arc A/B, on Windows 10/11 and Linux/SteamOS with Proton (`ANR/README.md:31-37`). The UI must label ANR FG experimental and untested.
3. **Only for games with DLSS frame generation**; DirectX 12 per DMFG ("only in DirectX 12 games that offer it", `DMFG/main.py:491-496`). Upstream's README for nr-record mentions "D3D12 or Vulkan game with DLSS frame generation" and the proxy `winmm.dll` for Vulkan games, so Vulkan support exists in some form; unverified for ANR FG itself.
4. Mutually exclusive with other tools that use a proxy DLL in the same folder (Decky Framegen OptiScaler, HelixSR Scaler, HelixSR-in-OptiScaler); the compatibility matrix must forbid combining them, and MAKO combination was not offered by DMFG.
5. Anti-cheat: not discussed upstream; treat like OptiScaler (replaces a proxy DLL in the game folder). Unverified.
6. The installer was written for Windows and Proton; Linux-native games are out of scope.
7. A tool that runs Apex's shell scripts runs third-party code with the user's privileges. Run only the unmodified script from a checksum-verified package, with `stdin` closed, a fixed argument list (no shell interpolation of the game path), and a timeout (180 s in DMFG).

## 10. Open questions / unverified

1. Exact contents of the real `install.sh`/`uninstall.sh` (backup file names and locations, whether `originals` lists files, behaviour when a proxy DLL or `OptiScaler.ini` already exists, behaviour on a second install). Read one real package once (in CI, not in this task) and record the file list and SHA-256 of each script in the manifest.
2. Contents and use of `anr-fg-*-addon.zip` (for games that already use OptiScaler) and whether it would allow ANR FG next to Decky Framegen's OptiScaler.
3. Whether `nr_fg_install.json` carries a version, and whether `nr_fg.ini` has more keys and different defaults than the fixture (`max_generated`, `path`, `build`).
4. Whether ANR FG works in Vulkan games (README says `winmm=n,b` is for Vulkan games; the DMFG notes say DirectX 12 only).
5. Compatibility of ANR FG with MAKO in the same game (DMFG does not offer the combination).
6. The beta cadence (about one release per 1-2 days) means pinned hashes go stale quickly; decide whether the manifest pins a version or tracks `latest`.
