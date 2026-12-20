//! Small, deterministic 2D game physics for playable Rustage slides.
//!
//! The MVP uses axis-aligned bounding boxes and solid static colliders. Element
//! rotation is visual only and deliberately does not affect physics.

use crate::animation::sample_transform;
use crate::model::{Color, Element, GameSettings, Slide, Transform, Vec2};

const MAX_FRAME_TIME: f32 = 0.25;
const MAX_SUBSTEP: f32 = 1.0 / 120.0;
const MAX_SPEED: f32 = 20_000.0;
const SETTLE_SPEED: f32 = 50.0;

/// Keyboard-independent input sampled by the desktop app or a headless caller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub jump: bool,
}

/// A renderable element together with its current mutable physics state.
#[derive(Clone, Debug)]
pub struct Body {
    pub element: Element,
    pub transform: Transform,
    pub velocity: Vec2,
    pub grounded: bool,
}

/// A playable slide and the initial state needed to reset it.
#[derive(Clone, Debug)]
pub struct GameWorld {
    background: Color,
    width: f32,
    height: f32,
    settings: GameSettings,
    bodies: Vec<Body>,
    initial_bodies: Vec<Body>,
    jump_was_down: bool,
}

impl GameWorld {
    /// Creates a world from the elements' transforms at local slide time zero.
    /// Elements without a [`GameBody`](crate::model::GameBody) remain decorative.
    pub fn from_slide(slide: &Slide, settings: &GameSettings, width: u32, height: u32) -> Self {
        let bodies: Vec<Body> = slide
            .elements
            .iter()
            .map(|element| Body {
                transform: sample_transform(element, 0.0),
                velocity: element.body.map_or(Vec2::ZERO, |body| body.velocity),
                element: element.clone(),
                grounded: false,
            })
            .collect();
        Self {
            background: slide.background,
            width: width.max(1) as f32,
            height: height.max(1) as f32,
            settings: *settings,
            initial_bodies: bodies.clone(),
            bodies,
            jump_was_down: false,
        }
    }

    pub fn bodies(&self) -> &[Body] {
        &self.bodies
    }

    pub fn background(&self) -> Color {
        self.background
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    /// Restores every element, velocity, and input latch to its initial state.
    pub fn reset(&mut self) {
        self.bodies.clone_from(&self.initial_bodies);
        self.jump_was_down = false;
    }

    /// Advances the world with internal substeps to reduce collision tunneling.
    /// Invalid/non-positive durations are ignored and long frames are capped at
    /// 250 ms so a suspended desktop cannot produce a spiral of physics work.
    pub fn step(&mut self, dt: f32, input: Input) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let total = dt.min(MAX_FRAME_TIME);
        let steps = (total / MAX_SUBSTEP).ceil().max(1.0) as usize;
        let substep = total / steps as f32;
        for _ in 0..steps {
            self.step_once(substep, input);
        }
    }

    fn step_once(&mut self, dt: f32, input: Input) {
        let jump_pressed = input.jump && !self.jump_was_down;
        let direction = f32::from(i8::from(input.right) - i8::from(input.left));
        let move_speed = finite_or(self.settings.move_speed, 0.0).max(0.0);
        let jump_speed = finite_or(self.settings.jump_speed, 0.0).max(0.0);
        let gravity = finite_or(self.settings.gravity, 0.0);

        for body in &mut self.bodies {
            let Some(options) = body.element.body else {
                continue;
            };
            if options.is_static {
                continue;
            }
            if options.player {
                body.velocity.x = direction * move_speed;
                if jump_pressed && body.grounded {
                    body.velocity.y = -jump_speed;
                    body.grounded = false;
                }
            }
            let gravity_scale = finite_or(options.gravity_scale, 0.0);
            body.velocity.y += gravity * gravity_scale * dt;
            body.velocity.x = finite_or(body.velocity.x, 0.0).clamp(-MAX_SPEED, MAX_SPEED);
            body.velocity.y = finite_or(body.velocity.y, 0.0).clamp(-MAX_SPEED, MAX_SPEED);
        }

        let colliders: Vec<Aabb> = self
            .bodies
            .iter()
            .filter(|body| {
                body.element
                    .body
                    .is_some_and(|options| options.is_static && options.solid)
            })
            .map(|body| Aabb::from_transform(body.transform))
            .collect();

        for index in 0..self.bodies.len() {
            let Some(options) = self.bodies[index].element.body else {
                continue;
            };
            if options.is_static {
                continue;
            }
            let restitution = finite_or(options.restitution, 0.0).clamp(0.0, 1.0);
            move_horizontal(
                &mut self.bodies[index],
                dt,
                self.width,
                &colliders,
                options.solid,
                restitution,
            );
        }

        for index in 0..self.bodies.len() {
            let Some(options) = self.bodies[index].element.body else {
                continue;
            };
            if options.is_static {
                continue;
            }
            let restitution = finite_or(options.restitution, 0.0).clamp(0.0, 1.0);
            move_vertical(
                &mut self.bodies[index],
                dt,
                self.height,
                &colliders,
                options.solid,
                restitution,
            );
        }

        self.jump_was_down = input.jump;
    }
}

fn move_horizontal(
    body: &mut Body,
    dt: f32,
    world_width: f32,
    colliders: &[Aabb],
    solid: bool,
    restitution: f32,
) {
    let width = body.transform.width.max(0.0);
    let previous_x = body.transform.x;
    let dx = body.velocity.x * dt;
    body.transform.x += dx;

    if body.transform.x < 0.0 {
        body.transform.x = 0.0;
        bounce_horizontal(body, restitution);
    } else if body.transform.x + width > world_width {
        body.transform.x = (world_width - width).max(0.0);
        bounce_horizontal(body, restitution);
    }
    if !solid {
        return;
    }

    for collider in colliders {
        let current = Aabb::from_transform(body.transform);
        let vertical_overlap = current.top < collider.bottom && current.bottom > collider.top;
        if !vertical_overlap {
            continue;
        }
        let previous_right = previous_x + width;
        let crossed = if dx > 0.0 {
            previous_right <= collider.left && current.right >= collider.left
        } else if dx < 0.0 {
            previous_x >= collider.right && current.left <= collider.right
        } else {
            false
        };
        if !crossed && !current.intersects(*collider) {
            continue;
        }

        if dx > 0.0 || (dx == 0.0 && current.center_x() < collider.center_x()) {
            body.transform.x = collider.left - width;
        } else {
            body.transform.x = collider.right;
        }
        bounce_horizontal(body, restitution);
        break;
    }
}

fn move_vertical(
    body: &mut Body,
    dt: f32,
    world_height: f32,
    colliders: &[Aabb],
    solid: bool,
    restitution: f32,
) {
    let height = body.transform.height.max(0.0);
    let previous_y = body.transform.y;
    let dy = body.velocity.y * dt;
    body.transform.y += dy;
    body.grounded = false;

    if body.transform.y < 0.0 {
        body.transform.y = 0.0;
        bounce_vertical(body, restitution, false);
    } else if body.transform.y + height > world_height {
        body.transform.y = (world_height - height).max(0.0);
        bounce_vertical(body, restitution, true);
    }
    if !solid {
        return;
    }

    for collider in colliders {
        let current = Aabb::from_transform(body.transform);
        let horizontal_overlap = current.left < collider.right && current.right > collider.left;
        if !horizontal_overlap {
            continue;
        }
        let previous_bottom = previous_y + height;
        let crossed = if dy > 0.0 {
            previous_bottom <= collider.top && current.bottom >= collider.top
        } else if dy < 0.0 {
            previous_y >= collider.bottom && current.top <= collider.bottom
        } else {
            false
        };
        if !crossed && !current.intersects(*collider) {
            continue;
        }

        let falling = dy > 0.0 || (dy == 0.0 && current.center_y() < collider.center_y());
        if falling {
            body.transform.y = collider.top - height;
            bounce_vertical(body, restitution, true);
        } else {
            body.transform.y = collider.bottom;
            bounce_vertical(body, restitution, false);
        }
        break;
    }
}

fn bounce_horizontal(body: &mut Body, restitution: f32) {
    body.velocity.x = finite_or(-body.velocity.x * restitution, 0.0);
    if body.velocity.x.abs() < 1.0 {
        body.velocity.x = 0.0;
    }
}

fn bounce_vertical(body: &mut Body, restitution: f32, landing: bool) {
    let impact = body.velocity.y;
    body.velocity.y = finite_or(-impact * restitution, 0.0);
    if landing && impact >= 0.0 && body.velocity.y.abs() < SETTLE_SPEED {
        body.velocity.y = 0.0;
        body.grounded = true;
    } else if body.velocity.y.abs() < 1.0 {
        body.velocity.y = 0.0;
    }
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

#[derive(Clone, Copy, Debug)]
struct Aabb {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Aabb {
    fn from_transform(transform: Transform) -> Self {
        Self {
            left: transform.x,
            top: transform.y,
            right: transform.x + transform.width.max(0.0),
            bottom: transform.y + transform.height.max(0.0),
        }
    }

    fn intersects(self, other: Self) -> bool {
        self.left < other.right
            && self.right > other.left
            && self.top < other.bottom
            && self.bottom > other.top
    }

    fn center_x(self) -> f32 {
        (self.left + self.right) * 0.5
    }

    fn center_y(self) -> f32 {
        (self.top + self.bottom) * 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Element, GameBody};

    fn settings() -> GameSettings {
        GameSettings::new(1_000.0, 200.0, 400.0)
    }

    fn rectangle(id: u64, x: f32, y: f32, width: f32, height: f32) -> Element {
        Element::rectangle(
            id,
            format!("body-{id}"),
            Color::WHITE,
            Transform::new(x, y, width, height),
        )
    }

    fn world(elements: Vec<Element>) -> GameWorld {
        let slide = Slide::new(1, "test", Color::BLACK, 5.0).with_elements(elements);
        GameWorld::from_slide(&slide, &settings(), 200, 200)
    }

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01, "{a} != {b}");
    }

    #[test]
    fn decorative_and_static_elements_do_not_fall() {
        let mut world = world(vec![
            rectangle(1, 10.0, 10.0, 20.0, 20.0),
            rectangle(2, 50.0, 20.0, 20.0, 20.0).with_body(GameBody::static_solid()),
        ]);
        world.step(0.1, Input::default());
        close(world.bodies()[0].transform.y, 10.0);
        close(world.bodies()[1].transform.y, 20.0);
    }

    #[test]
    fn dynamic_body_lands_on_static_floor() {
        let mut world = world(vec![
            rectangle(1, 0.0, 180.0, 200.0, 20.0).with_body(GameBody::static_solid()),
            rectangle(2, 50.0, 0.0, 20.0, 20.0).with_body(GameBody::new()),
        ]);
        for _ in 0..240 {
            world.step(1.0 / 120.0, Input::default());
        }
        let body = &world.bodies()[1];
        close(body.transform.y + body.transform.height, 180.0);
        close(body.velocity.y, 0.0);
        assert!(body.grounded);
    }

    #[test]
    fn horizontal_sweep_does_not_tunnel_through_wall() {
        let mut world = world(vec![
            rectangle(1, 100.0, 0.0, 20.0, 200.0).with_body(GameBody::static_solid()),
            rectangle(2, 0.0, 50.0, 20.0, 20.0).with_body(GameBody {
                gravity_scale: 0.0,
                velocity: Vec2::new(2_000.0, 0.0),
                ..GameBody::new()
            }),
        ]);
        world.step(0.25, Input::default());
        let body = &world.bodies()[1];
        close(body.transform.x, 80.0);
        assert!(
            !Aabb::from_transform(body.transform)
                .intersects(Aabb::from_transform(world.bodies()[0].transform))
        );
    }

    #[test]
    fn player_moves_and_jump_requires_a_new_press() {
        let mut world = world(vec![
            rectangle(1, 0.0, 180.0, 200.0, 20.0).with_body(GameBody::static_solid()),
            rectangle(2, 20.0, 160.0, 20.0, 20.0).with_body(GameBody::player()),
        ]);
        for _ in 0..30 {
            world.step(1.0 / 120.0, Input::default());
        }
        assert!(world.bodies()[1].grounded);
        let start_x = world.bodies()[1].transform.x;
        for _ in 0..30 {
            world.step(
                1.0 / 120.0,
                Input {
                    left: false,
                    right: true,
                    jump: false,
                },
            );
        }
        assert!(world.bodies()[1].transform.x > start_x);

        world.step(
            1.0 / 120.0,
            Input {
                left: false,
                right: false,
                jump: true,
            },
        );
        assert!(world.bodies()[1].velocity.y < 0.0);

        // Even if a caller marks the body grounded while jump remains held,
        // the input latch prevents an automatic second jump.
        world.bodies[1].grounded = true;
        world.bodies[1].velocity.y = 0.0;
        world.step(
            1.0 / 120.0,
            Input {
                left: false,
                right: false,
                jump: true,
            },
        );
        assert!(world.bodies()[1].velocity.y >= 0.0);
    }

    #[test]
    fn reset_restores_initial_state() {
        let mut world =
            world(vec![rectangle(1, 10.0, 20.0, 20.0, 20.0).with_body(
                GameBody::new().with_velocity(Vec2::new(5.0, 6.0)),
            )]);
        world.step(0.1, Input::default());
        assert_ne!(world.bodies()[0].transform.y, 20.0);
        world.reset();
        close(world.bodies()[0].transform.y, 20.0);
        close(world.bodies()[0].velocity.x, 5.0);
        close(world.bodies()[0].velocity.y, 6.0);
        assert!(!world.jump_was_down);
    }

    #[test]
    fn invalid_dt_is_ignored() {
        let mut world = world(vec![
            rectangle(1, 10.0, 20.0, 20.0, 20.0).with_body(GameBody::new()),
        ]);
        world.step(f32::NAN, Input::default());
        world.step(-1.0, Input::default());
        close(world.bodies()[0].transform.y, 20.0);
    }
}
