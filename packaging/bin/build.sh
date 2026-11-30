#!/usr/bin/env bash
# Builds dist/FG-Scaler_Assistant-<version>-x86_64.bin (+ .sha256): a self-extracting POSIX sh
# installer (header.sh followed by a tar.gz payload) for per-user installation.
#
#   bash packaging/bin/build.sh             build everything
#   bash packaging/bin/build.sh --check     offline checks only (no build, no network)
#   options: --no-7z        do not bundle 7zzs
#            --skip-build   reuse target/release/fgsa-desktop instead of building it
#
# Runs `npm run tauri -w fgsa-desktop -- build --no-bundle` unless --skip-build, and downloads the
# static 7-Zip named in manifest/manifest.json (SHA-256 checked). Writes only to dist/ and the
# cargo / npm caches.
set -euo pipefail

# shellcheck source=../common/lib.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/../common/lib.sh"

mode=build
with_7z=yes
skip_build=no
for arg in "$@"; do
    case "$arg" in
        --check) mode=check ;;
        --no-7z) with_7z=no ;;
        --skip-build) skip_build=yes ;;
        -h | --help) sed -n '2,11p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) fgsa_die "unknown option '$arg' (see --help)" ;;
    esac
done

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
header="$here/header.sh"

check() {
    fgsa_check_versions
    fgsa_check_files packaging/bin/header.sh packaging/bin/build.sh
    sh -n "$header" || fgsa_die "header.sh has a syntax error"
    local ph
    for ph in @VERSION@ @PAYLOAD_SHA256@ @PAYLOAD_LINE@; do
        grep -q "$ph" "$header" || fgsa_die "header.sh lacks the placeholder $ph"
    done
    fgsa_validate_metadata
    if command -v shellcheck >/dev/null 2>&1; then
        shellcheck -s sh "$header" || fgsa_die "shellcheck found problems in header.sh"
        fgsa_say "shellcheck passes on header.sh"
    else
        fgsa_skip "shellcheck is not installed"
    fi
    fgsa_need python3
    fgsa_manifest_7z sha256 > /dev/null || fgsa_die "cannot read the 7zip entry of manifest/manifest.json"
    fgsa_print_skipped
    fgsa_say "check passed"
}

check
[[ "$mode" == check ]] && exit 0

fgsa_need install find touch sha256sum tar gzip sed
version="$(fgsa_version)"
name="FG-Scaler_Assistant-$version-x86_64"
out="$FGSA_DIST/$name.bin"
stage="$FGSA_DIST/bin-stage"
epoch="$(fgsa_epoch)"
mkdir -p "$FGSA_DIST"

if [[ "$skip_build" == no ]]; then
    fgsa_build_release
else
    [[ -x "$FGSA_RELEASE_BIN" ]] || fgsa_die "--skip-build given but $FGSA_RELEASE_BIN does not exist"
fi

rm -rf "$stage"
mkdir -p "$stage/program/licenses"
install -m 755 "$FGSA_RELEASE_BIN" "$stage/program/fgsa-desktop"
fgsa_stage_share "$stage/share"
mv "$stage/share/licenses/fg-scaler-assistant/"* "$stage/program/licenses/"
rm -rf "$stage/share/licenses" "$stage/share/metainfo"
if [[ "$with_7z" == yes ]]; then
    fgsa_fetch_7z "$stage/program"
    mv "$stage/program/License.txt" "$stage/program/licenses/7-Zip-License.txt"
else
    fgsa_say "--no-7z: 7zzs is not bundled (the installer's --self-test will fail)"
fi

fgsa_leak_check "$stage"
fgsa_normalise_tree "$stage"

payload="$FGSA_DIST/$name.payload.tar.gz"
(
    cd "$stage"
    LC_ALL=C tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner --format=gnu \
        -cf - program share | gzip -n -9 > "$payload"
)
payload_sha="$(sha256sum "$payload" | cut -d' ' -f1)"

# The header's line count does not change when the placeholders are filled in.
header_lines="$(wc -l < "$header")"
sed -e "s/@VERSION@/$version/g" -e "s/@PAYLOAD_SHA256@/$payload_sha/g" -e "s/@PAYLOAD_LINE@/$((header_lines + 1))/g" \
    "$header" > "$out.part"
sh -n "$out.part" || fgsa_die "the generated header has a syntax error"
[[ "$(wc -l < "$out.part")" == "$header_lines" ]] || fgsa_die "header line count changed"
cat "$payload" >> "$out.part"
mv "$out.part" "$out"
chmod 755 "$out"
rm -f "$payload"
(cd "$FGSA_DIST" && sha256sum "$name.bin" > "$name.bin.sha256")

fgsa_say "running the installer's self-test"
mkdir -p "$FGSA_DIST/tmp"
TMPDIR="$FGSA_DIST/tmp" sh "$out" --self-test || fgsa_die "the built installer fails its own --self-test"
rm -rf "$FGSA_DIST/tmp"

fgsa_say "wrote $out ($(stat -c %s "$out") bytes)"
fgsa_say "wrote $out.sha256"
