#!/usr/bin/env bash
# Package the verified release assets as a signed pacman repository.
set -euo pipefail
[[ $# = 3 ]] || { echo "Usage: $0 RELEASE_TAG RELEASE_ASSETS OUTPUT_DIRECTORY" >&2; exit 2; }
tag=$1
assets=$(realpath "$2")
out=$(realpath -m "$3")
keyfile=$(realpath "$(dirname "$0")/cattree-repo.asc")
version_tag='^v([1-9][0-9]{3}\.(1[0-2]|[1-9])\.(0|[1-9][0-9]*))a([1-9][0-9]{0,5})$'
[[ "$tag" =~ $version_tag ]] || { echo "Not a CatTree alpha tag: $tag" >&2; exit 2; }
native_version="${BASH_REMATCH[1]}-0.${BASH_REMATCH[4]}"
prefix="cattree-${tag#v}"
repo=cattree-alpha
fingerprint=$(gpg --batch --with-colons --show-keys "$keyfile" | awk -F: '$1=="fpr" && !seen++ { print $10 }')
[[ "$fingerprint" =~ ^[A-F0-9]{40}$ ]]
gpg --batch --list-secret-keys "$fingerprint" >/dev/null

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$out/arch"
install -m 644 "$keyfile" "$out/cattree-repo.asc"
for arch in x86_64 aarch64; do
    if [[ "$arch" == x86_64 ]]; then assetarch=amd64; else assetarch=arm64; fi
    package="$prefix-arch.$assetarch.pkg.tar.zst"
    expected=$(awk -v name="$package" '$2==name { print $1 }' "$assets/SHA256SUMS")
    [[ "$expected" =~ ^[[:xdigit:]]{64}$ ]] || { echo "Invalid or missing checksum: $package" >&2; exit 1; }
    (cd "$assets"; printf '%s  %s\n' "$expected" "$package" | sha256sum -c --strict)

    dest="$out/arch/$arch"
    db="$scratch/$arch"
    mkdir -p "$dest" "$db"
    bsdtar -xOf "$assets/$package" .PKGINFO >"$db/PKGINFO"
    grep -Fxq 'pkgname = cattree' "$db/PKGINFO"
    grep -Fxq "pkgver = $native_version" "$db/PKGINFO"
    grep -Fxq "arch = $arch" "$db/PKGINFO"
    install -m 644 "$assets/$package" "$dest/$package"
    gpg --batch --local-user "$fingerprint" --detach-sign "$dest/$package"
    repo-add --sign --key "$fingerprint" "$db/$repo.db.tar.gz" "$dest/$package"
    for extension in db files; do
        install -m 644 "$db/$repo.$extension" "$dest/$repo.$extension"
        install -m 644 "$db/$repo.$extension.sig" "$dest/$repo.$extension.sig"
        gpg --batch --verify "$dest/$repo.$extension.sig" "$dest/$repo.$extension"
    done
    gpg --batch --verify "$dest/$package.sig" "$dest/$package"
    bsdtar -xOf "$dest/$repo.db" "cattree-$native_version/desc" | grep -Fx "$package"
done
printf '%s\n' "$tag" >"$out/version.txt"
cat >"$out/index.html" <<'HTML'
<!doctype html>
<html lang="en"><meta charset="utf-8"><title>CatTree Arch package repository</title>
<h1>CatTree Arch package repository</h1>
<p><a href="https://github.com/fonix232/CatTree/blob/main/packaging/pacman/README.md">Setup instructions</a> · <a href="cattree-repo.asc">Signing key</a> · <a href="version.txt">Published version</a></p>
HTML
