#!/usr/bin/env bash
# Builds dist/FG-Scaler_Assistant-<version>-x86_64.AppImage (+ .sha256).
#
#   bash packaging/appimage/build.sh              build everything
#   bash packaging/appimage/build.sh --check      offline checks only (no build, no network)
#   options: --no-7z        do not bundle 7zzs (the app then needs a system 7-Zip for .7z archives)
#            --skip-build   reuse target/release/fgsa-desktop instead of building it
#            --appdir-only  stop after staging dist/AppDir (no appimagetool needed)
#
# What it runs: `npm run tauri -w fgsa-desktop -- build --no-bundle` (frontend + release binary), then
# assembles an AppDir by hand and packs it with `appimagetool` + `mksquashfs`, which must already be
# installed (the script downloads neither). Tauri's own AppImage bundler is not used: it downloads
# linuxdeploy and its plugins on first use and bundles WebKitGTK, which this app takes from the system.
# The only download the script makes is the static 7-Zip from manifest/manifest.json (SHA-256 checked).
# The AppImage runtime itself needs FUSE 2; without it run it with --appimage-extract-and-run.
set -euo pipefail

# shellcheck source=../common/lib.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/../common/lib.sh"

mode=build
with_7z=yes
skip_build=no
appdir_only=no
for arg in "$@"; do
    case "$arg" in
        --check) mode=check ;;
        --no-7z) with_7z=no ;;
        --skip-build) skip_build=yes ;;
        --appdir-only) appdir_only=yes ;;
        -h | --help) sed -n '2,15p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) fgsa_die "unknown option '$arg' (see --help)" ;;
    esac
done

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

check() {
    fgsa_check_versions
    fgsa_check_files packaging/appimage/AppRun packaging/appimage/build.sh
    [[ -x "$here/AppRun" ]] || fgsa_die "packaging/appimage/AppRun is not executable"
    sh -n "$here/AppRun" || fgsa_die "AppRun has a syntax error"
    fgsa_validate_metadata
    if command -v appimagetool >/dev/null 2>&1 || [[ -n "${APPIMAGETOOL:-}" ]]; then
        fgsa_say "appimagetool found"
    else
        fgsa_skip "appimagetool is not installed (needed for a real build)"
    fi
    command -v mksquashfs >/dev/null 2>&1 || fgsa_skip "mksquashfs is not installed (needed for a real build)"
    fgsa_print_skipped
    fgsa_say "check passed"
}

if [[ "$mode" == check ]]; then
    check
    exit 0
fi

check
fgsa_need install find touch sha256sum
version="$(fgsa_version)"
name="FG-Scaler_Assistant-$version-x86_64"
appdir="$FGSA_DIST/AppDir"
out="$FGSA_DIST/$name.AppImage"
mkdir -p "$FGSA_DIST"

if [[ "$skip_build" == no ]]; then
    fgsa_build_release
else
    [[ -x "$FGSA_RELEASE_BIN" ]] || fgsa_die "--skip-build given but $FGSA_RELEASE_BIN does not exist"
fi

rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/lib/fg-scaler-assistant"
install -m 755 "$FGSA_RELEASE_BIN" "$appdir/usr/bin/$FGSA_BIN_NAME"
ln -s "$FGSA_BIN_NAME" "$appdir/usr/bin/fg-scaler-assistant"
install -m 755 "$here/AppRun" "$appdir/AppRun"
fgsa_stage_share "$appdir/usr"
if [[ "$with_7z" == yes ]]; then
    fgsa_fetch_7z "$appdir/usr/lib/fg-scaler-assistant"
    mv "$appdir/usr/lib/fg-scaler-assistant/License.txt" "$appdir/usr/share/licenses/fg-scaler-assistant/7-Zip-License.txt"
else
    fgsa_say "--no-7z: 7zzs is not bundled"
fi
# What appimagetool and desktop integration look for at the top of the AppDir.
cp "$appdir/usr/share/applications/$FGSA_APP_ID.desktop" "$appdir/$FGSA_APP_ID.desktop"
cp "$appdir/usr/share/icons/hicolor/256x256/apps/$FGSA_APP_ID.png" "$appdir/$FGSA_APP_ID.png"
ln -s "$FGSA_APP_ID.png" "$appdir/.DirIcon"

fgsa_leak_check "$appdir"
fgsa_normalise_tree "$appdir"
fgsa_say "AppDir staged in $appdir"
[[ "$appdir_only" == no ]] || exit 0

tool="${APPIMAGETOOL:-appimagetool}"
command -v "$tool" >/dev/null 2>&1 || fgsa_die "appimagetool is not installed; install it (https://github.com/AppImage/appimagetool/releases) or set APPIMAGETOOL=/path/to/it. The AppDir is ready in $appdir"
command -v mksquashfs >/dev/null 2>&1 || fgsa_die "mksquashfs (squashfs-tools) is not installed; appimagetool needs it. The AppDir is ready in $appdir"
rm -f "$out" "$out.sha256"
# Older appimagetool builds pass their own -mkfs-time to mksquashfs, which then refuses SOURCE_DATE_EPOCH
# ("can't be used at the same time"). File times are already normalised above and those builds set the
# filesystem time themselves, so packing again without the variable keeps the image reproducible.
pack_log="$(mktemp)"
trap 'rm -f "$pack_log"' EXIT
if ! SOURCE_DATE_EPOCH="$(fgsa_epoch)" ARCH=x86_64 "$tool" --no-appstream --comp xz "$appdir" "$out" > "$pack_log" 2>&1; then
    if grep -q 'SOURCE_DATE_EPOCH' "$pack_log"; then
        fgsa_say "this appimagetool sets the filesystem time itself; packing without SOURCE_DATE_EPOCH"
        rm -f "$out"
        env -u SOURCE_DATE_EPOCH ARCH=x86_64 "$tool" --no-appstream --comp xz "$appdir" "$out" > "$pack_log" 2>&1 \
            || { cat "$pack_log" >&2; fgsa_die "appimagetool failed"; }
    else
        cat "$pack_log" >&2
        fgsa_die "appimagetool failed"
    fi
fi
[[ -f "$out" ]] || fgsa_die "appimagetool did not write $out"
chmod 755 "$out"
(cd "$FGSA_DIST" && sha256sum "$name.AppImage" > "$name.AppImage.sha256")
fgsa_say "wrote $out ($(stat -c %s "$out") bytes)"
fgsa_say "wrote $out.sha256"
