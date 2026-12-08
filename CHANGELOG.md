# Changelog

Versions use `YEAR.MONTH.PATCH`. The `.0` release starts a monthly
feature line; subsequent versions on that line are for bug fixes only.

## 2026.12.0-alpha.2

- Keep the vendored Rust files intact during Debian package cleanup.

## 2026.12.0-alpha.1 (build only, not published)

- Qt-free Linux homescreen for KytyPS5-Native, navigable by controller,
  keyboard or mouse.
- Folder and archive library, selected-game backgrounds and music, and
  local trophy counts.
- Read-only Kyty settings import, per-game Options and version-matched
  local cheat switches, with Play Once and Reset.
- Native ATRAC9 decoding in release builds, with optional FFmpeg fallback.
- AppImage and Debian, Fedora and Arch packaging. Distro packages add a
  standalone Gamescope login session.
