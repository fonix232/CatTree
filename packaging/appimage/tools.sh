#!/bin/sh
# Download or verify exactly the pinned upstream files for this native architecture.
set -eu
[ "$#" -eq 2 ] || { echo "Usage: $0 fetch|verify TOOL_DIRECTORY" >&2; exit 2; }
operation=$1
destination=$2
case "$(uname -m)" in
    x86_64)
        arch=x86_64
        tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
        runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
    aarch64)
        arch=aarch64
        tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
        runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
    *) echo 'Unsupported native AppImage tool architecture.' >&2; exit 2 ;;
esac
check() {
    printf '%s  %s\n' "$1" "$2" | sha256sum --check
}
case "$operation" in
    fetch)
        mkdir -p "$destination"
        curl --fail --silent --show-error --location --retry 3 --max-time 90 \
            --output "$destination/tool" "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage"
        curl --fail --silent --show-error --location --retry 3 --max-time 90 \
            --output "$destination/runtime" "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch"
        chmod +x "$destination/tool"
        ;;
    verify) ;;
    *) echo 'Expected fetch or verify.' >&2; exit 2 ;;
esac
check "$tool_sha" "$destination/tool"
check "$runtime_sha" "$destination/runtime"
test -x "$destination/tool"
