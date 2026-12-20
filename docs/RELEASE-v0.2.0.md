# Rustage v0.2.0 — stable release

Rustage v0.2.0 promotes the editor to the stable release channel with safer file handling, a more complete editing workflow, and a more configurable interface. The v0.1.0 pre-release remains available separately.

## Editing features

- Bounded undo/redo with identity-aware continuous-edit coalescing and dedicated timeline buttons
- Duplicate slides with fresh IDs for the slide and every element
- Duplicate elements with their animation and physics data intact
- Speaker notes saved with each slide and backward-compatible project loading
- Delete/duplicate keyboard shortcuts and standard New/Open/Save shortcuts
- Optional canvas grid and 16-pixel drag snapping
- Teal, Violet, and Amber live interface accent themes
- F1 shortcut and display-settings panel

## Stability and safety

- Project saves use temporary sibling files, flush + sync, permission preservation, and atomic persist/replace
- Video exports use the same failure-preserving replacement strategy
- Discrete edits, different focused widgets, and logic-driven shortcuts receive independent undo snapshots; saving resets coalescing
- New, Open, and native window close guard unsaved changes with a modal prompt
- Dirty state is derived from the last saved/opened project snapshot
- CLI and GUI export reject source/output identity, including aliases and hard links
- Save As and Open reject an active export's output path, preventing a worker from overwriting a newly selected project
- ID exhaustion returns a status message instead of panicking
- Original project paths survive CLI launch for GUI export protection

## Compatibility

- The `.rustage` format remains version 1; older projects without speaker notes load with empty notes
- `Project::next_id` now returns `Option<u64>`; library callers must handle exhaustion
- Added direct Rust dependencies on `tempfile` and `same-file`
- Rust 1.95 or newer is required

## Build

```bash
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
cargo run --release
```

## Remaining limits

Rustage is stable-channel software, not a feature-complete office or game-production suite. PPTX import/export, slide transitions, a dedicated presenter-notes display, audio, video trimming, dynamic-versus-dynamic physics, slopes, and hardware-accelerated encoding are not included. Exported video is MJPEG AVI without audio. Forced operating-system termination cannot be intercepted by the unsaved-change guard.

Rustage is released under the Unlicense.
