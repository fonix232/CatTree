#!/bin/sh
# Cargo metadata follows workspace inheritance and never inspects Cargo's cache.
set -eu
version=$(cargo metadata --no-deps --locked --format-version 1 | python3 -c '
import json, sys
versions = [p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "cattree"]
if len(versions) != 1:
    sys.exit("Expected exactly one cattree package in Cargo metadata")
print(versions[0])
'
)
case "$version" in
    ?*) ;;
    *) echo 'Could not resolve version.' >&2; exit 1 ;;
esac
case "${1:-}" in
    '') ;;
    label)
        if [ -f packaging/alpha-release ]; then
            alpha=$(cat packaging/alpha-release)
            case "$alpha" in
                ''|0*|*[!0-9]*|???????*)
                    echo 'Invalid alpha-release marker.' >&2
                    exit 1
                    ;;
            esac
            version="${version}a$alpha"
        fi
        ;;
    check)
        if ! printf '%s\n' "$version" | grep -Eq '^[1-9][0-9]{3}\.([1-9]|1[0-2])\.(0|[1-9][0-9]*)$'; then
            echo "Invalid year-month version: $version" >&2
            exit 1
        fi
        [ "$(sed -n '1s/^cattree (\([0-9.]*\)-[0-9][0-9]*) .*/\1/p' packaging/debian/changelog)" = "$version" ] &&
        [ "$(awk '$1=="Version:" {print $2}' packaging/fedora/cattree.spec)" = "$version" ] &&
        [ "$(sed -n 's/^pkgver=//p' packaging/arch/PKGBUILD)" = "$version" ] ||
            { echo "Cargo and distro package versions differ: $version" >&2; exit 1; }
        ;;
    *) echo 'Usage: version.sh [check|label]' >&2; exit 2 ;;
esac
printf '%s\n' "$version"
