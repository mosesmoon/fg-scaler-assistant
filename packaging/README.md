# Packaging

Two ways to ship the desktop app on Linux (x86_64). Both bundle the release binary `fgsa-desktop` and
the static `7zzs` (7-Zip, version and SHA-256 taken from `manifest/manifest.json`) so `.7z` archives
unpack without a system 7-Zip. The app finds it through `FGSA_7Z`, which the launcher sets. Neither
bundles WebKitGTK: the system **WebKitGTK 4.1** is a run-time dependency.

| Distribution | Package |
|---|---|
| Arch, Manjaro, SteamOS | `webkit2gtk-4.1` |
| Fedora, Nobara, Bazzite | `webkit2gtk4.1` |
| Debian, Ubuntu, Mint | `libwebkit2gtk-4.1-0` |

| Folder | Contents |
|---|---|
| `common/` | desktop entry, AppStream metainfo, icon SVG, rendered PNGs (`icons/`), `render-icons.sh`, `lib.sh` (helpers shared by both build scripts) |
| `appimage/` | `build.sh`, `AppRun` |
| `bin/` | `build.sh`, `header.sh` (the installer script placed in front of the payload) |
| `decky/` | the Decky Loader plugin (separate) |

## Build

```sh
bash packaging/appimage/build.sh --check   # offline checks: versions agree, files exist, metadata validates
bash packaging/bin/build.sh --check

bash packaging/appimage/build.sh           # dist/FG-Scaler_Assistant-<version>-x86_64.AppImage (+ .sha256)
bash packaging/bin/build.sh                # dist/FG-Scaler_Assistant-<version>-x86_64.bin (+ .sha256)
```

Options: `--no-7z` (do not bundle 7zzs), `--skip-build` (reuse `target/release/fgsa-desktop`);
AppImage only: `--appdir-only` (stop after staging `dist/AppDir`).

What the scripts do and download:

* The release binary comes from `npm run tauri -w fgsa-desktop -- build --no-bundle` (builds the frontend,
  then the binary with the `custom-protocol` feature). Cargo and npm download their dependencies as usual.
  The build remaps the repository, cargo, rustup and home paths (`--remap-path-prefix`), and both scripts
  fail if the staged package still contains any of them.
* The only other download is `7z2501-linux-x64.tar.xz` from the URL in `manifest/manifest.json`; its
  size and SHA-256 are checked against the manifest. It is cached in `dist/cache/`.
* The AppImage is assembled by hand (not by Tauri's bundler, which downloads linuxdeploy and plugins on
  first use) and packed with `appimagetool` and `mksquashfs`, which must be installed. Nothing is downloaded
  for them. Running an AppImage needs FUSE 2 (or `--appimage-extract-and-run`).
* Everything is written under `dist/` (and the cargo / npm caches). Timestamps are fixed to
  `SOURCE_DATE_EPOCH` (default: the last commit time), file lists are sorted, gzip has no timestamp.

## The `.bin` installer

A POSIX `sh` script followed by a tar.gz payload; it needs no root and no FUSE.

```sh
sh FG-Scaler_Assistant-<version>-x86_64.bin              # install or upgrade in place into ~/.local
sh FG-Scaler_Assistant-<version>-x86_64.bin --uninstall  # remove the program; settings and downloads stay
sh FG-Scaler_Assistant-<version>-x86_64.bin --self-test  # verify the payload and the program, install nothing
sh FG-Scaler_Assistant-<version>-x86_64.bin --prefix DIR # install under DIR instead of ~/.local
```

Layout under the prefix (default `~/.local`): `opt/fg-scaler-assistant/` (program, `7zzs`, licences),
`bin/fg-scaler-assistant` (launcher), `share/applications/<app id>.desktop`, `share/icons/hicolor/...`.
The payload's SHA-256 is embedded in the header and checked before anything is extracted. Only files the
installer wrote (marked `fgsa-installer`) are ever replaced or deleted. `--uninstall` keeps
`~/.config/fg-scaler-assistant`, `~/.local/share/fg-scaler-assistant` and `~/.cache/fg-scaler-assistant`
and says so. The installer checks for WebKitGTK 4.1 and prints the package names above when it is
missing; it installs nothing itself.

The app has no `--version` switch (starting it opens the window), so `--self-test` inspects the binary
(ELF, linked libraries) and runs the bundled `7zzs`, but does not start the app.

## Icon

`common/fg-scaler-assistant.svg` is an original mark in the colours of `docs/design/tokens.md`. After
editing it run `bash packaging/common/render-icons.sh` (needs `rsvg-convert` or ImageMagick) and commit
the PNGs in `common/icons/` and `apps/desktop/src-tauri/icons/`.

## A release still needs (manual)

* Bump the version in `Cargo.toml`, `apps/desktop/package.json`, `apps/desktop/src-tauri/tauri.conf.json`
  and add a `<release>` entry (with the real date) to the metainfo; `--check` fails when they disagree.
* Build both packages on a machine with `appimagetool` and `squashfs-tools`, ideally an older distribution
  so the glibc requirement stays low.
* Smoke-test on a real desktop: AppImage start, `.bin` install, menu entry, upgrade over an older
  install, `--uninstall`, Wayland (XWayland restart) and X11 sessions.
* Upload the files and their `.sha256` to the GitHub release; the packages are not signed.
* Review the metainfo texts and add screenshots before submitting to a software centre.
