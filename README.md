# CatTree

CatTree is a controller-first Linux homescreen for an existing
KytyPS5-Native installation. It scans unpacked games and `.zar` archives,
shows title artwork, music and local trophies, and lets you edit launch
settings and version-matched local cheats. It closes the homescreen
while a game runs and returns to the same game afterward. No Qt required.

![CatTree library with SuperTuxKart selected](docs/screenshots/home.webp)

## Install

Get the Linux x86-64 alpha build for your system from [Releases](https://github.com/fonix232/CatTree/releases). There is no stable release yet.
Install KytyPS5-Native separately.

| Build | Install and run |
| --- | --- |
| AppImage | `chmod +x CatTree-*.AppImage`, then run the AppImage from your desktop. |
| Debian 13 | `sudo apt install ./cattree_*.deb` |
| Fedora | `sudo dnf install ./cattree-*.rpm` |
| Arch / CachyOS | `sudo pacman -U ./cattree-*.pkg.tar.zst` |

Run `cattree` from your desktop, or select **CatTree** at the login screen
with a distro package to start a standalone session. The login session
needs Gamescope and XWayland installed; on Debian 13, Gamescope is in
trixie-backports **contrib**. The AppImage does not install a login entry.

## Play

CatTree looks in `~/Games/PS5` and the folders saved in Kyty’s launcher.
For other locations, copy [config.example.json](config.example.json) to
`~/.config/cattree/config.json` and edit `game_dirs`. CatTree imports
Kyty’s saved profile without starting Qt or editing `Kyty.ini`.

- **Play:** Cross / Enter, or click Play.
- **Options:** controller Options / Square, **O**, or click Options. Save
  per game, play once, or reset. Only matching local cheats can be edited.
- **Trophies:** Triangle / **T**. **Control Center:** PS / Tab on the
  homescreen. While playing, the PS button still belongs to Kyty.

![Per-game Options panel](docs/screenshots/options.webp)

[Configuration and design](DESIGN.md) · [Architecture](ARCHITECTURE.md) ·
[Packaging](packaging/README.md) · [Screenshot credits](docs/screenshots/README.md)

CatTree is [GPL-3.0-or-later](LICENSE). Third-party assets retain their
own [licenses](NOTICE.md).
