#!/bin/sh
# Run after fetching all branches and tags. Stable publication is not enabled.
set -eu
tag=${1:?Expected an alpha version tag}
version=$(sh packaging/version.sh check)
case "$tag" in
    "v$version-alpha."*) number=${tag##*.} ;;
    *) echo "Expected v$version-alpha.N; stable publication is disabled." >&2; exit 1 ;;
esac
if ! printf '%s\n' "$number" | grep -Eq '^[1-9][0-9]{0,5}$' || [ "$tag" != "v$version-alpha.$number" ]; then
    echo 'Invalid alpha number.' >&2
    exit 1
fi
commit=$(git rev-parse "refs/tags/$tag^{commit}")
if ! git rev-list --first-parent refs/remotes/origin/main | grep -Fx "$commit" > /dev/null; then
    echo "Tag $tag must be on main's first-parent history." >&2
    exit 1
fi
if [ "$number" != 1 ]; then
    previous="refs/tags/v$version-alpha.$((number - 1))"
    prior_commit=$(git rev-parse "$previous^{commit}")
    if [ "$prior_commit" = "$commit" ] ||
        ! git rev-list --first-parent "$commit" | grep -Fx "$prior_commit" > /dev/null; then
        echo "Expected $previous to be on the preceding history." >&2
        exit 1
    fi
fi
printf '%s\n' "$number"
