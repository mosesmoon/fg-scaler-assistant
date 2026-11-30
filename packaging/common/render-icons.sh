#!/usr/bin/env bash
# Renders fg-scaler-assistant.svg to the PNG sizes the desktop entry and Tauri need and
# writes them to packaging/common/icons/ and apps/desktop/src-tauri/icons/.
# Needs rsvg-convert or ImageMagick; the PNGs are committed, so builds do not run this.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
svg="$here/fg-scaler-assistant.svg"
sizes=(16 24 32 48 64 128 256 512)

render() { # size out
    if command -v rsvg-convert >/dev/null 2>&1; then
        rsvg-convert -w "$1" -h "$1" "$svg" -o "$2"
    elif command -v magick >/dev/null 2>&1; then
        magick -background none -density 1200 "$svg" -resize "${1}x${1}" "PNG32:$2"
    elif command -v convert >/dev/null 2>&1; then
        convert -background none -density 1200 "$svg" -resize "${1}x${1}" "PNG32:$2"
    else
        echo "render-icons.sh: neither rsvg-convert nor ImageMagick is installed" >&2
        exit 1
    fi
}

mkdir -p "$here/icons"
for s in "${sizes[@]}"; do
    render "$s" "$here/icons/${s}x${s}.png"
done
# The same images in the freedesktop icon-theme layout, which the Flatpak manifest and the AUR
# package copy as a tree (icons/hicolor/<N>x<N>/apps/<app id>.png).
app_id="io.github.mosesmoon.FGScalerAssistant"
for f in "$here"/icons/*x*.png; do
    size="$(basename "$f" .png)"
    mkdir -p "$here/icons/hicolor/$size/apps"
    cp "$f" "$here/icons/hicolor/$size/apps/$app_id.png"
done

tauri="$root/apps/desktop/src-tauri/icons"
mkdir -p "$tauri"
cp "$here/icons/32x32.png" "$tauri/32x32.png"
cp "$here/icons/128x128.png" "$tauri/128x128.png"
cp "$here/icons/256x256.png" "$tauri/128x128@2x.png"
cp "$here/icons/512x512.png" "$tauri/icon.png"
echo "rendered ${#sizes[@]} sizes"
