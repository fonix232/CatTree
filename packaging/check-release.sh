#!/bin/sh
# Run after fetching all branches and tags. Stable publication is not enabled.
set -eu
tag=${1:?Expected an alpha version tag}
version=$(sh packaging/version.sh check)
case "$tag" in
    "v${version}a"*) number=${tag#"v${version}a"} ;;
    *) echo "Expected v${version}aN; stable publication is disabled." >&2; exit 1 ;;
esac
case "$number" in
    ''|0*|*[!0-9]*|???????*)
        echo 'Invalid alpha number.' >&2
        exit 1
        ;;
esac
commit=$(git rev-parse "refs/tags/$tag^{commit}")
if ! git rev-list --first-parent refs/remotes/origin/main | grep -Fx "$commit" > /dev/null; then
    echo "Tag $tag must be on main's first-parent history." >&2
    exit 1
fi
if [ "$number" != 1 ]; then
    previous="refs/tags/v${version}a$((number - 1))"
    prior_commit=$(git rev-parse "$previous^{commit}")
    # For alpha 3 only, accept the rewritten alpha 2 commit as the parent
    # anchor. The published tag still points to the original commit.
    if [ "$tag" = v2026.12.0a3 ] &&
        [ "$prior_commit" = 7b584c1c92e9cc872c39b7cdd4f01252b01310a3 ]; then
        rewritten=876159dc94ee597ec19b31688ced04915c855658
        if [ "$(git rev-parse "$prior_commit^{tree}")" = "$(git rev-parse "$rewritten^{tree}")" ]; then
            prior_commit=$rewritten
        fi
    fi
    if [ "$prior_commit" = "$commit" ] ||
        ! git rev-list --first-parent "$commit" | grep -Fx "$prior_commit" > /dev/null; then
        echo "Expected $previous to be on the preceding history." >&2
        exit 1
    fi
fi
printf '%s\n' "$number"
