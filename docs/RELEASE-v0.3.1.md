# Rustage v0.3.1 — stable release

Rustage v0.3.1 is a patch release that fixes a display-scaling regression introduced in v0.3.0. All v0.3.0 features (UI customization, rich text system, cleaner text editing) are unchanged. The `.rustage` format remains version 1.

## Fixed

- **Sidebar/inspector squishing on HiDPI displays:** the v0.3.0 UI scale feature used `set_pixels_per_point()`, which replaced the operating system's display scaling entirely. On Windows displays scaled to 125–150%, the whole UI rendered at 100%, leaving fixed-width panels (slides sidebar, inspector) physically narrow with clipped content. The scale setting now uses `set_zoom_factor()`, which multiplies native scaling — at the default 1.0 the interface behaves exactly like v0.2, and the scale slider works as a relative zoom on top of the OS scaling.

## Verification

- `cargo fmt --check` — clean
- `cargo clippy --all-targets -- -D warnings` — clean
- `cargo test` — 87/87 passing
- Release binary smoke-tested (`demo` + `validate` commands)

Rustage is released under the Unlicense.
