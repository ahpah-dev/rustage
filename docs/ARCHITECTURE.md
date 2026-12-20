# Rustage v0.2 architecture

Rustage is a native, pure-Rust desktop application for presentations, keyframed motion, and small 2D games. All first-party implementation files are Rust. The project format is JSON and uses the `.rustage` extension.

## Modes

- **Editor:** create, duplicate, select, move, and inspect slides and elements; edit transforms, keyframes, and speaker notes; undo and redo document changes.
- **Present:** full-screen slide playback with keyboard navigation and local slide animation time.
- **Play:** turn the selected slide into a 2D level with player input, gravity, and solid-body collisions.
- **Export:** render every slide at its local animation time and encode a real MJPEG AVI video. No FFmpeg executable or runtime is used.

## Shared model

`Project` contains canvas dimensions, fps, slides, and game settings. A `Slide` contains a background, duration, defaulted speaker notes, and elements. An `Element` has a kind (text, rectangle, or ellipse), color, base `Transform`, keyframes, and optional `GameBody` physics options. `Transform` uses top-left x/y, width/height, rotation in degrees around the element center, and opacity.

Keyframe times are local to their slide. The first and last keyframes hold outside the keyed range. Between keys, the earlier key's `Easing` controls interpolation. Game physics uses axis-aligned bounds and intentionally ignores rotation.

`Project::next_id` returns `Option<u64>` so ID exhaustion is reported without a panic. Duplication allocates fresh IDs for a copied slide and every copied element before mutating the document.

## Editor state and history

The app keeps the current `Project` and a `saved_project` baseline. Dirty state is derived by comparing them, so playhead movement and undoing back to the saved document do not produce false unsaved indicators.

Document edits are captured by an outer UI finalizer after all panels and dialogs have run. Bounded snapshot history holds at most 64 undo states. Continuous text bursts can coalesce within 400 ms only while the same egui widget stays focused; drag bursts use the canvas drag ID, including the final delta. Focus loss and discrete actions always receive their own snapshot, and saving or changing modes resets the coalescing window. Logic-driven shortcuts explicitly capture their pre-edit state. New/Open clears history and suppresses capture across the document boundary. Selection, playhead, drag, and game state are repaired when a snapshot is restored.

New, Open, and native close use a modal unsaved-change prompt. Native close is intercepted in `App::logic` with `ViewportCommand::CancelClose`, including logic-only passes for hidden windows. Save completes only after a successful save; Discard is explicit. An approved close sends a fresh `ViewportCommand::Close` because the original event was already canceled.

## Safe persistence and export

`Project::save` validates and serializes before creating a `tempfile::NamedTempFile` in the destination directory. It writes, flushes, syncs, copies existing permission bits where supported, and persists the temporary file over the destination. Errors drop the temporary file and preserve the previous destination.

`export_video_to_path` follows the same pattern around the streaming AVI writer. The generic `export_video` sink API remains unchanged because an arbitrary caller-provided `Write + Seek` cannot be rolled back.

`validate_export_paths` rejects exact path equality and uses `same-file` to detect aliases, symlinks, and hard links. When either path is missing, canonical parent plus filename comparison catches prospective `..` and Windows case aliases on a best-effort basis. Both CLI and GUI call this before export; the GUI preserves the source path through CLI launch and Save As operations. The active export retains its output path, and Save As/Open revalidate against it so a worker cannot overwrite a newly selected project.

## Modules

- `model.rs`: serializable document model, validation, ID allocation, atomic project persistence, and demo project.
- `animation.rs`: deterministic keyframe sampling.
- `engine.rs`: fixed-step-friendly 2D game world, input, gravity, and AABB collisions.
- `render.rs`: dependency-light software RGB frame renderer, including rotation and a built-in bitmap font.
- `video.rs`: streaming RIFF/AVI MJPEG writer, atomic path export, and file-identity validation.
- `app.rs`: `eframe`/`egui` desktop workflow, history, modal guards, and editor state.
- `app_render.rs`: interactive canvas rendering and hit testing.
- `theme.rs`: custom widgets, spacing, palette, and live accent selection.
- `main.rs`: GUI entry point and headless CLI export/validation commands.

## Verification

Unit tests cover interpolation, project round trips, notes compatibility, ID exhaustion, physics, rendering, AVI structure, atomic replacement failures, temporary-file cleanup, and path aliases. An end-to-end check exports the demo and can inspect the resulting video with an independent decoder when one is available. The README states current limitations rather than claiming feature parity with commercial products.

## License and credit

The project is released under the Unlicense. The README includes the project owner's confirmed credit: “Made with Mistral 5 Flash.”
