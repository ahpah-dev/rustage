//! Dependency-light, safe software rendering for slides and game worlds.
//!
//! The renderer works in logical coordinates and samples output pixels at their
//! centers.  Shapes are transformed back into element-local coordinates, which
//! makes rotation around the element center exact and avoids intermediate
//! image allocations.  Text uses the original 5x7 bitmap font below; no font
//! files, operating-system APIs, or unsafe code are involved.

use std::error::Error;
use std::fmt;

use image::{Rgb, RgbImage};

use crate::animation::sample_transform;
use crate::engine::GameWorld;
use crate::model::{Color, ElementKind, Slide, Transform};

/// Largest single output dimension accepted by the software renderer.
///
/// This also keeps dimensions within the JPEG encoder's `u16` size limit when
/// frames are exported through `video.rs`.
pub const MAX_OUTPUT_DIMENSION: u32 = 16_384;
/// Largest accepted output image area (16,777,216 pixels, or 48 MiB of RGB).
pub const MAX_OUTPUT_PIXELS: u64 = 16_777_216;

/// Errors produced before or while allocating/rendering a frame.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderError {
    /// Output width and height must both be non-zero.
    InvalidOutputDimensions { width: u32, height: u32 },
    /// Output dimensions exceed the renderer's explicit safety limits.
    OutputTooLarge { width: u32, height: u32 },
    /// Logical dimensions must be finite and strictly positive.
    InvalidLogicalDimensions { width: f64, height: f64 },
    /// The operating system refused the frame allocation.
    AllocationFailed { width: u32, height: u32 },
}

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOutputDimensions { width, height } => write!(
                formatter,
                "output dimensions must be non-zero (got {width}x{height})"
            ),
            Self::OutputTooLarge { width, height } => write!(
                formatter,
                "output dimensions {width}x{height} exceed the renderer safety limits"
            ),
            Self::InvalidLogicalDimensions { width, height } => write!(
                formatter,
                "logical dimensions must be finite and positive (got {width}x{height})"
            ),
            Self::AllocationFailed { width, height } => {
                write!(formatter, "could not allocate a {width}x{height} RGB frame")
            }
        }
    }
}

impl Error for RenderError {}

/// Render one slide at a local animation time.
///
/// `logical_width` and `logical_height` define the slide coordinate system;
/// output dimensions may differ and are scaled independently on each axis.
pub fn render_slide(
    slide: &Slide,
    logical_width: u32,
    logical_height: u32,
    time: f32,
    output_width: u32,
    output_height: u32,
) -> Result<RgbImage, RenderError> {
    let mut image = new_canvas(
        f64::from(logical_width),
        f64::from(logical_height),
        output_width,
        output_height,
        Rgba::from(slide.background),
    )?;
    let logical_width = f64::from(logical_width);
    let logical_height = f64::from(logical_height);

    for element in &slide.elements {
        let transform = sample_transform(element, time);
        let kind = draw_kind(&element.kind, element.corner_radius);
        draw_element(
            &mut image,
            logical_width,
            logical_height,
            kind,
            Rgba::from(element.color),
            Geometry::from(&transform),
            element.shadow,
        );
    }
    Ok(image)
}

/// Render the current state of a game world.
pub fn render_world(
    world: &GameWorld,
    output_width: u32,
    output_height: u32,
) -> Result<RgbImage, RenderError> {
    let logical_width = f64::from(world.width());
    let logical_height = f64::from(world.height());
    let mut image = new_canvas(
        logical_width,
        logical_height,
        output_width,
        output_height,
        Rgba::from(world.background()),
    )?;

    for body in world.bodies() {
        draw_element(
            &mut image,
            logical_width,
            logical_height,
            draw_kind(&body.element.kind, body.element.corner_radius),
            Rgba::from(body.element.color),
            Geometry::from(&body.transform),
            body.element.shadow,
        );
    }
    Ok(image)
}

fn draw_kind(kind: &ElementKind, corner_radius: f32) -> DrawKind<'_> {
    match kind {
        ElementKind::Rectangle => DrawKind::Rectangle {
            corner_radius: f64::from(corner_radius),
        },
        ElementKind::Ellipse => DrawKind::Ellipse,
        ElementKind::Text {
            text,
            font_size,
            style,
        } => DrawKind::Text {
            text,
            font_size: f64::from(*font_size),
            line_spacing: f64::from(style.line_spacing),
        },
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

impl From<Color> for Rgba {
    fn from(color: Color) -> Self {
        Self {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Geometry {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rotation: f64,
    opacity: f64,
}

impl From<&Transform> for Geometry {
    fn from(transform: &Transform) -> Self {
        Self {
            x: f64::from(transform.x),
            y: f64::from(transform.y),
            width: f64::from(transform.width),
            height: f64::from(transform.height),
            rotation: f64::from(transform.rotation),
            opacity: f64::from(transform.opacity),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum DrawKind<'a> {
    Rectangle {
        corner_radius: f64,
    },
    Ellipse,
    Text {
        text: &'a str,
        font_size: f64,
        line_spacing: f64,
    },
}

fn validate_output_dimensions(width: u32, height: u32) -> Result<(), RenderError> {
    if width == 0 || height == 0 {
        return Err(RenderError::InvalidOutputDimensions { width, height });
    }
    let pixels = u64::from(width) * u64::from(height);
    if width > MAX_OUTPUT_DIMENSION || height > MAX_OUTPUT_DIMENSION || pixels > MAX_OUTPUT_PIXELS {
        return Err(RenderError::OutputTooLarge { width, height });
    }
    Ok(())
}

fn validate_logical_dimensions(width: f64, height: f64) -> Result<(), RenderError> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(RenderError::InvalidLogicalDimensions { width, height });
    }
    Ok(())
}

fn allocate_image(width: u32, height: u32) -> Result<RgbImage, RenderError> {
    validate_output_dimensions(width, height)?;
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or(RenderError::OutputTooLarge { width, height })?;
    let byte_len = pixels
        .checked_mul(3)
        .ok_or(RenderError::OutputTooLarge { width, height })?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(byte_len)
        .map_err(|_| RenderError::AllocationFailed { width, height })?;
    bytes.resize(byte_len, 0);
    RgbImage::from_raw(width, height, bytes).ok_or(RenderError::AllocationFailed { width, height })
}

fn new_canvas(
    logical_width: f64,
    logical_height: f64,
    output_width: u32,
    output_height: u32,
    background: Rgba,
) -> Result<RgbImage, RenderError> {
    validate_logical_dimensions(logical_width, logical_height)?;
    let mut image = allocate_image(output_width, output_height)?;
    // RGB has no destination alpha.  Composite a translucent background over
    // opaque black so its alpha is handled deterministically as well.
    let alpha = f64::from(background.a) / 255.0;
    for pixel in image.pixels_mut() {
        blend_pixel(pixel, background, alpha);
    }
    Ok(image)
}

fn blend_pixel(pixel: &mut Rgb<u8>, color: Rgba, alpha: f64) {
    if !alpha.is_finite() || alpha <= 0.0 {
        return;
    }
    if alpha >= 1.0 {
        *pixel = Rgb([color.r, color.g, color.b]);
        return;
    }
    let inverse = 1.0 - alpha;
    let destination = pixel.0;
    *pixel = Rgb([
        blend_channel(color.r, destination[0], alpha, inverse),
        blend_channel(color.g, destination[1], alpha, inverse),
        blend_channel(color.b, destination[2], alpha, inverse),
    ]);
}

fn blend_channel(source: u8, destination: u8, alpha: f64, inverse: f64) -> u8 {
    (f64::from(source) * alpha + f64::from(destination) * inverse).round() as u8
}

#[derive(Clone, Copy)]
struct ElementGeometry {
    width: f64,
    height: f64,
    center_x: f64,
    center_y: f64,
    cos: f64,
    sin: f64,
}

impl ElementGeometry {
    fn new(transform: Geometry) -> Option<Self> {
        if !transform.x.is_finite()
            || !transform.y.is_finite()
            || !transform.width.is_finite()
            || !transform.height.is_finite()
            || !transform.rotation.is_finite()
            || !transform.opacity.is_finite()
            || transform.width <= 0.0
            || transform.height <= 0.0
        {
            return None;
        }
        let angle = transform.rotation.rem_euclid(360.0).to_radians();
        let (sin, cos) = angle.sin_cos();
        Some(Self {
            width: transform.width,
            height: transform.height,
            center_x: transform.x + transform.width * 0.5,
            center_y: transform.y + transform.height * 0.5,
            cos,
            sin,
        })
    }

    fn world_to_local(self, x: f64, y: f64) -> (f64, f64) {
        let dx = x - self.center_x;
        let dy = y - self.center_y;
        (
            self.cos * dx + self.sin * dy + self.width * 0.5,
            -self.sin * dx + self.cos * dy + self.height * 0.5,
        )
    }

    fn local_to_world(self, x: f64, y: f64) -> (f64, f64) {
        let dx = x - self.width * 0.5;
        let dy = y - self.height * 0.5;
        (
            self.center_x + self.cos * dx - self.sin * dy,
            self.center_y + self.sin * dx + self.cos * dy,
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct TextMetrics {
    scale: f64,
    line_height: f64,
    line_count: usize,
    width: f64,
    height: f64,
}

fn text_metrics(text: &str, font_size: f64, line_spacing: f64) -> Option<TextMetrics> {
    if !font_size.is_finite() || font_size <= 0.0 {
        return None;
    }
    let scale = font_size / 7.0;
    let line_height = scale * 8.0 * line_spacing.max(0.5);
    if !scale.is_finite() || !line_height.is_finite() || scale <= 0.0 || line_height <= 0.0 {
        return None;
    }
    let mut line_count = 0usize;
    let mut max_columns = 0usize;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        line_count = line_count.saturating_add(1);
        max_columns = max_columns.max(line.chars().count());
    }
    let width = max_columns as f64 * scale * 6.0;
    let height = line_count as f64 * line_height;
    if !width.is_finite() || !height.is_finite() {
        return None;
    }
    Some(TextMetrics {
        scale,
        line_height,
        line_count,
        width,
        height,
    })
}

const SHADOW_OFFSET_X: f64 = 6.0;
const SHADOW_OFFSET_Y: f64 = 8.0;

fn draw_element(
    image: &mut RgbImage,
    logical_width: f64,
    logical_height: f64,
    kind: DrawKind<'_>,
    color: Rgba,
    transform: Geometry,
    shadow: bool,
) {
    if !logical_width.is_finite()
        || !logical_height.is_finite()
        || logical_width <= 0.0
        || logical_height <= 0.0
        || !transform.opacity.is_finite()
    {
        return;
    }
    let opacity = transform.opacity.clamp(0.0, 1.0);
    let alpha = f64::from(color.a) / 255.0 * opacity;
    if alpha <= 0.0 {
        return;
    }
    let Some(geometry) = ElementGeometry::new(transform) else {
        return;
    };

    let metrics = match kind {
        DrawKind::Text {
            text,
            font_size,
            line_spacing,
            ..
        } => text_metrics(text, font_size, line_spacing),
        _ => None,
    };
    if matches!(kind, DrawKind::Text { .. }) && metrics.is_none() {
        return;
    }

    // Text may extend beyond its transform box.  Include both the box and the
    // measured text in the conservative dirty rectangle, without clipping the
    // glyphs to the box.
    let (bound_width, bound_height) = match metrics {
        Some(metrics) => (
            geometry.width.max(metrics.width),
            geometry.height.max(metrics.height),
        ),
        None => (geometry.width, geometry.height),
    };
    let corners = [
        geometry.local_to_world(0.0, 0.0),
        geometry.local_to_world(bound_width, 0.0),
        geometry.local_to_world(bound_width, bound_height),
        geometry.local_to_world(0.0, bound_height),
    ];
    let Some((mut min_x, mut max_x, mut min_y, mut max_y)) = bounds(corners) else {
        return;
    };
    // Drop shadows apply to shape elements only, and extend the dirty
    // rectangle so the offset shadow is not clipped.
    let shape_shadow = shadow && !matches!(kind, DrawKind::Text { .. });
    if shape_shadow {
        min_x -= SHADOW_OFFSET_X;
        max_x += SHADOW_OFFSET_X;
        min_y -= SHADOW_OFFSET_Y;
        max_y += SHADOW_OFFSET_Y;
    }

    let scale_x = image.width() as f64 / logical_width;
    let scale_y = image.height() as f64 / logical_height;
    let Some((start_x, end_x)) = output_range(min_x, max_x, scale_x, image.width()) else {
        return;
    };
    let Some((start_y, end_y)) = output_range(min_y, max_y, scale_y, image.height()) else {
        return;
    };

    let covers = |lx: f64, ly: f64| -> bool {
        match kind {
            DrawKind::Rectangle { corner_radius } => {
                if corner_radius > 0.0 {
                    rounded_rect_contains(lx, ly, geometry.width, geometry.height, corner_radius)
                } else {
                    lx >= 0.0 && lx <= geometry.width && ly >= 0.0 && ly <= geometry.height
                }
            }
            DrawKind::Ellipse => {
                let nx = (lx - geometry.width * 0.5) / (geometry.width * 0.5);
                let ny = (ly - geometry.height * 0.5) / (geometry.height * 0.5);
                nx * nx + ny * ny <= 1.0
            }
            DrawKind::Text { text, .. } => metrics.is_some_and(|m| text_pixel(text, m, lx, ly)),
        }
    };

    for output_y in start_y..end_y {
        let logical_y = (f64::from(output_y) + 0.5) / scale_y;
        for output_x in start_x..end_x {
            let logical_x = (f64::from(output_x) + 0.5) / scale_x;
            if shape_shadow {
                let (sx, sy) = geometry
                    .world_to_local(logical_x - SHADOW_OFFSET_X, logical_y - SHADOW_OFFSET_Y);
                if covers(sx, sy) {
                    blend_pixel(
                        image.get_pixel_mut(output_x, output_y),
                        Rgba {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 255,
                        },
                        0.30 * alpha,
                    );
                }
            }
            let (local_x, local_y) = geometry.world_to_local(logical_x, logical_y);
            if covers(local_x, local_y) {
                blend_pixel(image.get_pixel_mut(output_x, output_y), color, alpha);
            }
        }
    }
}

/// Exact coverage test for a rounded rectangle: the point must lie within the
/// outer bounds and within `radius` of the inner rectangle shrunk by `radius`.
fn rounded_rect_contains(x: f64, y: f64, w: f64, h: f64, radius: f64) -> bool {
    if !x.is_finite() || !y.is_finite() || x < 0.0 || y < 0.0 || x > w || y > h {
        return false;
    }
    let r = radius.min(w.min(h) * 0.5);
    if r <= 0.0 {
        return true;
    }
    let dx = if x < r {
        r - x
    } else if x > w - r {
        x - (w - r)
    } else {
        0.0
    };
    let dy = if y < r {
        r - y
    } else if y > h - r {
        y - (h - r)
    } else {
        0.0
    };
    dx * dx + dy * dy <= r * r
}

fn bounds(corners: [(f64, f64); 4]) -> Option<(f64, f64, f64, f64)> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in corners {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    Some((min_x, max_x, min_y, max_y))
}

fn output_range(min: f64, max: f64, scale: f64, limit: u32) -> Option<(u32, u32)> {
    if !min.is_finite() || !max.is_finite() || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let lower = (min * scale).floor();
    let upper = (max * scale).ceil();
    if !lower.is_finite() || !upper.is_finite() || upper <= 0.0 || lower >= f64::from(limit) {
        return None;
    }
    let start = lower.max(0.0) as u32;
    let end = upper.clamp(0.0, f64::from(limit)) as u32;
    (end > start).then_some((start, end))
}

fn text_pixel(text: &str, metrics: TextMetrics, x: f64, y: f64) -> bool {
    if !x.is_finite() || !y.is_finite() || x < 0.0 || y < 0.0 {
        return false;
    }
    let line_index = (y / metrics.line_height).floor();
    if line_index < 0.0 || line_index >= metrics.line_count as f64 {
        return false;
    }
    let line_y = y - line_index * metrics.line_height;
    if line_y < 0.0 || line_y >= metrics.scale * 7.0 {
        return false;
    }
    let row = (line_y / metrics.scale).floor() as usize;
    if row >= 7 {
        return false;
    }
    let Some(line) = text
        .split('\n')
        .nth(line_index as usize)
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
    else {
        return false;
    };

    let mut pen_x = 0.0;
    for character in line.chars() {
        let glyph = glyph_rows(character);
        let glyph_width = metrics.scale * 5.0;
        if x >= pen_x && x < pen_x + glyph_width {
            let column = ((x - pen_x) / metrics.scale).floor() as usize;
            return column < 5 && glyph[row] & (1 << (4 - column)) != 0;
        }
        pen_x += metrics.scale * 6.0;
    }
    false
}

/// Original 5x7 glyphs, stored as seven rows of five bits (bit 4 is leftmost).
/// ASCII lowercase is folded to uppercase; every unsupported scalar uses `?`.
fn glyph_rows(character: char) -> [u8; 7] {
    match character.to_ascii_uppercase() {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110,
        ],
        '6' => [
            0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110,
        ],
        ' ' => [0; 7],
        '!' => [
            0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100,
        ],
        '"' => [0b01010, 0b01010, 0b01010, 0, 0, 0, 0],
        '#' => [
            0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010,
        ],
        '$' => [
            0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100,
        ],
        '%' => [
            0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011,
        ],
        '&' => [
            0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101,
        ],
        '\'' => [0b00100, 0b00100, 0b01000, 0, 0, 0, 0],
        '(' => [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
        ')' => [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
        '*' => [0, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0],
        '+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        ',' => [0, 0, 0, 0, 0b00100, 0b00100, 0b01000],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '.' => [0, 0, 0, 0, 0, 0b00110, 0b00110],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        ':' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0],
        ';' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0b01000],
        '<' => [
            0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010,
        ],
        '=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        '>' => [
            0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000,
        ],
        '?' => [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100,
        ],
        '@' => [
            0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110,
        ],
        '[' => [
            0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110,
        ],
        '\\' => [
            0b10000, 0b01000, 0b01000, 0b00100, 0b00010, 0b00010, 0b00001,
        ],
        ']' => [
            0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110,
        ],
        '^' => [0b00100, 0b01010, 0b10001, 0, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0b11111],
        '`' => [0b01000, 0b00100, 0b00010, 0, 0, 0, 0],
        '{' => [
            0b00010, 0b00100, 0b00100, 0b01000, 0b00100, 0b00100, 0b00010,
        ],
        '|' => [
            0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        '}' => [
            0b01000, 0b00100, 0b00100, 0b00010, 0b00100, 0b00100, 0b01000,
        ],
        '~' => [0, 0, 0b01001, 0b10110, 0, 0, 0],
        _ => glyph_rows('?'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Element;

    const OPAQUE: Rgba = Rgba {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    const BLUE: Rgba = Rgba {
        r: 0,
        g: 0,
        b: 255,
        a: 255,
    };
    const RED: Rgba = Rgba {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };

    fn geometry(x: f64, y: f64, width: f64, height: f64) -> Geometry {
        Geometry {
            x,
            y,
            width,
            height,
            rotation: 0.0,
            opacity: 1.0,
        }
    }

    fn canvas(width: u32, height: u32) -> RgbImage {
        new_canvas(width as f64, height as f64, width, height, BLUE).unwrap()
    }

    #[test]
    fn rejects_zero_and_huge_dimensions_without_allocating() {
        assert!(matches!(
            allocate_image(0, 10),
            Err(RenderError::InvalidOutputDimensions {
                width: 0,
                height: 10
            })
        ));
        assert!(matches!(
            allocate_image(10, 0),
            Err(RenderError::InvalidOutputDimensions {
                width: 10,
                height: 0
            })
        ));
        assert!(matches!(
            allocate_image(u32::MAX, u32::MAX),
            Err(RenderError::OutputTooLarge { .. })
        ));
        assert!(matches!(
            allocate_image(MAX_OUTPUT_DIMENSION + 1, 1),
            Err(RenderError::OutputTooLarge { .. })
        ));
        assert!(matches!(
            new_canvas(0.0, 1.0, 1, 1, OPAQUE),
            Err(RenderError::InvalidLogicalDimensions { .. })
        ));
        assert!(matches!(
            new_canvas(f64::NAN, 1.0, 1, 1, OPAQUE),
            Err(RenderError::InvalidLogicalDimensions { .. })
        ));
    }

    #[test]
    fn background_alpha_is_composited_over_black() {
        let translucent = Rgba {
            r: 200,
            g: 100,
            b: 50,
            a: 128,
        };
        let image = new_canvas(1.0, 1.0, 1, 1, translucent).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [100, 50, 25]);
        let transparent = new_canvas(1.0, 1.0, 1, 1, Rgba::default()).unwrap();
        assert_eq!(transparent.get_pixel(0, 0).0, [0, 0, 0]);
    }

    #[test]
    fn rectangle_scales_and_alpha_blends() {
        let mut image = canvas(4, 4);
        draw_element(
            &mut image,
            2.0,
            2.0,
            DrawKind::Rectangle { corner_radius: 0.0 },
            RED,
            geometry(0.0, 0.0, 1.0, 1.0),
            false,
        );
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(image.get_pixel(1, 1).0, [255, 0, 0]);
        assert_eq!(image.get_pixel(2, 0).0, [0, 0, 255]);
        assert_eq!(image.get_pixel(0, 2).0, [0, 0, 255]);

        let mut translucent = geometry(0.0, 0.0, 2.0, 2.0);
        translucent.opacity = 0.5;
        let mut blended = canvas(1, 1);
        draw_element(
            &mut blended,
            1.0,
            1.0,
            DrawKind::Rectangle { corner_radius: 0.0 },
            RED,
            translucent,
            false,
        );
        assert_eq!(blended.get_pixel(0, 0).0, [128, 0, 128]);
    }

    #[test]
    fn zero_opacity_and_degenerate_transforms_are_noops() {
        let mut image = canvas(2, 2);
        let before = image.clone();
        let mut transparent = geometry(0.0, 0.0, 2.0, 2.0);
        transparent.opacity = 0.0;
        draw_element(
            &mut image,
            2.0,
            2.0,
            DrawKind::Rectangle { corner_radius: 0.0 },
            RED,
            transparent,
            false,
        );
        draw_element(
            &mut image,
            2.0,
            2.0,
            DrawKind::Rectangle { corner_radius: 0.0 },
            RED,
            geometry(0.0, 0.0, 0.0, 2.0),
            false,
        );
        let mut non_finite = geometry(0.0, 0.0, 2.0, 2.0);
        non_finite.rotation = f64::NAN;
        draw_element(
            &mut image,
            2.0,
            2.0,
            DrawKind::Rectangle { corner_radius: 0.0 },
            RED,
            non_finite,
            false,
        );
        assert_eq!(image, before);
    }

    #[test]
    fn ellipse_excludes_corners_and_includes_center() {
        let mut image = canvas(5, 5);
        draw_element(
            &mut image,
            5.0,
            5.0,
            DrawKind::Ellipse,
            RED,
            geometry(0.0, 0.0, 5.0, 5.0),
            false,
        );
        assert_eq!(image.get_pixel(2, 2).0, [255, 0, 0]);
        assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255]);
        assert_eq!(image.get_pixel(4, 4).0, [0, 0, 255]);
    }

    #[test]
    fn rotation_is_around_the_element_center() {
        let transform = geometry(1.0, 2.0, 4.0, 2.0);
        let mut rotated = transform;
        rotated.rotation = 90.0;
        let geometry = ElementGeometry::new(rotated).unwrap();
        let center = geometry.local_to_world(2.0, 1.0);
        assert!((center.0 - 3.0).abs() < 1e-9);
        assert!((center.1 - 3.0).abs() < 1e-9);
        let top = geometry.local_to_world(2.0, 0.0);
        let round_trip = geometry.world_to_local(top.0, top.1);
        assert!((round_trip.0 - 2.0).abs() < 1e-9);
        assert!((round_trip.1 - 0.0).abs() < 1e-9);
        // Local top-center rotates to the right of the center in screen space.
        assert!(top.0 > center.0);
        assert!((top.1 - center.1).abs() < 1e-9);
    }

    #[test]
    fn offscreen_and_non_finite_elements_are_ignored() {
        let mut image = canvas(2, 2);
        let before = image.clone();
        draw_element(
            &mut image,
            2.0,
            2.0,
            DrawKind::Rectangle { corner_radius: 0.0 },
            RED,
            geometry(100.0, 100.0, 2.0, 2.0),
            false,
        );
        draw_element(
            &mut image,
            2.0,
            2.0,
            DrawKind::Rectangle { corner_radius: 0.0 },
            RED,
            geometry(f64::INFINITY, 0.0, 2.0, 2.0),
            false,
        );
        assert_eq!(image, before);
        assert_eq!(output_range(-10.0, -1.0, 1.0, 2), None);
        assert_eq!(output_range(10.0, 20.0, 1.0, 2), None);
    }

    #[test]
    fn font_folds_lowercase_and_substitutes_unknown_glyphs() {
        assert_eq!(glyph_rows('a'), glyph_rows('A'));
        assert_eq!(glyph_rows('z'), glyph_rows('Z'));
        assert_eq!(glyph_rows('é'), glyph_rows('?'));
        assert_eq!(glyph_rows('🦀'), glyph_rows('?'));
        assert_eq!(glyph_rows(' '), [0; 7]);
        for character in ('A'..='Z').chain('0'..='9') {
            assert_ne!(glyph_rows(character), [0; 7], "missing glyph {character}");
        }
    }

    #[test]
    fn text_renders_bitmap_pixels_and_newlines() {
        let metrics = text_metrics("A\nA", 7.0, 1.2).unwrap();
        assert_eq!(metrics.scale, 1.0);
        assert_eq!(metrics.line_height, 9.6);
        assert_eq!(metrics.line_count, 2);
        assert!(text_pixel("A\nA", metrics, 1.5, 0.5));
        assert!(!text_pixel("A\nA", metrics, 0.5, 0.5));
        assert!(!text_pixel("A\nA", metrics, 1.5, 7.5));
        assert!(text_pixel("A\nA", metrics, 1.5, 10.1));
        assert!(text_pixel(
            "A\r\nA",
            text_metrics("A\r\nA", 7.0, 1.2).unwrap(),
            1.5,
            10.1
        ));
    }

    #[test]
    fn text_draws_to_an_rgb_image() {
        let mut image = canvas(5, 7);
        draw_element(
            &mut image,
            5.0,
            7.0,
            DrawKind::Text {
                text: "a",
                font_size: 7.0,
                line_spacing: 1.2,
            },
            RED,
            geometry(0.0, 0.0, 5.0, 7.0),
            false,
        );
        assert_eq!(image.get_pixel(1, 0).0, [255, 0, 0]);
        assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255]);
        assert_eq!(image.get_pixel(0, 3).0, [255, 0, 0]);
    }

    #[test]
    fn invalid_text_metrics_are_rejected() {
        assert!(text_metrics("A", 0.0, 1.2).is_none());
        assert!(text_metrics("A", -1.0, 1.2).is_none());
        assert!(text_metrics("A", f64::NAN, 1.2).is_none());
        assert!(text_metrics("A", f64::INFINITY, 1.2).is_none());
        assert!(!text_pixel(
            "A",
            text_metrics("A", 7.0, 1.2).unwrap(),
            -1.0,
            0.0
        ));
        assert!(!text_pixel(
            "A",
            text_metrics("A", 7.0, 1.2).unwrap(),
            0.0,
            100.0
        ));
    }

    #[test]
    fn public_slide_renderer_draws_background_elements_and_text() {
        let slide = Slide::new(1, "test", Color::rgb(0, 0, 255), 1.0).with_elements(vec![
            Element::rectangle(
                1,
                "rectangle",
                Color::rgb(255, 0, 0),
                Transform::new(0.0, 0.0, 2.0, 2.0),
            ),
            Element::text(
                2,
                "text",
                "A",
                7.0,
                Color::rgb(255, 255, 255),
                Transform::new(0.0, 0.0, 5.0, 7.0),
            ),
        ]);
        let image = render_slide(&slide, 5, 7, 0.0, 5, 7).unwrap();
        // The rectangle covers the logical 2x2 corner; the text is drawn on
        // top of it and uses the same top-left local coordinate system.
        assert_eq!(image.get_pixel(4, 6).0, [255, 255, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [255, 255, 255]);
        assert_eq!(image.get_pixel(2, 6).0, [0, 0, 255]);
    }

    #[test]
    fn public_slide_renderer_validates_output_before_drawing() {
        let slide = Slide::new(1, "empty", Color::BLACK, 1.0);
        assert!(matches!(
            render_slide(&slide, 10, 10, 0.0, 0, 10),
            Err(RenderError::InvalidOutputDimensions { .. })
        ));
        assert!(matches!(
            render_slide(&slide, 10, 10, 0.0, u32::MAX, u32::MAX),
            Err(RenderError::OutputTooLarge { .. })
        ));
        assert!(matches!(
            render_slide(&slide, 0, 10, 0.0, 10, 10),
            Err(RenderError::InvalidLogicalDimensions { .. })
        ));
    }

    #[test]
    fn public_world_renderer_uses_body_transforms() {
        let slide = Slide::new(1, "world", Color::rgb(0, 0, 255), 1.0).with_elements(vec![
            Element::rectangle(
                1,
                "body",
                Color::rgb(255, 0, 0),
                Transform::new(0.0, 0.0, 1.0, 1.0),
            ),
        ]);
        let world = GameWorld::from_slide(&slide, &crate::model::GameSettings::default(), 2, 2);
        let image = render_world(&world, 2, 2).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(image.get_pixel(1, 1).0, [0, 0, 255]);
        assert!(matches!(
            render_world(&world, 0, 2),
            Err(RenderError::InvalidOutputDimensions { .. })
        ));
    }
}
