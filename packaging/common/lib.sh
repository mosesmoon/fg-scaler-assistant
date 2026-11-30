# shellcheck shell=bash
# Shared helpers for packaging/appimage/build.sh and packaging/bin/build.sh. Source it; do not run it.
# Everything written goes under $FGSA_DIST (dist/ in the repository root) and the cargo / npm caches.

FGSA_COMMON_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FGSA_ROOT="$(cd "$FGSA_COMMON_DIR/../.." && pwd)"
FGSA_DIST="$FGSA_ROOT/dist"
FGSA_APP_ID="io.github.mosesmoon.FGScalerAssistant"
FGSA_BIN_NAME="fgsa-desktop"
FGSA_TARGET="${CARGO_TARGET_DIR:-$FGSA_ROOT/target}"
FGSA_RELEASE_BIN="$FGSA_TARGET/release/$FGSA_BIN_NAME"
FGSA_SKIPPED=()

fgsa_say() { printf '%s\n' "$*"; }
fgsa_die() { printf 'error: %s\n' "$*" >&2; exit 1; }
fgsa_skip() { FGSA_SKIPPED+=("$*"); printf 'skipped: %s\n' "$*"; }
fgsa_need() { # tool...
    local tool
    for tool in "$@"; do
        command -v "$tool" >/dev/null 2>&1 || fgsa_die "required tool '$tool' is not installed"
    done
}

# The workspace version from the root Cargo.toml.
fgsa_version() {
    sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\([^"]*\)".*/\1/p}' "$FGSA_ROOT/Cargo.toml" | head -n 1
}

# SOURCE_DATE_EPOCH: honour the environment, else the last commit, else a fixed date.
fgsa_epoch() {
    if [[ -n "${SOURCE_DATE_EPOCH:-}" ]]; then
        printf '%s' "$SOURCE_DATE_EPOCH"
    elif git -C "$FGSA_ROOT" log -1 --format=%ct >/dev/null 2>&1; then
        git -C "$FGSA_ROOT" log -1 --format=%ct
    else
        printf '1764460800'
    fi
}

# Fails unless the version in every place that carries one is the workspace version.
fgsa_check_versions() {
    local v tauri pkg meta
    v="$(fgsa_version)"
    [[ -n "$v" ]] || fgsa_die "cannot read the workspace version from Cargo.toml"
    tauri="$(sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' "$FGSA_ROOT/apps/desktop/src-tauri/tauri.conf.json" | head -n 1)"
    pkg="$(sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' "$FGSA_ROOT/apps/desktop/package.json" | head -n 1)"
    meta="$(sed -n 's/.*<release version="\([^"]*\)".*/\1/p' "$FGSA_COMMON_DIR/$FGSA_APP_ID.metainfo.xml" | head -n 1)"
    [[ "$tauri" == "$v" ]] || fgsa_die "tauri.conf.json version '$tauri' differs from the workspace version '$v'"
    [[ "$pkg" == "$v" ]] || fgsa_die "apps/desktop/package.json version '$pkg' differs from the workspace version '$v'"
    [[ "$meta" == "$v" ]] || fgsa_die "the newest release in the metainfo is '$meta', the workspace version is '$v'"
    fgsa_say "versions agree: $v"
}

# Files every package needs, relative to the repository root.
fgsa_check_files() {
    local f missing=0
    for f in packaging/common/fg-scaler-assistant.svg \
        "packaging/common/$FGSA_APP_ID.desktop" "packaging/common/$FGSA_APP_ID.metainfo.xml" \
        packaging/common/icons/16x16.png packaging/common/icons/48x48.png packaging/common/icons/256x256.png \
        packaging/common/icons/512x512.png LICENSE CREDITS.md manifest/manifest.json \
        apps/desktop/src-tauri/icons/icon.png apps/desktop/src-tauri/icons/128x128.png \
        "$@"; do
        if [[ ! -f "$FGSA_ROOT/$f" ]]; then
            printf 'missing file: %s\n' "$f" >&2
            missing=1
        fi
    done
    [[ $missing -eq 0 ]] || fgsa_die "files are missing"
    fgsa_say "required files exist"
}

# Runs desktop-file-validate and appstreamcli when they are installed.
fgsa_validate_metadata() {
    if command -v desktop-file-validate >/dev/null 2>&1; then
        desktop-file-validate "$FGSA_COMMON_DIR/$FGSA_APP_ID.desktop" || fgsa_die "desktop entry does not validate"
        fgsa_say "desktop entry validates"
    else
        fgsa_skip "desktop-file-validate is not installed"
    fi
    if command -v appstreamcli >/dev/null 2>&1; then
        appstreamcli validate --no-net "$FGSA_COMMON_DIR/$FGSA_APP_ID.metainfo.xml" >/dev/null \
            || fgsa_die "metainfo does not validate (run: appstreamcli validate --no-net packaging/common/*.metainfo.xml)"
        fgsa_say "metainfo validates"
    else
        fgsa_skip "appstreamcli is not installed"
    fi
}

fgsa_print_skipped() {
    local item
    if [[ ${#FGSA_SKIPPED[@]} -gt 0 ]]; then
        printf 'checks skipped: %s\n' "${#FGSA_SKIPPED[@]}"
        for item in "${FGSA_SKIPPED[@]}"; do printf '  - %s\n' "$item"; done
    fi
}

# Reads one field of the first asset of the 7zip component in manifest/manifest.json.
fgsa_manifest_7z() { # url|sha256|size|member
    python3 -I - "$FGSA_ROOT/manifest/manifest.json" "$1" <<'PY'
import json, sys
asset = json.load(open(sys.argv[1]))["components"]["7zip"]["assets"][0]
field = sys.argv[2]
if field == "member":
    print(asset["members"][0])
else:
    print(asset[field])
PY
}

# Downloads the static 7-Zip named by the manifest (checks size and SHA-256), unpacks 7zzs and its
# licence into $1. The download is cached in dist/cache/.
fgsa_fetch_7z() { # destdir
    local dest="$1" url sha size cache archive got tmp
    fgsa_need python3 tar xz sha256sum
    url="$(fgsa_manifest_7z url)"
    sha="$(fgsa_manifest_7z sha256)"
    size="$(fgsa_manifest_7z size)"
    cache="$FGSA_DIST/cache"
    archive="$cache/$(basename "$url")"
    mkdir -p "$cache" "$dest"
    if [[ ! -f "$archive" ]] || [[ "$(sha256sum "$archive" | cut -d' ' -f1)" != "$sha" ]]; then
        fgsa_need curl
        fgsa_say "downloading $url (about $size bytes) from the manifest"
        tmp="$archive.part"
        curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --output "$tmp" "$url" \
            || { rm -f "$tmp"; fgsa_die "download of $url failed"; }
        mv "$tmp" "$archive"
    fi
    got="$(sha256sum "$archive" | cut -d' ' -f1)"
    [[ "$got" == "$sha" ]] || { rm -f "$archive"; fgsa_die "SHA-256 of $(basename "$archive") is $got, the manifest says $sha"; }
    [[ "$(stat -c %s "$archive")" == "$size" ]] || fgsa_die "size of $(basename "$archive") differs from the manifest"
    tar -xJf "$archive" -C "$dest" --no-same-owner 7zzs License.txt || fgsa_die "cannot unpack 7zzs from $(basename "$archive")"
    chmod 755 "$dest/7zzs"
    chmod 644 "$dest/License.txt"
    fgsa_say "7zzs verified (SHA-256 $sha)"
}

# Builds the frontend and the release binary through Tauri without bundling, with every build-machine
# path remapped so the binary carries none.
fgsa_build_release() {
    local flags sep=$'\x1f' base
    fgsa_need npm cargo
    # CARGO_ENCODED_RUSTFLAGS separates flags with \x1f, so paths with spaces survive.
    base="${CARGO_ENCODED_RUSTFLAGS:-${RUSTFLAGS:-}}"
    if [[ -z "${CARGO_ENCODED_RUSTFLAGS:-}" ]]; then base="${base// /$sep}"; fi
    flags="${base:+$base$sep}--remap-path-prefix=$FGSA_ROOT=/build/fg-scaler-assistant"
    flags="$flags${sep}--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/build/cargo"
    flags="$flags${sep}--remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/build/rustup"
    flags="$flags${sep}--remap-path-prefix=$HOME=/build/home"
    fgsa_say "building the frontend and the release binary (npm run tauri -w fgsa-desktop -- build --no-bundle)"
    (
        cd "$FGSA_ROOT"
        unset RUSTFLAGS
        export CARGO_ENCODED_RUSTFLAGS="$flags"
        export CARGO_PROFILE_RELEASE_STRIP=symbols
        npm run tauri -w fgsa-desktop -- build --no-bundle
    ) || fgsa_die "the release build failed"
    [[ -x "$FGSA_RELEASE_BIN" ]] || fgsa_die "the build did not produce $FGSA_RELEASE_BIN"
}

# Fails when any file under the given paths contains a path of this machine.
fgsa_leak_check() { # path...
    local needle bad=0 seen=""
    for needle in "$FGSA_ROOT" "${CARGO_HOME:-$HOME/.cargo}" "${RUSTUP_HOME:-$HOME/.rustup}" "$HOME" "$(pwd -P)"; do
        [[ -n "$needle" && "$needle" != "/" ]] || continue
        case " $seen " in *" $needle "*) continue ;; esac
        seen="$seen $needle"
        if grep -rlaF -- "$needle" "$@" 2>/dev/null | head -n 5 | grep -q .; then
            printf 'build-machine path "%s" found in:\n' "$needle" >&2
            grep -rlaF -- "$needle" "$@" | head -n 5 >&2
            bad=1
        fi
    done
    [[ $bad -eq 0 ]] || fgsa_die "the package would contain build-machine paths"
    fgsa_say "no build-machine paths in the package"
}

# Sets every file's mtime to SOURCE_DATE_EPOCH and normalises modes, so archives are reproducible.
fgsa_normalise_tree() { # dir
    local dir="$1" epoch
    epoch="$(fgsa_epoch)"
    find "$dir" -type d -exec chmod 755 {} +
    find "$dir" -type f ! -perm /111 -exec chmod 644 {} +
    find "$dir" -type f -perm /111 -exec chmod 755 {} +
    find "$dir" -exec touch -h -d "@$epoch" {} +
}

# Copies the files common to both packages into a tree laid out like a prefix (bin/, share/, ...).
fgsa_stage_share() { # root   (root/share/...)
    local root="$1" s
    for s in 16 24 32 48 64 128 256 512; do
        install -D -m 644 "$FGSA_COMMON_DIR/icons/${s}x${s}.png" "$root/share/icons/hicolor/${s}x${s}/apps/$FGSA_APP_ID.png"
    done
    install -D -m 644 "$FGSA_COMMON_DIR/fg-scaler-assistant.svg" "$root/share/icons/hicolor/scalable/apps/$FGSA_APP_ID.svg"
    install -D -m 644 "$FGSA_COMMON_DIR/$FGSA_APP_ID.desktop" "$root/share/applications/$FGSA_APP_ID.desktop"
    install -D -m 644 "$FGSA_COMMON_DIR/$FGSA_APP_ID.metainfo.xml" "$root/share/metainfo/$FGSA_APP_ID.metainfo.xml"
    install -D -m 644 "$FGSA_ROOT/LICENSE" "$root/share/licenses/fg-scaler-assistant/LICENSE"
    install -D -m 644 "$FGSA_ROOT/CREDITS.md" "$root/share/licenses/fg-scaler-assistant/CREDITS.md"
}
