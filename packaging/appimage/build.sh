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
# Pin official release asset hashes for each native executable architecture.
case "$(uname -m)" in
    x86_64)
        native_arch=x86_64; asset_arch=amd64
        tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
        runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
        ;;
    aarch64)
        native_arch=aarch64; asset_arch=arm64
        tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
        runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
        ;;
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
verified_download() {
    curl --fail --silent --show-error --location --retry 3 --max-time 90 --output "$2" "$1"
    printf '%s  %s\n' "$3" "$2" | sha256sum --check --status
}
verified_download "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$native_arch.AppImage" "$temp/tool" "$tool_sha"
verified_download "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$native_arch" "$temp/runtime" "$runtime_sha"
chmod +x "$temp/tool"
image="$out/cattree-$label.$asset_arch.AppImage"
ARCH="$native_arch" "$temp/tool" --appimage-extract-and-run --runtime-file "$temp/runtime" "$app" "$image"
[ "$(APPIMAGE_EXTRACT_AND_RUN=1 "$image" --version)" = "CatTree $label" ]
APPIMAGE_EXTRACT_AND_RUN=1 sh packaging/smoke.sh "$image"
