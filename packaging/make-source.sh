#!/bin/sh
# Make the local, vendored input used by the three offline distro builds.
set -eu
cd "$(dirname "$0")/.."
out=$(realpath -m "${1:-dist}")
version=$(sh packaging/version.sh check)
alpha=${2:-}
if [ -n "$alpha" ] && ! printf '%s\n' "$alpha" | grep -Eq '^[1-9][0-9]{0,5}$'; then
    echo 'Expected an alpha sequence number.' >&2
    exit 2
fi
[ -n "$version" ] || { echo 'Could not find project version.' >&2; exit 1; }
name="cattree-$version"
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT HUP INT TERM
mkdir -p "$stage/$name/.cargo" "$out"
cp -p Cargo.toml Cargo.lock ./*.md LICENSE config.example.json "$stage/$name/"
cp -a crates assets docs packaging .github "$stage/$name/"
archive=$name
if [ -n "$alpha" ]; then
    archive="$name-alpha.$alpha"
    recipes="$stage/$name/packaging"
    printf '%s\n' "$alpha" > "$recipes/alpha-release"
    # Debian's tilde, RPM's pre-stable release, and Arch's lower pkgrel
    # all upgrade cleanly to the unchanged stable versions.
    sed -i "1s/-1)/~alpha.$alpha-1)/" "$recipes/debian/changelog"
    sed -i -e "s/^Release: .*/Release:        0.alpha.$alpha.1%{?dist}/" \
        -e "s/^Source0: .*/Source0:        %{name}-%{version}-alpha.$alpha.tar.gz/" \
        "$recipes/fedora/cattree.spec"
    sed -i -e "s/^pkgrel=.*/pkgrel=0.$alpha/" \
        -e "s/\.tar\.gz\"/\-alpha.$alpha.tar.gz\"/" "$recipes/arch/PKGBUILD"
fi
# cargo vendor emits the source-replacement configuration; keep paths relative.
(cd "$stage/$name"; cargo vendor --locked vendor > .cargo/config.toml)
# Keep inputs consistent across local build hosts.
tar --sort=name --mtime="@${SOURCE_DATE_EPOCH:-0}" --owner=0 --group=0 --numeric-owner \
    -C "$stage" -cf - "$name" | gzip -n > "$out/$archive.tar.gz"
printf '%s\n' "$out/$archive.tar.gz"
