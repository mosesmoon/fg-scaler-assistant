# AUR package: fg-scaler-assistant-bin

This directory holds the Arch User Repository (AUR) package for FG-Scaler Assistant.
It installs the prebuilt x86_64 release, not a source build.

Files:

- `PKGBUILD`: the package recipe. `sha256sums` is a placeholder until a release is published.
- `.SRCINFO`: generated from `PKGBUILD` with `makepkg --printsrcinfo`. The AUR requires it.
- `update.sh`: sets `pkgver`, the checksum, and regenerates `.SRCINFO` for a release.
- `README.md`: this file.

## Release tarball contract

The package downloads one asset from the GitHub release `v<version>`:

```
https://github.com/mosesmoon/fg-scaler-assistant/releases/download/v<version>/fg-scaler-assistant-<version>-x86_64.tar.gz
```

A matching `...tar.gz.sha256` asset must sit beside it (standard `sha256sum` format,
`<hex>  <filename>`). `update.sh` reads that file.

The tarball is flat (no top-level directory) and contains exactly:

| Path in tarball | Installed to |
| --- | --- |
| `fgsa-desktop` | `/usr/lib/fg-scaler-assistant/fgsa-desktop` |
| `7zzs` (static 7-Zip) | `/usr/lib/fg-scaler-assistant/7zzs` |
| `io.github.mosesmoon.FGScalerAssistant.desktop` | `/usr/share/applications/` |
| `icons/hicolor/<N>x<N>/apps/io.github.mosesmoon.FGScalerAssistant.png` | `/usr/share/icons/hicolor/` |
| `LICENSE`, `CREDITS.md`, `7-Zip-License.txt` | `/usr/share/licenses/fg-scaler-assistant-bin/` |

The package also installs the launcher `/usr/bin/fg-scaler-assistant`. It sets `FGSA_7Z`
to the bundled `7zzs` when that file is present and `FGSA_7Z` is not already set.

`bash packaging/tarball/build.sh` builds this tarball and its `.sha256` into `dist/`. The other release
assets (`FG-Scaler_Assistant-<version>-x86_64.AppImage`, `...x86_64.bin`,
`FG-Scaler-Assistant-Decky-<version>.zip`) are not used by this package.

## Maintainer: publish a new version to the AUR

The AUR is a separate git repository on `aur.archlinux.org`. It is not this repository,
so do not push this repository to the AUR.

1. Make sure the GitHub release `v<version>` exists and has the tarball and its
   `.sha256` asset, with the layout above.
2. In this repository, bump the workspace version in the root `Cargo.toml` if needed,
   then run:

   ```sh
   packaging/aur/update.sh <version>
   ```

   This sets `pkgver`, resets `pkgrel` to 1, writes the published checksum into
   `PKGBUILD`, and regenerates `.SRCINFO`.
3. Review the result with `git diff packaging/aur`. Commit it in this repository if you
   want to keep a record.
4. Test the build on an Arch system (outside this repository's checks), for example
   in a clean chroot with `extra-x86_64-build` or `makechrootpkg`. Run `namcap PKGBUILD`
   and `namcap` on the built package.
5. Clone the AUR repository once, or update an existing clone:

   ```sh
   git clone ssh://aur@aur.archlinux.org/fg-scaler-assistant-bin.git
   ```

   Your AUR account needs an SSH key registered on aur.archlinux.org.
6. Copy `PKGBUILD` and `.SRCINFO` from `packaging/aur/` into the AUR clone (no other
   files are needed; the package has no `.install` script).
7. In the AUR clone, commit and push to `master`:

   ```sh
   git add PKGBUILD .SRCINFO
   git commit -m "Update to <version>"
   git push
   ```

The checks that run here are `bash -n PKGBUILD`, `bash -n update.sh`, and
`makepkg --printsrcinfo` against the committed `.SRCINFO`.

## User: install from the AUR

With an AUR helper:

```sh
yay -S fg-scaler-assistant-bin
```

Or by hand:

```sh
git clone https://aur.archlinux.org/fg-scaler-assistant-bin.git
cd fg-scaler-assistant-bin
makepkg -si
```

Optional dependencies (install the ones you need):

- `7zip`: only if the bundled `7zzs` is not used.
- `flatpak`: Flatpak game and launcher features.
- `steam`, `heroic-games-launcher`, `lutris`: game support for each launcher.
- `mako-renderer-bin`: MAKO Renderer frame generation.

Start the app from the application menu or with `fg-scaler-assistant`.
