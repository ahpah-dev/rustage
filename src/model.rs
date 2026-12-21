//! Serializable shared document model for Rustage.
//!
//! Positions and sizes are expressed in logical canvas pixels. Transforms use
//! a top-left origin; positive rotation is clockwise on screen because the
//! Y axis increases downward.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Write as _,
    ops::{Add, AddAssign, Mul, MulAssign, Sub, SubAssign},
    path::Path,
};
use thiserror::Error;

/// Current version of the `.rustage` document format.
pub const FORMAT_VERSION: u32 = 1;

/// An eight-bit, straight-alpha RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    /// Creates an opaque color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Creates a color with explicit alpha.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}

/// A two-dimensional vector or point.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self::new(0.0, 0.0);

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }
}

impl Add for Vec2 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

impl Sub for Vec2 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl SubAssign for Vec2 {
    fn sub_assign(&mut self, rhs: Self) {
        self.x -= rhs.x;
        self.y -= rhs.y;
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self::Output {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

impl MulAssign<f32> for Vec2 {
    fn mul_assign(&mut self, rhs: f32) {
        self.x *= rhs;
        self.y *= rhs;
    }
}

/// Position, size, rotation, and opacity of an element.
///
/// `x` and `y` locate the unrotated top-left corner. Rotation is in degrees
/// around [`Transform::center`]. Local points passed to
/// [`Transform::local_to_world`] use the unrotated top-left as `(0, 0)`, so
/// `(width, height)` is the local bottom-right corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation: f32,
    pub opacity: f32,
}

impl Transform {
    /// Creates an unrotated, fully opaque transform.
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
            rotation: 0.0,
            opacity: 1.0,
        }
    }

    /// Returns the world-space center used as the rotation pivot.
    pub fn center(&self) -> Vec2 {
        Vec2::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    /// Converts a top-left-origin local point to world space.
    ///
    /// With zero rotation this is simply `local + (x, y)`. Positive angles
    /// rotate clockwise in Rustage's downward-Y coordinate system.
    pub fn local_to_world(&self, local: Vec2) -> Vec2 {
        let center = self.center();
        let dx = local.x - self.width * 0.5;
        let dy = local.y - self.height * 0.5;
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        Vec2::new(
            center.x + dx * cos - dy * sin,
            center.y + dx * sin + dy * cos,
        )
    }

    /// Converts a world-space point to top-left-origin local coordinates.
    pub fn world_to_local(&self, world: Vec2) -> Vec2 {
        let center = self.center();
        let dx = world.x - center.x;
        let dy = world.y - center.y;
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        Vec2::new(
            self.width * 0.5 + dx * cos + dy * sin,
            self.height * 0.5 - dx * sin + dy * cos,
        )
    }

    /// Linearly interpolates every field, clamping `t` to `0..=1` and opacity
    /// to `0..=1`. Rotation is interpolated directly, not along a shortest
    /// angular arc. A NaN `t` is treated as zero.
    pub fn interpolate(&self, other: &Self, t: f32) -> Self {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        Self {
            x: lerp(self.x, other.x, t),
            y: lerp(self.y, other.y, t),
            width: lerp(self.width, other.width, t),
            height: lerp(self.height, other.height, t),
            rotation: lerp(self.rotation, other.rotation, t),
            opacity: clamp_opacity(lerp(self.opacity, other.opacity, t)),
        }
    }

    pub(crate) fn opacity_clamped(mut self) -> Self {
        self.opacity = clamp_opacity(self.opacity);
        self
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::new(0.0, 0.0, 100.0, 100.0)
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn clamp_opacity(opacity: f32) -> f32 {
    if opacity.is_nan() {
        0.0
    } else {
        opacity.clamp(0.0, 1.0)
    }
}

/// Easing applied to the segment starting at a keyframe.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Easing {
    #[default]
    Linear,
    SmoothStep,
}

/// A transform value at a local slide time, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub time: f32,
    pub transform: Transform,
    pub easing: Easing,
}

impl Keyframe {
    pub const fn new(time: f32, transform: Transform, easing: Easing) -> Self {
        Self {
            time,
            transform,
            easing,
        }
    }
}

/// Font family available for text elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FontFamily {
    #[default]
    Sans,
    Serif,
    Mono,
    Rounded,
    Custom,
}

impl FontFamily {
    pub const ALL: [Self; 5] = [
        Self::Sans,
        Self::Serif,
        Self::Mono,
        Self::Rounded,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sans => "Sans",
            Self::Serif => "Serif",
            Self::Mono => "Mono",
            Self::Rounded => "Rounded",
            Self::Custom => "Custom",
        }
    }
}

/// Font weight for text elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FontWeight {
    Light,
    #[default]
    Regular,
    Medium,
    Bold,
    Black,
}

impl FontWeight {
    pub const ALL: [Self; 5] = [
        Self::Light,
        Self::Regular,
        Self::Medium,
        Self::Bold,
        Self::Black,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Regular => "Regular",
            Self::Medium => "Medium",
            Self::Bold => "Bold",
            Self::Black => "Black",
        }
    }
}

/// Horizontal text alignment within the element's bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl TextAlign {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }
}

/// Text styling properties shared by all text elements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    #[serde(default)]
    pub font_family: FontFamily,
    #[serde(default)]
    pub font_weight: FontWeight,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default = "default_line_spacing")]
    pub line_spacing: f32,
    #[serde(default)]
    pub letter_spacing: f32,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    /// Name of a custom font loaded by the user (only used when
    /// `font_family == FontFamily::Custom`).
    #[serde(default)]
    pub custom_font_name: String,
}

fn default_line_spacing() -> f32 {
    1.2
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_family: FontFamily::Sans,
            font_weight: FontWeight::Regular,
            align: TextAlign::Left,
            line_spacing: 1.2,
            letter_spacing: 0.0,
            italic: false,
            underline: false,
            custom_font_name: String::new(),
        }
    }
}

/// The renderable content of an element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ElementKind {
    Text {
        text: String,
        font_size: f32,
        #[serde(default)]
        style: TextStyle,
    },
    Rectangle,
    Ellipse,
}

/// Optional game-physics properties for an element.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GameBody {
    pub player: bool,
    pub is_static: bool,
    pub solid: bool,
    pub velocity: Vec2,
    pub gravity_scale: f32,
    pub restitution: f32,
}

impl GameBody {
    /// Creates a dynamic, solid body affected by gravity.
    pub const fn new() -> Self {
        Self {
            player: false,
            is_static: false,
            solid: true,
            velocity: Vec2::ZERO,
            gravity_scale: 1.0,
            restitution: 0.0,
        }
    }

    /// Creates a dynamic solid body controlled by player input.
    pub const fn player() -> Self {
        Self {
            player: true,
            ..Self::new()
        }
    }

    /// Creates an immovable solid obstacle.
    pub const fn static_solid() -> Self {
        Self {
            player: false,
            is_static: true,
            solid: true,
            velocity: Vec2::ZERO,
            gravity_scale: 0.0,
            restitution: 0.0,
        }
    }

    pub const fn with_velocity(mut self, velocity: Vec2) -> Self {
        self.velocity = velocity;
        self
    }
}

impl Default for GameBody {
    fn default() -> Self {
        Self::new()
    }
}

/// A renderable slide element and its optional animation and physics data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub id: u64,
    pub name: String,
    pub kind: ElementKind,
    pub color: Color,
    pub transform: Transform,
    /// Corner radius in logical pixels for rectangle elements (0 = sharp).
    #[serde(default)]
    pub corner_radius: f32,
    /// Draw a soft drop shadow under shape elements.
    #[serde(default)]
    pub shadow: bool,
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
    #[serde(default)]
    pub body: Option<GameBody>,
}

impl Element {
    pub fn new(
        id: u64,
        name: impl Into<String>,
        kind: ElementKind,
        color: Color,
        transform: Transform,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            color,
            transform,
            corner_radius: 0.0,
            shadow: false,
            keyframes: Vec::new(),
            body: None,
        }
    }

    pub fn with_corner_radius(mut self, radius: f32) -> Self {
        self.corner_radius = radius;
        self
    }

    pub fn with_shadow(mut self, on: bool) -> Self {
        self.shadow = on;
        self
    }

    pub fn text(
        id: u64,
        name: impl Into<String>,
        text: impl Into<String>,
        font_size: f32,
        color: Color,
        transform: Transform,
    ) -> Self {
        Self::new(
            id,
            name,
            ElementKind::Text {
                text: text.into(),
                font_size,
                style: TextStyle::default(),
            },
            color,
            transform,
        )
    }

    pub fn text_with_style(
        id: u64,
        name: impl Into<String>,
        text: impl Into<String>,
        font_size: f32,
        style: TextStyle,
        color: Color,
        transform: Transform,
    ) -> Self {
        Self::new(
            id,
            name,
            ElementKind::Text {
                text: text.into(),
                font_size,
                style,
            },
            color,
            transform,
        )
    }

    pub fn rectangle(id: u64, name: impl Into<String>, color: Color, transform: Transform) -> Self {
        Self::new(id, name, ElementKind::Rectangle, color, transform)
    }

    pub fn ellipse(id: u64, name: impl Into<String>, color: Color, transform: Transform) -> Self {
        Self::new(id, name, ElementKind::Ellipse, color, transform)
    }

    pub fn with_keyframes(mut self, keyframes: Vec<Keyframe>) -> Self {
        self.keyframes = keyframes;
        self
    }

    pub fn with_body(mut self, body: GameBody) -> Self {
        self.body = Some(body);
        self
    }
}

/// A timed slide containing zero or more elements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    pub id: u64,
    pub name: String,
    pub background: Color,
    pub duration: f32,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub elements: Vec<Element>,
}

impl Slide {
    pub fn new(id: u64, name: impl Into<String>, background: Color, duration: f32) -> Self {
        Self {
            id,
            name: name.into(),
            background,
            duration,
            notes: String::new(),
            elements: Vec::new(),
        }
    }

    pub fn with_notes(mut self, notes: impl Into<String>) -> Self {
        self.notes = notes.into();
        self
    }

    pub fn with_elements(mut self, elements: Vec<Element>) -> Self {
        self.elements = elements;
        self
    }

    pub fn push_element(&mut self, element: Element) {
        self.elements.push(element);
    }
}

/// Tunable settings shared by all playable slides.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GameSettings {
    pub gravity: f32,
    pub move_speed: f32,
    pub jump_speed: f32,
}

impl GameSettings {
    pub const fn new(gravity: f32, move_speed: f32, jump_speed: f32) -> Self {
        Self {
            gravity,
            move_speed,
            jump_speed,
        }
    }
}

impl Default for GameSettings {
    fn default() -> Self {
        Self::new(1_800.0, 360.0, 750.0)
    }
}

/// A complete Rustage presentation/game document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub format_version: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    #[serde(default)]
    pub slides: Vec<Slide>,
    pub game: GameSettings,
}

impl Project {
    /// Creates a valid one-slide project with default game settings.
    pub fn new(name: impl Into<String>, width: u32, height: u32, fps: u32) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            name: name.into(),
            width,
            height,
            fps,
            slides: vec![Slide::new(1, "Slide 1", Color::rgb(18, 22, 33), 5.0)],
            game: GameSettings::default(),
        }
    }

    /// Builds the three-slide MVP showcase: welcome, keyframe motion, and a
    /// playable platformer. All IDs are unique across slides and elements.
    pub fn demo() -> Self {
        let welcome_title = Transform::new(80.0, 160.0, 760.0, 104.0);
        let welcome_subtitle = Transform::new(84.0, 292.0, 1040.0, 48.0);
        let welcome_rule = Transform::new(84.0, 378.0, 240.0, 6.0);

        let welcome = Slide::new(1, "Welcome to Rustage", Color::rgb(12, 16, 28), 6.0)
            .with_notes("Introduce Rustage as one shared document for slides, motion, and play.")
            .with_elements(vec![
                Element::ellipse(
                    101,
                    "Soft glow",
                    Color::rgba(104, 126, 255, 42),
                    Transform::new(880.0, -140.0, 520.0, 520.0),
                )
                .with_keyframes(vec![
                    Keyframe::new(
                        0.0,
                        Transform {
                            opacity: 0.25,
                            ..Transform::new(940.0, -100.0, 440.0, 440.0)
                        },
                        Easing::SmoothStep,
                    ),
                    Keyframe::new(
                        3.0,
                        Transform {
                            opacity: 0.8,
                            ..Transform::new(880.0, -140.0, 520.0, 520.0)
                        },
                        Easing::Linear,
                    ),
                ]),
                Element::text(
                    102,
                    "Title",
                    "Rustage",
                    76.0,
                    Color::rgb(245, 247, 255),
                    welcome_title,
                )
                .with_keyframes(vec![
                    Keyframe::new(
                        0.0,
                        Transform {
                            opacity: 0.0,
                            ..Transform::new(80.0, 202.0, 760.0, 104.0)
                        },
                        Easing::SmoothStep,
                    ),
                    Keyframe::new(
                        1.4,
                        Transform {
                            opacity: 1.0,
                            ..welcome_title
                        },
                        Easing::Linear,
                    ),
                ]),
                Element::text(
                    103,
                    "Subtitle",
                    "Slides, motion, and tiny games in pure Rust.",
                    28.0,
                    Color::rgb(174, 190, 216),
                    welcome_subtitle,
                )
                .with_keyframes(vec![
                    Keyframe::new(
                        0.35,
                        Transform {
                            opacity: 0.0,
                            ..welcome_subtitle
                        },
                        Easing::SmoothStep,
                    ),
                    Keyframe::new(
                        1.9,
                        Transform {
                            opacity: 1.0,
                            ..welcome_subtitle
                        },
                        Easing::Linear,
                    ),
                ]),
                Element::rectangle(104, "Accent rule", Color::rgb(110, 231, 213), welcome_rule)
                    .with_corner_radius(6.0)
                    .with_keyframes(vec![
                        Keyframe::new(
                            0.8,
                            Transform {
                                opacity: 0.0,
                                ..Transform::new(84.0, 378.0, 1.0, 6.0)
                            },
                            Easing::SmoothStep,
                        ),
                        Keyframe::new(
                            2.1,
                            Transform {
                                opacity: 1.0,
                                ..welcome_rule
                            },
                            Easing::Linear,
                        ),
                    ]),
                Element::text(
                    105,
                    "Footer",
                    "3 slides  /  1 shared model  /  no runtime scripts",
                    20.0,
                    Color::rgb(112, 128, 153),
                    Transform::new(84.0, 622.0, 900.0, 34.0),
                ),
            ]);

        let moving_cube = Transform::new(120.0, 292.0, 120.0, 120.0);
        let moving_dot = Transform::new(160.0, 500.0, 64.0, 64.0);
        let motion = Slide::new(2, "Keyframe Motion", Color::rgb(20, 25, 39), 8.0)
            .with_notes("Explain that the earlier keyframe controls each segment's easing.")
            .with_elements(vec![
                Element::text(
                    201,
                    "Title",
                    "Keyframe motion",
                    42.0,
                    Color::rgb(245, 247, 255),
                    Transform::new(64.0, 48.0, 800.0, 62.0),
                ),
                Element::text(
                    202,
                    "Explanation",
                    "The earlier keyframe owns each segment's easing.",
                    22.0,
                    Color::rgb(174, 190, 216),
                    Transform::new(66.0, 118.0, 980.0, 38.0),
                ),
                Element::rectangle(203, "Eased cube", Color::rgb(255, 159, 92), moving_cube)
                    .with_corner_radius(14.0)
                    .with_shadow(true)
                    .with_keyframes(vec![
                        Keyframe::new(0.0, moving_cube, Easing::SmoothStep),
                        Keyframe::new(
                            2.0,
                            Transform {
                                rotation: 90.0,
                                ..Transform::new(420.0, 212.0, 120.0, 120.0)
                            },
                            Easing::Linear,
                        ),
                        Keyframe::new(
                            4.0,
                            Transform {
                                rotation: 180.0,
                                ..Transform::new(760.0, 332.0, 120.0, 120.0)
                            },
                            Easing::SmoothStep,
                        ),
                        Keyframe::new(
                            6.0,
                            Transform {
                                rotation: 270.0,
                                ..Transform::new(1_040.0, 232.0, 120.0, 120.0)
                            },
                            Easing::Linear,
                        ),
                    ]),
                Element::ellipse(204, "Motion dot", Color::rgb(110, 231, 213), moving_dot)
                    .with_keyframes(vec![
                        Keyframe::new(0.0, moving_dot, Easing::Linear),
                        Keyframe::new(
                            2.0,
                            Transform::new(460.0, 500.0, 64.0, 64.0),
                            Easing::SmoothStep,
                        ),
                        Keyframe::new(
                            4.0,
                            Transform::new(800.0, 500.0, 64.0, 64.0),
                            Easing::Linear,
                        ),
                        Keyframe::new(
                            6.0,
                            Transform::new(1_080.0, 500.0, 64.0, 64.0),
                            Easing::Linear,
                        ),
                    ]),
                Element::text(
                    205,
                    "Footer",
                    "Linear and smoothstep  /  local slide time  /  endpoint holds",
                    20.0,
                    Color::rgb(112, 128, 153),
                    Transform::new(66.0, 634.0, 1_100.0, 34.0),
                ),
            ]);

        let platformer = Slide::new(3, "Playable Platformer", Color::rgb(15, 23, 42), 20.0)
            .with_notes("Press F6 to play. Move with A/D or arrows and jump with Space, W, or Up.")
            .with_elements(vec![
                Element::text(
                    301,
                    "Title",
                    "Playable platformer",
                    38.0,
                    Color::rgb(245, 247, 255),
                    Transform::new(54.0, 34.0, 760.0, 56.0),
                ),
                Element::text(
                    302,
                    "Instructions",
                    "Move: A/D or Left/Right    Jump: Space / W / Up    R: reset",
                    21.0,
                    Color::rgb(174, 190, 216),
                    Transform::new(56.0, 98.0, 1_050.0, 36.0),
                ),
                Element::rectangle(
                    310,
                    "Ground",
                    Color::rgb(45, 62, 80),
                    Transform::new(0.0, 640.0, 1_280.0, 80.0),
                )
                .with_body(GameBody::static_solid()),
                Element::rectangle(
                    311,
                    "Low platform",
                    Color::rgb(65, 85, 110),
                    Transform::new(260.0, 520.0, 260.0, 32.0),
                )
                .with_corner_radius(12.0)
                .with_shadow(true)
                .with_body(GameBody::static_solid()),
                Element::rectangle(
                    312,
                    "Middle platform",
                    Color::rgb(65, 85, 110),
                    Transform::new(620.0, 410.0, 240.0, 32.0),
                )
                .with_corner_radius(12.0)
                .with_shadow(true)
                .with_body(GameBody::static_solid()),
                Element::rectangle(
                    313,
                    "High platform",
                    Color::rgb(65, 85, 110),
                    Transform::new(980.0, 300.0, 220.0, 32.0),
                )
                .with_corner_radius(12.0)
                .with_shadow(true)
                .with_body(GameBody::static_solid()),
                Element::rectangle(
                    320,
                    "Player",
                    Color::rgb(110, 231, 213),
                    Transform::new(80.0, 590.0, 44.0, 50.0),
                )
                .with_corner_radius(14.0)
                .with_shadow(true)
                .with_body(GameBody::player()),
                Element::rectangle(
                    321,
                    "Physics crate",
                    Color::rgb(255, 159, 92),
                    Transform::new(700.0, 340.0, 44.0, 44.0),
                )
                .with_corner_radius(10.0)
                .with_shadow(true)
                .with_body(GameBody {
                    restitution: 0.15,
                    ..GameBody::new()
                }),
                Element::ellipse(
                    330,
                    "Goal",
                    Color::rgba(255, 214, 102, 210),
                    Transform::new(1_100.0, 238.0, 44.0, 44.0),
                ),
            ]);

        Self {
            format_version: FORMAT_VERSION,
            name: "Rustage MVP Demo".to_owned(),
            width: 1_280,
            height: 720,
            fps: 60,
            slides: vec![welcome, motion, platformer],
            game: GameSettings::default(),
        }
    }

    /// Sum of all slide durations in seconds.
    pub fn total_duration(&self) -> f32 {
        self.slides.iter().map(|slide| slide.duration).sum()
    }

    /// Start time of a slide in the project timeline. Indices beyond the end
    /// return [`Project::total_duration`].
    pub fn slide_start(&self, index: usize) -> f32 {
        self.slides
            .iter()
            .take(index)
            .map(|slide| slide.duration)
            .sum()
    }

    /// Locates a timeline time as `(slide_index, local_slide_time)`.
    ///
    /// The lookup clamps to the project's valid range. Exact internal
    /// boundaries select the following slide at local time zero; the exact
    /// project end selects the final slide at its duration. NaN and negative
    /// times select the first slide at zero. Empty projects return `(0, 0)`.
    pub fn locate_time(&self, time: f32) -> (usize, f32) {
        let Some(first) = self.slides.first() else {
            return (0, 0.0);
        };
        if time.is_nan() || time <= 0.0 {
            return (0, 0.0);
        }

        let mut start = 0.0;
        for (index, slide) in self.slides.iter().enumerate() {
            let end = start + slide.duration;
            if time < end || index + 1 == self.slides.len() {
                let local = if time.is_infinite() && time.is_sign_positive() {
                    slide.duration
                } else {
                    (time - start).clamp(0.0, slide.duration)
                };
                return (index, local);
            }
            start = end;
        }

        // The loop always returns for a nonempty slide list. Keep a total
        // fallback for readability if that implementation changes later.
        let _ = first;
        (self.slides.len() - 1, self.slides.last().unwrap().duration)
    }

    /// Strict variant of [`Project::locate_time`]. Returns `None` for an empty
    /// project, a non-finite/negative time, or a time beyond the total duration.
    pub fn try_locate_time(&self, time: f32) -> Option<(usize, f32)> {
        if self.slides.is_empty() || !time.is_finite() || time < 0.0 || time > self.total_duration()
        {
            return None;
        }
        Some(self.locate_time(time))
    }

    /// Returns one greater than the largest slide or element ID, or `None`
    /// when `u64::MAX` is already in use and the ID space is exhausted.
    pub fn next_id(&self) -> Option<u64> {
        let maximum = self.slides.iter().fold(0_u64, |maximum, slide| {
            let slide_max = slide
                .elements
                .iter()
                .fold(slide.id, |current, element| current.max(element.id));
            maximum.max(slide_max)
        });
        maximum.checked_add(1)
    }

    /// Validates the complete document, including finite numbers, positive
    /// dimensions and durations, ordered keyframes, and globally unique IDs.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.format_version != FORMAT_VERSION {
            return Err(ValidationError::UnsupportedFormatVersion {
                found: self.format_version,
                expected: FORMAT_VERSION,
            });
        }
        if self.width == 0 || self.height == 0 {
            return Err(ValidationError::InvalidDimensions {
                width: self.width,
                height: self.height,
            });
        }
        if self.fps == 0 {
            return Err(ValidationError::InvalidFps { fps: self.fps });
        }
        if self.slides.is_empty() {
            return Err(ValidationError::EmptySlides);
        }

        ensure_finite(self.game.gravity, "game.gravity")?;
        ensure_finite(self.game.move_speed, "game.move_speed")?;
        ensure_finite(self.game.jump_speed, "game.jump_speed")?;
        ensure_nonnegative(self.game.move_speed, "game.move_speed")?;
        ensure_nonnegative(self.game.jump_speed, "game.jump_speed")?;

        let mut ids = HashSet::new();
        let mut cumulative_duration = 0.0_f32;
        for (slide_index, slide) in self.slides.iter().enumerate() {
            if !ids.insert(slide.id) {
                return Err(ValidationError::DuplicateId { id: slide.id });
            }
            let slide_path = format!("slides[{slide_index}]");
            ensure_positive(slide.duration, &format!("{slide_path}.duration"))?;
            cumulative_duration += slide.duration;
            ensure_finite(
                cumulative_duration,
                "project.total_duration (cumulative slide durations)",
            )?;

            for (element_index, element) in slide.elements.iter().enumerate() {
                if !ids.insert(element.id) {
                    return Err(ValidationError::DuplicateId { id: element.id });
                }
                let element_path = format!("{slide_path}.elements[{element_index}]");
                validate_transform(&element.transform, &format!("{element_path}.transform"))?;
                ensure_finite(
                    element.corner_radius,
                    &format!("{element_path}.corner_radius"),
                )?;
                ensure_nonnegative(
                    element.corner_radius,
                    &format!("{element_path}.corner_radius"),
                )?;
                if let ElementKind::Text {
                    font_size, style, ..
                } = &element.kind
                {
                    ensure_positive(*font_size, &format!("{element_path}.kind.font_size"))?;
                    ensure_positive(
                        style.line_spacing,
                        &format!("{element_path}.kind.style.line_spacing"),
                    )?;
                    ensure_finite(
                        style.line_spacing,
                        &format!("{element_path}.kind.style.line_spacing"),
                    )?;
                    ensure_finite(
                        style.letter_spacing,
                        &format!("{element_path}.kind.style.letter_spacing"),
                    )?;
                }

                let mut previous_time = None;
                for (keyframe_index, keyframe) in element.keyframes.iter().enumerate() {
                    let keyframe_path = format!("{element_path}.keyframes[{keyframe_index}]");
                    ensure_finite(keyframe.time, &format!("{keyframe_path}.time"))?;
                    ensure_nonnegative(keyframe.time, &format!("{keyframe_path}.time"))?;
                    if let Some(previous) = previous_time
                        && keyframe.time <= previous
                    {
                        return Err(ValidationError::InvalidValue {
                            path: format!("{keyframe_path}.time"),
                            reason: "must be strictly greater than the previous keyframe time",
                        });
                    }
                    previous_time = Some(keyframe.time);
                    validate_transform(&keyframe.transform, &format!("{keyframe_path}.transform"))?;
                }

                if let Some(body) = element.body {
                    let body_path = format!("{element_path}.body");
                    ensure_finite(body.velocity.x, &format!("{body_path}.velocity.x"))?;
                    ensure_finite(body.velocity.y, &format!("{body_path}.velocity.y"))?;
                    ensure_finite(body.gravity_scale, &format!("{body_path}.gravity_scale"))?;
                    ensure_finite(body.restitution, &format!("{body_path}.restitution"))?;
                    ensure_nonnegative(body.restitution, &format!("{body_path}.restitution"))?;
                }
            }
        }
        Ok(())
    }

    /// Serializes a validated project as pretty JSON, including a trailing
    /// newline suitable for `.rustage` files.
    pub fn to_json_pretty(&self) -> Result<String, ModelError> {
        self.validate()?;
        let mut json = serde_json::to_string_pretty(self)?;
        json.push('\n');
        Ok(json)
    }

    /// Deserializes and validates a project from JSON.
    pub fn from_json_str(json: &str) -> Result<Self, ModelError> {
        let project: Self = serde_json::from_str(json)?;
        project.validate()?;
        Ok(project)
    }

    /// Validates and atomically saves pretty JSON. A `.rustage` extension is
    /// conventional but is not forced. The temporary file is written in the
    /// destination directory and only replaces the destination after all
    /// bytes are flushed, so a failed save preserves any previous good file.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ModelError> {
        let path = path.as_ref();
        let json = self.to_json_pretty()?;
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        temporary.write_all(json.as_bytes())?;
        temporary.flush()?;
        temporary.as_file().sync_all()?;
        match fs::metadata(path) {
            Ok(metadata) => temporary
                .as_file()
                .set_permissions(metadata.permissions())?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        temporary
            .persist(path)
            .map_err(|error| ModelError::Io(error.error))?;
        Ok(())
    }

    /// Loads JSON and validates it before returning the project.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ModelError> {
        let json = fs::read_to_string(path)?;
        Self::from_json_str(&json)
    }
}

impl Default for Project {
    fn default() -> Self {
        Self::demo()
    }
}

fn validate_transform(transform: &Transform, path: &str) -> Result<(), ValidationError> {
    ensure_finite(transform.x, &format!("{path}.x"))?;
    ensure_finite(transform.y, &format!("{path}.y"))?;
    ensure_finite(transform.width, &format!("{path}.width"))?;
    ensure_finite(transform.height, &format!("{path}.height"))?;
    ensure_finite(transform.rotation, &format!("{path}.rotation"))?;
    ensure_finite(transform.opacity, &format!("{path}.opacity"))?;
    ensure_positive(transform.width, &format!("{path}.width"))?;
    ensure_positive(transform.height, &format!("{path}.height"))?;
    if !(0.0..=1.0).contains(&transform.opacity) {
        return Err(ValidationError::InvalidValue {
            path: format!("{path}.opacity"),
            reason: "must be between 0 and 1 inclusive",
        });
    }
    Ok(())
}

fn ensure_finite(value: f32, path: &str) -> Result<(), ValidationError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(ValidationError::NonFinite {
            path: path.to_owned(),
        })
    }
}

fn ensure_positive(value: f32, path: &str) -> Result<(), ValidationError> {
    ensure_finite(value, path)?;
    if value > 0.0 {
        Ok(())
    } else {
        Err(ValidationError::InvalidValue {
            path: path.to_owned(),
            reason: "must be greater than zero",
        })
    }
}

fn ensure_nonnegative(value: f32, path: &str) -> Result<(), ValidationError> {
    ensure_finite(value, path)?;
    if value >= 0.0 {
        Ok(())
    } else {
        Err(ValidationError::InvalidValue {
            path: path.to_owned(),
            reason: "must be nonnegative",
        })
    }
}

/// Structural and numeric project-validation failures.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ValidationError {
    #[error("unsupported format version {found}; expected {expected}")]
    UnsupportedFormatVersion { found: u32, expected: u32 },
    #[error("project dimensions must be positive, got {width}x{height}")]
    InvalidDimensions { width: u32, height: u32 },
    #[error("project fps must be greater than zero, got {fps}")]
    InvalidFps { fps: u32 },
    #[error("project must contain at least one slide")]
    EmptySlides,
    #[error("{path} must be finite")]
    NonFinite { path: String },
    #[error("{path} {reason}")]
    InvalidValue { path: String, reason: &'static str },
    #[error("duplicate slide/element ID {id}; IDs must be unique across the project")]
    DuplicateId { id: u64 },
}

/// Persistence or validation failure.
#[derive(Debug, Error)]
pub enum ModelError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid project: {0}")]
    Validation(#[from] ValidationError),
}

/// Backwards-friendly descriptive alias for [`ModelError`].
pub type ProjectError = ModelError;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-4, "{a} != {b}");
    }

    fn temporary_project_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "rustage-{}-{nonce}-{label}.rustage",
            std::process::id()
        ))
    }

    #[test]
    fn color_constructors_set_alpha() {
        assert_eq!(Color::rgb(1, 2, 3), Color::rgba(1, 2, 3, 255));
        assert_eq!(Color::rgba(4, 5, 6, 7).a, 7);
        assert_eq!(Color::default(), Color::WHITE);
    }

    #[test]
    fn transform_center_and_local_world_round_trip() {
        let transform = Transform {
            rotation: 90.0,
            ..Transform::new(100.0, 200.0, 40.0, 20.0)
        };
        assert_eq!(transform.center(), Vec2::new(120.0, 210.0));

        let unrotated = Transform::new(100.0, 200.0, 40.0, 20.0);
        assert_eq!(
            unrotated.local_to_world(Vec2::new(4.0, 6.0)),
            Vec2::new(104.0, 206.0)
        );

        for local in [
            Vec2::new(0.0, 0.0),
            Vec2::new(40.0, 0.0),
            Vec2::new(40.0, 20.0),
            Vec2::new(13.0, 7.0),
        ] {
            let world = transform.local_to_world(local);
            let round_trip = transform.world_to_local(world);
            close(round_trip.x, local.x);
            close(round_trip.y, local.y);
        }
        close(transform.local_to_world(Vec2::new(20.0, 10.0)).x, 120.0);
        close(transform.local_to_world(Vec2::new(20.0, 10.0)).y, 210.0);
    }

    #[test]
    fn interpolation_clamps_time_and_opacity() {
        let a = Transform {
            opacity: 0.25,
            ..Transform::new(0.0, 10.0, 100.0, 200.0)
        };
        let b = Transform {
            rotation: 90.0,
            opacity: 0.75,
            ..Transform::new(100.0, 30.0, 300.0, 400.0)
        };
        let middle = a.interpolate(&b, 0.5);
        close(middle.x, 50.0);
        close(middle.y, 20.0);
        close(middle.width, 200.0);
        close(middle.height, 300.0);
        close(middle.rotation, 45.0);
        close(middle.opacity, 0.5);
        assert_eq!(a.interpolate(&b, -10.0), a);
        assert_eq!(a.interpolate(&b, 10.0), b);

        let excessive = Transform { opacity: 4.0, ..a };
        close(excessive.interpolate(&b, 0.0).opacity, 1.0);
    }

    #[test]
    fn demo_is_valid_and_has_three_distinct_slides() {
        let project = Project::demo();
        project.validate().unwrap();
        assert_eq!(project.slides.len(), 3);
        assert_eq!(project.format_version, FORMAT_VERSION);
        assert!(
            project.slides[2]
                .elements
                .iter()
                .any(|element| element.body.is_some_and(|body| body.player))
        );
        assert_eq!(Project::default(), project);
        assert!(project.next_id().is_some_and(|id| id > 330));
        assert!(project.slides.iter().all(|slide| !slide.notes.is_empty()));
        close(
            project.total_duration(),
            project.slides.iter().map(|slide| slide.duration).sum(),
        );
    }

    #[test]
    fn timeline_lookup_handles_boundaries_and_clamping() {
        let project = Project {
            slides: vec![
                Slide::new(1, "A", Color::BLACK, 2.0),
                Slide::new(2, "B", Color::BLACK, 3.0),
                Slide::new(3, "C", Color::BLACK, 4.0),
            ],
            ..Project::new("Timeline", 100, 100, 30)
        };
        close(project.slide_start(0), 0.0);
        close(project.slide_start(2), 5.0);
        close(project.slide_start(99), 9.0);
        assert_eq!(project.locate_time(-1.0), (0, 0.0));
        assert_eq!(project.locate_time(1.0), (0, 1.0));
        assert_eq!(project.locate_time(2.0), (1, 0.0));
        assert_eq!(project.locate_time(5.0), (2, 0.0));
        assert_eq!(project.locate_time(9.0), (2, 4.0));
        assert_eq!(project.locate_time(100.0), (2, 4.0));
        assert_eq!(project.locate_time(f32::NAN), (0, 0.0));
        assert_eq!(project.try_locate_time(5.0), Some((2, 0.0)));
        assert_eq!(project.try_locate_time(9.1), None);
        assert_eq!(project.try_locate_time(f32::INFINITY), None);
    }

    #[test]
    fn validation_rejects_invalid_dimensions_durations_and_empty_slides() {
        let mut project = Project::new("Invalid", 0, 720, 60);
        assert!(matches!(
            project.validate(),
            Err(ValidationError::InvalidDimensions { .. })
        ));

        project = Project::new("Invalid", 1280, 720, 0);
        assert!(matches!(
            project.validate(),
            Err(ValidationError::InvalidFps { .. })
        ));

        project = Project::new("Invalid", 1280, 720, 60);
        project.slides.clear();
        assert_eq!(project.validate(), Err(ValidationError::EmptySlides));

        project = Project::new("Invalid", 1280, 720, 60);
        project.slides[0].duration = f32::NAN;
        assert!(matches!(
            project.validate(),
            Err(ValidationError::NonFinite { .. })
        ));

        project.slides[0].duration = 0.0;
        assert!(matches!(
            project.validate(),
            Err(ValidationError::InvalidValue { .. })
        ));
    }

    #[test]
    fn validation_rejects_nonfinite_values_and_nonpositive_element_sizes() {
        let mut project = Project::new("Invalid", 100, 100, 30);
        project.slides[0].elements.push(Element::rectangle(
            10,
            "Bad",
            Color::WHITE,
            Transform::new(0.0, 0.0, f32::INFINITY, 10.0),
        ));
        assert!(matches!(
            project.validate(),
            Err(ValidationError::NonFinite { .. })
        ));

        project.slides[0].elements[0].transform = Transform::new(0.0, 0.0, -1.0, 10.0);
        assert!(matches!(
            project.validate(),
            Err(ValidationError::InvalidValue { .. })
        ));
    }

    #[test]
    fn validation_rejects_duplicate_ids_across_slides_and_elements() {
        let mut project = Project::new("Invalid", 100, 100, 30);
        project.slides[0].elements.push(Element::rectangle(
            1,
            "Conflicts with slide ID",
            Color::WHITE,
            Transform::default(),
        ));
        assert_eq!(
            project.validate(),
            Err(ValidationError::DuplicateId { id: 1 })
        );

        let mut project = Project::new("Invalid", 100, 100, 30);
        project
            .slides
            .push(Slide::new(2, "Second", Color::BLACK, 2.0));
        for slide in &mut project.slides {
            slide.elements.push(Element::rectangle(
                42,
                "Repeated element ID",
                Color::WHITE,
                Transform::default(),
            ));
        }
        assert_eq!(
            project.validate(),
            Err(ValidationError::DuplicateId { id: 42 })
        );
    }

    #[test]
    fn validation_rejects_unordered_keyframes() {
        let mut project = Project::new("Invalid", 100, 100, 30);
        project.slides[0].elements.push(
            Element::rectangle(10, "Keys", Color::WHITE, Transform::default()).with_keyframes(
                vec![
                    Keyframe::new(1.0, Transform::default(), Easing::Linear),
                    Keyframe::new(1.0, Transform::default(), Easing::Linear),
                ],
            ),
        );
        assert!(matches!(
            project.validate(),
            Err(ValidationError::InvalidValue { .. })
        ));
    }

    #[test]
    fn next_id_scans_both_slides_and_elements() {
        let mut project = Project::new("IDs", 100, 100, 30);
        project.slides[0].id = 7;
        project.slides[0].elements.push(Element::rectangle(
            20,
            "Highest",
            Color::WHITE,
            Transform::default(),
        ));
        assert_eq!(project.next_id(), Some(21));
    }

    #[test]
    fn next_id_returns_none_when_id_space_is_exhausted() {
        let mut project = Project::new("IDs", 100, 100, 30);
        project.slides[0].id = u64::MAX - 1;
        assert_eq!(project.next_id(), Some(u64::MAX));
        project.slides[0].id = u64::MAX;
        assert_eq!(project.next_id(), None);

        project.slides[0].id = 1;
        project.slides[0].elements.push(Element::rectangle(
            u64::MAX,
            "Maximum",
            Color::WHITE,
            Transform::default(),
        ));
        assert_eq!(project.next_id(), None);
    }

    #[test]
    fn speaker_notes_round_trip_and_default_for_legacy_projects() {
        let mut project = Project::new("Notes", 100, 100, 30);
        project.slides[0].notes = "Remember to demo the timeline.".into();
        let json = project.to_json_pretty().unwrap();
        let loaded = Project::from_json_str(&json).unwrap();
        assert_eq!(loaded.slides[0].notes, "Remember to demo the timeline.");

        let mut legacy = serde_json::to_value(&project).unwrap();
        legacy["slides"][0].as_object_mut().unwrap().remove("notes");
        let loaded = Project::from_json_str(&legacy.to_string()).unwrap();
        assert_eq!(loaded.slides[0].notes, "");
    }

    #[test]
    fn pretty_json_save_load_round_trip_and_load_validation() {
        let project = Project::demo();
        let path = temporary_project_path("round-trip");
        fs::write(&path, b"previous contents").unwrap();
        project.save(&path).unwrap();
        let json = fs::read_to_string(&path).unwrap();
        assert!(json.ends_with('\n'));
        assert!(json.contains("\n  \"format_version\": 1,"));
        let loaded = Project::load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(loaded, project);

        let mut value = serde_json::to_value(&project).unwrap();
        value["width"] = serde_json::json!(0);
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();
        assert!(matches!(
            Project::load(&path),
            Err(ModelError::Validation(
                ValidationError::InvalidDimensions { .. }
            ))
        ));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn save_validates_before_writing() {
        let mut project = Project::new("Invalid", 100, 100, 30);
        project.slides.clear();
        let path = temporary_project_path("invalid-save");
        assert!(matches!(
            project.save(&path),
            Err(ModelError::Validation(ValidationError::EmptySlides))
        ));
        assert!(!path.exists());
    }

    #[test]
    fn failed_save_preserves_existing_file() {
        let mut project = Project::new("Invalid", 100, 100, 30);
        project.slides.clear();
        let path = temporary_project_path("preserve-save");
        fs::write(&path, b"previous good project").unwrap();
        assert!(project.save(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"previous good project");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn persist_failure_preserves_destination_and_cleans_temporary_file() {
        let project = Project::new("Valid", 100, 100, 30);
        let parent = tempfile::tempdir().unwrap();
        let directory = parent.path().join("destination");
        fs::create_dir(&directory).unwrap();
        let sentinel = directory.join("sentinel");
        fs::write(&sentinel, b"keep me").unwrap();

        assert!(matches!(project.save(&directory), Err(ModelError::Io(_))));
        assert_eq!(fs::read(&sentinel).unwrap(), b"keep me");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn save_preserves_existing_permissions() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = Project::new("Permissions", 100, 100, 30);
        let path = temporary_project_path("permissions");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        project.save(&path).unwrap();

        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        fs::remove_file(path).unwrap();
    }
}
