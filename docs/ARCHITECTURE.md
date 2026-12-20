# Rustage MVP architecture

Rustage is a native, pure-Rust desktop application for presentations, keyframed motion, and small 2D games. All first-party implementation files are Rust. The project format is JSON and uses the `.rustage` extension.

## Modes

- **Editor:** create, select, move, and inspect slides and elements; edit transforms and keyframes.
- **Present:** full-screen slide playback with keyboard navigation and local slide animation time.
- **Play:** turn the selected slide into a 2D level with player input, gravity, and solid-body collisions.
- **Export:** render every slide at its local animation time and encode a real MJPEG AVI video. No FFmpeg executable or runtime is used.

## Shared model

`Project` contains canvas dimensions, fps, slides, and game settings. A `Slide` contains a background, duration, and elements. An `Element` has a kind (text, rectangle, or ellipse), color, base `Transform`, keyframes, and optional `GameBody` physics options. `Transform` uses top-left x/y, width/height, rotation in degrees around the element center, and opacity.

Keyframe times are local to their slide. The first and last keyframes hold outside the keyed range. Between keys, the earlier key's `Easing` controls interpolation. Game physics uses axis-aligned bounds and intentionally ignores rotation.

## Modules

- `model.rs`: serializable document model, validation, persistence, and demo project.
- `animation.rs`: deterministic keyframe sampling.
- `engine.rs`: fixed-step-friendly 2D game world, input, gravity, and AABB collisions.
- `render.rs`: dependency-light software RGB frame renderer, including rotation and a built-in bitmap font.
- `video.rs`: streaming RIFF/AVI MJPEG writer with JPEG frames encoded by the pure-Rust `image` crate.
- `app.rs`: `eframe`/`egui` desktop interface.
- `main.rs`: GUI entry point and headless CLI export/validation commands.

## Verification

Unit tests cover interpolation, project round trips, physics, rendering, and AVI structure. An end-to-end check exports the demo and inspects the resulting video with an independent decoder when one is available. The README states MVP limitations rather than claiming feature parity with commercial products.

## License and credit

The project is released under the Unlicense. The README includes the project owner's confirmed credit: “Made with Mistral 5 Flash.”
