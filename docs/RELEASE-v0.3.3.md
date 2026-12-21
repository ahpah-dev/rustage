# Rustage v0.3.3 — stable release

Rustage v0.3.3 fixes a crash when clicking the Present button and adds a visual upgrade across the editor. The `.rustage` format remains version 1 (new `corner_radius` field is defaulted, so older projects load unchanged).

## Fixed

- **Crash when clicking the Present (or Play) toolbar button.** Toolbar mode switches called `set_mode` directly during the UI pass, mutating `self.mode` after `ui_inner`'s Present early-return check had already run; the central panel's mode match then hit `unreachable!()` and the app panicked. Mode switches requested from toolbar buttons are now deferred to the logic pass (the same path F5/F6 use), and the central panel match is total — present mode can no longer panic regardless of when the mode changes.

## Visual upgrade

- **Rounded corners for rectangle elements**: new per-element `corner_radius` (logical pixels, default 0 = sharp) with an inspector slider, rendered in both the interactive canvas and the software video exporter. Demo platforms, player, crate, and motion cube now ship with rounded corners.
- **Larger slide thumbnails** in the slides panel (104×59) with slide-number badges, hover accent borders, and a taller scroll area.
- **Fade-in slide transitions** in present mode: each slide (including the first) fades in from black over ~0.35s.
- **Toolbar polish**: glossy logo tile with glow and top highlight, plus a live version badge next to the wordmark.

## Verification

- Root cause confirmed from a captured panic (`unreachable!` at the present-mode match) and code analysis; fix verified with the running app (full presentation cycle with no panic, empty stderr).
- Visual upgrade confirmed via direct window captures.
- `cargo fmt --check` — clean
- `cargo clippy --all-targets -- -D warnings` — clean
- `cargo test` — 87/87 passing

Rustage is released under the Unlicense.
