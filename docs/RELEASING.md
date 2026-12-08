# Releasing CatTree

## First alpha

The first prerelease line is `2026.12.0-alpha.N`, cut from `main`. The
sequence starts at 1, including failed builds. Do not cut a stable tag
or a release branch for an alpha. Stable publication is not enabled.

1. Let CI pass. Optionally dispatch **CI** with **packages** checked to
   exercise the packaging jobs without tagging or publishing anything.
2. Tag the reviewed commit on `main` with
   `git tag -a v2026.12.0-alpha.1 -m 'CatTree 2026.12.0 alpha 1'`, then
   push that tag. Do not move published tags.
3. **Release** validates the version and first-parent history on `main`
   (and the preceding alpha for `alpha.2` and later). It builds x86-64 Debian
   13, Fedora 45, Arch/CachyOS, AppImage and corresponding vendored source
   artifacts. It publishes only after builds and smoke tests pass, as a
   GitHub prerelease, never the latest stable release.

The checked-in Cargo version remains `2026.12.0`. The alpha's AppImage and
source archive names carry `-alpha.N`. Debian uses `2026.12.0~alpha.N-1`;
Fedora uses a `0.alpha.N.1` release; Arch uses package release `0.N` and an
alpha-labelled download name. All three upgrade cleanly to the stable
packaging revision `1`. `SHA256SUMS` lists all published files.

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
