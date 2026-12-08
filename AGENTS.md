# Working on CatTree

- Keep the dependency direction in [ARCHITECTURE.md](ARCHITECTURE.md).
  Prefer small functions and concrete adapters; don’t add an interface
  solely to wrap one implementation.
- Use `cargo fmt --all -- --check`, `cargo test --locked --workspace`
  and `cargo test --locked --workspace --features native-atrac9`. The last
  needs Rust 1.94+. SDL3 development files are required unless using the
  bundled SDL feature.
- Test launch argument changes through a fake runner and the command
  preview. Preserve raw argument boundaries, guard file sizes, and never
  overwrite game assets or the original Kyty profile and cheat file.
- Keep Gamescope optional for desktop use. Build and stage packages
  without installing on a developer’s live greeter.
- Don’t commit game binaries, firmware, copyrighted game assets,
  credentials, local saves or absolute home paths. Use `/games` in
  examples and note the provenance and license of all screenshots.
- Follow [release policy](docs/RELEASING.md). Keep feature work on main;
  monthly patch releases accept fixes only.
