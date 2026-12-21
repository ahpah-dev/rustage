# Rustage v0.3.0 — stable release

Rustage v0.3.0 adds deep interface customization, a rich per-element text system, and a cleaner text editing experience. The `.rustage` format remains version 1 — projects saved by v0.2 load normally with sensible defaults.

## UI customization (F1 settings panel)

- 10 accent colors with a visual swatch picker: Teal, Violet, Amber, Rose, Blue, Green, Orange, Red, Cyan, Pink
- 4 corner styles: Sharp, Rounded, Soft, Pill
- 3 density levels: Compact, Comfortable, Spacious
- Adjustable UI scale from 0.75x to 1.5x
- Light and dark mode
- All changes apply live with instant preview

## Rich text system

Each text element now carries a full `TextStyle`:

- Font family: Sans, Serif, Mono, Rounded, Custom
- Font weight: Light, Regular, Medium, Bold, Black
- Italic and underline toggles
- Text alignment: Left, Center, Right (rendered on the interactive canvas)
- Line spacing: 0.5x to 3.0x
- Letter spacing: -5 to +20

## Cleaner text editing

- Reorganized inspector with labeled sections
- Larger 4-row multiline text editor
- Font size and line spacing on one row
- Font family and weight dropdowns
- Alignment button group
- All controls follow the customized theme

## Compatibility

- The `.rustage` format remains version 1; text style fields use defaulted serde fields, so v0.2 projects load with default styling
- Font weight, italic, and underline are editor-only — the software video renderer keeps the built-in bitmap font
- `FontFamily::Custom` is reserved for a future release and currently falls back to the default proportional font
- Rust 1.95 or newer is required

## Build

```bash
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
cargo run --release
```

## Verification

- `cargo fmt --check` — clean
- `cargo clippy --all-targets -- -D warnings` — clean
- `cargo test` — 87/87 passing

## Remaining limits

Rustage is stable-channel software, not a feature-complete office or game-production suite. PPTX import/export, slide transitions, a dedicated presenter-notes display, audio, video trimming, dynamic-versus-dynamic physics, slopes, and hardware-accelerated encoding are not included. Exported video is MJPEG AVI without audio.

Rustage is released under the Unlicense.
