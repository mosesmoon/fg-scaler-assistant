#!/bin/sh
# FG-Scaler Assistant @VERSION@: single-file installer for x86_64 Linux.
# FG-Scaler 助手 @VERSION@：x86_64 Linux 單一檔案安裝程式。
#
# Installs for the current user only (no root, no FUSE):
#   program   PREFIX/opt/fg-scaler-assistant
#   command   PREFIX/bin/fg-scaler-assistant
#   menu      PREFIX/share/applications and PREFIX/share/icons/hicolor
# PREFIX is ~/.local unless --prefix is given.
#
#   sh FG-Scaler_Assistant-@VERSION@-x86_64.bin               install or upgrade
#   sh FG-Scaler_Assistant-@VERSION@-x86_64.bin --uninstall   remove the program
#   sh FG-Scaler_Assistant-@VERSION@-x86_64.bin --self-test   check the file, change nothing
#   sh FG-Scaler_Assistant-@VERSION@-x86_64.bin --help
#
# The system WebKitGTK 4.1 is needed at run time; this installer never installs packages.
# This header is followed by a tar.gz payload; its SHA-256 is checked before anything is extracted.
set -eu

VERSION="@VERSION@"
PAYLOAD_SHA256="@PAYLOAD_SHA256@"
PAYLOAD_LINE=@PAYLOAD_LINE@
APP_ID="io.github.mosesmoon.FGScalerAssistant"
MARKER=".fgsa-installer"
self="$0"

action=install
prefix="${HOME:-}/.local"
prefix_given=no

say() { printf '%s\n' "$@"; }
die() { printf 'error: %s\n' "$@" >&2; exit 1; }

usage() {
    say "FG-Scaler Assistant $VERSION installer / FG-Scaler 助手 $VERSION 安裝程式" "" \
        "  sh $(basename "$self")                 install or upgrade / 安裝或升級" \
        "  sh $(basename "$self") --uninstall     remove the program, keep settings / 移除程式、保留設定" \
        "  sh $(basename "$self") --self-test     verify the file and the program, change nothing / 自我檢查" \
        "  --prefix DIR   install under DIR instead of ~/.local (program in DIR/opt, command in DIR/bin," \
        "                 menu entry and icons in DIR/share) / 安裝到 DIR" \
        "  -h, --help     this text / 顯示說明" "" \
        "Needs the system WebKitGTK 4.1; nothing is installed for you. / 需要系統的 WebKitGTK 4.1，安裝程式不會代為安裝。"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --uninstall) action=uninstall ;;
        --self-test) action=selftest ;;
        --prefix)
            [ $# -ge 2 ] || die "--prefix needs a directory"
            prefix="$2"; prefix_given=yes; shift ;;
        --prefix=*) prefix="${1#--prefix=}"; prefix_given=yes ;;
        -h | --help) usage; exit 0 ;;
        *) die "unknown option '$1' (see --help) / 不明的選項" ;;
    esac
    shift
done

[ -n "$prefix" ] || die "no home directory; give --prefix DIR"
case "$prefix" in /*) ;; *) prefix="$(pwd)/$prefix" ;; esac
while [ "${prefix%/}" != "$prefix" ] && [ "$prefix" != "/" ]; do prefix="${prefix%/}"; done
[ "$prefix" != "/" ] || die "refusing to use / as the prefix"

opt_dir="$prefix/opt/fg-scaler-assistant"
bin_dir="$prefix/bin"
launcher="$bin_dir/fg-scaler-assistant"
apps_dir="$prefix/share/applications"
desktop="$apps_dir/$APP_ID.desktop"
icons_dir="$prefix/share/icons/hicolor"

config_home="${XDG_CONFIG_HOME:-${HOME:-~}/.config}"
data_home="${XDG_DATA_HOME:-${HOME:-~}/.local/share}"
cache_home="${XDG_CACHE_HOME:-${HOME:-~}/.cache}"

# A directory we may delete: one this installer made.
ours() { [ -f "$1/$MARKER" ]; }
# A file we may overwrite or delete: one this installer wrote.
ours_file() { [ -f "$1" ] && grep -q "fgsa-installer" "$1" 2>/dev/null; }

need_tools() {
    for tool in "$@"; do
        command -v "$tool" >/dev/null 2>&1 || die "'$tool' is needed but not installed / 缺少 $tool"
    done
}

sha256_of_stdin() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum | cut -d' ' -f1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 | cut -d' ' -f1
    else
        die "sha256sum is needed to verify the installer / 缺少 sha256sum"
    fi
}

payload() { tail -n +"$PAYLOAD_LINE" "$self"; }

verify_payload() {
    actual="$(payload | sha256_of_stdin)"
    [ "$actual" = "$PAYLOAD_SHA256" ] || die \
        "the installer file is damaged or incomplete (checksum mismatch); download it again." \
        "安裝檔已損毀或下載不完整（檢查碼不符），請重新下載。"
}

check_platform() {
    [ "$(uname -m)" = x86_64 ] || die "this installer is for x86_64 only / 此安裝程式只支援 x86_64"
    need_tools tar gzip tail cut sed grep mkdir mv cp rm chmod
}

# Looks for libwebkit2gtk-4.1; prints install hints and returns 1 when it is not found.
check_webkit() {
    found=no
    if command -v ldconfig >/dev/null 2>&1 && ldconfig -p 2>/dev/null | grep -q 'libwebkit2gtk-4\.1\.so\.0'; then
        found=yes
    elif [ -x /sbin/ldconfig ] && /sbin/ldconfig -p 2>/dev/null | grep -q 'libwebkit2gtk-4\.1\.so\.0'; then
        found=yes
    else
        for dir in /usr/lib /usr/lib64 /usr/lib/x86_64-linux-gnu /lib /lib64 /usr/local/lib; do
            if [ -e "$dir/libwebkit2gtk-4.1.so.0" ]; then found=yes; break; fi
        done
    fi
    [ "$found" = yes ] && return 0
    say "WebKitGTK 4.1 (libwebkit2gtk-4.1.so.0) was not found. FG-Scaler Assistant needs it to run." \
        "Install it with your package manager / 請用套件管理員安裝:" \
        "  Arch, Manjaro, SteamOS:      sudo pacman -S webkit2gtk-4.1" \
        "  Fedora, Nobara, Bazzite:     sudo dnf install webkit2gtk4.1" \
        "  Debian, Ubuntu, Mint:        sudo apt install libwebkit2gtk-4.1-0" \
        "(this installer does not install packages) / （此安裝程式不會安裝套件）"
    return 1
}

refresh_menus() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$apps_dir" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -f "$icons_dir/index.theme" ]; then
        gtk-update-icon-cache -q -t "$icons_dir" >/dev/null 2>&1 || true
    fi
}

where_user_data_is() {
    say "Your settings and downloads were kept / 你的設定與下載內容都已保留:" \
        "  $config_home/fg-scaler-assistant" \
        "  $data_home/fg-scaler-assistant" \
        "  $cache_home/fg-scaler-assistant" \
        "Delete those folders yourself if you want them gone. / 若要一併清除，請自行刪除上述資料夾。"
}

# ---------------------------------------------------------------- --uninstall
if [ "$action" = uninstall ]; then
    removed=no
    if [ -e "$opt_dir" ]; then
        ours "$opt_dir" || die "$opt_dir was not created by this installer; nothing removed." \
            "$opt_dir 不是這個安裝程式建立的，沒有移除任何檔案。"
        rm -rf "$opt_dir"
        removed=yes
    fi
    if ours_file "$launcher"; then rm -f "$launcher"; removed=yes; fi
    if ours_file "$desktop"; then rm -f "$desktop"; removed=yes; fi
    for f in "$icons_dir"/*/apps/"$APP_ID".png "$icons_dir"/*/apps/"$APP_ID".svg; do
        [ -f "$f" ] && rm -f "$f"
    done
    refresh_menus
    if [ "$removed" = yes ]; then
        say "FG-Scaler Assistant was removed from $prefix. / 已從 $prefix 移除 FG-Scaler 助手。"
        where_user_data_is
    else
        say "FG-Scaler Assistant is not installed in $prefix. / FG-Scaler 助手沒有安裝在 $prefix。"
    fi
    exit 0
fi

# ---------------------------------------------------------------- --self-test
if [ "$action" = selftest ]; then
    check_platform
    verify_payload
    say "ok: payload checksum matches"
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/fgsa-selftest.XXXXXX")" || die "cannot create a temporary directory"
    trap 'rm -rf "$tmp"' EXIT INT TERM
    payload | tar -xzf - -C "$tmp" || die "the payload cannot be extracted"
    say "ok: payload extracts"
    for f in program/fgsa-desktop program/7zzs share/applications/$APP_ID.desktop \
        share/icons/hicolor/256x256/apps/$APP_ID.png program/licenses/LICENSE; do
        [ -f "$tmp/$f" ] || die "the payload lacks $f"
    done
    [ -x "$tmp/program/fgsa-desktop" ] || die "program/fgsa-desktop is not executable"
    say "ok: expected files are present"
    # The app has no --version switch (it would open its window), so the binary is only inspected,
    # not started.
    if [ "$(head -c 4 "$tmp/program/fgsa-desktop" | od -An -c | tr -d ' ')" = '177ELF' ]; then
        say "ok: program/fgsa-desktop is an ELF executable (not started: it has no --version switch)"
    else
        die "program/fgsa-desktop is not an ELF executable"
    fi
    if command -v ldd >/dev/null 2>&1; then
        missing="$(ldd "$tmp/program/fgsa-desktop" 2>/dev/null | grep 'not found' || true)"
        if [ -n "$missing" ]; then
            say "warning: libraries this system lacks:" "$missing"
        else
            say "ok: every library the program links is present"
        fi
    fi
    if "$tmp/program/7zzs" i >/dev/null 2>&1; then
        say "ok: the bundled 7zzs runs"
    else
        die "the bundled 7zzs does not run on this system"
    fi
    check_webkit && say "ok: WebKitGTK 4.1 is installed"
    say "self-test finished; nothing was installed. / 自我檢查完成，沒有安裝任何東西。"
    exit 0
fi

# ---------------------------------------------------------------- install
check_platform
if [ "$(id -u)" -eq 0 ]; then
    say "Note: running as root; the program is installed for root only. / 注意：以 root 執行，只會安裝給 root。"
fi

[ -d "$prefix" ] || [ "$prefix_given" = no ] || say "creating $prefix"
if [ -e "$opt_dir" ] && ! ours "$opt_dir"; then
    die "$opt_dir already exists and was not created by this installer; use --prefix to choose another place." \
        "$opt_dir 已存在且不是這個安裝程式建立的，請用 --prefix 指定其他位置。"
fi
if [ -e "$launcher" ] && ! ours_file "$launcher"; then
    die "$launcher already exists and was not created by this installer; move it away or use --prefix." \
        "$launcher 已存在且不是這個安裝程式建立的。"
fi
if [ -e "$desktop" ] && ! ours_file "$desktop"; then
    die "$desktop already exists and was not created by this installer; move it away or use --prefix." \
        "$desktop 已存在且不是這個安裝程式建立的。"
fi

verify_payload
old_version=""
if ours "$opt_dir"; then old_version="$(sed -n 's/^version=//p' "$opt_dir/$MARKER" 2>/dev/null | head -n 1)"; fi
if [ -n "$old_version" ]; then
    say "Upgrading FG-Scaler Assistant $old_version -> $VERSION / 升級 $old_version -> $VERSION …"
else
    say "Installing FG-Scaler Assistant $VERSION into $prefix / 正在安裝 FG-Scaler 助手 $VERSION …"
fi

mkdir -p "$prefix/opt" "$bin_dir" "$apps_dir"
stage="$prefix/opt/.fg-scaler-assistant.staging.$$"
old="$prefix/opt/.fg-scaler-assistant.old.$$"
cleanup() { rm -rf "$stage" "$old"; }
trap cleanup EXIT INT TERM
rm -rf "$stage"
mkdir -p "$stage"
payload | tar -xzf - -C "$stage" || die "the payload cannot be extracted"
[ -x "$stage/program/fgsa-desktop" ] || die "the payload lacks the program"
printf 'version=%s\n' "$VERSION" > "$stage/program/$MARKER"

# Swap the new program in only after it is fully unpacked.
if [ -d "$opt_dir" ]; then
    mv "$opt_dir" "$old"
fi
if ! mv "$stage/program" "$opt_dir"; then
    [ -d "$old" ] && mv "$old" "$opt_dir"
    die "cannot move the program into place"
fi
rm -rf "$old"

# Icons.
for icon in "$stage"/share/icons/hicolor/*/apps/*; do
    [ -f "$icon" ] || continue
    rel="${icon#"$stage"/share/}"
    mkdir -p "$prefix/share/$(dirname "$rel")"
    cp "$icon" "$prefix/share/$rel"
done

# Launcher: finds the bundled 7-Zip unless the user set FGSA_7Z.
cat > "$launcher.new.$$" <<LAUNCHER
#!/bin/sh
# fgsa-installer: written by the FG-Scaler Assistant installer
if [ -z "\${FGSA_7Z:-}" ] && [ -x "$opt_dir/7zzs" ]; then
    FGSA_7Z="$opt_dir/7zzs"
    export FGSA_7Z
fi
exec "$opt_dir/fgsa-desktop" "\$@"
LAUNCHER
chmod 755 "$launcher.new.$$"
mv "$launcher.new.$$" "$launcher"

# Desktop entry: absolute Exec so the menu finds the launcher even when ~/.local/bin is not on PATH.
exec_path="$launcher"
case "$exec_path" in *\\* | *\"* | *\`* | *\$*) die "the prefix contains characters a desktop entry cannot quote" ;; esac
sed -e "s|^Exec=.*|Exec=\"$exec_path\"|" "$stage/share/applications/$APP_ID.desktop" > "$desktop.new.$$"
printf '# fgsa-installer\nX-FGSA-Installer=true\n' >> "$desktop.new.$$"
chmod 644 "$desktop.new.$$"
mv "$desktop.new.$$" "$desktop"

refresh_menus
trap - EXIT INT TERM
cleanup

say "Done. / 完成。" \
    "  program   $opt_dir" \
    "  command   $launcher" \
    "  menu      $desktop"
case ":${PATH:-}:" in
    *":$bin_dir:"*) ;;
    *) say "Note: $bin_dir is not on your PATH; start the app from the menu or run $launcher." ;;
esac
check_webkit || true
exit 0
