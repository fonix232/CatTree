# Releasing CatTree

## First alpha

The first prerelease line is `2026.12.0aN`, cut from `main`. The
sequence starts at 1, including failed builds. Do not cut a stable tag
or a release branch for an alpha. Stable publication is not enabled.

1. Add a matching `## YEAR.MONTH.PATCHaN` section to `CHANGELOG.md`.
   Dispatch **CI** for the candidate commit with **packages** checked and
   **alpha** set to the candidate number. This runs the same package builds,
   exact filename gate and checksums as the tagged release, without
   publishing or reserving a tag.
2. After preflight passes, tag that reviewed commit on `main` with
   `git tag -a v2026.12.0a1 -m 'CatTree 2026.12.0 alpha 1'` and push the tag.
   Do not move published tags.
3. **Release** checks the version and first-parent history on `main`, and
   checks the preceding tag for `a2` and later. It publishes only when all
   builds and smoke tests pass, as a GitHub prerelease, not the latest
   stable release. Release notes come from the tagged changelog section.

The checked-in Cargo version remains `2026.12.0`; release filenames use
`2026.12.0aN`. Debian 13, Fedora 45, Arch, and AppImage packages are built on
native amd64 and arm64 runners. The Arch arm64 build uses Arch Linux ARM;
the amd64 package also targets CachyOS. Debian uses `2026.12.0~alpha.N-1`,
Fedora uses release `0.alpha.N.1`, and Arch uses package release `0.N`, so
all three upgrade to stable packaging revision `1`. The workflow requires
all eight packages and the vendored source; `SHA256SUMS` lists all nine
files.

## Stable release policy (for later)

CatTree uses `YEAR.MONTH.PATCH`. The first full release of a UTC calendar
month is `PATCH=0`; subsequent releases for that month are bug fixes only.
Months are unpadded for SemVer, e.g. January 2027 is `2027.1.0`.

- Merge features to `main`. Once stable releases are enabled, cut a fresh
  `release/YEAR.MONTH` from each month's intended feature commit.
- Fix bugs on `main`, then cherry-pick specific fixes to the applicable
  release branch (prefer `git cherry-pick -x`). Do not merge `main` or new
  features into an existing release branch. Reviewers enforce bug-fix scope.
- Update Cargo's workspace version and lockfile, Debian changelog, Fedora spec
  version, and Arch `pkgver` together. Reset distro packaging revision to
  `1` for a new upstream version; run `sh packaging/version.sh check`.

Protect `main`, eventual `release/*` branches, and `v*` tags in repository
settings where available. If a tagged build fails before publication, rerun
the workflow; if it needs a source fix, use a new tag.
