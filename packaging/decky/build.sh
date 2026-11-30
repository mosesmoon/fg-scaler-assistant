#!/usr/bin/env bash
# Builds the Decky Loader plugin of FG-Scaler Assistant: dist/decky/FG-Scaler-Assistant-Decky-<version>.zip
#
#   bash packaging/decky/build.sh             full build: frontend, release backend, 7-Zip, zip
#   bash packaging/decky/build.sh --no-7z     the same without bundling 7-Zip (no download)
#   bash packaging/decky/build.sh --check     only the checks that need no network and no release build
#
# The zip has one top folder, FG-Scaler-Assistant/, in the layout Decky's "Install plugin from ZIP" expects:
#   plugin.json  package.json  main.py  README.md  LICENSE  CREDITS.md
#   dist/index.js                  the Quick Access panel (npm run build -w fgsa-decky)
#   bin/fgsa-backend               the Rust backend (cargo build --release -p fgsa-backend)
#   bin/7zzs                       7-Zip's static build, from the manifest's `7zip` component, SHA-256 checked
#   licenses/                      7-Zip's licence and notice
# Every file gets the same modification time (SOURCE_DATE_EPOCH, default 2026-01-01) and the files are added in
# sorted order, so building twice from the same sources gives the same zip.
set -euo pipefail
export LC_ALL=C
export TZ=UTC # zip stores local times: keep the zip the same wherever it is built

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
app="$root/apps/decky"
name="FG-Scaler-Assistant"
out="$root/dist/decky"
stage="$out/$name"
epoch="${SOURCE_DATE_EPOCH:-1767225600}"

mode=full
bundle_7z=1
for arg in "$@"; do
    case "$arg" in
        --check) mode=check ;;
        --no-7z) bundle_7z=0 ;;
        -h | --help)
            sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d' | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "unknown option: $arg (see --help)" >&2
            exit 2
            ;;
    esac
done

die() {
    echo "error: $*" >&2
    exit 1
}
step() { echo "==> $*"; }
need() { command -v "$1" >/dev/null 2>&1 || die "$1 is needed but was not found"; }

need python3

# ---- checks that need neither the network nor a release build --------------------------------------------------

json_field() { # json_field <file> <dotted.path>  (prints nothing when the field is missing)
    python3 - "$1" "$2" <<'PY'
import json, sys
value = json.load(open(sys.argv[1], encoding="utf-8"))
for part in sys.argv[2].split("."):
    if not isinstance(value, dict) or part not in value:
        sys.exit(0)
    value = value[part]
print(value if not isinstance(value, (dict, list)) else json.dumps(value))
PY
}

check_files() {
    local missing=0 file
    for file in \
        "$app/plugin.json" "$app/package.json" "$app/main.py" "$app/decky.pyi" "$app/rollup.config.js" \
        "$app/tsconfig.json" "$app/README.md" "$app/src/index.tsx" "$app/tests/test_main.py" \
        "$root/LICENSE" "$root/CREDITS.md" "$root/manifest/manifest.json" "$root/Cargo.toml"; do
        if [[ ! -f "$file" ]]; then
            echo "missing: ${file#"$root"/}" >&2
            missing=1
        fi
    done
    [[ "$missing" == 0 ]] || die "required files are missing"
}

check_manifests() {
    local api_version flags
    [[ "$(json_field "$app/package.json" name)" == "fgsa-decky" ]] || die "apps/decky/package.json: the workspace name must be fgsa-decky"
    [[ -n "$(json_field "$app/package.json" scripts.build)" ]] || die "apps/decky/package.json: no build script"
    [[ -n "$(json_field "$app/plugin.json" name)" ]] || die "apps/decky/plugin.json: no name"
    [[ -n "$(json_field "$app/plugin.json" author)" ]] || die "apps/decky/plugin.json: no author"
    api_version="$(json_field "$app/plugin.json" api_version)"
    [[ "$api_version" == "1" ]] || die "apps/decky/plugin.json: api_version must be 1 (it is '$api_version')"
    flags="$(json_field "$app/plugin.json" flags)"
    [[ "$flags" == "[]" ]] || die "apps/decky/plugin.json: flags must be empty (the backend runs as the deck user, not root); it is $flags"
    python3 - "$root/package.json" <<'PY' || die "the root package.json does not list apps/* as workspaces"
import json, sys
workspaces = json.load(open(sys.argv[1], encoding="utf-8")).get("workspaces", [])
sys.exit(0 if "apps/*" in workspaces else 1)
PY
}

check_versions() {
    local pkg plugin cargo desktop
    pkg="$(json_field "$app/package.json" version)"
    plugin="$(json_field "$app/plugin.json" version)"
    cargo="$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\(.*\)".*/\1/p}' "$root/Cargo.toml" | head -n 1)"
    desktop="$(json_field "$root/apps/desktop/package.json" version 2>/dev/null || true)"
    [[ -n "$pkg" ]] || die "apps/decky/package.json has no version"
    [[ -n "$cargo" ]] || die "Cargo.toml has no [workspace.package] version"
    [[ "$pkg" == "$cargo" ]] || die "version mismatch: apps/decky/package.json is $pkg, the Cargo workspace (fgsa-backend) is $cargo"
    if [[ -n "$plugin" && "$plugin" != "$pkg" ]]; then
        die "version mismatch: apps/decky/plugin.json is $plugin, package.json is $pkg"
    fi
    if [[ -n "$desktop" && "$desktop" != "$pkg" ]]; then
        die "version mismatch: apps/desktop/package.json is $desktop, apps/decky/package.json is $pkg"
    fi
    version="$pkg"
}

check_python() {
    # Decky runs main.py on its own bundled Python (3.11 on SteamOS): it must at least parse everywhere.
    python3 - "$app/main.py" <<'PY' || die "apps/decky/main.py does not compile"
import ast, sys
path = sys.argv[1]
ast.parse(open(path, encoding="utf-8").read(), path)
PY
    local py version_text checked=0
    for py in python3.9 python3.10 python3.11; do
        command -v "$py" >/dev/null 2>&1 || continue
        version_text="$("$py" -c 'import sys; print("%d.%d" % sys.version_info[:2])')"
        "$py" -I -c 'import ast, sys; ast.parse(open(sys.argv[1], encoding="utf-8").read(), sys.argv[1])' "$app/main.py" ||
            die "apps/decky/main.py does not compile on Python $version_text (Decky's Python is older than 3.12)"
        echo "main.py compiles on Python $version_text"
        checked=1
    done
    [[ "$checked" == 1 ]] || echo "note: no Python 3.9 to 3.11 found; main.py was only checked with $(python3 -c 'import sys; print("%d.%d" % sys.version_info[:2])')"
    ast_feature_check
}

ast_feature_check() {
    # Syntax newer than 3.9 that Decky's Python could reject: a match statement or a PEP 604 / 695 construct in main.py.
    python3 - "$app/main.py" <<'PY' || die "apps/decky/main.py uses syntax that Python 3.9 cannot parse"
import ast, sys
path = sys.argv[1]
try:
    ast.parse(open(path, encoding="utf-8").read(), path, feature_version=(3, 9))
except SyntaxError as error:
    print(error, file=sys.stderr)
    sys.exit(1)
PY
}

check_manifest_7zip() {
    python3 - "$root/manifest/manifest.json" <<'PY' || die "manifest/manifest.json has no usable 7zip component (url, sha256 and the 7zzs member)"
import json, re, sys
component = json.load(open(sys.argv[1], encoding="utf-8"))["components"]["7zip"]
asset = component["assets"][0]
assert asset["url"].startswith("https://"), "url"
assert re.fullmatch(r"[0-9a-f]{64}", asset["sha256"]), "sha256"
assert "7zzs" in asset["members"], "members"
PY
}

# check_leaks <path>...: no build-machine paths inside what goes into the plugin
check_leaks() {
    local leak target found=0
    for leak in "$HOME" "$root" "${CARGO_HOME:-}" "${RUSTUP_HOME:-}" "$(pwd)"; do
        [[ -n "$leak" && "$leak" != "/" && ${#leak} -gt 5 ]] || continue
        for target in "$@"; do
            [[ -e "$target" ]] || continue
            if grep -r -a -l -F -- "$leak" "$target" >/dev/null 2>&1; then
                echo "build-machine path '$leak' is in:" >&2
                grep -r -a -l -F -- "$leak" "$target" | head -n 5 >&2
                found=1
            fi
        done
    done
    [[ "$found" == 0 ]] || die "the bundle contains paths of this machine"
}

run_checks() {
    step "checking the plugin's sources"
    check_files
    check_manifests
    check_versions
    check_python
    check_manifest_7zip
    # What would go into the bundle, as far as it exists without a build.
    check_leaks "$app/plugin.json" "$app/package.json" "$app/main.py" "$app/README.md" "$root/LICENSE" "$root/CREDITS.md"
    if [[ -f "$app/dist/index.js" ]]; then check_leaks "$app/dist/index.js"; fi
    echo "checks ok (version $version)"
}

version=""
run_checks
if [[ "$mode" == check ]]; then
    exit 0
fi

# ---- the full build ----------------------------------------------------------------------------------------------

need npm
need cargo
need zip
need tar
need sha256sum

step "building the panel (npm run build -w fgsa-decky)"
cd "$root"
if [[ ! -d node_modules ]]; then npm ci --no-audit --no-fund; fi
npm run build -w fgsa-decky
[[ -f "$app/dist/index.js" ]] || die "the panel build did not produce apps/decky/dist/index.js"

step "building fgsa-backend (release)"
# The binary must not carry this machine's paths (panic messages hold source paths): remap them and strip symbols.
# CARGO_ENCODED_RUSTFLAGS takes flags separated by 0x1f, so a path with spaces stays one flag.
sep=$'\x1f'
remap="--remap-path-prefix=${HOME}=~${sep}--remap-path-prefix=${root}=."
if [[ -n "${CARGO_HOME:-}" ]]; then remap="--remap-path-prefix=${CARGO_HOME}=/cargo${sep}${remap}"; fi
if [[ -n "${RUSTUP_HOME:-}" ]]; then remap="--remap-path-prefix=${RUSTUP_HOME}=/rustup${sep}${remap}"; fi
CARGO_ENCODED_RUSTFLAGS="$remap" CARGO_PROFILE_RELEASE_STRIP=symbols \
    cargo build --release -p fgsa-backend --manifest-path "$root/Cargo.toml"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
backend="$target_dir/release/fgsa-backend"
[[ -x "$backend" ]] || die "cargo did not produce $backend"
"$backend" --version

step "assembling $stage"
rm -rf "$stage"
mkdir -p "$stage/dist" "$stage/bin" "$stage/licenses"
cp "$app/plugin.json" "$app/package.json" "$app/main.py" "$app/README.md" "$stage/"
cp "$root/LICENSE" "$root/CREDITS.md" "$stage/"
cp "$app/dist/index.js" "$stage/dist/index.js"
cp "$backend" "$stage/bin/fgsa-backend"
chmod 755 "$stage/bin/fgsa-backend"
chmod 644 "$stage/plugin.json" "$stage/package.json" "$stage/main.py" "$stage/README.md" "$stage/LICENSE" "$stage/CREDITS.md" "$stage/dist/index.js"

if [[ "$bundle_7z" == 1 ]]; then
    step "adding 7-Zip (the manifest's 7zip component, SHA-256 checked)"
    mkdir -p "$out/cache"
    read -r seven_url seven_sha seven_name seven_version < <(python3 - "$root/manifest/manifest.json" <<'PY'
import json, sys
component = json.load(open(sys.argv[1], encoding="utf-8"))["components"]["7zip"]
asset = component["assets"][0]
print(asset["url"], asset["sha256"], asset["name"], component["version"])
PY
    )
    archive="$out/cache/$seven_name"
    if ! { [[ -f "$archive" ]] && echo "$seven_sha  $archive" | sha256sum -c --status; }; then
        need curl
        curl -fL --retry 3 --progress-bar -o "$archive" "$seven_url"
        echo "$seven_sha  $archive" | sha256sum -c --status || {
            rm -f "$archive"
            die "the SHA-256 of $seven_name does not match the manifest"
        }
    fi
    seven_tmp="$(mktemp -d)"
    trap 'rm -rf "$seven_tmp"' EXIT
    tar -xJf "$archive" -C "$seven_tmp" 7zzs License.txt readme.txt
    cp "$seven_tmp/7zzs" "$stage/bin/7zzs"
    chmod 755 "$stage/bin/7zzs"
    cp "$seven_tmp/License.txt" "$stage/licenses/7zip-License.txt"
    cp "$seven_tmp/readme.txt" "$stage/licenses/7zip-readme.txt"
    cat >"$stage/licenses/7zip-SOURCE.txt" <<SOURCE
bin/7zzs is the static Linux x64 build of 7-Zip $seven_version by Igor Pavlov, unchanged
(the manifest's 7zip component: $seven_url, SHA-256 $seven_sha).
Its licence is in 7zip-License.txt (GNU LGPL with the unRAR restriction, BSD 3-clause, BSD 2-clause).
FG-Scaler Assistant uses it only to unpack the OptiScaler release it downloads.
SOURCE
else
    echo "(--no-7z: bin/7zzs is not bundled; the backend then uses a 7-Zip found on the system)"
    rmdir "$stage/licenses"
fi

step "checking the bundle"
python3 -I -c 'import ast, sys; ast.parse(open(sys.argv[1], encoding="utf-8").read(), sys.argv[1], feature_version=(3, 9))' "$stage/main.py"
for file in plugin.json package.json main.py dist/index.js bin/fgsa-backend LICENSE CREDITS.md; do
    [[ -s "$stage/$file" ]] || die "the bundle has no $file"
done
find "$stage" -name '__pycache__' -prune -exec rm -rf {} +
check_leaks "$stage"

step "zipping"
zip_path="$out/$name-Decky-$version.zip"
rm -f "$zip_path"
find "$stage" -exec touch -h -d "@$epoch" {} +
(cd "$out" && find "$name" | sort | zip -X -q "$zip_path" -@)
unzip -tq "$zip_path" >/dev/null || die "the zip is damaged"

echo
echo "done: $zip_path ($(du -h "$zip_path" | cut -f1), sha256 $(sha256sum "$zip_path" | cut -d' ' -f1))"
