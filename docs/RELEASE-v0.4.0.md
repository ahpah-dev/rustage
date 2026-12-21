# Rustage v0.4.0 — stable release

Rustage v0.4.0 is a ground-up visual redesign of the editor, departing from the default egui dark look toward a professional, Linear/Raycast-style design language. The `.rustage` format remains version 1 (all new fields are defaulted, so older projects load unchanged).

## Professional redesign

- **System typefaces**: the UI now loads Segoe UI (regular + bold) and Consolas from Windows Fonts, with egui's bundled fonts as glyph fallbacks. A dedicated semi-bold font family powers headings, labels, and buttons — real font weight instead of color-only "strong" text.
- **Neutral near-black palette**: retuned from blue-tinted dark to neutral near-black surfaces (app `#09090B`, panels `#0F0F12`, surfaces `#17171C`) with hairline borders, brighter text (`#EDEDF0`), and one accent used sparingly.
- **Ghost buttons**: inactive buttons are now transparent with a hairline border, filling only on hover — the hallmark of modern pro tools.
- **Segmented mode control**: Editor / Present / Play is now a macOS-style segmented control in the toolbar instead of three separate buttons.
- **Micro-label section headers**: panel sections (Slides, Elements, Timeline, Inspector) use tracked uppercase semi-bold micro-labels.
- **Dot-grid canvas**: the canvas backdrop is now a Figma-style dot grid instead of line grid.
- **Pill primary button**: Export video is a rounded pill in the accent color with bold white text.
- **Element drop shadows**: rectangles and ellipses support an optional soft drop shadow (inspector checkbox), rendered in both the interactive canvas and the software video exporter. Demo platforms, player, crate, and motion cube ship with shadows enabled.
- **Neon selection**: selected elements get an accent-colored glow (layered strokes + glowing corner handles) instead of a flat outline.

## Customization

- **Opt-in aurora backdrop**: the animated aurora gradient from the previous iteration is now off by default and can be enabled in F1 Help → Settings ("Animated aurora background"), together with "Glass panels" translucency. The default look is clean and opaque.
- All existing theme settings (10 accents, corner styles, density, UI scale, light/dark) remain, now applied on top of the new design language.

## Verification

- Visual redesign confirmed via direct window captures (editor at t=0 and t≈2s with the demo project).
- `cargo fmt --check` — clean
- `cargo clippy --all-targets -- -D warnings` — clean
- `cargo test` — 87/87 passing

Rustage is released under the Unlicense.
