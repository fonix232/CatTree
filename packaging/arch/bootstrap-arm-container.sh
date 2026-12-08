#!/bin/bash
# Import the upstream Arch Linux ARM generic rootfs, not an unofficial OCI image.
set -euo pipefail
image=${1:?Expected the local image tag}
[[ "$(uname -m)" = aarch64 ]] || { echo 'Arch Linux ARM bootstrap requires a native AArch64 host.' >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
chmod 700 "$work"
# A single pinned key, exported from the official Arch Linux ARM keyring.
# https://archlinuxarm.org/about/package-signing
gpg --batch --homedir "$work" --dearmor -o "$work/alarm.gpg" "$here/archlinuxarm-builder.asc"
key=$(gpg --batch --homedir "$work" --with-colons --show-keys "$work/alarm.gpg" | awk -F: '$1=="fpr" && !seen++ {print $10}')
[[ "$key" = 68B3537F39A313B3E574D06777193F152BDBE6A6 ]] ||
    { echo 'Arch Linux ARM build key fingerprint does not match.' >&2; exit 1; }

rootfs=ArchLinuxARM-aarch64-latest.tar.gz
download() {
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
        --connect-timeout 15 --retry 2 --max-time "$3" --output "$2" "$1"
}
# The mirror and dispatcher are project-owned; detached signature remains mandatory.
verified=
for mirror in https://ca.us.mirror.archlinuxarm.org/os https://os.archlinuxarm.org/os; do
    if download "$mirror/$rootfs.sig" "$work/$rootfs.sig" 60 &&
       download "$mirror/$rootfs" "$work/$rootfs" 600 &&
       gpgv --homedir "$work" --keyring "$work/alarm.gpg" "$work/$rootfs.sig" "$work/$rootfs"; then
        verified=1
        break
    fi
done
[[ "$verified" = 1 ]] || { echo 'Could not download and verify the official Arch Linux ARM root filesystem.' >&2; exit 1; }
sha256sum "$work/$rootfs"
docker import --platform linux/arm64 "$work/$rootfs" "$image"
[[ "$(docker image inspect --format '{{.Architecture}}' "$image")" = arm64 ]]
