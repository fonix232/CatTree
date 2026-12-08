# Linux packaging

CatTree builds for x86-64 (`amd64`) and AArch64 (`arm64`) Linux as an
AppImage, a Debian 13 package, a Fedora 45 package, or an Arch package. The
x86-64 Arch package targets Arch/CachyOS; the AArch64 package targets true
Arch Linux ARM. The distro packages
install a normal desktop launcher and an optional **CatTree** graphical login
session. The AppImage is a desktop application and does not alter login
sessions. Kyty is installed separately.

The login entry starts standalone Gamescope on DRM. CatTree and Kyty share
its XWayland server. Install Gamescope and XWayland to use this session;
on Debian 13, Gamescope is in the official trixie-backports **contrib**
component. A display manager honoring `TryExec` hides the entry if Gamescope
is absent. CatTree does not change greeter defaults, start services, or
configure autologin. Choose **CatTree** from the session picker when ready.
The login entry marks standalone Gamescope mode so CatTree can hand off
fullscreen to Kyty. The default is to unload the menu here but keep it
open on a normal desktop. Set `"offload_menu": false` in
`~/.config/cattree/config.json` to retain it in both modes (it will be
hidden during play in the standalone session).

The default output mode is Gamescope's detected monitor mode.
`CATTREE_SESSION_SIZE=3440x1440` is an optional override;
`CATTREE_FORCE_COMPOSITION=1` is a layout/artifact diagnostic, not a
guaranteed hardware fix. For physical verification follow the smoke test
below.

## Build locally

Run `sh packaging/make-source.sh /path/to/build-inputs` with Python 3 and
Cargo. This creates the versioned, vendored source input shared by the
recipes. To reproduce an alpha input, pass its sequence number as the
second argument, e.g. `sh packaging/make-source.sh /path/to/build-inputs 1`.
The CLI and download filenames use `2026.12.0a1` for alpha 1. Native package
metadata uses each package manager’s prerelease ordering, so the eventual
stable version upgrades cleanly. Use recipes from inside the matching
vendored archive. Build with the target
distro's toolchain rather than unpacking a package for another distribution. Release builds use Rust 1.94+ and export
`CATTREE_NATIVE_ATRAC9=1` so supported title music plays without FFmpeg;
FFmpeg with ATRAC9 support is an optional fallback. Set the flag to `0` or
omit it for an FFmpeg-only build.

- **Debian 13:** install `build-essential debhelper pkgconf libsdl3-dev`
  and a matching Cargo/Rust pair from trixie-backports. Unpack the vendored
  source, copy `packaging/debian` to `debian`, and run
  `dpkg-buildpackage -b -us -uc`. Install the produced native package with `sudo apt install ./cattree_*.deb`.
- **Fedora 45:** install `rpm-build gcc rust cargo SDL3-devel pkgconf-pkg-config`.
  Run `rpmbuild -bb --define "_sourcedir /path/to/build-inputs" packaging/fedora/cattree.spec`.
  Install with `sudo dnf install ./cattree-*.rpm`.
- **Arch/CachyOS and Arch Linux ARM:** copy `packaging/arch/PKGBUILD` beside the vendored archive,
  install `base-devel rust sdl3 pkgconf`, and run `makepkg -s` as a normal user.
  Install with `sudo pacman -U ./cattree-*.pkg.tar.zst`. CI imports the
  signed [Arch Linux ARM root filesystem](https://archlinuxarm.org/platforms/armv8/generic)
  on a native AArch64 runner; it does not reuse an x86-64 Arch image.
- **AppImage:** on native Ubuntu 24.04 x86-64 or AArch64, install the
  build dependencies listed in [the builder Dockerfile](appimage/builder/Dockerfile).
  Unpack the vendored archive and run `sh packaging/appimage/build.sh /path/to/artifacts`.
  It statically links SDL3, verifies the pinned upstream tools, and smoke-tests
  the result without FUSE. This local path does not require a GHCR account.
  By default it fetches the pinned tools as needed; set
  `CATTREE_APPIMAGE_TOOLS_DIR` to a directory populated by
  `sh packaging/appimage/tools.sh fetch /path/to/tools` for an offline build.

## Prebuilt AppImage builder in CI

The one-time **Provision AppImage builder** workflow builds Ubuntu 24.04
containers on native amd64 and arm64 hosts. The image pins the base index,
Rust 1.98.1 binaries and AppImage tool/runtime checksums. It installs the
native compiler and SDL development libraries when provisioning the image,
not on every release. The finished CatTree application remains a separate
artifact. Neither the CatTree source nor release credentials enter the
builder image.

1. To bootstrap before this workflow exists on the default branch, push the
   `build/appimage-builder` branch with changes to the builder inputs. After
   merge, run **Provision AppImage builder** manually when dependencies need
   a refresh.
2. The workflow writes an image digest to its summary after checking both
   architecture manifests. The image is linked to this repository via its
   OCI source label; leave GHCR visibility private and make sure this
   repository has Actions read access to the package.
3. Set the checked-in `packaging/appimage/builder/index.digest` to the
   validated **index** `sha256:…` from the workflow, not an architecture
   digest and not a mutable tag. Run the ordinary CI package preflight on
   the branch before merging or tagging. Pinning the previous index again
   rolls back a builder refresh.

AppImage package jobs run the digest-pinned image natively and offline,
then repeat the headless smoke on the clean Ubuntu runner before uploading
and verifying the same files as before. Missing/invalid builder
pins fail rather than silently rebuilding dependencies or pulling a mutable
tag. This change does not alter distro package jobs or ordinary app packaging.

## Graphical login smoke test

On the target machine, select **CatTree** at the graphical greeter. Start
with the standalone session and no desktop running. At the monitor's normal
resolution and at 3440×1440 where available:

1. Move the mouse from the center toward both sides. Confirm one visible,
   moving pointer and hover selection at the pointed-to tile. Click two
   off-center targets (for example Trophies and Control Center), then confirm
   keyboard and controller navigation still work and the mouse can resume.
2. Click Play on a known-good title. Verify the game is in front and receives
   input; exit it and repeat the mouse and controller checks on the restored
   homescreen. Check that the cursor does not persist over the game.
3. Record invisible cursor, missing mouse events, offset click targets, and
   any stationary greeter stripe separately. The wrapper check does not
   exercise any of these.

The packaged baseline already uses XWayland for both CatTree and Kyty.
Before considering a native Wayland CatTree client, compare against that
baseline without changing Kyty's backend. If native Wayland delivers
motion/clicks but no visible pointer, try a CatTree-only drawn pointer using
[SDL's renderer coordinates](https://wiki.libsdl.org/SDL3/SDL_ConvertEventToRenderCoordinates)
for both drawing and hit testing. Suppress it on focus loss or when switching
to controller navigation; do not draw a second pointer over a working native
cursor. A drawn pointer cannot fix missing mouse events or a static stripe.

### Controller and auxiliary-button checks

Use a build that includes Input Settings and the controller power display;
the published `2026.12.0-alpha.2` predates both. Repeat these checks in
the standalone session before treating physical input as verified:

- Connect a DualSense over USB, verify Cross selects, then use a mouse
  without unplugging it. Controller hints should stay visible. Check
  Control Center for Charging, Full or Discharging if SDL reports it.
  Repeat over Bluetooth and disconnect all controllers to check keyboard
  hints return. Do not force enhanced controller reports for this test.
- A mouse auxiliary control can send a key like F14, F15 or F16 instead of
  a mouse-button event. Capture it on the Keyboard tab when CatTree
  identifies it as a key. Bind one to Game Options, verify it opens the
  panel exactly once, restart to verify persistence, and reset the binding.
- Launch and quit a game once; verify the same title is selected and
  confirm the controller, hints and mouse still work on return.
