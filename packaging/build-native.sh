#!/bin/bash
# Invoked inside the requested distro container by the packaging workflow.
set -euo pipefail
kind=${1:?Expected Debian, Fedora or Arch target}
src=${2:?Expected vendored source archive}
out=${3:?Expected artifact directory}
case "$kind" in
    debian)
        export DEBIAN_FRONTEND=noninteractive
        printf '%s\n' 'deb http://deb.debian.org/debian trixie-backports main' \
            > /etc/apt/sources.list.d/trixie-backports.list
        apt-get update
        apt-get install -y --no-install-recommends build-essential debhelper desktop-file-utils libsdl3-dev pkgconf
        apt-get install -y --no-install-recommends -t trixie-backports cargo rustc
        ;;
    fedora) dnf install -y cargo rust gcc rpm-build cpio diffutils findutils gzip tar SDL3-devel desktop-file-utils pkgconf-pkg-config ;;
    arch) pacman -Syu --noconfirm --needed base-devel rust sdl3 desktop-file-utils pkgconf ;;
    *) printf 'Unknown package target: %s\n' "$kind" >&2; exit 2 ;;
esac
export CATTREE_NATIVE_ATRAC9=1
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
tar -xf "$src" -C "$work"
cd "$work"/cattree-*/
sh packaging/check-install.sh
case "$kind" in
    debian)
        cp -a packaging/debian debian
        dpkg-buildpackage -b -us -uc
        package=(../cattree_*_amd64.deb)
        dpkg-deb -x "${package[0]}" "$work/install"
        ;;
    fedora)
        rpmbuild -bb --define "_sourcedir $(dirname "$src")" --define "_rpmdir $work/rpms" \
            packaging/fedora/cattree.spec
        package=("$work"/rpms/x86_64/cattree-*.rpm)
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
        (cd "$work/makepkg"; runuser -u builder -- makepkg --noconfirm)
        package=("$work"/makepkg/cattree-*.pkg.tar.zst)
        mkdir "$work/install"
        bsdtar -xf "${package[0]}" -C "$work/install"
        ;;
esac
sh packaging/smoke.sh "$work/install/usr/bin/cattree"
test -x "$work/install/usr/bin/cattree-session"
test -f "$work/install/usr/share/wayland-sessions/cattree.desktop"
test -f "$work/install/usr/share/applications/cattree.desktop"
if [ "$kind" = arch ] && [ -r packaging/alpha-release ]; then
    alpha=$(cat packaging/alpha-release)
    asset=${package[0]##*/}
    cp -- "${package[0]}" "$out/${asset%-0.$alpha-x86_64.pkg.tar.zst}-alpha.$alpha-x86_64.pkg.tar.zst"
else
    cp -- "${package[0]}" "$out/"
fi
