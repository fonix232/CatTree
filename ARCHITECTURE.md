# Engine and integration notes

## Workspace and dependency direction

- **`cattree-core`**: shared launch, game and options types. It has no
  filesystem access, emulator process management or SDL dependency.
- **`cattree-kyty`**: config, library discovery, QSettings import, per-game
  persistence, argument assembly and title-media adapters. It depends on
  the core, not on the UI.
- **`cattree`**: SDL3 homescreen, CLI and process supervisor. It composes
  both crates, and owns controller, rendering and audio lifetimes.

Keep data formats near their adapters; there is no DI framework, service
locator or extra crate per feature. Cargo builds the launcher by default;
use `--workspace` for tests in all three crates.

## Decision: start with SDL3's 2D renderer

For a full-screen game rail, artwork, text, animated cards and a control center, use SDL3's GPU-accelerated 2D renderer through the Rust bindings. SDL also gives us windowing, hot-plugged gamepads, keyboard and mouse in one event loop. We can fake depth with scaling, layered textures, alpha, offsets and geometry. It is a lean starting point, not a measured win over every engine on the BC-250.

| Candidate | Fit for this project |
|---|---|
| [SDL3 Render](https://wiki.libsdl.org/SDL3/CategoryRender) + [Rust bindings](https://docs.rs/sdl3/0.23.0/sdl3/) | Best first baseline. Handles the required rendering and inputs without an entity system, Qt or browser. We write focus, navigation and animation. |
| [SDL_GPU](https://wiki.libsdl.org/SDL3/CategoryGPU), or [wgpu](https://wgpu.rs/) with windowing and input | Worth adding for custom shaders or real 3D. More setup, shader compilation/pipeline work, text and texture plumbing to own. Retain SDL input if we move to SDL_GPU. |
| [Macroquad/Miniquad](https://docs.rs/miniquad/latest/miniquad/) | Lean graphics, suitable for a prototype. Its documented Linux path is GL/GLES; verify windowing, Guide mapping and externally managed focus before choosing it for this project. SDL has the inputs together. |
| [Slint](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/) | Good for settings, forms and declarative transitions. Still requires controller-focus policy and Gamescope lifecycle work; the choice of render backend affects startup and memory. |
| [Bevy](https://bevy.org/learn/quick-start/getting-started/setup/) | A useful option if this becomes a 3D shell. ECS, asset pipeline and a larger general-purpose renderer are not requirements of the first milestone. |

The main memory decision is **process ownership**, not how quickly a library can drop a hidden window. Offload mode exits the UI process and leaves only the supervisor. In resident mode the UI prepares launch on a worker, starts Kyty as a child, and polls it while continuing to process SDL events. Regular desktops keep the homescreen window mapped; standalone Gamescope unmaps it before starting Kyty and shows it again afterward. The runner handle retains any temporary patch until Kyty exits. The launcher draws only when needed, retains cover textures for the visible rail, and bounds image decoding. A cancellable worker fills the visible titles and thumbnails without delaying the initial scan. The renderer uses a fixed content layout at uniform scale inside a drawable-sized backdrop; SDL maps pointer events into the content viewport. Consider a disk thumbnail cache or text atlas only if profiling warrants it.

### What to measure on the actual BC-250

- Cold/warm launch to first usable frame, and return-to-home latency after a title exits.
- Peak and idle PSS via Linux `/proc/<pid>/smaps_rollup`; compare the homescreen and the supervisor while a game runs. Do not equate RSS with unified GPU memory, or add the RSS of processes sharing libraries.
- Verify that offload mode leaves no homescreen process, and that resident standalone Gamescope leaves no visible homescreen surface during play. Check that Gamescope stays alive and the game gets focus at 3440×1440. Compare like for like where the SDL and emulator occupy the same Gamescope client backend.
- Record frame times for a cover-heavy scroll and input-to-focus latency. Test controller reconnects over USB and Bluetooth, Guide/Options ownership, a runner failure, and game exit with the in-game menu. Aim for a responsive first frame and steady 60 Hz during scroll rather than assuming renderer choice guarantees either.

## Kyty integration

- **Launch and return:** [MastaG launcher mode](https://github.com/MastaG/KytyPS5-Native/commit/c094f03b5332c9fd249e48bd26f73ed1eb41fc47) passes explicit emulator arguments and uses the launcher working directory. The [packaged wrapper](https://github.com/MastaG/bc250-emulators/blob/main/packages/kytyps5-native-git/kytyps5-native-wrapper.sh) stages it in the user's data directory. Do not substitute the plain Steam shortcut and assume saves or settings are identical. Read-only import derives launch arguments from the current saved Kyty settings; the dry run shows the selected INI and runner arguments. The packaged runner still owns any extra package defaults.
- **Trophies:** upstream [local format and metadata handling](https://github.com/MastaG/KytyPS5-Native/blob/main/src/common/trophies.cpp) separates the local unlock JSON from the title's trophy packages. v0 reads the former. Add a bounded read-only parser for locally owned title metadata to display descriptions, totals, locked/hidden states and grades; never alter Kyty's records.
- **In-game PS replacement:** [Kyty's existing menu handler](https://github.com/MastaG/KytyPS5-Native/blob/main/src/graphics/presentation/gameMenu.cpp) already consumes SDL Guide, Share+Options and F10 internally. A separate launcher cannot reliably replace that in stock Kyty. Preferred v1: keep this handler and Kyty-side input ownership. Restyle its existing ImGui presentation pass to match the new home control center, so Gamescope never changes focus. Share the layout and visual tokens, not the SDL renderer or a second GPU context. An opt-in, compositor-supported short-lived overlay with a versioned IPC handshake is an alternative only if it can actually obtain the needed focus and placement. Do not use a background evdev grab or a generic always-on-top Wayland window. Keep the stock menu as a fallback if a hook or overlay fails; close/return and pause semantics must remain Kyty's responsibility. Prototype Resume, monitoring, trophies and return-to-home first. Neither in-game design should depend on the external homescreen being resident.

These are separate milestones. The standalone UI does not require a fork or compositor changes; replacing the in-game menu would need Kyty cooperation and target-hardware testing.

### In-process title music

Enable `cargo build --release --features native-atrac9` on Rust 1.94 or
newer. The [pure Rust decoder](https://crates.io/crates/atrac9) reads typical
48 kHz mono/stereo `snd0.at9` previews in the existing media worker, without
starting FFmpeg. It checks RIFF lengths and format, trims encoder delay and
padding, and bounds output to 45 seconds. The worker can cancel between
superframes; the UI and its audio stream still unload before Kyty starts.
Archive extraction can still invoke Kyty's archive reader.

Builds without the feature, plus unsupported streams or native decode
failures, use the existing optional FFmpeg command. The distro recipes
keep this opt-in so they can use the older supported build toolchain. The
new feature does not require FFmpeg libraries. Debian 13 stable's original
Rust is older than 1.94; use a sufficiently recent backport or toolchain for
this feature.

Validation uses local test input, not redistributed title assets. Set
`CATTREE_MEDIA_TEST_SAMPLE` to a supported AT9 file and optionally
`CATTREE_MEDIA_TEST_REFERENCE_PCM` to gapless, stereo 48 kHz S16LE output
capped at 45 seconds. The [LibAtrac9 C reference](https://github.com/Thealexbarney/LibAtrac9)
matched the preview output sample-for-sample; FFmpeg 7.1.5 was not a
bit-exact reference for the tested homebrew titles and dropped frames on
one of them. Tests use SDL's dummy audio driver; physical sound and controls
under Gamescope remain to be tested on the BC-250.

### Control Center: controller power (after per-game settings and patches)

Read the already-open active gamepad through
[`SDL_GetGamepadPowerInfo`](https://wiki.libsdl.org/SDL3/SDL_GetGamepadPowerInfo).
Show charging or charged when known, and percentage only when SDL supplies a
valid battery estimate. Do not treat an unknown state with value zero as an
empty battery. Do not enable enhanced HID reports or open another device
handle just for the badge. Verify USB, Bluetooth, reconnect, unavailable
readings, and release/reacquire across game launch.
