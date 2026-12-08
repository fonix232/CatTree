#!/bin/sh
# Install only the three official components needed at build time.
set -eu
version=1.98.1
date=2026-09-03
case "$(uname -m)" in
    x86_64)
        arch=x86_64
        cargo_sha=ea1de9f9e23107d97ee2b41a72c552f34064a593da503789218387aee59f3ba4
        rustc_sha=e974f036b28565f37c0f3bd92ddefa809bee16c04f9dcf07b9ed96e05aaaf7c4
        std_sha=fa3ff450172a16c026944030230c5069947af93c728d9179971d44e5e0cfb561 ;;
    aarch64)
        arch=aarch64
        cargo_sha=c09425a7f300af148c0bdfded0e7d5f1fe7c075b2b9674e8935afa769297b2f6
        rustc_sha=89fb83041993b48816514815606f53a5264729b8b449671a6b291e6f0ae74f40
        std_sha=9bf796a6ec5b004813ebd0b650775a7c6a4f3aae97ad362ae294798dca4f3b23 ;;
    *) echo 'Unsupported native Rust builder architecture.' >&2; exit 2 ;;
esac
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT HUP INT TERM
cd "$work"
install_component() {
    artifact="$1-$version-$arch-unknown-linux-gnu"
    curl --fail --silent --show-error --location --retry 3 --max-time 300 \
        --output "$artifact.tar.xz" "https://static.rust-lang.org/dist/$date/$artifact.tar.xz"
    printf '%s  %s\n' "$2" "$artifact.tar.xz" | sha256sum --check
    tar -xJf "$artifact.tar.xz"
    sh "$artifact/install.sh" --prefix=/usr/local --disable-ldconfig
}
install_component rustc "$rustc_sha"
install_component rust-std "$std_sha"
install_component cargo "$cargo_sha"
rustc --version | grep -E "^rustc $version "
cargo --version | grep -E "^cargo $version "
