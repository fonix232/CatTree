#!/bin/sh
# Build from the vendored release source; no FUSE mount or host installation required.
set -eu
[ "$#" -eq 1 ] || { echo "Usage: $0 OUTPUT_DIR" >&2; exit 2; }
out=$(realpath -m -- "$1")
cd "$(dirname "$0")/../.."
label=$(sh packaging/version.sh label)
if [ -r packaging/alpha-release ]; then
    CATTREE_ALPHA=$(cat packaging/alpha-release)
    export CATTREE_ALPHA
fi
case "$(uname -m)" in
    x86_64) native_arch=x86_64; asset_arch=amd64 ;;
    aarch64) native_arch=aarch64; asset_arch=arm64 ;;
    *) echo 'AppImage requires a native x86-64 or AArch64 build host.' >&2; exit 2 ;;
esac
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT HUP INT TERM
app="$temp/CatTree.AppDir"
mkdir -p "$app" "$out"
cargo build -p cattree --release --frozen --target-dir target --features native-atrac9,bundled-sdl
sh packaging/install.sh "$app" target/release/cattree
# An AppImage is a desktop application. A system package registers the login session.
rm -- "$app/usr/bin/cattree-session" "$app/usr/share/wayland-sessions/cattree.desktop"
ln -s usr/share/applications/cattree.desktop "$app/cattree.desktop"
ln -s usr/share/icons/hicolor/scalable/apps/cattree.svg "$app/cattree.svg"
ln -s cattree.svg "$app/.DirIcon"
cmp packaging/appimage/cattree.svg "$app/usr/share/icons/hicolor/scalable/apps/cattree.svg"
install -Dm755 packaging/appimage/AppRun "$app/AppRun"
install -Dm644 LICENSE "$app/usr/share/doc/cattree/LICENSE"
install -Dm644 assets/DejaVu-LICENSE.txt "$app/usr/share/doc/cattree/DejaVu-LICENSE.txt"
install -Dm644 vendor/sdl3-src*/SDL/LICENSE.txt "$app/usr/share/doc/cattree/SDL-LICENSE.txt"

# SDL is compiled into the executable; do not inject AppDir paths into external Kyty.
if ldd "$app/usr/bin/cattree" | grep -qi sdl; then
    echo 'AppImage CatTree was linked to system SDL.' >&2
    exit 1
fi
if [ -n "${CATTREE_APPIMAGE_TOOLS_DIR:-}" ]; then
    tools=$CATTREE_APPIMAGE_TOOLS_DIR
    sh packaging/appimage/tools.sh verify "$tools"
else
    tools=$temp/tools
    sh packaging/appimage/tools.sh fetch "$tools"
fi
image="$out/cattree-$label.$asset_arch.AppImage"
ARCH="$native_arch" "$tools/tool" --appimage-extract-and-run --runtime-file "$tools/runtime" "$app" "$image"
[ "$(APPIMAGE_EXTRACT_AND_RUN=1 "$image" --version)" = "CatTree $label" ]
APPIMAGE_EXTRACT_AND_RUN=1 sh packaging/smoke.sh "$image"
