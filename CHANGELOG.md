# Changelog

Versions use `YEAR.MONTH.PATCH`. The `.0` release starts a monthly
feature line; subsequent versions on that line are for bug fixes only.

## 2026.12.0a4

- Render controller and battery icons from vectors at the window’s pixel density.
- Keep the homescreen responsive while Kyty starts and runs on the desktop.
- Make homescreen unloading configurable. The standalone Gamescope session
  still unloads the menu by default. Use `--keep-menu` or `--offload-menu` to override.
- Build both AppImages in a pinned, prebuilt Ubuntu 24.04 environment.

## 2026.12.0a3

- Render text at the window’s pixel density, including after resizing, and keep
  title music playing when the window loses focus.
- Separate per-game Options, Mods and Cheats, and retain matching selections
  when the local Kyty patch list changes.
- Add controller button icons and a top-right clock and battery indicator.
- Show individual local trophies with names, grades, icons and unlock status
  when available. Fall back to recorded trophy IDs if metadata is missing.

## 2026.12.0a2

- Load embedded ZAR titles and cover art for visible games, and read DDS covers.
- Fit the backdrop and footer to resized windows without stretching the tiles.
- Fit long titles before the library counter.
- Resume title music after a resize or temporary window focus loss.

## 2026.12.0a1

- Qt-free Linux homescreen for KytyPS5-Native, with menu navigation by
  controller, keyboard or mouse.
- Controller hotplug, controller-specific prompts, and battery status
  and charge level when reported by the controller.
- In-app remapping for keyboard, mouse and controller.
- Folder and archive library, selected-game backgrounds and music, and
  local trophy counts.
- Read-only Kyty settings import, per-game Options and version-matched
  local cheats, with Play Once and Reset.
- Native ATRAC9 decoding, with optional FFmpeg fallback.
- Debian 13, Fedora 45, Arch and AppImage builds for amd64 and arm64.
  Distro packages add a standalone Gamescope login session.
