#!/bin/sh
# Called from the project root by the distro recipes, not an end-user installer.
set -eu
[ "$#" -eq 2 ] || { echo "Usage: $0 DESTDIR BINARY" >&2; exit 2; }
[ -n "$1" ] || { echo 'Refusing to install without a staging directory.' >&2; exit 2; }
dest=$(realpath -m -- "$1")
[ "$dest" != / ] || { echo 'Refusing to stage into the host root.' >&2; exit 2; }

stage() {
    path=$(realpath -m -- "$dest/$3")
    case "$path" in
        "$dest/"*) install -Dm"$1" -- "$2" "$path" ;;
        *) printf 'Refusing to stage outside DESTDIR: %s\n' "$3" >&2; exit 2 ;;
    esac
}
stage 755 "$2" usr/bin/cattree
stage 755 packaging/session/cattree-session usr/bin/cattree-session
stage 644 packaging/session/cattree.desktop usr/share/wayland-sessions/cattree.desktop
stage 644 packaging/appimage/cattree.desktop usr/share/applications/cattree.desktop
stage 644 packaging/appimage/cattree.svg usr/share/icons/hicolor/scalable/apps/cattree.svg

# Vendored inputs keep the dependency notices alongside redistributed binaries.
for dependency in vendor/*; do
    [ -d "$dependency" ] || continue
    for notice in "$dependency"/LICENSE* "$dependency"/COPYING* "$dependency"/NOTICE*; do
        [ -f "$notice" ] || continue
        stage 644 "$notice" "usr/share/doc/cattree/third-party/${dependency##*/}/${notice##*/}"
    done
done
