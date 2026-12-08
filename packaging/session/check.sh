#!/bin/sh
# Validate the unprivileged launch contract without a compositor or greeter.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT HUP INT TERM
for tool in cattree Xwayland; do
    printf '#!/bin/sh\nexit 0\n' > "$tmp/$tool"
done
cat > "$tmp/gamescope" <<'INNER'
#!/bin/sh
printf '%s\n' "$@"
INNER
chmod 755 "$tmp/cattree" "$tmp/Xwayland" "$tmp/gamescope"
PATH="$tmp:$PATH" CATTREE_SESSION_SIZE=3440x1440 CATTREE_FORCE_COMPOSITION=1 \
    "$dir/cattree-session" > "$tmp/actual"
printf '%s\n' --backend drm --force-windows-fullscreen --force-composition -w 3440 -h 1440 \
    -- env SDL_VIDEODRIVER=x11 SDL_VIDEO_DRIVER=x11 CATTREE_STANDALONE_GAMESCOPE=1 cattree --fullscreen > "$tmp/expected"
diff -u "$tmp/expected" "$tmp/actual"
if PATH="$tmp:$PATH" CATTREE_SESSION_SIZE=3440x1440x1 "$dir/cattree-session" >/dev/null 2>&1; then
    echo 'Malformed dimensions were accepted' >&2; exit 1
fi
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$dir/cattree.desktop"
fi
