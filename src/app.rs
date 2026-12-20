use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense,
    Stroke, Ui, Vec2,
};
use rustage::animation::sample_transform;
use rustage::engine::{GameWorld, Input};
use rustage::model::{
    Color, Easing, Element, ElementKind, GameBody, GameSettings, Keyframe, Project, Slide,
    Transform, Vec2 as ModelVec2,
};
use rustage::video::{VideoOptions, export_video_to_path};

use crate::app_render::{
    CanvasView, allocate_canvas, color32, draw_slide, draw_world, hit_test, model_color,
};
use crate::theme;

const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Editor,
    Present,
    Play,
}

#[derive(Clone)]
struct DragState {
    element_id: u64,
    original: Element,
}

enum ExportMessage {
    Progress { frame: usize, total: usize },
    Finished(Result<PathBuf, String>),
}

struct ExportState {
    receiver: Receiver<ExportMessage>,
    frame: usize,
    total: usize,
}

pub struct RustageApp {
    project: Project,
    project_path: Option<PathBuf>,
    selected_slide: usize,
    selected_element: Option<u64>,
    selected_keyframe: Option<usize>,
    mode: Mode,
    playing: bool,
    playhead: f32,
    presentation_time: f32,
    game: Option<GameWorld>,
    game_accumulator: f32,
    drag: Option<DragState>,
    dirty: bool,
    status: String,
    show_export: bool,
    export: Option<ExportState>,
    export_width: u32,
    export_height: u32,
    export_fps: u32,
    export_quality: u8,
}

impl RustageApp {
    fn new(project: Option<Project>, cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);

        let project = project.unwrap_or_default();
        let export_fps = project.fps;
        Self {
            project,
            project_path: None,
            selected_slide: 0,
            selected_element: None,
            selected_keyframe: None,
            mode: Mode::Editor,
            playing: false,
            playhead: 0.0,
            presentation_time: 0.0,
            game: None,
            game_accumulator: 0.0,
            drag: None,
            dirty: false,
            status: "Welcome to Rustage — the demo includes slides, motion, and a playable level."
                .into(),
            show_export: false,
            export: None,
            export_width: 640,
            export_height: 360,
            export_fps,
            export_quality: 80,
        }
    }

    fn replace_project(&mut self, project: Project, path: Option<PathBuf>) {
        self.export_fps = project.fps;
        self.project = project;
        self.project_path = path;
        self.selected_slide = 0;
        self.selected_element = None;
        self.selected_keyframe = None;
        self.mode = Mode::Editor;
        self.playing = false;
        self.playhead = 0.0;
        self.presentation_time = 0.0;
        self.game = None;
        self.drag = None;
        self.dirty = false;
    }

    fn set_mode(&mut self, ctx: &egui::Context, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.drag = None;
        self.playing = false;
        match mode {
            Mode::Editor => {
                self.game = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            Mode::Present => {
                self.presentation_time = 0.0;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
            Mode::Play => {
                let slide = &self.project.slides[self.selected_slide];
                self.game = Some(GameWorld::from_slide(
                    slide,
                    &self.project.game,
                    self.project.width,
                    self.project.height,
                ));
                self.game_accumulator = 0.0;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                self.status =
                    "Play mode: move with A/D or arrows, jump with Space/W/Up, R resets.".into();
            }
        }
        ctx.request_repaint();
    }

    fn select_slide(&mut self, index: usize) {
        if index >= self.project.slides.len() {
            return;
        }
        self.selected_slide = index;
        self.selected_element = None;
        self.selected_keyframe = None;
        self.playhead = 0.0;
        self.presentation_time = 0.0;
        self.playing = false;
        self.drag = None;
    }

    fn advance_presentation(&mut self, ctx: &egui::Context, forward: bool) {
        if forward {
            if self.selected_slide + 1 < self.project.slides.len() {
                self.selected_slide += 1;
                self.presentation_time = 0.0;
            } else {
                self.status = "Presentation finished.".into();
                self.set_mode(ctx, Mode::Editor);
            }
        } else if self.selected_slide > 0 {
            self.selected_slide -= 1;
            self.presentation_time = 0.0;
        } else {
            self.presentation_time = 0.0;
        }
        self.selected_element = None;
        self.selected_keyframe = None;
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let keys = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::F5),
                input.key_pressed(egui::Key::F6),
                input.key_pressed(egui::Key::Escape),
                input.key_pressed(egui::Key::ArrowRight),
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::Space),
                input.key_pressed(egui::Key::PageDown),
                input.key_pressed(egui::Key::PageUp),
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::R),
            )
        });
        if keys.0 && self.mode != Mode::Present {
            self.set_mode(ctx, Mode::Present);
            return;
        }
        if keys.1 && self.mode == Mode::Editor {
            self.set_mode(ctx, Mode::Play);
            return;
        }
        match self.mode {
            Mode::Present => {
                if keys.2 {
                    self.set_mode(ctx, Mode::Editor);
                } else if keys.3 || keys.5 || keys.6 || keys.8 {
                    self.advance_presentation(ctx, true);
                } else if keys.4 || keys.7 {
                    self.advance_presentation(ctx, false);
                }
            }
            Mode::Play => {
                if keys.2 {
                    self.set_mode(ctx, Mode::Editor);
                } else if keys.9
                    && let Some(world) = &mut self.game
                {
                    world.reset();
                }
            }
            Mode::Editor => {}
        }
    }

    fn logic_tick(&mut self, ctx: &egui::Context) {
        self.poll_export();
        self.handle_shortcuts(ctx);
        let dt = ctx.input(|input| input.stable_dt.min(0.1));
        match self.mode {
            Mode::Editor => {
                if self.playing {
                    let duration = self.project.slides[self.selected_slide].duration.max(0.001);
                    self.playhead = (self.playhead + dt) % duration;
                    ctx.request_repaint();
                }
            }
            Mode::Present => {
                self.presentation_time += dt;
                let duration = self.project.slides[self.selected_slide].duration.max(0.001);
                if self.presentation_time >= duration {
                    self.advance_presentation(ctx, true);
                }
                ctx.request_repaint();
            }
            Mode::Play => {
                let (left, right, jump) = ctx.input(|input| {
                    (
                        input.key_down(egui::Key::A) || input.key_down(egui::Key::ArrowLeft),
                        input.key_down(egui::Key::D) || input.key_down(egui::Key::ArrowRight),
                        input.key_down(egui::Key::Space)
                            || input.key_down(egui::Key::W)
                            || input.key_down(egui::Key::ArrowUp),
                    )
                });
                self.game_accumulator += dt;
                let fixed_dt = 1.0 / 120.0;
                let mut steps = 0;
                while self.game_accumulator >= fixed_dt && steps < 12 {
                    if let Some(world) = &mut self.game {
                        world.step(fixed_dt, Input { left, right, jump });
                    }
                    self.game_accumulator -= fixed_dt;
                    steps += 1;
                }
                ctx.request_repaint();
            }
        }
        if self.export.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn poll_export(&mut self) {
        let messages = self
            .export
            .as_ref()
            .map(|export| export.receiver.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for message in messages {
            match message {
                ExportMessage::Progress { frame, total } => {
                    if let Some(export) = &mut self.export {
                        export.frame = frame;
                        export.total = total;
                    }
                }
                ExportMessage::Finished(result) => {
                    self.export = None;
                    self.show_export = false;
                    match result {
                        Ok(path) => self.status = format!("Exported video to {}", path.display()),
                        Err(error) => self.status = format!("Video export failed: {error}"),
                    }
                }
            }
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let mut requested_mode = None;
        ui.horizontal(|ui| {
            let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
            let painter = ui.painter_at(logo_rect);
            painter.rect_filled(logo_rect, CornerRadius::same(10), theme::ACCENT);
            painter.text(
                logo_rect.center(),
                Align2::CENTER_CENTER,
                "R",
                FontId::proportional(21.0),
                theme::APP_BG,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    RichText::new("RUSTAGE")
                        .size(18.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.label(
                    RichText::new("PRESENTATION STUDIO")
                        .size(9.0)
                        .strong()
                        .color(theme::MUTED),
                );
            });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(4.0);
            if theme::action_button(ui, "New").clicked() {
                self.replace_project(blank_project(), None);
                self.status = "Created a new project.".into();
            }
            if theme::action_button(ui, "Open").clicked() {
                self.open_project();
            }
            if theme::action_button(ui, "Save").clicked() {
                self.save_project(false);
            }
            if theme::action_button(ui, "Save as").clicked() {
                self.save_project(true);
            }

            ui.add_space(8.0);
            let name_edit = ui.add(
                egui::TextEdit::singleline(&mut self.project.name)
                    .desired_width(150.0)
                    .hint_text("Project name"),
            );
            if name_edit.changed() {
                self.dirty = true;
            }
            if self.dirty {
                ui.label(
                    RichText::new("UNSAVED")
                        .size(10.0)
                        .strong()
                        .color(theme::WARNING),
                )
                .on_hover_text("Unsaved changes");
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::primary_button(ui, "Export video").clicked() {
                    self.show_export = true;
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                for (mode, label, tooltip) in [
                    (Mode::Play, "Play", "Play the selected slide (F6)"),
                    (Mode::Present, "Present", "Present full-screen (F5)"),
                    (Mode::Editor, "Editor", "Return to the editor (Esc)"),
                ] {
                    if theme::mode_button(ui, label, self.mode == mode)
                        .on_hover_text(tooltip)
                        .clicked()
                    {
                        requested_mode = Some(mode);
                    }
                }
                if self.mode == Mode::Play
                    && theme::action_button(ui, "Reset")
                        .on_hover_text("Reset game (R)")
                        .clicked()
                    && let Some(world) = &mut self.game
                {
                    world.reset();
                }
            });
        });
        if let Some(mode) = requested_mode {
            let ctx = ui.ctx().clone();
            self.set_mode(&ctx, mode);
        }
    }

    fn open_project(&mut self) {
        let path = rfd::FileDialog::new()
            .add_filter("Rustage project", &["rustage"])
            .set_title("Open Rustage project")
            .pick_file();
        if let Some(path) = path {
            match Project::load(&path) {
                Ok(project) => {
                    self.replace_project(project, Some(path.clone()));
                    self.status = format!("Opened {}", path.display());
                }
                Err(error) => self.status = format!("Could not open project: {error}"),
            }
        }
    }

    fn save_project(&mut self, save_as: bool) {
        let path = if save_as || self.project_path.is_none() {
            rfd::FileDialog::new()
                .add_filter("Rustage project", &["rustage"])
                .set_title("Save Rustage project")
                .set_file_name(format!("{}.rustage", self.project.name))
                .save_file()
        } else {
            self.project_path.clone()
        };
        if let Some(path) = path.map(|path| ensure_extension(path, "rustage")) {
            match self.project.save(&path) {
                Ok(()) => {
                    self.project_path = Some(path.clone());
                    self.dirty = false;
                    self.status = format!("Saved {}", path.display());
                }
                Err(error) => self.status = format!("Could not save project: {error}"),
            }
        }
    }

    fn slides_panel(&mut self, ui: &mut Ui) {
        enum SlideAction {
            Add,
            Select(usize),
            Delete(usize),
            Move(usize, usize),
        }
        enum ElementAction {
            Select(u64),
            Delete(u64),
        }

        let mut slide_action = None;
        let mut element_action = None;
        ui.horizontal(|ui| {
            ui.label(theme::section_label("Slides"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::small_button(ui, "+ Add").clicked() {
                    slide_action = Some(SlideAction::Add);
                }
            });
        });
        ui.label(theme::muted(format!(
            "{} slides in this project",
            self.project.slides.len()
        )));
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("slides_scroll")
            .max_height(268.0)
            .show(ui, |ui| {
                for index in 0..self.project.slides.len() {
                    let slide = self.project.slides[index].clone();
                    let selected = self.selected_slide == index;
                    let fill = if selected {
                        theme::SELECTED
                    } else {
                        theme::SURFACE
                    };
                    let border = if selected {
                        theme::ACCENT
                    } else {
                        theme::BORDER
                    };
                    egui::Frame::new()
                        .fill(fill)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (thumb_rect, thumb_response) =
                                    ui.allocate_exact_size(Vec2::new(68.0, 40.0), Sense::click());
                                let painter = ui.painter_at(thumb_rect);
                                let view = CanvasView::new(
                                    thumb_rect,
                                    self.project.width,
                                    self.project.height,
                                );
                                draw_slide(&painter, view, &slide, 0.0, None);
                                painter.add(egui::Shape::rect_stroke(
                                    thumb_rect,
                                    CornerRadius::same(3),
                                    Stroke::new(1.0, theme::BORDER),
                                    egui::StrokeKind::Inside,
                                ));
                                if thumb_response.clicked() {
                                    slide_action = Some(SlideAction::Select(index));
                                }

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    let name_response = ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "{:02}  {}",
                                                index + 1,
                                                slide.name
                                            ))
                                            .strong()
                                            .color(
                                                if selected { theme::TEXT } else { theme::MUTED },
                                            ),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    if name_response.clicked() {
                                        slide_action = Some(SlideAction::Select(index));
                                    }
                                    ui.label(
                                        RichText::new(format!("{} elements", slide.elements.len()))
                                            .size(10.0)
                                            .color(theme::MUTED),
                                    );
                                    ui.horizontal(|ui| {
                                        if index > 0
                                            && theme::small_button(ui, "Up")
                                                .on_hover_text("Move slide up")
                                                .clicked()
                                        {
                                            slide_action =
                                                Some(SlideAction::Move(index, index - 1));
                                        }
                                        if index + 1 < self.project.slides.len()
                                            && theme::small_button(ui, "Dn")
                                                .on_hover_text("Move slide down")
                                                .clicked()
                                        {
                                            slide_action =
                                                Some(SlideAction::Move(index, index + 1));
                                        }
                                        if theme::small_button(ui, "×")
                                            .on_hover_text("Delete slide")
                                            .clicked()
                                        {
                                            slide_action = Some(SlideAction::Delete(index));
                                        }
                                    });
                                });
                            });
                        });
                    ui.add_space(4.0);
                }
            });

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(theme::section_label("Elements"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let count = self.project.slides[self.selected_slide].elements.len();
                ui.label(theme::muted(format!("{count} total")));
            });
        });
        ui.horizontal_wrapped(|ui| {
            if theme::small_button(ui, "+ Text").clicked() {
                self.add_element(ElementKind::Text {
                    text: "Editable text".into(),
                    font_size: 42.0,
                });
            }
            if theme::small_button(ui, "+ Rect")
                .on_hover_text("Add a rectangle")
                .clicked()
            {
                self.add_element(ElementKind::Rectangle);
            }
            if theme::small_button(ui, "+ Ellipse").clicked() {
                self.add_element(ElementKind::Ellipse);
            }
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("elements_scroll")
            .show(ui, |ui| {
                let Some(slide) = self.project.slides.get(self.selected_slide) else {
                    return;
                };
                if slide.elements.is_empty() {
                    ui.label(theme::muted("No elements yet. Add text or a shape above."));
                }
                for element in &slide.elements {
                    let id = element.id;
                    let selected = self.selected_element == Some(id);
                    let fill = if selected {
                        theme::SELECTED
                    } else {
                        theme::SURFACE
                    };
                    let border = if selected {
                        theme::ACCENT
                    } else {
                        theme::BORDER
                    };
                    egui::Frame::new()
                        .fill(fill)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (dot_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                                ui.painter_at(dot_rect).circle_filled(
                                    dot_rect.center(),
                                    4.0,
                                    color32(element.color, 1.0),
                                );
                                let name_response =
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(element.name.clone()).color(
                                                if selected { theme::TEXT } else { theme::MUTED },
                                            ),
                                        )
                                        .sense(Sense::click()),
                                    );
                                if name_response.clicked() {
                                    element_action = Some(ElementAction::Select(id));
                                }
                                if element.body.is_some() {
                                    ui.label(theme::badge("PHYSICS"));
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if theme::small_button(ui, "×").clicked() {
                                        element_action = Some(ElementAction::Delete(id));
                                    }
                                });
                            });
                        });
                    ui.add_space(2.0);
                }
            });

        match slide_action {
            Some(SlideAction::Add) => {
                let id = self.project.next_id();
                let number = self.project.slides.len() + 1;
                self.project.slides.push(Slide {
                    id,
                    name: format!("Slide {number}"),
                    background: Color::rgb(20, 24, 34),
                    duration: 5.0,
                    elements: Vec::new(),
                });
                self.select_slide(self.project.slides.len() - 1);
                self.dirty = true;
            }
            Some(SlideAction::Select(index)) => self.select_slide(index),
            Some(SlideAction::Delete(index)) => {
                if self.project.slides.len() > 1 {
                    self.project.slides.remove(index);
                    self.select_slide(index.min(self.project.slides.len() - 1));
                    self.dirty = true;
                } else {
                    self.status = "A project needs at least one slide.".into();
                }
            }
            Some(SlideAction::Move(from, to)) => {
                self.project.slides.swap(from, to);
                self.selected_slide = to;
                self.dirty = true;
            }
            None => {}
        }
        match element_action {
            Some(ElementAction::Select(id)) => {
                self.selected_element = Some(id);
                self.selected_keyframe = None;
            }
            Some(ElementAction::Delete(id)) => {
                self.project.slides[self.selected_slide]
                    .elements
                    .retain(|element| element.id != id);
                if self.selected_element == Some(id) {
                    self.selected_element = None;
                    self.selected_keyframe = None;
                }
                self.dirty = true;
            }
            None => {}
        }
    }

    fn add_element(&mut self, kind: ElementKind) {
        let id = self.project.next_id();
        let (name, color, transform) = match &kind {
            ElementKind::Text { .. } => (
                "Text",
                Color::rgb(240, 240, 245),
                Transform {
                    x: 340.0,
                    y: 290.0,
                    width: 600.0,
                    height: 100.0,
                    rotation: 0.0,
                    opacity: 1.0,
                },
            ),
            ElementKind::Rectangle => (
                "Rectangle",
                Color::rgb(80, 160, 255),
                Transform {
                    x: 540.0,
                    y: 260.0,
                    width: 200.0,
                    height: 140.0,
                    rotation: 0.0,
                    opacity: 1.0,
                },
            ),
            ElementKind::Ellipse => (
                "Ellipse",
                Color::rgb(255, 120, 90),
                Transform {
                    x: 540.0,
                    y: 260.0,
                    width: 200.0,
                    height: 200.0,
                    rotation: 0.0,
                    opacity: 1.0,
                },
            ),
        };
        self.project.slides[self.selected_slide]
            .elements
            .push(Element {
                id,
                name: name.into(),
                kind,
                color,
                transform,
                keyframes: Vec::new(),
                body: None,
            });
        self.selected_element = Some(id);
        self.selected_keyframe = None;
        self.dirty = true;
    }

    fn inspector_panel(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let mut delete_element = false;
        let mut selected_key_after = self.selected_keyframe;
        ui.horizontal(|ui| {
            ui.label(theme::section_label("Inspector"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::badge("LIVE"));
            });
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .id_salt("inspector_scroll")
            .show(ui, |ui| {
                egui::CollapsingHeader::new(RichText::new("Project settings").strong())
                    .default_open(false)
                    .show(ui, |ui| {
                        changed |= ui.text_edit_singleline(&mut self.project.name).changed();
                        changed |=
                            drag_value(ui, "Canvas width", &mut self.project.width, 16..=4096, 1.0);
                        changed |= drag_value(
                            ui,
                            "Canvas height",
                            &mut self.project.height,
                            16..=4096,
                            1.0,
                        );
                        changed |= drag_value(ui, "FPS", &mut self.project.fps, 1..=120, 1.0);
                        changed |= drag_value(
                            ui,
                            "Gravity",
                            &mut self.project.game.gravity,
                            0.0..=5000.0,
                            10.0,
                        );
                        changed |= drag_value(
                            ui,
                            "Move speed",
                            &mut self.project.game.move_speed,
                            0.0..=2000.0,
                            10.0,
                        );
                        changed |= drag_value(
                            ui,
                            "Jump speed",
                            &mut self.project.game.jump_speed,
                            0.0..=2000.0,
                            10.0,
                        );
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(theme::section_label("Slide"));
                ui.label(theme::muted("Name"));
                changed |= ui
                    .text_edit_singleline(&mut self.project.slides[self.selected_slide].name)
                    .changed();
                changed |= drag_value(
                    ui,
                    "Duration (s)",
                    &mut self.project.slides[self.selected_slide].duration,
                    0.1..=3600.0,
                    0.1,
                );
                changed |= color_editor(
                    ui,
                    "Background",
                    &mut self.project.slides[self.selected_slide].background,
                );

                let element_index = self.project.slides[self.selected_slide]
                    .elements
                    .iter()
                    .position(|element| Some(element.id) == self.selected_element);
                if let Some(element_index) = element_index {
                    ui.separator();
                    let playhead = self.playhead;
                    let sampled = sample_transform(
                        &self.project.slides[self.selected_slide].elements[element_index],
                        playhead,
                    );
                    let element =
                        &mut self.project.slides[self.selected_slide].elements[element_index];
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(theme::section_label("Element"));
                    ui.label(theme::muted("Name"));
                    changed |= ui.text_edit_singleline(&mut element.name).changed();
                    if let ElementKind::Text { text, font_size } = &mut element.kind {
                        ui.label("Text content");
                        changed |= ui.text_edit_multiline(text).changed();
                        changed |= drag_value(ui, "Font size", font_size, 4.0..=300.0, 1.0);
                    }
                    changed |= color_editor(ui, "Color", &mut element.color);

                    let mut physics = element.body.is_some();
                    if ui.checkbox(&mut physics, "Enable game physics").changed() {
                        element.body = physics.then(default_game_body);
                        changed = true;
                    }
                    if let Some(body) = &mut element.body {
                        changed |= ui.checkbox(&mut body.player, "Player controlled").changed();
                        changed |= ui.checkbox(&mut body.is_static, "Static").changed();
                        changed |= ui.checkbox(&mut body.solid, "Solid collision").changed();
                        changed |= drag_value(
                            ui,
                            "Gravity scale",
                            &mut body.gravity_scale,
                            -5.0..=5.0,
                            0.1,
                        );
                        changed |=
                            drag_value(ui, "Restitution", &mut body.restitution, 0.0..=1.0, 0.05);
                        changed |= drag_value(
                            ui,
                            "Velocity X",
                            &mut body.velocity.x,
                            -2000.0..=2000.0,
                            10.0,
                        );
                        changed |= drag_value(
                            ui,
                            "Velocity Y",
                            &mut body.velocity.y,
                            -2000.0..=2000.0,
                            10.0,
                        );
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    let key_index =
                        selected_key_after.filter(|index| *index < element.keyframes.len());
                    ui.label(theme::section_label("Transform"));
                    ui.label(if key_index.is_some() {
                        theme::muted("Editing selected keyframe")
                    } else {
                        theme::muted("Editing base transform")
                    });
                    if let Some(index) = key_index {
                        changed |= transform_editor(ui, &mut element.keyframes[index].transform);
                    } else {
                        changed |= transform_editor(ui, &mut element.transform);
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(theme::section_label("Keyframes"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::small_button(ui, "+ At playhead").clicked() {
                                let key = Keyframe {
                                    time: playhead,
                                    transform: sampled,
                                    easing: Easing::SmoothStep,
                                };
                                if let Some(existing) = element
                                    .keyframes
                                    .iter_mut()
                                    .find(|key| (key.time - playhead).abs() < 0.0001)
                                {
                                    *existing = key;
                                } else {
                                    element.keyframes.push(key);
                                }
                                element.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                selected_key_after = element
                                    .keyframes
                                    .iter()
                                    .position(|key| (key.time - playhead).abs() < 0.0001);
                                changed = true;
                            }
                        });
                    });
                    let mut delete_key = None;
                    for (index, key) in element.keyframes.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    selected_key_after == Some(index),
                                    format!("{:.2}s", key.time),
                                )
                                .clicked()
                            {
                                selected_key_after = Some(index);
                            }
                            let easing_label = match key.easing {
                                Easing::Linear => "Linear",
                                Easing::SmoothStep => "Smooth",
                            };
                            if theme::small_button(ui, easing_label).clicked() {
                                key.easing = match key.easing {
                                    Easing::Linear => Easing::SmoothStep,
                                    Easing::SmoothStep => Easing::Linear,
                                };
                                changed = true;
                            }
                            if theme::small_button(ui, "×").clicked() {
                                delete_key = Some(index);
                            }
                        });
                    }
                    if let Some(index) = delete_key {
                        element.keyframes.remove(index);
                        selected_key_after = None;
                        changed = true;
                    }
                    if selected_key_after != self.selected_keyframe {
                        // Keep the base transform as a useful editing snapshot for the selected key.
                        if let Some(index) =
                            selected_key_after.filter(|index| *index < element.keyframes.len())
                        {
                            element.transform = element.keyframes[index].transform;
                            changed = true;
                        }
                    }
                    ui.add_space(8.0);
                    if theme::danger_button(ui, "Delete element").clicked() {
                        delete_element = true;
                    }
                } else {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(theme::muted(
                        "Select an element on the canvas or in the list.",
                    ));
                }
            });
        self.selected_keyframe = selected_key_after;
        if delete_element && let Some(id) = self.selected_element {
            self.project.slides[self.selected_slide]
                .elements
                .retain(|element| element.id != id);
            self.selected_element = None;
            self.selected_keyframe = None;
            changed = true;
        }
        if changed {
            self.dirty = true;
        }
    }

    fn add_keyframe_at_playhead(&mut self) {
        let Some(id) = self.selected_element else {
            self.status = "Select an element before adding a keyframe.".into();
            return;
        };
        let playhead = self.playhead;
        let slide = &mut self.project.slides[self.selected_slide];
        let Some(element) = slide.elements.iter_mut().find(|element| element.id == id) else {
            return;
        };
        let key = Keyframe {
            time: playhead,
            transform: sample_transform(element, playhead),
            easing: Easing::SmoothStep,
        };
        if let Some(existing) = element
            .keyframes
            .iter_mut()
            .find(|key| (key.time - playhead).abs() < 0.0001)
        {
            *existing = key;
        } else {
            element.keyframes.push(key);
        }
        element.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.selected_keyframe = element
            .keyframes
            .iter()
            .position(|key| (key.time - playhead).abs() < 0.0001);
        self.dirty = true;
    }

    fn timeline_panel(&mut self, ui: &mut Ui) {
        let duration = self.project.slides[self.selected_slide].duration.max(0.001);
        ui.horizontal(|ui| {
            ui.label(theme::section_label("Timeline"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::muted(format!(
                    "{} FPS   •   Total {:.2}s",
                    self.project.fps,
                    self.project.total_duration()
                )));
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let play_label = if self.playing { "Pause" } else { "Play" };
            if theme::primary_button(ui, play_label).clicked() {
                self.playing = !self.playing;
                self.selected_keyframe = None;
            }
            if theme::action_button(ui, "Stop").clicked() {
                self.playing = false;
                self.playhead = 0.0;
                self.selected_keyframe = None;
            }
            if theme::action_button(ui, "+ Keyframe").clicked() {
                self.add_keyframe_at_playhead();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.2} / {:.2}s", self.playhead, duration))
                        .monospace()
                        .color(theme::TEXT),
                );
            });
        });
        let slider = egui::Slider::new(&mut self.playhead, 0.0..=duration)
            .show_value(false)
            .trailing_fill(true)
            .handle_shape(egui::style::HandleShape::Rect { aspect_ratio: 0.35 });
        let slider_width = ui.available_width();
        ui.spacing_mut().slider_width = slider_width;
        if ui.add_sized([slider_width, 28.0], slider).changed() {
            self.playing = false;
            self.selected_keyframe = None;
            self.dirty = true;
        }

        let markers: Vec<(u64, Vec<f32>)> = self.project.slides[self.selected_slide]
            .elements
            .iter()
            .map(|element| {
                (
                    element.id,
                    element.keyframes.iter().map(|key| key.time).collect(),
                )
            })
            .collect();
        let width = ui.available_width().max(100.0);
        let (response, painter) = ui.allocate_painter(Vec2::new(width, 48.0), Sense::click());
        let rect = response.rect;
        let track_left = rect.left() + 10.0;
        let track_right = rect.right() - 10.0;
        let track_width = (track_right - track_left).max(1.0);
        let track_y = rect.top() + 18.0;
        painter.rect_filled(rect, CornerRadius::same(6), theme::INPUT_BG);
        painter.add(egui::Shape::rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Inside,
        ));
        for tick in 0..=4 {
            let fraction = tick as f32 / 4.0;
            let x = track_left + fraction * track_width;
            painter.line_segment(
                [
                    Pos2::new(x, rect.top() + 6.0),
                    Pos2::new(x, rect.bottom() - 14.0),
                ],
                Stroke::new(1.0, theme::GRID),
            );
            painter.text(
                Pos2::new(x, rect.bottom() - 3.0),
                Align2::CENTER_BOTTOM,
                format!("{:.1}s", duration * fraction),
                FontId::proportional(9.0),
                theme::MUTED,
            );
        }
        painter.line_segment(
            [
                Pos2::new(track_left, track_y),
                Pos2::new(track_right, track_y),
            ],
            Stroke::new(2.0, theme::BORDER),
        );
        for (element_id, times) in markers {
            for time in times {
                let x = track_left + (time / duration).clamp(0.0, 1.0) * track_width;
                let color = if self.selected_element == Some(element_id) {
                    theme::ACCENT_HOVER
                } else {
                    theme::PURPLE
                };
                painter.circle_filled(Pos2::new(x, track_y), 4.0, color);
            }
        }
        let playhead_x = track_left + (self.playhead / duration).clamp(0.0, 1.0) * track_width;
        painter.line_segment(
            [
                Pos2::new(playhead_x, rect.top() + 5.0),
                Pos2::new(playhead_x, rect.bottom() - 14.0),
            ],
            Stroke::new(2.0, theme::ACCENT),
        );
        painter.circle_filled(Pos2::new(playhead_x, track_y), 5.0, theme::ACCENT_HOVER);
        if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.playhead = ((pointer.x - track_left) / track_width).clamp(0.0, 1.0) * duration;
            self.playing = false;
            self.selected_keyframe = None;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
            ui.painter_at(dot_rect).circle_filled(
                dot_rect.center(),
                3.0,
                if self.dirty {
                    theme::WARNING
                } else {
                    theme::ACCENT
                },
            );
            ui.label(theme::muted(self.status.clone()));
        });
    }

    fn editor_canvas(&mut self, ui: &mut Ui) {
        let slide_name = self.project.slides[self.selected_slide].name.clone();
        let details = format!(
            "{} × {}   •   {} FPS",
            self.project.width, self.project.height, self.project.fps
        );
        let hint = self
            .selected_element
            .and_then(|id| {
                self.project.slides[self.selected_slide]
                    .elements
                    .iter()
                    .find(|element| element.id == id)
            })
            .map(|element| format!("Selected: {}", element.name))
            .unwrap_or_else(|| "Click to select   •   Drag to move".into());
        let available_width = ui.available_width();
        let show_details = available_width >= 420.0;
        let show_hint = available_width >= 680.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(slide_name).size(16.0).strong());
            if show_details {
                ui.label(theme::muted(details));
            }
            if show_hint {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::muted(hint));
                });
            }
        });
        ui.add_space(8.0);

        let (response, painter, view) =
            allocate_canvas(ui, self.project.width, self.project.height);
        paint_canvas_backdrop(&painter, response.rect);
        paint_slide_shadow(&painter, view.rect);
        draw_slide(
            &painter,
            view,
            &self.project.slides[self.selected_slide],
            self.playhead,
            self.selected_element,
        );
        paint_slide_border(&painter, view.rect);
        self.handle_canvas_input(&response, view);
    }

    fn handle_canvas_input(&mut self, response: &egui::Response, view: CanvasView) {
        if response.clicked() || response.drag_started() {
            let hit = response.interact_pointer_pos().and_then(|pointer| {
                let point = view.model_point(pointer);
                hit_test(
                    &self.project.slides[self.selected_slide],
                    self.playhead,
                    point,
                )
            });
            self.selected_element = hit;
            self.selected_keyframe = None;
            if response.drag_started() {
                self.drag = hit.and_then(|id| {
                    self.project.slides[self.selected_slide]
                        .elements
                        .iter()
                        .find(|element| element.id == id)
                        .cloned()
                        .map(|original| DragState {
                            element_id: id,
                            original,
                        })
                });
            }
        }
        if response.dragged()
            && let Some(drag) = self.drag.clone()
        {
            let delta = response.total_drag_delta().unwrap_or_default() / view.scale;
            let element = self.project.slides[self.selected_slide]
                .elements
                .iter_mut()
                .find(|element| element.id == drag.element_id);
            if let Some(element) = element {
                element.transform.x = drag.original.transform.x + delta.x;
                element.transform.y = drag.original.transform.y + delta.y;
                for (index, key) in element.keyframes.iter_mut().enumerate() {
                    if let Some(original) = drag.original.keyframes.get(index) {
                        key.transform.x = original.transform.x + delta.x;
                        key.transform.y = original.transform.y + delta.y;
                    }
                }
                self.dirty = true;
            }
        }
        if response.drag_stopped() {
            self.drag = None;
        }
    }

    fn play_canvas(&mut self, ui: &mut Ui) {
        let (response, painter, view) =
            allocate_canvas(ui, self.project.width, self.project.height);
        paint_canvas_backdrop(&painter, response.rect);
        paint_slide_shadow(&painter, view.rect);
        if let Some(world) = &self.game {
            draw_world(&painter, view, world);
        }
        paint_slide_border(&painter, view.rect);
    }

    fn present_canvas(&mut self, ui: &mut Ui) {
        let (response, painter, view) =
            allocate_canvas(ui, self.project.width, self.project.height);
        painter.rect_filled(response.rect, CornerRadius::ZERO, Color32::BLACK);
        draw_slide(
            &painter,
            view,
            &self.project.slides[self.selected_slide],
            self.presentation_time,
            None,
        );
    }

    fn export_window(&mut self, ui: &mut Ui) {
        if !self.show_export {
            return;
        }
        let mut open = self.show_export;
        egui::Window::new("Export MJPEG AVI video")
            .open(&mut open)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label(RichText::new("Export MJPEG AVI").size(18.0).strong());
                ui.label(theme::muted(
                    "Render every slide with its keyframes into a real AVI video.",
                ));
                ui.label(theme::muted(
                    "No FFmpeg required. The exported video has no audio track.",
                ));
                ui.add_space(10.0);
                theme::surface_frame().show(ui, |ui| {
                    drag_value(ui, "Width", &mut self.export_width, 16..=1920, 16.0);
                    drag_value(ui, "Height", &mut self.export_height, 16..=1080, 16.0);
                    drag_value(ui, "FPS", &mut self.export_fps, 1..=60, 1.0);
                    drag_value(ui, "JPEG quality", &mut self.export_quality, 1..=100, 1.0);
                });
                ui.add_space(10.0);
                if let Some(export) = &self.export {
                    let fraction = if export.total > 0 {
                        export.frame as f32 / export.total as f32
                    } else {
                        0.0
                    };
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .text(format!("Frame {}/{}", export.frame, export.total)),
                    );
                } else if theme::primary_button(ui, "Choose file and export").clicked() {
                    self.begin_export();
                }
            });
        self.show_export = open;
    }

    fn begin_export(&mut self) {
        if let Err(error) = self.project.validate() {
            self.status = format!("Fix the project before exporting: {error}");
            return;
        }
        let path = rfd::FileDialog::new()
            .add_filter("AVI video", &["avi"])
            .set_title("Export video")
            .set_file_name(format!("{}.avi", self.project.name))
            .save_file();
        let Some(path) = path.map(|path| ensure_extension(path, "avi")) else {
            return;
        };
        let project = self.project.clone();
        let options = VideoOptions {
            width: self.export_width,
            height: self.export_height,
            fps: self.export_fps,
            jpeg_quality: self.export_quality,
        };
        let (sender, receiver) = channel();
        let worker_sender = sender.clone();
        let worker_path = path.clone();
        let spawn = thread::Builder::new()
            .name("rustage-video-export".into())
            .spawn(move || {
                let result =
                    export_video_to_path(&project, &worker_path, options, move |progress| {
                        let _ = worker_sender.send(ExportMessage::Progress {
                            frame: progress.frame,
                            total: progress.total_frames,
                        });
                    })
                    .map(|()| worker_path)
                    .map_err(|error| error.to_string());
                let _ = sender.send(ExportMessage::Finished(result));
            });
        match spawn {
            Ok(_handle) => {
                self.export = Some(ExportState {
                    receiver,
                    frame: 0,
                    total: 0,
                });
                self.status = format!("Exporting to {}", path.display());
            }
            Err(error) => self.status = format!("Could not start video export: {error}"),
        }
    }
}

impl eframe::App for RustageApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.logic_tick(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if self.mode == Mode::Present {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| self.present_canvas(ui));
            return;
        }

        egui::Panel::top("toolbar")
            .exact_size(64.0)
            .frame(theme::toolbar_frame())
            .show(ui, |ui| self.toolbar(ui));
        if self.mode == Mode::Editor {
            egui::Panel::bottom("timeline")
                .default_size(196.0)
                .resizable(false)
                .frame(theme::panel_frame())
                .show(ui, |ui| self.timeline_panel(ui));
            egui::Panel::left("slides")
                .default_size(280.0)
                .size_range(240.0..=400.0)
                .frame(theme::panel_frame())
                .show(ui, |ui| self.slides_panel(ui));
            egui::Panel::right("inspector")
                .default_size(326.0)
                .size_range(280.0..=460.0)
                .frame(theme::panel_frame())
                .show(ui, |ui| self.inspector_panel(ui));
        } else {
            egui::Panel::bottom("game_help")
                .default_size(48.0)
                .frame(theme::panel_frame())
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(theme::muted(
                            "A/D or Left/Right: move   Space/W/Up: jump   R: reset   Esc: editor",
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(theme::muted(self.status.clone()));
                        });
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(theme::canvas_frame())
            .show(ui, |ui| match self.mode {
                Mode::Editor => self.editor_canvas(ui),
                Mode::Play => self.play_canvas(ui),
                Mode::Present => unreachable!(),
            });
        self.export_window(ui);
    }
}

pub fn run(project: Option<Project>) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rustage — slides, motion, and play")
            .with_inner_size([1500.0, 950.0])
            .with_min_inner_size([1100.0, 720.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Rustage",
        options,
        Box::new(move |cc| Ok(Box::new(RustageApp::new(project, cc)))),
    )
}

fn blank_project() -> Project {
    Project {
        format_version: FORMAT_VERSION,
        name: "Untitled Rustage".into(),
        width: 1280,
        height: 720,
        fps: 30,
        slides: vec![Slide {
            id: 1,
            name: "Slide 1".into(),
            background: Color::rgb(20, 24, 34),
            duration: 5.0,
            elements: Vec::new(),
        }],
        game: GameSettings {
            gravity: 1800.0,
            move_speed: 320.0,
            jump_speed: 650.0,
        },
    }
}

fn default_game_body() -> GameBody {
    GameBody {
        player: false,
        is_static: false,
        solid: true,
        velocity: ModelVec2 { x: 0.0, y: 0.0 },
        gravity_scale: 1.0,
        restitution: 0.0,
    }
}

fn ensure_extension(path: PathBuf, extension: &str) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension(extension)
    }
}

fn drag_value<T>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    speed: f64,
) -> bool
where
    T: egui::emath::Numeric,
{
    ui.horizontal(|ui| {
        ui.label(theme::muted(label));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::DragValue::new(value).range(range).speed(speed))
        })
        .inner
        .changed()
    })
    .inner
}

fn transform_editor(ui: &mut Ui, transform: &mut Transform) -> bool {
    let mut changed = false;
    egui::Grid::new("transform_editor")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label(theme::muted("X"));
            changed |= ui
                .add(egui::DragValue::new(&mut transform.x).speed(1.0))
                .changed();
            ui.end_row();
            ui.label(theme::muted("Y"));
            changed |= ui
                .add(egui::DragValue::new(&mut transform.y).speed(1.0))
                .changed();
            ui.end_row();
            ui.label(theme::muted("Width"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut transform.width)
                        .range(0.1..=10000.0)
                        .speed(1.0),
                )
                .changed();
            ui.end_row();
            ui.label(theme::muted("Height"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut transform.height)
                        .range(0.1..=10000.0)
                        .speed(1.0),
                )
                .changed();
            ui.end_row();
            ui.label(theme::muted("Rotation °"));
            changed |= ui
                .add(egui::DragValue::new(&mut transform.rotation).speed(1.0))
                .changed();
            ui.end_row();
            ui.label(theme::muted("Opacity"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut transform.opacity)
                        .range(0.0..=1.0)
                        .speed(0.01),
                )
                .changed();
            ui.end_row();
        });
    changed
}

fn color_editor(ui: &mut Ui, label: &str, color: &mut Color) -> bool {
    let original = color32(*color, 1.0);
    let mut edited = original;
    ui.horizontal(|ui| {
        ui.label(theme::muted(label));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.color_edit_button_srgba(&mut edited);
        });
    });
    if edited != original {
        *color = model_color(edited);
        true
    } else {
        false
    }
}

fn paint_canvas_backdrop(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::same(10), theme::CANVAS_BG);
    let painter = painter.with_clip_rect(rect);
    let step = 32.0;
    let mut x = rect.left() + step;
    while x < rect.right() {
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0, theme::GRID),
        );
        x += step;
    }
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, theme::GRID),
        );
        y += step;
    }
}

fn paint_slide_shadow(painter: &egui::Painter, rect: Rect) {
    let shadow = Rect::from_min_max(
        rect.min + Vec2::new(0.0, 8.0),
        rect.max + Vec2::new(0.0, 8.0),
    );
    painter.rect_filled(
        shadow,
        CornerRadius::same(4),
        Color32::from_black_alpha(120),
    );
}

fn paint_slide_border(painter: &egui::Painter, rect: Rect) {
    painter.add(egui::Shape::rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    ));
}
