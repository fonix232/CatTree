# Release review: 2026.12.0-alpha.1

**What this repo does:** CatTree discovers a local PS5 game library,
imports settings, displays artwork and trophies, and assembles a Kyty
launch. The homescreen exits before the emulator starts. The audit
assumes one local user, one foreground game, and a library of hundreds
of titles.

The whole-tree audit and follow-up change review used
[Ponytail, Ponytail Audit and Ponytail Review](https://github.com/DietrichGebert/ponytail).
Scope: source and dependencies, filesystem inputs and outputs, media
cancellation, the supervisor/runner handoff, build recipes and publishing.

## Must fix, resolved

1. **Cancel could wait for a descendant’s open pipe**
   (`crates/cattree-kyty/src/title_media.rs`). A wrapper could finish while
   a background child held stdout, blocking Play or Quit. The capture now
   uses bounded, nonblocking pipes and cleans up the helper process group.
   Tests exercise a direct helper and a wrapper that leaves a pipe open.
2. **A bad profile prevented its own repair** (`library.rs`).
   Broken JSON used to block Open Options and Play. Options now opens
   with a warning. Only Save or Reset replaces the original file.
   The regression test checks recovery and that opening the menu does
   not rewrite the file.
3. **Options could remove another flag’s value** (`game_options.rs`).
   A value such as the username `--stretch` could be mistaken for an
   actual setting. Edits skip operands of known Kyty flags, with a
   regression for a dash-leading value. Unknown raw arguments remain a
   power-user option.
4. **Staging could escape its output directory** (`packaging/install.sh`).
   Root aliases and staging symlinks could bypass a literal-path test.
   Resolved paths must stay within a non-root staging directory; the
   installer smoke test covers the rejected paths.

## Should fix, resolved

5. **Cheat copies accumulated and stale switches were misleading.**
   A per-launch file now lasts only until the synchronous runner returns,
   including failed starts. A changed source is shown as paused instead
   of being silently re-enabled. Tests check cleanup and stale data.
6. **Saved switches depended on menu order.** Profiles now use named keys.
   There was no public release using the old array format; the Options
   recovery path lets users reset an old private-preview profile.
7. **Discovery repeated profile filesystem lookups.** Profile paths and
   roots are indexed once per scan. The directory walk has a global
   budget, in addition to its depth and library limits. The launch
   preview now reports the INI from the same read used for its arguments.
8. **AppImage library paths could affect Kyty.** The AppImage builds SDL
   into CatTree. Its wrapper does not alter the external emulator’s
   library search path.

## Dependency check

Compared the locked crate versions to the RustSec database snapshot
`35cac1c` (2026-12-08). No locked version matched the affected ranges
for a published vulnerability. RustSec flags `ttf-parser` as unmaintained;
it is a transitive dependency of the font renderer and CatTree only
passes it the bundled font, not arbitrary user-supplied fonts.

## Verification

Passed formatting, Clippy, workspace tests with and without native ATRAC9,
real ATRAC9 playback through SDL's dummy driver, and the headless render.
Actionlint, package staging, desktop entries, session arguments, and
tag-history checks passed. The vendored source built offline. A local
console-SDL AppImage packed and ran without FUSE; this is not a graphical
Ubuntu build or a substitute for the hosted package matrix.

**Verdict:** Local preflight passed. Run hosted graphical AppImage and
Debian, Fedora and Arch package jobs before publishing the alpha.

**Not checked:** Physical BC-250 input, audio and graphical login;
commercial game compatibility and cold Gamescope startup; publishing a
live GitHub release. No game dumps or hardware credentials were used.
