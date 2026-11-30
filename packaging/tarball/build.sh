#!/usr/bin/env bash
# Builds dist/fg-scaler-assistant-<version>-x86_64.tar.gz (+ .sha256): the release tarball that
# the AUR package (packaging/aur/PKGBUILD) downloads. Flat layout, as PKGBUILD's package() reads it:
#
#   fgsa-desktop  7zzs  io.github.mosesmoon.FGScalerAssistant.desktop  icons/hicolor/...
#   LICENSE  CREDITS.md  7-Zip-License.txt
#
#   bash packaging/tarball/build.sh             build everything
#   bash packaging/tarball/build.sh --check     offline checks only (no build, no network)
#   options: --skip-build   reuse target/release/fgsa-desktop instead of building it
#
# Downloads the static 7-Zip named in manifest/manifest.json (SHA-256 checked). Writes only to
# dist/ and the cargo / npm caches.
set -euo pipefail

# shellcheck source=../common/lib.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/../common/lib.sh"

mode=build
skip_build=no
for arg in "$@"; do
    case "$arg" in
        --check) mode=check ;;
        --skip-build) skip_build=yes ;;
        -h | --help) sed -n '2,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) fgsa_die "unknown option '$arg' (see --help)" ;;
    esac
done

pkgbuild="$FGSA_ROOT/packaging/aur/PKGBUILD"

check() {
    fgsa_check_versions
    fgsa_check_files packaging/tarball/build.sh packaging/aur/PKGBUILD
    # Every file PKGBUILD installs must be one this script puts in the tarball.
    local f
    for f in 'fgsa-desktop' '7zzs' '"${appid}.desktop"' 'icons/hicolor' ' LICENSE '; do
        grep -qF -- "$f" "$pkgbuild" || fgsa_die "PKGBUILD no longer installs $f; update packaging/tarball/build.sh"
    done
    grep -qF 'fg-scaler-assistant-${pkgver}-x86_64.tar.gz' "$pkgbuild" \
        || fgsa_die "PKGBUILD's source name differs from the tarball name built here"
    fgsa_need python3
    fgsa_manifest_7z sha256 > /dev/null || fgsa_die "cannot read the 7zip entry of manifest/manifest.json"
    fgsa_print_skipped
    fgsa_say "check passed"
}

check
[[ "$mode" == check ]] && exit 0

fgsa_need install sha256sum tar gzip
version="$(fgsa_version)"
name="fg-scaler-assistant-$version-x86_64"
out="$FGSA_DIST/$name.tar.gz"
stage="$FGSA_DIST/tarball-stage"
epoch="$(fgsa_epoch)"
mkdir -p "$FGSA_DIST"

if [[ "$skip_build" == no ]]; then
    fgsa_build_release
else
    [[ -x "$FGSA_RELEASE_BIN" ]] || fgsa_die "--skip-build given but $FGSA_RELEASE_BIN does not exist"
fi

rm -rf "$stage"
mkdir -p "$stage/root" "$stage/tmp"
install -m 755 "$FGSA_RELEASE_BIN" "$stage/root/fgsa-desktop"
fgsa_stage_share "$stage/tmp"
mv "$stage/tmp/share/icons" "$stage/root/icons"
mv "$stage/tmp/share/applications/$FGSA_APP_ID.desktop" "$stage/root/"
mv "$stage/tmp/share/licenses/fg-scaler-assistant/"* "$stage/root/"
rm -rf "$stage/tmp"
fgsa_fetch_7z "$stage/root"
mv "$stage/root/License.txt" "$stage/root/7-Zip-License.txt"

fgsa_leak_check "$stage/root"
fgsa_normalise_tree "$stage/root"

(
    cd "$stage/root"
    LC_ALL=C tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner --format=gnu \
        -cf - . | gzip -n -9 > "$out.part"
)
mv "$out.part" "$out"
rm -rf "$stage"
(cd "$FGSA_DIST" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")

fgsa_say "wrote $out ($(stat -c %s "$out") bytes)"
fgsa_say "wrote $out.sha256"
