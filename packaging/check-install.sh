#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT HUP INT TERM
ln -s / "$tmp/root"
mkdir "$tmp/escape"
ln -s "$tmp" "$tmp/escape/usr"
for dir in '' / // /./ "$tmp/root" "$tmp/escape"; do
    if sh packaging/install.sh "$dir" /bin/true 2>/dev/null; then
        printf 'Unsafe staging path accepted: %s\n' "$dir" >&2
        exit 1
    fi
done
sh packaging/install.sh "$tmp/good" /bin/true
test -x "$tmp/good/usr/bin/cattree"
test -x "$tmp/good/usr/bin/cattree-session"
test -f "$tmp/good/usr/share/wayland-sessions/cattree.desktop"
test -f "$tmp/good/usr/share/applications/cattree.desktop"
if command -v desktop-file-validate > /dev/null; then
    desktop-file-validate "$tmp/good/usr/share/applications/cattree.desktop"
fi
