#!/usr/bin/env bash
# Usage: packaging/aur/update.sh <version>
#
# Points the AUR package at a published GitHub release:
#   - sets pkgver (and resets pkgrel to 1),
#   - replaces the checksum placeholder with the release tarball's published .sha256,
#   - regenerates .SRCINFO with makepkg.
# Needs curl and makepkg. Run from anywhere; paths are relative to this script.
set -euo pipefail

die() { printf 'update.sh: %s\n' "$*" >&2; exit 1; }

[[ $# -eq 1 ]] || die "usage: $0 <version>   (for example 0.1.0)"
version=$1
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] \
    || die "version '$version' is not a plain semver like 0.1.0 or 0.2.0-rc1"

command -v curl >/dev/null || die "curl is required"
command -v makepkg >/dev/null || die "makepkg is required (run this on an Arch-based system)"

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
asset="fg-scaler-assistant-${version}-x86_64.tar.gz"
base="https://github.com/mosesmoon/fg-scaler-assistant/releases/download/v${version}"

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

curl -fsSL --proto '=https' --tlsv1.2 -o "$tmp/$asset.sha256" "$base/$asset.sha256" \
    || die "could not download $base/$asset.sha256 (is release v${version} published?)"

read -r sum _ < "$tmp/$asset.sha256" || true
[[ $sum =~ ^[0-9a-fA-F]{64}$ ]] || die "published checksum file does not start with a SHA-256 hex digest"
sum=${sum,,}

pkgbuild="$here/PKGBUILD"
[[ -f $pkgbuild ]] || die "missing $pkgbuild"

# Rewrite the three lines in place through a temp file, then swap it in.
awk -v ver="$version" -v sum="$sum" '
    /^pkgver=/      { print "pkgver=" ver; next }
    /^pkgrel=/      { print "pkgrel=1"; next }
    /^sha256sums=/  { print "sha256sums=(\x27" sum "\x27)"; next }
    { print }
' "$pkgbuild" > "$tmp/PKGBUILD"
grep -q "^pkgver=${version}\$" "$tmp/PKGBUILD" || die "pkgver line not updated"
grep -q "^sha256sums=('${sum}')\$" "$tmp/PKGBUILD" || die "sha256sums line not updated"
mv -- "$tmp/PKGBUILD" "$pkgbuild"

(cd -- "$here" && makepkg --printsrcinfo > .SRCINFO.tmp) || die "makepkg --printsrcinfo failed"
mv -- "$here/.SRCINFO.tmp" "$here/.SRCINFO"

printf 'Updated %s to %s (sha256 %s).\n' "$pkgbuild" "$version" "$sum"
printf 'Review the diff, then follow packaging/aur/README.md to publish.\n'
