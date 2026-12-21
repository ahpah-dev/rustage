# Rustage

**One pure-Rust canvas for slides, motion, and play.**

Rustage v0.3 is a tested desktop application that combines three tools in one shared document:

- **Presentation maker:** create, duplicate, and reorder slides; add and duplicate text and shapes; edit colors and transforms; save projects; edit speaker notes; and present full-screen.
- **Video animation maker:** animate elements with keyframes, scrub a timeline, preview motion, and export a real MJPEG AVI video.
- **2D game engine:** mark elements as players, static bodies, or solid colliders, then play the selected slide with gravity, movement, jumping, and collisions.
- **Complete editing workflow:** bounded undo/redo, keyboard shortcuts, optional canvas grid, and 16-pixel drag snapping.
- **Deep UI customization:** 10 accent colors, 4 corner styles (Sharp/Rounded/Soft/Pill), 3 density levels (Compact/Comfortable/Spacious), adjustable UI scale (0.75x–1.5x), and light/dark mode — all live-previewed from the F1 settings panel.
- **Rich text system:** per-element font family (Sans/Serif/Mono/Rounded/Custom), font weight (Light/Regular/Medium/Bold/Black), italic, underline, text alignment (Left/Center/Right), line spacing, and letter spacing — all editable from a clean, organized inspector panel.

> **Status:** v0.3 is the stable release channel, with atomic file replacement and unsaved-change guards. It is still not a feature-complete replacement for PowerPoint, a commercial video editor, or a production game engine. Current limits are listed below.

## Made with Mistral 5 Flash

This project was **made with Mistral 5 Flash**. The application, document model, animation system, physics, software renderer, video encoder integration, and AVI muxer are implemented in Rust.

## Pure Rust

All first-party implementation files are Rust. Rustage does not invoke FFmpeg, a browser, Python, JavaScript, or an external video runtime. Frames are rendered in software, encoded as JPEG by the Rust `image` crate, and muxed into RIFF/AVI by Rustage's own Rust writer.

Native windows and file dialogs are provided through Rust crates (`eframe`/`egui` and `rfd`) and operating-system APIs. Temporary-file persistence and file-identity checks use the Rust `tempfile` and `same-file` crates. Third-party dependencies retain their own licenses.

## Build

Requirements:

- Rust **1.95 or newer** (edition 2024)
- A platform supported by `eframe` and `rfd`
- On Windows, the MSVC Rust toolchain and linker

```bash
cargo build --release
cargo test
cargo run --release
```

The app opens with a three-slide demo: a title slide, a keyframed motion slide, and a playable platformer.

## Desktop controls

| Context | Controls |
|---|---|
| Global | **F1** shortcuts/display settings, **Ctrl/Cmd+S** save, **Ctrl/Cmd+O** open, **Ctrl/Cmd+N** new, **F5** present, **F6** play, **Esc** return/cancel |
| Editor | **Ctrl/Cmd+Z** undo, **Ctrl/Cmd+Shift+Z** or **Ctrl/Cmd+Y** redo, **Ctrl/Cmd+D** duplicate element, **Delete/Backspace** delete element |
| Canvas | Drag elements to move them; enable **Snap** in F1 settings to round movement to a 16-pixel grid |
| Slides | Add, duplicate, select, reorder, or delete slides using the left panel |
| Timeline | Play/pause, stop, scrub, click the ruler, add a keyframe, or use the Undo/Redo buttons |
| Present | **Right**, **Space**, **Enter**, or **Page Down** for next; **Left** or **Page Up** for previous |
| Play | **A/D** or **Left/Right** to move; **Space**, **W**, or **Up** to jump; **R** to reset |

Select a keyframe in the inspector to edit its transform without changing the element's base transform. The easing button toggles between linear and smooth-step interpolation. Dragging an element moves its base transform and all of its keyframes together.

New, Open, and native window close prompt before discarding unsaved changes. Project saves and video exports write to a temporary sibling file and replace the destination only after success. CLI and GUI export reject an output that refers to the same file as the source project, including path aliases and hard links. During an active export, Save As and Open also reject the export's output path so the worker cannot overwrite a newly selected project.

## Command line

```text
rustage                         Launch with the demo
rustage <PROJECT.rustage>       Open a project
rustage demo [OUTPUT]           Write the demo project
rustage validate <PROJECT>      Validate and summarize a project
rustage export <PROJECT> <AVI> [options]
```

Export options:

```text
--width <PIXELS>   Output width (default: 640)
--height <PIXELS>  Output height (default: 360)
--fps <FRAMES>     Frames per second (default: project fps)
--quality <1-100>  JPEG quality (default: 80)
```

Example:

```bash
cargo run --release -- demo rustage-demo.rustage
cargo run --release -- validate rustage-demo.rustage
cargo run --release -- export rustage-demo.rustage rustage-demo.avi --width 640 --height 360 --fps 24
```

## Project format

Projects are validated, pretty-printed JSON with the `.rustage` extension. One `Project` contains slides, canvas settings, fps, and game settings. Each slide includes optional speaker notes and owns its elements. Each element owns its base transform, local-slide keyframes, optional physics body, and — for text elements — a full `TextStyle` (font family, weight, alignment, line spacing, letter spacing, italic, underline), so the editor, presenter, game world, and video exporter all use the same source of truth.

The format version remains `1`. Speaker notes and text style fields use defaulted serde fields, so projects saved by older versions still load normally.

## Current limits

- No PPTX import/export, slide transitions, dedicated presenter-notes display, audio, or video trimming yet.
- Exported video is **MJPEG AVI without an audio track**. It is intended for broad desktop-player compatibility, not minimum-size delivery.
- The built-in export font renders A–Z, digits, and common punctuation; lowercase is mapped to uppercase. Desktop text editing supports normal Unicode text through `egui`. Font weight, italic, and underline are editor-only — the software video renderer uses the built-in bitmap font.
- Custom font loading (`FontFamily::Custom`) is reserved for a future release; it currently falls back to the default proportional font.
- Game physics uses axis-aligned bounding boxes and solid static colliders. Rotation is visual only; dynamic-versus-dynamic collision and slopes are not included.
- Video export is intentionally simple: hard cuts between slides and no hardware-accelerated encoding.
- Atomic replacement requires write/rename permission on the destination directory and enough temporary disk space for both the old and new file. Existing permission bits are copied where supported; ACLs and ownership metadata may not be preserved. Atomic replacement does not provide power-loss durability.

## Source layout

```text
src/
├── model.rs       Shared serializable document, validation, and atomic project saves
├── animation.rs   Keyframe sampling and easing
├── engine.rs      2D input, gravity, and AABB physics
├── render.rs      Software RGB frame renderer and built-in font
├── video.rs       JPEG encoding, atomic AVI export, and RIFF/AVI MJPEG muxing
├── app.rs         Native desktop workflow, history, dialogs, and editor state
├── app_render.rs  Interactive egui canvas rendering
├── theme.rs       Custom widgets, palette, accent themes, density, corner styles, and UI scale
├── main.rs        GUI entry point and headless CLI
└── lib.rs         Reusable engine library
```

## Verification

Run:

```bash
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
```

The tests cover project round trips and validation, speaker-note compatibility, ID exhaustion, keyframe interpolation, game physics, software rendering, AVI structure, atomic replacement failures, temporary-file cleanup, and export path aliases. FFmpeg may be used as an independent test tool, never as an application dependency.

## License

Rustage is released under the **Unlicense**. See [LICENSE](LICENSE). Third-party crates and operating-system components are not relicensed by this project.
