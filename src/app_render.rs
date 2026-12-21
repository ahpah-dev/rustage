use eframe::egui::{
    self, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui,
    Vec2 as EguiVec2,
};
use rustage::animation::sample_transform;
use rustage::engine::GameWorld;
use rustage::model::{
    Color, Element, ElementKind, FontFamily, Slide, TextAlign, Transform, Vec2 as ModelVec2,
};

#[derive(Clone, Copy, Debug)]
pub struct CanvasView {
    pub rect: Rect,
    pub scale: f32,
}

impl CanvasView {
    pub fn new(available: Rect, logical_width: u32, logical_height: u32) -> Self {
        Self::new_zoomed(
            available,
            logical_width,
            logical_height,
            1.0,
            EguiVec2::ZERO,
        )
    }

    /// Fit-to-view scale multiplied by `zoom`, with the view center offset by
    /// `pan` (screen pixels). Used by the editor canvas for wheel zoom and
    /// middle-mouse panning; thumbnails and present/play keep `new`.
    pub fn new_zoomed(
        available: Rect,
        logical_width: u32,
        logical_height: u32,
        zoom: f32,
        pan: EguiVec2,
    ) -> Self {
        let width = logical_width.max(1) as f32;
        let height = logical_height.max(1) as f32;
        let fit = (available.width() / width)
            .min(available.height() / height)
            .max(0.0001);
        let scale = (fit * zoom).max(0.0001);
        let size = EguiVec2::new(width * scale, height * scale);
        Self {
            rect: Rect::from_center_size(available.center() + pan, size),
            scale,
        }
    }

    pub fn point(self, x: f32, y: f32) -> Pos2 {
        self.rect.min + EguiVec2::new(x * self.scale, y * self.scale)
    }

    pub fn model_point(self, point: Pos2) -> ModelVec2 {
        let relative = point - self.rect.min;
        ModelVec2 {
            x: relative.x / self.scale,
            y: relative.y / self.scale,
        }
    }

    pub fn corners(self, transform: &Transform) -> Vec<Pos2> {
        let width = transform.width.max(0.0);
        let height = transform.height.max(0.0);
        [
            ModelVec2 { x: 0.0, y: 0.0 },
            ModelVec2 { x: width, y: 0.0 },
            ModelVec2 {
                x: width,
                y: height,
            },
            ModelVec2 { x: 0.0, y: height },
        ]
        .into_iter()
        .map(|point| {
            let world = transform.local_to_world(point);
            self.point(world.x, world.y)
        })
        .collect()
    }
}

pub fn allocate_canvas(
    ui: &mut Ui,
    logical_width: u32,
    logical_height: u32,
) -> (egui::Response, Painter, CanvasView) {
    let available = ui.available_rect_before_wrap();
    let (response, painter) = ui.allocate_painter(available.size(), Sense::click_and_drag());
    let view = CanvasView::new(response.rect, logical_width, logical_height);
    (response, painter, view)
}

pub fn color32(color: Color, opacity: f32) -> Color32 {
    let alpha = (f32::from(color.a) * opacity.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(color.r, color.g, color.b, alpha)
}

pub fn model_color(color: Color32) -> Color {
    let [r, g, b, a] = color.to_array();
    Color { r, g, b, a }
}

pub fn draw_slide(
    painter: &Painter,
    view: CanvasView,
    slide: &Slide,
    time: f32,
    selected_element: Option<u64>,
) {
    painter.rect_filled(
        view.rect,
        CornerRadius::ZERO,
        color32(slide.background, 1.0),
    );
    let painter = painter.with_clip_rect(view.rect);
    for element in &slide.elements {
        let transform = sample_transform(element, time);
        draw_element(&painter, view, element, &transform);
        if selected_element == Some(element.id) {
            draw_selection(&painter, view, &transform);
        }
    }
}

pub fn draw_world(painter: &Painter, view: CanvasView, world: &GameWorld) {
    painter.rect_filled(
        view.rect,
        CornerRadius::ZERO,
        color32(world.background(), 1.0),
    );
    let painter = painter.with_clip_rect(view.rect);
    for body in world.bodies() {
        draw_element(&painter, view, &body.element, &body.transform);
    }
}

fn draw_element(painter: &Painter, view: CanvasView, element: &Element, transform: &Transform) {
    let color = color32(element.color, transform.opacity);
    match &element.kind {
        ElementKind::Rectangle => {
            let radius = element
                .corner_radius
                .min(transform.width.abs().min(transform.height.abs()) * 0.5);
            let points = if radius > 0.5 {
                rounded_rect_points(view, transform, radius.max(0.0))
            } else {
                view.corners(transform)
            };
            if element.shadow {
                let offset = EguiVec2::new(4.0, 6.0) * view.scale;
                let shadow: Vec<Pos2> = points.iter().map(|p| *p + offset).collect();
                painter.add(Shape::convex_polygon(
                    shadow,
                    Color32::from_black_alpha(70),
                    Stroke::NONE,
                ));
            }
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        ElementKind::Ellipse => {
            let points: Vec<Pos2> = (0..48)
                .map(|index| {
                    let angle = index as f32 / 48.0 * std::f32::consts::TAU;
                    let local = ModelVec2 {
                        x: transform.width * (0.5 + 0.5 * angle.cos()),
                        y: transform.height * (0.5 + 0.5 * angle.sin()),
                    };
                    let world = transform.local_to_world(local);
                    view.point(world.x, world.y)
                })
                .collect();
            if element.shadow {
                let offset = EguiVec2::new(4.0, 6.0) * view.scale;
                let shadow: Vec<Pos2> = points.iter().map(|p| *p + offset).collect();
                painter.add(Shape::convex_polygon(
                    shadow,
                    Color32::from_black_alpha(70),
                    Stroke::NONE,
                ));
            }
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        ElementKind::Text {
            text,
            font_size,
            style,
        } => {
            let color = color32(element.color, 1.0);
            let scaled_size = (font_size * view.scale).max(4.0);

            // Select font based on family
            let font = match style.font_family {
                FontFamily::Sans => FontId::proportional(scaled_size),
                FontFamily::Serif => FontId::proportional(scaled_size),
                FontFamily::Mono => FontId::monospace(scaled_size),
                FontFamily::Rounded => FontId::proportional(scaled_size),
                FontFamily::Custom => FontId::proportional(scaled_size),
            };

            let wrap_width = (transform.width * view.scale).max(1.0);
            let galley = painter.layout(text.clone(), font, color, wrap_width);

            // Apply alignment offset
            let align_offset = match style.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (wrap_width - galley.size().x) * 0.5,
                TextAlign::Right => wrap_width - galley.size().x,
            };

            let angle = transform.rotation.to_radians();
            let original_pos = view.point(transform.x, transform.y);
            let center = view.point(
                transform.x + transform.width * 0.5,
                transform.y + transform.height * 0.5,
            );
            let pos = center
                + rotate(original_pos - center, angle)
                + EguiVec2::new(align_offset.max(0.0), 0.0);
            let mut text_shape = egui::epaint::TextShape::new(pos, galley, color);
            text_shape.angle = angle;
            text_shape.opacity_factor = transform.opacity.clamp(0.0, 1.0);
            painter.add(Shape::Text(text_shape));
        }
    }
}

/// Outline points for a rounded rectangle in world space, ready for the
/// canvas view. Corners are approximated with quarter-circle arcs.
fn rounded_rect_points(view: CanvasView, transform: &Transform, radius: f32) -> Vec<Pos2> {
    let w = transform.width.max(0.0);
    let h = transform.height.max(0.0);
    let r = radius.min(w.min(h) * 0.5).max(0.0);
    let segments = 6;
    let mut points = Vec::with_capacity(4 * (segments + 1));
    // Corner centers in local space, with the arc start angle for each.
    let corners = [
        (w - r, r, -std::f32::consts::FRAC_PI_2), // top-right
        (w - r, h - r, 0.0),                      // bottom-right
        (r, h - r, std::f32::consts::FRAC_PI_2),  // bottom-left
        (r, r, std::f32::consts::PI),             // top-left
    ];
    for (cx, cy, start) in corners {
        for step in 0..=segments {
            let angle = start + (step as f32 / segments as f32) * std::f32::consts::FRAC_PI_2;
            let local = ModelVec2 {
                x: cx + r * angle.cos(),
                y: cy + r * angle.sin(),
            };
            let world = transform.local_to_world(local);
            points.push(view.point(world.x, world.y));
        }
    }
    points
}

fn rotate(vector: EguiVec2, angle: f32) -> EguiVec2 {
    let (sin, cos) = angle.sin_cos();
    EguiVec2::new(
        vector.x * cos - vector.y * sin,
        vector.x * sin + vector.y * cos,
    )
}

fn draw_selection(painter: &Painter, view: CanvasView, transform: &Transform) {
    let mut points = view.corners(transform);
    if let Some(first) = points.first().copied() {
        points.push(first);
    }
    let color = crate::theme::accent();
    // Neon glow: wide translucent strokes under a crisp core line.
    for (width, alpha) in [(9.0, 22u8), (5.0, 45), (2.5, 90)] {
        painter.add(Shape::line(
            points.clone(),
            Stroke::new(width, crate::theme::with_alpha(color, alpha)),
        ));
    }
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
    for point in view.corners(transform) {
        painter.circle_filled(point, 6.0, crate::theme::with_alpha(color, 45));
        painter.circle_filled(point, 3.0, color);
    }
}

pub fn hit_test(slide: &Slide, time: f32, point: ModelVec2) -> Option<u64> {
    slide.elements.iter().rev().find_map(|element| {
        let transform = sample_transform(element, time);
        let local = transform.world_to_local(point);
        if local.x < 0.0 || local.y < 0.0 || local.x > transform.width || local.y > transform.height
        {
            return None;
        }
        if matches!(&element.kind, ElementKind::Ellipse) {
            let nx = (local.x / transform.width.max(0.0001)) * 2.0 - 1.0;
            let ny = (local.y / transform.height.max(0.0001)) * 2.0 - 1.0;
            (nx * nx + ny * ny <= 1.0).then_some(element.id)
        } else {
            Some(element.id)
        }
    })
}
