#!/usr/bin/env bash
# Builds the Flatpak of FG-Scaler Assistant: dist/flatpak/FG-Scaler_Assistant-<version>-x86_64.flatpak
#
#   bash packaging/flatpak/build.sh                     build the release binary, then the bundle
#   bash packaging/flatpak/build.sh --binary PATH       use an existing release binary of fgsa-desktop
#   bash packaging/flatpak/build.sh --check             no network, no build: checks only
#   bash packaging/flatpak/build.sh --generate-sources  write cargo-sources.json and node-sources.json
#                                                       for the from-source manifest (needs the generators)
#   bash packaging/flatpak/build.sh --from-source       build the bundle from the .source.yml manifest
#
# The default (prebuilt) manifest bundles the binary built on this machine. It is linked
# against this machine's glibc: build on a machine whose glibc is not newer than the GNOME
# runtime's (or use --from-source, which compiles inside the SDK).
# Needs flatpak and flatpak-builder; the GNOME 51 runtime and SDK come from Flathub on the
# first build (--install-deps-from=flathub). Users installing the bundle get the runtime
# from Flathub through --runtime-repo.
#
# packaging/common/ (another task) must provide:
#   io.github.mosesmoon.FGScalerAssistant.desktop
#   io.github.mosesmoon.FGScalerAssistant.metainfo.xml
#   icons/hicolor/<size>/apps/io.github.mosesmoon.FGScalerAssistant.png
set -euo pipefail
export LC_ALL=C

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
common="$root/packaging/common"
app_id="io.github.mosesmoon.FGScalerAssistant"
manifest="$here/$app_id.yml"
manifest_src="$here/$app_id.source.yml"
out="$root/dist/flatpak"
flathub="https://dl.flathub.org/repo/flathub.flatpakrepo"

mode=build
binary=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --check) mode=check ;;
        --generate-sources) mode=generate ;;
        --from-source) mode=source ;;
        --binary) shift; binary="${1:?--binary needs a path}"; ;;
        -h|--help) sed -n '2,12p' "${BASH_SOURCE[0]}"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done

version="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' "$root/Cargo.toml" | head -1)"
[[ -n "$version" ]] || { echo "error: no version in the workspace Cargo.toml" >&2; exit 1; }
bundle="$out/FG-Scaler_Assistant-${version}-x86_64.flatpak"

common_files=(
    "$common/$app_id.desktop"
    "$common/$app_id.metainfo.xml"
)

fail=0
bad() { echo "FAIL: $*" >&2; fail=1; }
ok() { echo "ok:   $*"; }
skip() { echo "skip: $*"; }

check() {
    # Files of this packaging.
    for f in "$manifest" "$manifest_src" "$here/fg-scaler-assistant.sh" "$here/README.md" \
             "$root/LICENSE" "$root/CREDITS.md"; do
        if [[ -f "$f" ]]; then ok "exists ${f#"$root"/}"; else bad "missing ${f#"$root"/}"; fi
    done

    # Files from packaging/common (written by another task: pending, not failing, while
    # the directory does not exist yet; set FGSA_STRICT=1 to make that a failure).
    local pending=0
    for f in "${common_files[@]}"; do
        if [[ -f "$f" ]]; then ok "exists ${f#"$root"/}"
        elif [[ -z "${FGSA_STRICT:-}" ]]; then echo "pend: missing ${f#"$root"/} (packaging/common not delivered yet)"; pending=1
        else bad "missing ${f#"$root"/}"; fi
    done
    if compgen -G "$common/icons/hicolor/*/apps/$app_id.png" >/dev/null; then
        ok "icons in packaging/common/icons/hicolor"
    elif [[ -z "${FGSA_STRICT:-}" ]]; then
        echo "pend: no packaging/common/icons/hicolor/<size>/apps/$app_id.png"; pending=1
    else bad "no icons in packaging/common/icons/hicolor"; fi

    # The manifests parse and name the right app.
    for m in "$manifest" "$manifest_src"; do
        if python3 -c "
import sys, yaml
d = yaml.safe_load(open(sys.argv[1]))
assert d['app-id'] == sys.argv[2], 'app-id'
assert d['runtime'] == 'org.gnome.Platform' and d['sdk'] == 'org.gnome.Sdk'
assert d['command'] == 'fg-scaler-assistant'
assert any(a == '--talk-name=org.freedesktop.Flatpak' for a in d['finish-args'])
assert d['modules'], 'modules'
" "$m" "$app_id" 2>/dev/null; then
            ok "YAML parses and has the required keys: ${m#"$root"/}"
        else bad "manifest does not parse or lacks keys: ${m#"$root"/}"; fi
    done
    if python3 - "$manifest" "$manifest_src" <<'PY' 2>/dev/null
import sys, yaml
a, b = (yaml.safe_load(open(p)) for p in sys.argv[1:3])
sys.exit(0 if a["finish-args"] == b["finish-args"] and a["runtime-version"] == b["runtime-version"] else 1)
PY
    then ok "both manifests have the same finish-args and runtime"
    else bad "the two manifests differ in finish-args or runtime-version"; fi

    # Versions agree.
    local tauri pkg
    tauri="$(sed -n 's/^ *"version": *"\(.*\)".*/\1/p' "$root/apps/desktop/src-tauri/tauri.conf.json" | head -1)"
    pkg="$(sed -n 's/^ *"version": *"\(.*\)".*/\1/p' "$root/apps/desktop/package.json" | head -1)"
    [[ "$tauri" == "$version" ]] && ok "tauri.conf.json version $tauri" || bad "tauri.conf.json is $tauri, Cargo workspace is $version"
    [[ "$pkg" == "$version" ]] && ok "apps/desktop/package.json version $pkg" || bad "package.json is $pkg, Cargo workspace is $version"
    if [[ -f "${common_files[1]}" ]]; then
        if grep -q "<release version=\"$version\"" "${common_files[1]}"; then ok "metainfo has release $version"
        else bad "metainfo <releases> lacks version $version"; fi
    fi

    # Tools, when installed.
    if [[ -f "${common_files[1]}" ]]; then
        if command -v appstreamcli >/dev/null; then
            if appstreamcli validate --no-net "${common_files[1]}"; then ok "appstreamcli validate"
            else bad "appstreamcli validate"; fi
        else skip "appstreamcli not installed"; fi
    else skip "appstreamcli validate (metainfo not delivered yet)"; fi
    if command -v flatpak-builder >/dev/null; then
        if (( pending )); then skip "flatpak-builder --show-manifest (packaging/common not delivered yet: its source paths do not resolve)"
        elif flatpak-builder --show-manifest "$manifest" >/dev/null; then ok "flatpak-builder --show-manifest"
        else bad "flatpak-builder --show-manifest"; fi
    else skip "flatpak-builder not installed"; fi
    command -v desktop-file-validate >/dev/null && [[ -f "${common_files[0]}" ]] \
        && { desktop-file-validate "${common_files[0]}" && ok "desktop-file-validate" || bad "desktop-file-validate"; }

    if (( fail )); then echo "check failed" >&2; exit 1; fi
    echo "check passed (version $version)"
}

need_tools() {
    for tool in flatpak flatpak-builder; do
        command -v "$tool" >/dev/null || { echo "error: $tool is needed (for example: sudo pacman -S $tool)" >&2; exit 1; }
    done
}

run_builder() { # manifest
    mkdir -p "$out"
    flatpak --user remote-add --if-not-exists flathub "$flathub"
    echo "==> flatpak-builder"
    flatpak-builder --user --install-deps-from=flathub --force-clean --disable-rofiles-fuse \
        --state-dir="$out/state" --repo="$out/repo" --default-branch=stable "$out/app" "$1"
    echo "==> bundle"
    rm -f "$bundle"
    flatpak build-bundle --runtime-repo="$flathub" "$out/repo" "$bundle" "$app_id" stable
    for leak in "$HOME" "$root"; do
        if grep -r -a -l -F "$leak" "$out/app/files" >/dev/null 2>&1; then
            echo "error: the bundle contains the build machine's path $leak:" >&2
            grep -r -a -l -F "$leak" "$out/app/files" | head -5 >&2
            echo "(release binaries embed source paths unless built with --remap-path-prefix)" >&2
            exit 1
        fi
    done
    echo
    echo "done: $bundle ($(du -h "$bundle" | cut -f1))"
    echo "install: flatpak install --user $(basename "$bundle")"
}

require_common() {
    for f in "${common_files[@]}"; do
        [[ -f "$f" ]] || { echo "error: missing ${f#"$root"/} (packaging/common)" >&2; exit 1; }
    done
    compgen -G "$common/icons/hicolor/*/apps/$app_id.png" >/dev/null \
        || { echo "error: no icons in packaging/common/icons/hicolor" >&2; exit 1; }
}

case "$mode" in
    check) check ;;
    generate)
        # flatpak-cargo-generator.py and flatpak-node-generator come from
        # https://github.com/flatpak/flatpak-builder-tools (pipx install ./node for the second).
        gen_cargo="$(command -v flatpak-cargo-generator flatpak-cargo-generator.py 2>/dev/null | head -1 || true)"
        gen_node="$(command -v flatpak-node-generator 2>/dev/null || true)"
        [[ -n "$gen_cargo" && -n "$gen_node" ]] || {
            echo "error: flatpak-cargo-generator(.py) and flatpak-node-generator are needed (flatpak-builder-tools)" >&2; exit 1; }
        "$gen_cargo" "$root/Cargo.lock" -o "$here/cargo-sources.json"
        (cd "$root" && "$gen_node" --output "$here/node-sources.json" npm package-lock.json)
        echo "wrote $here/cargo-sources.json and $here/node-sources.json"
        ;;
    source)
        need_tools; require_common
        for f in cargo-sources.json node-sources.json; do
            [[ -f "$here/$f" ]] || { echo "error: $f missing; run build.sh --generate-sources first" >&2; exit 1; }
        done
        run_builder "$manifest_src"
        ;;
    build)
        need_tools; require_common
        if [[ -z "$binary" ]]; then
            echo "==> frontend and release binary"
            (cd "$root" && npm ci && npm run build -w fgsa-desktop \
                && RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$root=. --remap-path-prefix=$HOME=~" \
                   cargo build --release -p fgsa-desktop --features custom-protocol)
            binary="$root/target/release/fgsa-desktop"
        fi
        [[ -x "$binary" ]] || { echo "error: $binary is not an executable file" >&2; exit 1; }
        mkdir -p "$out/stage"
        install -m755 "$binary" "$out/stage/fgsa-desktop"
        run_builder "$manifest"
        ;;
esac
