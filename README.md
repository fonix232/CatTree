# CatTree

CatTree is a controller-first Linux homescreen for an existing
KytyPS5-Native installation. It scans unpacked games and `.zar` archives,
shows title artwork, music and local trophies, and lets you edit launch
settings and version-matched local mods and cheats. It brings you back to
the homescreen after a game. No Qt required.

![CatTree library with SuperTuxKart selected](docs/screenshots/home.webp)

## Install

Get the Linux alpha build for your distro and architecture (`amd64` or
`arm64`) from [Releases](https://github.com/fonix232/CatTree/releases). There
is no stable release yet. Install a compatible KytyPS5-Native runner
separately; CatTree’s arm64 builds do not include an emulator.

| Build | Install and run |
| --- | --- |
| AppImage | `chmod +x cattree-*.AppImage`, then run the AppImage from your desktop. |
| Debian 13 | `sudo apt install ./cattree-*.deb` |
| Fedora 45 | `sudo dnf install ./cattree-*.rpm` |
| Arch / CachyOS (amd64), Arch Linux ARM (arm64) | `sudo pacman -U ./cattree-*.pkg.tar.zst` |

For automatic Arch/CachyOS updates, add the [signed CatTree package feed](packaging/pacman/README.md).

Run `cattree` from your desktop, or select **CatTree** at the login screen
with a distro package to start a standalone session. The login session
needs Gamescope and XWayland installed; on Debian 13, Gamescope is in
trixie-backports **contrib**. The AppImage does not install a login entry.

On a regular desktop, CatTree keeps its window open while Kyty runs.
Use your desktop’s window switcher to return to it; another game can only
start after the current one exits. The packaged Gamescope session normally
unloads the homescreen while the game runs and brings it back afterward.
Set `"offload_menu": false` in CatTree’s configuration to keep it resident
in Gamescope; its window is still hidden until the game exits. Set it to
`true` to unload on either mode, or `null` for automatic behavior.
For one launch, use `--keep-menu` or `--offload-menu`.

## Play

CatTree looks in `~/Games/PS5` and the folders saved in Kyty’s launcher.
For other locations, copy [config.example.json](config.example.json) to
`~/.config/cattree/config.json` and edit `game_dirs`. CatTree imports
Kyty’s saved profile without starting Qt or editing `Kyty.ini`.

Use the D-pad, left stick, or arrow keys to move. Move down from the
game shelf to **Play**, **Options**, **Trophies**, **Control Center**, and
**Input Settings**. Select an entry with Cross / Enter, or click it.
Back returns to the entry you opened.

- **Options** has separate Options, Mods and Cheats pages. Save applies the
  whole draft, or choose Play Once to try it without saving.
- The clock and active controller’s reported battery are in the top right.
- **Input Settings** remaps navigation, Select, Back and title music for
  CatTree only. While playing, the PS button still belongs to Kyty.

![Per-game Options panel](docs/screenshots/options.webp)

[View Input Settings](docs/screenshots/input-settings.webp)

[Configuration and design](DESIGN.md) · [Architecture](ARCHITECTURE.md) ·
[Packaging](packaging/README.md) · [Screenshot credits](docs/screenshots/README.md)

CatTree is [GPL-3.0-or-later](LICENSE). Third-party assets retain their
own [licenses](NOTICE.md).
