# Design

CatTree is meant to be used from a couch or desk. The selected title
drives the backdrop, music and visible actions. Mouse, keyboard and
controller share the same options. Launching does not leave a hidden
homescreen retaining textures, audio streams or controller handles.

## Library and profiles

An unpacked title is a folder with `eboot.bin`; an archive ends in
`.zar`. The normal scan is local and bounded. CatTree does not decompress
all archives at startup; it asks Kyty for selected archive metadata or
assets on demand. Local trophies are counts from the matching user and
title, not a trophy database or PSN sync.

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
It never edits the source or downloads cheats.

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

CatTree uses `pic0.png`, with DDS and `pic1` alternatives, and gives
`snd0.at9` a bounded one-pass preview. Set `title_music` or
`title_music_volume` (0–100, default 30) in configuration; **M** toggles
the current session. Missing, unsupported, or corrupt media does not
prevent play. Native ATRAC9 decoding is available via `native-atrac9`;
FFmpeg is optional for fallback and for builds without the feature.

The distro session uses standalone Gamescope. It neither changes the
system’s default session nor configures autologin. No nested desktop
starts by default. [Desktop switching notes](docs/desktop-switch.md)
cover exploration, not shipped features.
