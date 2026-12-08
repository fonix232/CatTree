#!/bin/bash
# Invoked inside the requested distro container by the packaging workflow.
set -euo pipefail
kind=${1:?Expected Debian, Fedora or Arch target}
src=${2:?Expected vendored source archive}
out=${3:?Expected artifact directory}
src=$(realpath "$src")
out=$(realpath -m "$out")
mkdir -p "$out"
case "$(uname -m)" in
    x86_64) asset_arch=amd64; native_arch=x86_64 ;;
    aarch64) asset_arch=arm64; native_arch=aarch64 ;;
    *) printf 'Unsupported native architecture: %s\n' "$(uname -m)" >&2; exit 2 ;;
esac
case "$kind" in
    debian)
        export DEBIAN_FRONTEND=noninteractive
        printf '%s\n' 'deb http://deb.debian.org/debian trixie-backports main' \
            > /etc/apt/sources.list.d/trixie-backports.list
        apt-get update
        apt-get install -y --no-install-recommends build-essential debhelper desktop-file-utils libsdl3-dev pkgconf python3
        apt-get install -y --no-install-recommends -t trixie-backports cargo rustc
        ;;
    fedora) dnf install -y cargo rust gcc rpm-build cpio diffutils findutils gzip tar python3 SDL3-devel desktop-file-utils pkgconf-pkg-config ;;
    arch)
        pacman_download_flags=()
        if [ "$asset_arch" = arm64 ]; then
            ( . /etc/os-release; [ "${ID:-}" = archarm ] ) ||
                { echo 'ARM packages must be built on Arch Linux ARM, not another distro.' >&2; exit 2; }
            pacman-key --init
            pacman-key --populate archlinuxarm
            # Hosted Docker can reject pacman's nested Landlock ruleset.
            # Keep download-user and package-signature checks unchanged.
            if pacman -Q --disable-sandbox-filesystem pacman >/dev/null 2>&1; then
                pacman_download_flags+=(--disable-sandbox-filesystem)
            elif pacman -Q --disable-sandbox pacman >/dev/null 2>&1; then
                # Pacman 7.0 lacks the per-sandbox switches.
                pacman_download_flags+=(--disable-sandbox)
            fi
        fi
        pacman "${pacman_download_flags[@]}" -Syu --noconfirm --needed base-devel rust sdl3 desktop-file-utils pkgconf python
        ;;

    *) printf 'Unknown package target: %s\n' "$kind" >&2; exit 2 ;;
esac
export CATTREE_NATIVE_ATRAC9=1
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
tar -xf "$src" -C "$work"
cd "$work"/cattree-*/
label=$(sh packaging/version.sh label)
sh packaging/check-install.sh
shopt -s nullglob

case "$kind" in
    debian)
        cp -a packaging/debian debian
        dpkg-buildpackage -b -us -uc
        package=(../cattree_*_"$asset_arch".deb)
        [ "${#package[@]}" -eq 1 ]
        [ "$(dpkg-deb -f "${package[0]}" Architecture)" = "$asset_arch" ]
        filename="cattree-$label-debian-13.$asset_arch.deb"
        dpkg-deb -x "${package[0]}" "$work/install"
        ;;
    fedora)
        rpmbuild -bb --define "_sourcedir $(dirname "$src")" --define "_rpmdir $work/rpms" \
            packaging/fedora/cattree.spec
        package=("$work"/rpms/"$native_arch"/cattree-*.rpm)
        [ "${#package[@]}" -eq 1 ]
        [ "$(rpm -qp --qf '%{ARCH}' "${package[0]}")" = "$native_arch" ]
        filename="cattree-$label-fedora-45.$asset_arch.rpm"
        mkdir "$work/install"
        (cd "$work/install"; rpm2cpio "${package[0]}" | cpio -idm --quiet)
        ;;
    arch)
        # makepkg must never run as root; the release workspace is disposable.
        useradd --create-home builder
        mkdir "$work/makepkg"
        cp packaging/arch/PKGBUILD "$work/makepkg/"
        cp "$src" "$work/makepkg/"
        chown -R builder:builder "$work"
        # Arch Linux ARM defaults to xz; produce the same real zstd format on both targets.
        (cd "$work/makepkg"; runuser -u builder -- env PKGEXT=.pkg.tar.zst makepkg --noconfirm)
        package=("$work"/makepkg/cattree-*-"$native_arch".pkg.tar.zst)
        if [ "${#package[@]}" -ne 1 ]; then
            printf 'Expected one Arch %s zstd package; found %s.\n' "$native_arch" "${#package[@]}" >&2
            exit 1
        fi
        filename="cattree-$label-arch.$asset_arch.pkg.tar.zst"
        mkdir "$work/install"
        bsdtar -xf "${package[0]}" -C "$work/install"
        grep -Fqx "arch = $native_arch" "$work/install/.PKGINFO"
        ;;
esac
[ "$("$work/install/usr/bin/cattree" --version)" = "CatTree $label" ]
sh packaging/smoke.sh "$work/install/usr/bin/cattree"
test -x "$work/install/usr/bin/cattree-session"
test -f "$work/install/usr/share/wayland-sessions/cattree.desktop"
test -f "$work/install/usr/share/applications/cattree.desktop"
cmp packaging/appimage/cattree.svg "$work/install/usr/share/icons/hicolor/scalable/apps/cattree.svg"
cp -- "${package[0]}" "$out/$filename"
