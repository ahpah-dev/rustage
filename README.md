# Rustage

**One pure-Rust canvas for slides, motion, and play.**

Rustage is a functional desktop MVP that combines three tools in one shared document:

- **Presentation maker:** create and reorder slides, add text and shapes, edit colors and transforms, save projects, and present full-screen.
- **Video animation maker:** animate elements with keyframes, scrub a timeline, preview motion, and export a real MJPEG AVI video.
- **2D game engine:** mark elements as players, static bodies, or solid colliders, then play the selected slide with gravity, movement, jumping, and collisions.

> **Status:** this is a compact, tested MVP, not a feature-complete replacement for PowerPoint, a commercial video editor, or a production game engine. Current limits are listed below.

## Made with Mistral 5 Flash

This project was **made with Mistral 5 Flash**. The application, document model, animation system, physics, software renderer, video encoder integration, and AVI muxer are implemented in Rust.

## Pure Rust

All first-party implementation files are Rust. Rustage does not invoke FFmpeg, a browser, Python, JavaScript, or an external video runtime. Frames are rendered in software, encoded as JPEG by the Rust `image` crate, and muxed into RIFF/AVI by Rustage's own Rust writer.

Native windows and file dialogs are provided through Rust crates (`eframe`/`egui` and `rfd`) and operating-system APIs. Third-party dependencies retain their own licenses.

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
| Global | **F5** present, **F6** play the selected slide, **Esc** return to the editor |
| Editor | Drag elements on the canvas; use the inspector for text, color, transforms, physics, and keyframes |
| Timeline | Play/pause, stop, scrub, click the ruler, or add a keyframe at the playhead |
| Present | **Right**, **Space**, **Enter**, or **Page Down** for next; **Left** or **Page Up** for previous |
| Play | **A/D** or **Left/Right** to move; **Space**, **W**, or **Up** to jump; **R** to reset |

Select a keyframe in the inspector to edit its transform. The easing button toggles between linear and smooth-step interpolation. Dragging an element moves its base transform and all of its keyframes together.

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

Projects are validated, pretty-printed JSON with the `.rustage` extension. One `Project` contains slides, canvas settings, fps, and game settings. Each element owns its base transform, local-slide keyframes, and optional physics body, so the editor, presenter, game world, and video exporter all use the same source of truth.

The format version is currently `1`.

## Current MVP limits

- No PPTX import/export, slide transitions, speaker notes, audio, or video trimming yet.
- Exported video is **MJPEG AVI without an audio track**. It is intended for broad desktop-player compatibility, not minimum-size delivery.
- The built-in export font renders A–Z, digits, and common punctuation; lowercase is mapped to uppercase. Desktop text editing supports normal Unicode text through `egui`.
- Game physics uses axis-aligned bounding boxes and solid static colliders. Rotation is visual only; dynamic-versus-dynamic collision and slopes are not included.
- Video export is intentionally simple: hard cuts between slides and no hardware-accelerated encoding.

## Source layout

```text
src/
├── model.rs       Shared serializable document and validation
├── animation.rs   Keyframe sampling and easing
├── engine.rs      2D input, gravity, and AABB physics
├── render.rs      Software RGB frame renderer and built-in font
├── video.rs       JPEG frame encoding and RIFF/AVI MJPEG muxing
├── app.rs         Native desktop workflow
├── app_render.rs  Interactive egui canvas rendering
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

The tests cover project round trips and validation, keyframe interpolation, game physics, software rendering, and AVI structure. The release workflow also exports the demo and can inspect it independently with `ffprobe`; FFmpeg is a test tool only, never an application dependency.

## License

Rustage is released under the **Unlicense**. See [LICENSE](LICENSE). Third-party crates and operating-system components are not relicensed by this project.
