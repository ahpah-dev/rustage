# Rustage v0.5.0 — stable release

Rustage v0.5.0 makes the editor dramatically easier to use: a command palette for every action, right-click context menus, drag-to-reorder slides, and real canvas zoom and panning. The `.rustage` format remains version 1 — no project changes required.

## Command palette (Ctrl+K)

- Press **Ctrl+K** (or click the **Ctrl K** toolbar button) to open a searchable command palette with every action grouped by category: Project, Slide, Element, Edit, Mode, View, and Help.
- Type to filter by label or group, navigate with **Up/Down**, run with **Enter**, close with **Esc**. Shortcuts are shown next to each command, and unavailable actions (e.g. Undo with empty history) are greyed out.
- The search field keeps keyboard focus while the palette is open.

## Context menus

- **Right-click any slide card** for Select, Duplicate, Move up, Move down, and Delete.
- **Right-click any element row** for Select, Duplicate, and Delete. Right-clicking also selects the item first.

## Drag-to-reorder slides

- Drag a slide thumbnail (drag grip dots mark the handle) to reorder slides; the nearest card is highlighted while dragging, and the slide lands where you drop it. Reordering is undoable like any other edit.

## Canvas zoom and pan

- **Scroll wheel over the canvas** zooms toward the cursor (Ctrl/Cmd+scroll is left to the OS/UI zoom).
- **Middle-mouse drag** pans the canvas.
- A floating zoom control in the canvas corner offers **− / % / + / Fit**, and the status bar now shows slide position, element count, and zoom level.

## Smaller usability improvements

- Toolbar buttons now show their shortcuts on hover (New ⌃N, Open ⌃O, Save ⌃S, Save as ⌃⇧S — **Ctrl+Shift+S** is a new shortcut).
- The F1 help window documents the new keyboard and mouse gestures.

## Verification

- All features verified with the running app via direct window captures: palette open/filter/run, context menu with selection, slide drag-reorder, wheel zoom, and zoom controls.
- `cargo fmt --check` — clean
- `cargo clippy --all-targets -- -D warnings` — clean
- `cargo test` — 89/89 passing (includes new command palette filtering and command runner tests)
- Release binary smoke test: `demo` + `validate` — OK

Rustage is released under the Unlicense.
