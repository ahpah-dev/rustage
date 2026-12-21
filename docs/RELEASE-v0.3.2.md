# Rustage v0.3.2 — stable release

Rustage v0.3.2 is a patch release that fixes the inspector sidebar layout bug reported after v0.3.0/v0.3.1. All v0.3.x features (UI customization, rich text system) are unchanged. The `.rustage` format remains version 1.

## Fixed

- **Inspector sidebar growing past its intended width and clipping its content when a text element was selected.** The v0.3.0 text inspector placed the font-size and line-spacing controls on a single shared row. Each labeled value row spans the full panel width (label on the left, value right-aligned), so the first control consumed the entire row and pushed the second past the panel edge. Because egui side panels persist their content-expanded width between frames, the inspector then grew a little wider every frame until it hit its 460px maximum — squeezing the canvas and clipping labels during the growth. Font size and line spacing now sit on separate rows like every other labeled value in the inspector, so the content fits the default 326px panel and the panel no longer grows.

## Verification

- Reproduced the bug live (panel measured growing 326px → 460px with content overflowing the panel edge), then verified the fix with in-app layout instrumentation: panel stays at 326px and all content fits inside the panel with a text element selected.
- Visually confirmed the inspector renders correctly with a text element selected.
- `cargo fmt --check` — clean
- `cargo clippy --all-targets -- -D warnings` — clean
- `cargo test` — 87/87 passing

Rustage is released under the Unlicense.
