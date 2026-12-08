# Design

CatTree is meant to be used from a couch or desk. The selected title
drives the backdrop, music and visible actions. Mouse, keyboard and
controller share the same options. Launching does not leave a hidden
homescreen retaining textures, audio streams or controller handles.

## Library and profiles

An unpacked title is a folder with `eboot.bin`; an archive ends in
`.zar`. The normal scan is local and bounded. CatTree does not decompress
all archives at startup. A background job asks Kyty for the library’s
visible archive titles and cover art, with the selected title first. The
backdrop and music come from the selected game only. Trophies combine local
game metadata with the matching Kyty user’s unlock records. When metadata
is missing, CatTree shows recorded unlock IDs instead. Archive trophy sets
without local progress can be missing; there is no PSN sync.

The launched command is built in this order:

1. Import the matching Kyty per-game profile, or its global profile.
2. Append CatTree’s configured `game_args` and title-specific `args`.
3. Apply the saved per-install Options or the temporary Play Once draft.

`Inherit` means don’t override the arguments from steps 1 and 2. Settings
that the installed package runner adds internally are outside CatTree’s
control. Run `cattree --show-launch-args /games/PPSA12345` for a dry check.
A path labelled `preview-…` represents a temporary cheat file that is only
written on actual launch. CatTree only edits a derived copy when local
cheat metadata matches the game title, installed version and executable.
It never edits the source or downloads cheats. Options, Mods and Cheats
share a draft. To add cheats without replacing existing mods, use **Keep
other cheats** in Kyty’s importer. A mod removed from Kyty’s file must be
reimported there.

By default CatTree looks for `Kyty.ini` in
`~/.local/share/KytyPS5-Native/package` and then `~/.config/Kyty` (or the
equivalent XDG locations). `kyty_settings_path` and `kyty_launcher_dir`
override those locations; `import_kyty_settings: false` disables imports.
The default runner needs `--launcher` support. For an emulator without
that runner, set `launch_mode: "direct"`, `emulator` and any required
`runtime_dir`. Set `trophy_root` to the folder containing `_Trophies`.
Options are stored by canonical game path in `$XDG_CONFIG_HOME/cattree/games`
by default. Fix an unreadable profile by opening Options and choosing
Reset or Save deliberately; the file is not silently overwritten.

## Media and session

CatTree uses `icon0.png` or `icon0.dds` for covers. The backdrop uses
`pic0.png`, with DDS and `pic1` alternatives. Artwork fills the window
without stretching tiles. `snd0.at9` gets a bounded one-pass preview. Set `title_music` or
`title_music_volume` (0–100, default 30) in configuration; **M** toggles
the current session. Missing, unsupported, or corrupt media does not
prevent play. Native ATRAC9 decoding is available via `native-atrac9`;
FFmpeg is optional for fallback and for builds without the feature.
Normal focus changes do not interrupt title music. CatTree pauses its
title preview when launching Kyty and resumes it when the game exits.
Text is rasterized at the
current drawable scale while the UI retains its logical geometry.

The distro session uses standalone Gamescope. It neither changes the
system’s default session nor configures autologin. No nested desktop
starts by default. Menu offloading is configurable via `offload_menu`:
`null` (default) keeps CatTree resident on a regular desktop and offloads
it in the packaged Gamescope session; `true` always offloads and `false`
always keeps it resident. In resident Gamescope mode the window is hidden
during play; it is not an in-game overlay. [Desktop switching notes](docs/desktop-switch.md)
cover exploration, not shipped features.

## Homescreen input

Input Settings stores mappings in `$XDG_CONFIG_HOME/cattree/bindings.json`
(or `~/.config/cattree/bindings.json`). Changes apply immediately after
saving; reset a binding or use **Restore all defaults** for recovery. Escape
and primary click always remain usable. Binding capture uses the selected
device and does not also invoke the recorded action. Left stick and wheel
remain alternate navigation controls; the setup edits buttons, not axes.

The game shelf and action row share directional focus. Select opens the
focused entry; Back restores focus to that entry. Screens do not have
dedicated hotkeys. The last deliberately used controller supplies prompts;
if none is present, CatTree shows keyboard controls. Nintendo-style pads default to the physical
A for Select and B for Back, unless those controller actions are remapped.
SDL can report estimated battery percentage and whether it is charging, full,
or discharging. The top-right indicator shows available power data beside the
local clock. Missing data is shown as unreported, not as zero. CatTree does
not force enhanced HID mode. These settings do not change Kyty guest controls.
