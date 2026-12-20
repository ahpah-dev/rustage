//! Rustage's shared document, animation, game, rendering, and video engine.
//!
//! All first-party code is safe Rust. The crate has no FFmpeg runtime dependency.

#![forbid(unsafe_code)]

pub mod animation;
pub mod engine;
pub mod model;
pub mod render;
pub mod video;

pub use model::{Project, ProjectError};
