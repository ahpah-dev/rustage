use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense,
    Stroke, Ui, Vec2,
};
use rustage::animation::sample_transform;
use rustage::engine::{GameWorld, Input};
use rustage::model::{
    Color, Easing, Element, ElementKind, FontFamily, FontWeight, GameBody, GameSettings, Keyframe,
    Project, Slide, TextAlign, Transform, Vec2 as ModelVec2,
};
use rustage::video::{VideoError, VideoOptions, export_video_to_path, validate_export_paths};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingAction {
    New,
    Open,
    Close,
}

#[derive(Default)]
struct ShortcutState {
    present: bool,
    play: bool,
    escape: bool,
    next: bool,
    previous: bool,
    reset: bool,
    help: bool,
    undo: bool,
    redo: bool,
    duplicate: bool,
    delete: bool,
    save: bool,
    open: bool,
    new: bool,
    palette: bool,
    command: bool,
    shift: bool,
}

#[derive(Default)]
struct CommandPaletteState {
    query: String,
    selected: usize,
}

struct SlideDragState {
    from: usize,
    drop_target: Option<usize>,
    stopped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandId {
    NewProject,
    OpenProject,
    SaveProject,
    SaveProjectAs,
    AddSlide,
    DuplicateSlide,
    DeleteSlide,
    AddText,
    AddRectangle,
    AddEllipse,
    DuplicateElement,
    DeleteElement,
    Undo,
    Redo,
    ModeEditor,
    ModePresent,
    ModePlay,
    ExportVideo,
    ToggleGrid,
    ToggleSnap,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    Settings,
}

struct CommandItem {
    id: CommandId,
    label: &'static str,
    group: &'static str,
    shortcut: &'static str,
    enabled: bool,
}

/// Indices of commands whose label or group contains `query` (case-insensitive).
fn filter_command_indices(all: &[CommandItem], query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    all.iter()
        .enumerate()
        .filter(|(_, item)| {
            item.label.to_lowercase().contains(&query) || item.group.to_lowercase().contains(&query)
        })
        .map(|(index, _)| index)
        .collect()
}

#[derive(Clone)]
struct DragState {
    element_id: u64,
    original: Element,
    canvas_id: egui::Id,
}

enum ExportMessage {
    Progress { frame: usize, total: usize },
    Finished(Result<PathBuf, String>),
}

struct ExportState {
    receiver: Receiver<ExportMessage>,
    output_path: PathBuf,
    frame: usize,
    total: usize,
}

pub struct RustageApp {
    project: Project,
    saved_project: Project,
    project_path: Option<PathBuf>,
    source_path: Option<PathBuf>,
    selected_slide: usize,
    selected_element: Option<u64>,
    selected_keyframe: Option<usize>,
    mode: Mode,
    playing: bool,
    playhead: f32,
    presentation_time: f32,
    /// 0..1 fade-in progress when a slide appears in present mode.
    present_fade: f32,
    game: Option<GameWorld>,
    game_accumulator: f32,
    drag: Option<DragState>,
    dirty: bool,
    undo_stack: Vec<Project>,
    redo_stack: Vec<Project>,
    last_history_at: Option<Instant>,
    coalescing_active: bool,
    coalescing_id: Option<egui::Id>,
    coalescing_drag: bool,
    suppress_history: bool,
    pending_action: Option<PendingAction>,
    pending_mode: Option<Mode>,
    close_approved: bool,
    show_help: bool,
    accent: theme::Accent,
    theme_settings: theme::ThemeSettings,
    snap_to_grid: bool,
    show_grid: bool,
    status: String,
    show_export: bool,
    export: Option<ExportState>,
    export_width: u32,
    export_height: u32,
    export_fps: u32,
    export_quality: u8,
    command_palette: Option<CommandPaletteState>,
    slide_drag: Option<SlideDragState>,
    /// Canvas zoom where 1.0 is fit-to-view.
    zoom: f32,
    /// Canvas pan offset in screen pixels (middle-mouse drag).
    pan: egui::Vec2,
}

impl RustageApp {
    fn new(
        project: Option<Project>,
        source_path: Option<PathBuf>,
        cc: &eframe::CreationContext<'_>,
    ) -> Self {
        theme::load_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);
        Self::with_source(project, source_path)
    }

    fn with_source(project: Option<Project>, source_path: Option<PathBuf>) -> Self {
        let project = project.unwrap_or_default();
        let export_fps = project.fps;
        let saved_project = project.clone();
        Self {
            project,
            saved_project,
            project_path: source_path.clone(),
            source_path,
            selected_slide: 0,
            selected_element: None,
            selected_keyframe: None,
            mode: Mode::Editor,
            playing: false,
            playhead: 0.0,
            presentation_time: 0.0,
            present_fade: 1.0,
            game: None,
            game_accumulator: 0.0,
            drag: None,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_history_at: None,
            coalescing_active: false,
            coalescing_id: None,
            coalescing_drag: false,
            suppress_history: false,
            pending_action: None,
            pending_mode: None,
            close_approved: false,
            show_help: false,
            accent: theme::Accent::Teal,
            theme_settings: theme::ThemeSettings::default(),
            snap_to_grid: false,
            show_grid: true,
            status: "Welcome to Rustage — the demo includes slides, motion, and a playable level."
                .into(),
            show_export: false,
            export: None,
            export_width: 640,
            export_height: 360,
            export_fps,
            export_quality: 80,
            command_palette: None,
            slide_drag: None,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
        }
    }

    fn replace_project(&mut self, project: Project, path: Option<PathBuf>) {
        self.export_fps = project.fps;
        self.saved_project = project.clone();
        self.project = project;
        self.source_path = path.clone();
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
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_history_at = None;
        self.coalescing_active = false;
        self.coalescing_id = None;
        self.coalescing_drag = false;
        self.suppress_history = true;
        self.pending_action = None;
        self.pending_mode = None;
        self.close_approved = false;
        self.command_palette = None;
        self.slide_drag = None;
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }

    fn refresh_dirty(&mut self) {
        self.dirty = self.project != self.saved_project;
    }

    fn next_id_or_status(&mut self) -> Option<u64> {
        let id = self.project.next_id();
        if id.is_none() {
            self.status =
                "Cannot add content: project ID space is exhausted (u64::MAX is in use).".into();
        }
        id
    }

    fn allocate_ids(&mut self, count: usize) -> Option<Vec<u64>> {
        let ids = self.project.next_id().and_then(|first| {
            (0..count)
                .map(|offset| {
                    let offset = u64::try_from(offset).ok()?;
                    first.checked_add(offset)
                })
                .collect::<Option<Vec<_>>>()
        });
        if ids.is_none() {
            self.status =
                "Cannot duplicate: project ID space is exhausted (u64::MAX is in use).".into();
        }
        ids
    }

    fn continuous_id(&self, ctx: &egui::Context) -> Option<egui::Id> {
        if let Some(drag) = &self.drag {
            Some(drag.canvas_id)
        } else if ctx.text_edit_focused() {
            ctx.memory(|memory| memory.focused())
        } else {
            None
        }
    }

    fn capture_history(
        &mut self,
        before: Project,
        continuous_before: Option<egui::Id>,
        continuous_after: Option<egui::Id>,
    ) {
        if !self.suppress_history && self.project != before {
            let now = Instant::now();
            let within_session = self
                .last_history_at
                .is_some_and(|last| now.duration_since(last) < Duration::from_millis(400));
            let after_is_drag = self
                .drag
                .as_ref()
                .is_some_and(|drag| Some(drag.canvas_id) == continuous_after);
            let identity_continues = match (continuous_before, continuous_after) {
                (Some(before_id), Some(after_id)) => {
                    before_id == after_id
                        && self.coalescing_id == Some(after_id)
                        && self.coalescing_drag == after_is_drag
                }
                // A final drag delta may join its drag session. Focus loss from
                // a text editor must not absorb a discrete button edit.
                (Some(before_id), None) => {
                    self.coalescing_id == Some(before_id) && self.coalescing_drag
                }
                _ => false,
            };
            let continue_session = self.coalescing_active && within_session && identity_continues;
            if !continue_session {
                self.undo_stack.push(before);
                if self.undo_stack.len() > 64 {
                    let excess = self.undo_stack.len() - 64;
                    self.undo_stack.drain(0..excess);
                }
            }
            if let Some(id) = continuous_after {
                self.coalescing_active = true;
                self.coalescing_id = Some(id);
                self.coalescing_drag = after_is_drag;
                self.last_history_at = Some(now);
            } else {
                self.coalescing_active = false;
                self.coalescing_id = None;
                self.coalescing_drag = false;
                self.last_history_at = None;
            }
            self.redo_stack.clear();
        } else if continuous_after.is_none() {
            self.coalescing_active = false;
            self.coalescing_id = None;
            self.coalescing_drag = false;
            self.last_history_at = None;
        }
        self.suppress_history = false;
        self.refresh_dirty();
    }

    fn record_edit(&mut self, edit: impl FnOnce(&mut Self)) {
        let before = self.project.clone();
        edit(self);
        self.capture_history(before, None, None);
    }

    fn restore_snapshot(&mut self, snapshot: Project) {
        self.export_fps = snapshot.fps;
        self.project = snapshot;
        self.selected_slide = self
            .selected_slide
            .min(self.project.slides.len().saturating_sub(1));
        self.selected_element = self.selected_element.filter(|id| {
            self.project
                .slides
                .get(self.selected_slide)
                .is_some_and(|slide| slide.elements.iter().any(|element| element.id == *id))
        });
        self.selected_keyframe = None;
        self.playhead = 0.0;
        self.presentation_time = 0.0;
        self.playing = false;
        self.game = None;
        self.drag = None;
        self.refresh_dirty();
        self.last_history_at = None;
        self.coalescing_active = false;
        self.coalescing_id = None;
        self.coalescing_drag = false;
    }

    fn undo(&mut self) {
        if self.mode != Mode::Editor {
            return;
        }
        let Some(snapshot) = self.undo_stack.pop() else {
            self.status = "Nothing to undo.".into();
            return;
        };
        self.redo_stack.push(self.project.clone());
        self.restore_snapshot(snapshot);
        self.suppress_history = true;
        self.status = "Undid last change.".into();
    }

    fn redo(&mut self) {
        if self.mode != Mode::Editor {
            return;
        }
        let Some(snapshot) = self.redo_stack.pop() else {
            self.status = "Nothing to redo.".into();
            return;
        };
        self.undo_stack.push(self.project.clone());
        self.restore_snapshot(snapshot);
        self.suppress_history = true;
        self.status = "Redid last change.".into();
    }

    fn set_mode(&mut self, ctx: &egui::Context, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.last_history_at = None;
        self.coalescing_active = false;
        self.coalescing_id = None;
        self.coalescing_drag = false;
        self.drag = None;
        self.playing = false;
        match mode {
            Mode::Editor => {
                self.game = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            Mode::Present => {
                self.presentation_time = 0.0;
                self.present_fade = 0.0;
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
                self.present_fade = 0.0;
            } else {
                self.status = "Presentation finished.".into();
                self.set_mode(ctx, Mode::Editor);
            }
        } else if self.selected_slide > 0 {
            self.selected_slide -= 1;
            self.presentation_time = 0.0;
            self.present_fade = 0.0;
        } else {
            self.presentation_time = 0.0;
            self.present_fade = 0.0;
        }
        self.selected_element = None;
        self.selected_keyframe = None;
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let keys = ctx.input(|input| ShortcutState {
            present: input.key_pressed(egui::Key::F5),
            play: input.key_pressed(egui::Key::F6),
            escape: input.key_pressed(egui::Key::Escape),
            next: input.key_pressed(egui::Key::ArrowRight)
                || input.key_pressed(egui::Key::Space)
                || input.key_pressed(egui::Key::PageDown)
                || input.key_pressed(egui::Key::Enter),
            previous: input.key_pressed(egui::Key::ArrowLeft)
                || input.key_pressed(egui::Key::PageUp),
            reset: input.key_pressed(egui::Key::R),
            help: input.key_pressed(egui::Key::F1),
            undo: input.key_pressed(egui::Key::Z),
            redo: input.key_pressed(egui::Key::Y),
            duplicate: input.key_pressed(egui::Key::D),
            delete: input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace),
            save: input.key_pressed(egui::Key::S),
            open: input.key_pressed(egui::Key::O),
            new: input.key_pressed(egui::Key::N),
            palette: input.key_pressed(egui::Key::K),
            command: input.modifiers.command,
            shift: input.modifiers.shift,
        });

        if self.command_palette.is_some() {
            // While the palette is open it owns the keyboard: Esc or Ctrl+K
            // closes it, everything else is left to the palette window.
            if keys.escape || (keys.command && keys.palette) {
                self.command_palette = None;
            }
            return;
        }
        if keys.command && keys.palette {
            self.command_palette = Some(CommandPaletteState::default());
            return;
        }
        if keys.escape && self.pending_action.is_some() {
            self.pending_action = None;
            self.close_approved = false;
            return;
        }
        if self.pending_action.is_some() || self.close_approved {
            return;
        }
        if keys.help {
            self.show_help = !self.show_help;
            return;
        }
        if keys.escape && self.show_help {
            self.show_help = false;
            return;
        }
        if keys.command && keys.save {
            if keys.shift {
                self.save_project(true);
            } else {
                self.save_project(false);
            }
            return;
        }
        if keys.command && keys.open {
            self.request_open();
            return;
        }
        if keys.command && keys.new {
            self.request_new();
            return;
        }
        if self.mode == Mode::Editor && !ctx.text_edit_focused() && self.drag.is_none() {
            if keys.command && keys.undo {
                if keys.shift {
                    self.redo();
                } else {
                    self.undo();
                }
                return;
            }
            if keys.command && keys.redo {
                self.redo();
                return;
            }
            if keys.command && keys.duplicate {
                self.record_edit(|app| app.duplicate_selected_element());
                return;
            }
            if keys.delete {
                self.record_edit(|app| app.delete_selected_element());
                return;
            }
        }

        if keys.present && self.mode != Mode::Present {
            self.set_mode(ctx, Mode::Present);
            return;
        }
        if keys.play && self.mode == Mode::Editor {
            self.set_mode(ctx, Mode::Play);
            return;
        }
        match self.mode {
            Mode::Present => {
                if keys.escape {
                    self.set_mode(ctx, Mode::Editor);
                } else if keys.next {
                    self.advance_presentation(ctx, true);
                } else if keys.previous {
                    self.advance_presentation(ctx, false);
                }
            }
            Mode::Play => {
                if keys.escape {
                    self.set_mode(ctx, Mode::Editor);
                } else if keys.reset
                    && let Some(world) = &mut self.game
                {
                    world.reset();
                }
            }
            Mode::Editor => {}
        }
    }

    fn logic_tick(&mut self, ctx: &egui::Context) {
        // Apply mode switches requested from toolbar buttons. These are
        // deferred from the UI pass so self.mode never changes mid-ui_inner.
        if let Some(mode) = self.pending_mode.take() {
            self.set_mode(ctx, mode);
        }
        self.refresh_dirty();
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
                self.present_fade = (self.present_fade + dt / 0.35).min(1.0);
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

    fn commands(&self) -> Vec<CommandItem> {
        let has_element = self.selected_element.is_some();
        let item = |id, label, group, shortcut, enabled| CommandItem {
            id,
            label,
            group,
            shortcut,
            enabled,
        };
        vec![
            item(
                CommandId::NewProject,
                "New project",
                "Project",
                "Ctrl+N",
                true,
            ),
            item(
                CommandId::OpenProject,
                "Open project…",
                "Project",
                "Ctrl+O",
                true,
            ),
            item(
                CommandId::SaveProject,
                "Save project",
                "Project",
                "Ctrl+S",
                true,
            ),
            item(
                CommandId::SaveProjectAs,
                "Save project as…",
                "Project",
                "Ctrl+Shift+S",
                true,
            ),
            item(CommandId::AddSlide, "Add slide", "Slide", "", true),
            item(
                CommandId::DuplicateSlide,
                "Duplicate slide",
                "Slide",
                "",
                true,
            ),
            item(
                CommandId::DeleteSlide,
                "Delete slide",
                "Slide",
                "",
                self.project.slides.len() > 1,
            ),
            item(CommandId::AddText, "Add text element", "Element", "", true),
            item(
                CommandId::AddRectangle,
                "Add rectangle",
                "Element",
                "",
                true,
            ),
            item(CommandId::AddEllipse, "Add ellipse", "Element", "", true),
            item(
                CommandId::DuplicateElement,
                "Duplicate element",
                "Element",
                "Ctrl+D",
                has_element,
            ),
            item(
                CommandId::DeleteElement,
                "Delete element",
                "Element",
                "Del",
                has_element,
            ),
            item(
                CommandId::Undo,
                "Undo",
                "Edit",
                "Ctrl+Z",
                !self.undo_stack.is_empty(),
            ),
            item(
                CommandId::Redo,
                "Redo",
                "Edit",
                "Ctrl+Shift+Z",
                !self.redo_stack.is_empty(),
            ),
            item(CommandId::ModeEditor, "Switch to editor", "Mode", "", true),
            item(
                CommandId::ModePresent,
                "Present (full screen)",
                "Mode",
                "F5",
                true,
            ),
            item(CommandId::ModePlay, "Play game level", "Mode", "F6", true),
            item(CommandId::ExportVideo, "Export video…", "Project", "", true),
            item(
                CommandId::ToggleGrid,
                "Toggle canvas grid",
                "View",
                "",
                true,
            ),
            item(
                CommandId::ToggleSnap,
                "Toggle snap to grid",
                "View",
                "",
                true,
            ),
            item(CommandId::ZoomIn, "Zoom in", "View", "", true),
            item(CommandId::ZoomOut, "Zoom out", "View", "", true),
            item(CommandId::ZoomFit, "Fit canvas to view", "View", "", true),
            item(
                CommandId::Settings,
                "Settings & shortcuts…",
                "Help",
                "F1",
                true,
            ),
        ]
    }

    fn run_command(&mut self, id: CommandId) {
        match id {
            CommandId::NewProject => self.request_new(),
            CommandId::OpenProject => self.request_open(),
            CommandId::SaveProject => self.save_project(false),
            CommandId::SaveProjectAs => self.save_project(true),
            CommandId::AddSlide => self.add_slide(),
            CommandId::DuplicateSlide => self.duplicate_slide(self.selected_slide),
            CommandId::DeleteSlide => {
                if self.project.slides.len() > 1 {
                    self.project.slides.remove(self.selected_slide);
                    let last = self.project.slides.len() - 1;
                    self.select_slide(self.selected_slide.min(last));
                    self.dirty = true;
                    self.status = "Deleted slide.".into();
                }
            }
            CommandId::AddText => self.add_element(ElementKind::Text {
                text: "Editable text".into(),
                font_size: 42.0,
                style: rustage::model::TextStyle::default(),
            }),
            CommandId::AddRectangle => self.add_element(ElementKind::Rectangle),
            CommandId::AddEllipse => self.add_element(ElementKind::Ellipse),
            CommandId::DuplicateElement => self.duplicate_selected_element(),
            CommandId::DeleteElement => self.delete_selected_element(),
            CommandId::Undo => self.undo(),
            CommandId::Redo => self.redo(),
            // Mode switches are deferred to the logic pass, same as toolbar.
            CommandId::ModeEditor => self.pending_mode = Some(Mode::Editor),
            CommandId::ModePresent => self.pending_mode = Some(Mode::Present),
            CommandId::ModePlay => self.pending_mode = Some(Mode::Play),
            CommandId::ExportVideo => self.show_export = true,
            CommandId::ToggleGrid => self.show_grid = !self.show_grid,
            CommandId::ToggleSnap => self.snap_to_grid = !self.snap_to_grid,
            CommandId::ZoomIn => self.zoom = (self.zoom * 1.25).min(8.0),
            CommandId::ZoomOut => self.zoom = (self.zoom / 1.25).max(0.25),
            CommandId::ZoomFit => {
                self.zoom = 1.0;
                self.pan = egui::Vec2::ZERO;
            }
            CommandId::Settings => self.show_help = true,
        }
    }

    fn command_palette_window(&mut self, ui: &mut Ui) {
        let Some(state) = self.command_palette.take() else {
            return;
        };
        let mut state = state;
        let input_id = egui::Id::unique("command_palette_input");
        let all = self.commands();
        let filtered = filter_command_indices(&all, &state.query);
        state.selected = state.selected.min(filtered.len().saturating_sub(1));

        let (down, up, enter) = ui.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowDown),
                input.key_pressed(egui::Key::ArrowUp),
                input.key_pressed(egui::Key::Enter),
            )
        });
        if down && !filtered.is_empty() {
            state.selected = (state.selected + 1) % filtered.len();
        }
        if up && !filtered.is_empty() {
            state.selected = (state.selected + filtered.len() - 1) % filtered.len();
        }

        let mut run = None;
        egui::Window::new("command_palette")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ui.ctx(), |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .id(input_id)
                        .desired_width(460.0)
                        .hint_text("Type a command…"),
                );
                // Keep keyboard focus in the search field while the palette is
                // open: rows are not focusable, so this never steals focus
                // from the list.
                if ui.ctx().memory(|memory| memory.focused()) != Some(input_id) {
                    edit.request_focus();
                }
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        let mut last_group = "";
                        for (position, index) in filtered.iter().enumerate() {
                            let item = &all[*index];
                            if item.group != last_group {
                                last_group = item.group;
                                ui.label(theme::section_label(item.group));
                            }
                            let selected = position == state.selected;
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width().max(200.0), 26.0),
                                Sense::click(),
                            );
                            if response.hovered() {
                                state.selected = position;
                            }
                            let painter = ui.painter_at(rect);
                            if selected {
                                painter.rect_filled(
                                    rect,
                                    CornerRadius::same(6),
                                    theme::selected_fill(),
                                );
                            }
                            let label_color = if item.enabled {
                                if selected { theme::TEXT } else { theme::MUTED }
                            } else {
                                Color32::from_rgba_unmultiplied(
                                    theme::MUTED.r(),
                                    theme::MUTED.g(),
                                    theme::MUTED.b(),
                                    90,
                                )
                            };
                            painter.text(
                                rect.left_center() + Vec2::new(8.0, 0.0),
                                Align2::LEFT_CENTER,
                                item.label,
                                FontId::proportional(13.0),
                                label_color,
                            );
                            if !item.shortcut.is_empty() {
                                painter.text(
                                    rect.right_center() - Vec2::new(8.0, 0.0),
                                    Align2::RIGHT_CENTER,
                                    item.shortcut,
                                    FontId::proportional(11.0),
                                    theme::MUTED,
                                );
                            }
                            if response.clicked() && item.enabled {
                                run = Some(item.id);
                            }
                        }
                        if filtered.is_empty() {
                            ui.label(theme::muted("No matching commands."));
                        }
                    });
            });
        if enter
            && !filtered.is_empty()
            && let Some(index) = filtered.get(state.selected)
            && all[*index].enabled
        {
            run = Some(all[*index].id);
        }
        if let Some(id) = run {
            self.run_command(id);
        } else {
            self.command_palette = Some(state);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let mut requested_mode = None;
        ui.horizontal(|ui| {
            let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
            let painter = ui.painter_at(logo_rect);
            // Glossy logo tile: accent base, lighter top gloss, soft glow.
            painter.rect_filled(
                logo_rect.expand(3.0),
                CornerRadius::same(11),
                theme::accent().linear_multiply(0.18),
            );
            painter.rect_filled(logo_rect, CornerRadius::same(8), theme::accent());
            let gloss = Rect::from_min_size(
                logo_rect.min + Vec2::new(2.0, 2.0),
                Vec2::new(logo_rect.width() - 4.0, logo_rect.height() * 0.42),
            );
            painter.rect_filled(gloss, CornerRadius::same(6), Color32::from_white_alpha(38));
            painter.text(
                logo_rect.center(),
                Align2::CENTER_CENTER,
                "R",
                theme::bold_font(17.0),
                Color32::WHITE,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("RUSTAGE")
                            .font(theme::bold_font(14.0))
                            .color(theme::TEXT),
                    );
                    ui.label(
                        RichText::new(env!("CARGO_PKG_VERSION"))
                            .font(theme::bold_font(9.0))
                            .color(theme::accent()),
                    );
                });
                ui.label(
                    RichText::new("PRESENTATION STUDIO")
                        .font(theme::bold_font(8.0))
                        .color(theme::MUTED),
                );
            });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(4.0);
            if theme::action_button(ui, "New")
                .on_hover_text("New project (Ctrl+N)")
                .clicked()
            {
                self.request_new();
            }
            if theme::action_button(ui, "Open")
                .on_hover_text("Open project (Ctrl+O)")
                .clicked()
            {
                self.request_open();
            }
            if theme::action_button(ui, "Save")
                .on_hover_text("Save (Ctrl+S)")
                .clicked()
            {
                self.save_project(false);
            }
            if theme::action_button(ui, "Save as")
                .on_hover_text("Save as… (Ctrl+Shift+S)")
                .clicked()
            {
                self.save_project(true);
            }
            if theme::small_button(ui, "Ctrl K")
                .on_hover_text("Command palette — search every action (Ctrl+K)")
                .clicked()
            {
                self.command_palette = Some(CommandPaletteState::default());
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
                let modes = [Mode::Editor, Mode::Present, Mode::Play];
                let selected = modes.iter().position(|m| *m == self.mode).unwrap_or(0);
                if let Some(index) = theme::segmented(ui, &["Editor", "Present", "Play"], selected)
                {
                    requested_mode = Some(modes[index]);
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
            // Defer the switch to the logic pass: changing self.mode here would
            // mutate it mid-ui_inner, after the Present early-return check has
            // already run, and the central panel match would hit Present.
            self.pending_mode = Some(mode);
        }
    }

    fn create_new_project(&mut self) {
        self.replace_project(blank_project(), None);
        self.status = "Created a new project.".into();
    }

    fn request_new(&mut self) {
        self.refresh_dirty();
        if self.dirty {
            self.pending_action = Some(PendingAction::New);
        } else {
            self.create_new_project();
        }
    }

    fn request_open(&mut self) {
        self.refresh_dirty();
        if self.dirty {
            self.pending_action = Some(PendingAction::Open);
        } else {
            self.open_project();
        }
    }

    fn open_project(&mut self) {
        let path = rfd::FileDialog::new()
            .add_filter("Rustage project", &["rustage"])
            .set_title("Open Rustage project")
            .pick_file();
        if let Some(path) = path {
            if let Err(error) = self.validate_project_path_against_export(&path) {
                self.status = format!("Could not open project during video export: {error}");
                return;
            }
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
            self.save_project_to(path);
        }
    }

    fn validate_project_path_against_export(&self, path: &Path) -> Result<(), VideoError> {
        if let Some(export) = &self.export {
            validate_export_paths(path, &export.output_path)?;
        }
        Ok(())
    }

    fn save_project_to(&mut self, path: PathBuf) {
        if let Err(error) = self.validate_project_path_against_export(&path) {
            self.status = format!("Could not save project during video export: {error}");
            return;
        }
        match self.project.save(&path) {
            Ok(()) => {
                self.saved_project = self.project.clone();
                self.source_path = Some(path.clone());
                self.project_path = Some(path.clone());
                self.dirty = false;
                self.last_history_at = None;
                self.coalescing_active = false;
                self.coalescing_id = None;
                self.coalescing_drag = false;
                self.status = format!("Saved {}", path.display());
            }
            Err(error) => self.status = format!("Could not save project: {error}"),
        }
    }

    fn slides_panel(&mut self, ui: &mut Ui) {
        enum SlideAction {
            Add,
            Duplicate(usize),
            Select(usize),
            Delete(usize),
            Move(usize, usize),
        }
        enum ElementAction {
            Select(u64),
            Duplicate(u64),
            Delete(u64),
        }

        let mut card_rects: Vec<(usize, egui::Rect)> = Vec::new();
        let slide_context_menu =
            |ui: &mut Ui, index: usize, len: usize, action: &mut Option<SlideAction>| {
                if ui.button("Select").clicked() {
                    *action = Some(SlideAction::Select(index));
                    ui.close();
                }
                if ui.button("Duplicate").clicked() {
                    *action = Some(SlideAction::Duplicate(index));
                    ui.close();
                }
                if index > 0 && ui.button("Move up").clicked() {
                    *action = Some(SlideAction::Move(index, index - 1));
                    ui.close();
                }
                if index + 1 < len && ui.button("Move down").clicked() {
                    *action = Some(SlideAction::Move(index, index + 1));
                    ui.close();
                }
                ui.separator();
                if ui.button("Delete").clicked() {
                    *action = Some(SlideAction::Delete(index));
                    ui.close();
                }
            };
        let element_context_menu = |ui: &mut Ui, id: u64, action: &mut Option<ElementAction>| {
            if ui.button("Select").clicked() {
                *action = Some(ElementAction::Select(id));
                ui.close();
            }
            if ui.button("Duplicate").clicked() {
                *action = Some(ElementAction::Duplicate(id));
                ui.close();
            }
            ui.separator();
            if ui.button("Delete").clicked() {
                *action = Some(ElementAction::Delete(id));
                ui.close();
            }
        };

        let mut slide_action = None;
        let mut element_action = None;
        ui.horizontal(|ui| {
            ui.label(theme::section_label("Slides"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::small_button(ui, "+ Add").clicked() {
                    slide_action = Some(SlideAction::Add);
                }
                if theme::small_button(ui, "Duplicate")
                    .on_hover_text("Duplicate the selected slide")
                    .clicked()
                {
                    slide_action = Some(SlideAction::Duplicate(self.selected_slide));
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
            .max_height(360.0)
            .show(ui, |ui| {
                let slide_count = self.project.slides.len();
                for index in 0..slide_count {
                    let slide = self.project.slides[index].clone();
                    let selected = self.selected_slide == index;
                    let fill = if selected {
                        theme::selected_fill()
                    } else {
                        theme::SURFACE
                    };
                    let border = if selected {
                        theme::accent()
                    } else {
                        theme::BORDER
                    };
                    let card = egui::Frame::new()
                        .fill(fill)
                        .stroke(Stroke::new(1.0, border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                // Drag grip: six dots signal "drag to reorder".
                                let (grip_rect, _) =
                                    ui.allocate_exact_size(Vec2::new(10.0, 59.0), Sense::hover());
                                let grip_painter = ui.painter_at(grip_rect);
                                for row in 0..3 {
                                    for col in 0..2 {
                                        grip_painter.circle_filled(
                                            grip_rect.min
                                                + Vec2::new(
                                                    3.0 + col as f32 * 4.0,
                                                    22.0 + row as f32 * 7.0,
                                                ),
                                            1.2,
                                            theme::MUTED,
                                        );
                                    }
                                }
                                let (thumb_rect, thumb_response) = ui.allocate_exact_size(
                                    Vec2::new(104.0, 59.0),
                                    Sense::click_and_drag(),
                                );
                                let painter = ui.painter_at(thumb_rect);
                                let view = CanvasView::new(
                                    thumb_rect,
                                    self.project.width,
                                    self.project.height,
                                );
                                draw_slide(&painter, view, &slide, 0.0, None);
                                // Slide number badge over the preview.
                                let badge = Rect::from_min_size(
                                    thumb_rect.min + Vec2::splat(3.0),
                                    Vec2::new(18.0, 14.0),
                                );
                                painter.rect_filled(
                                    badge,
                                    CornerRadius::same(4),
                                    if selected {
                                        theme::accent()
                                    } else {
                                        Color32::from_black_alpha(160)
                                    },
                                );
                                painter.text(
                                    badge.center(),
                                    Align2::CENTER_CENTER,
                                    format!("{:02}", index + 1),
                                    FontId::proportional(9.0),
                                    if selected { theme::APP_BG } else { theme::TEXT },
                                );
                                let stroke_color = if thumb_response.hovered() || selected {
                                    theme::accent()
                                } else {
                                    theme::BORDER
                                };
                                painter.add(egui::Shape::rect_stroke(
                                    thumb_rect,
                                    CornerRadius::same(3),
                                    Stroke::new(
                                        if thumb_response.hovered() { 1.5 } else { 1.0 },
                                        stroke_color,
                                    ),
                                    egui::StrokeKind::Inside,
                                ));
                                if thumb_response.clicked() {
                                    slide_action = Some(SlideAction::Select(index));
                                }
                                if thumb_response.drag_started() {
                                    self.slide_drag = Some(SlideDragState {
                                        from: index,
                                        drop_target: None,
                                        stopped: false,
                                    });
                                }
                                if thumb_response.drag_stopped()
                                    && let Some(drag) = &mut self.slide_drag
                                {
                                    drag.stopped = true;
                                }

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    let name_response = ui.add(
                                        egui::Label::new(
                                            RichText::new(slide.name.clone()).strong().color(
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
                    card_rects.push((index, card.response.rect));
                    if card.response.container_secondary_clicked() {
                        slide_action = Some(SlideAction::Select(index));
                    }
                    let _ = card.response.container_context_menu(|ui| {
                        slide_context_menu(ui, index, slide_count, &mut slide_action);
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
                if theme::small_button(ui, "Copy")
                    .on_hover_text("Duplicate the selected element (Ctrl+D)")
                    .clicked()
                {
                    if let Some(id) = self.selected_element {
                        element_action = Some(ElementAction::Duplicate(id));
                    } else {
                        self.status = "Select an element before duplicating.".into();
                    }
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if theme::small_button(ui, "+ Text").clicked() {
                self.add_element(ElementKind::Text {
                    text: "Editable text".into(),
                    font_size: 42.0,
                    style: rustage::model::TextStyle::default(),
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
                        theme::selected_fill()
                    } else {
                        theme::SURFACE
                    };
                    let border = if selected {
                        theme::accent()
                    } else {
                        theme::BORDER
                    };
                    let row = egui::Frame::new()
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
                    if row.response.container_secondary_clicked() {
                        element_action = Some(ElementAction::Select(id));
                    }
                    let _ = row.response.container_context_menu(|ui| {
                        element_context_menu(ui, id, &mut element_action);
                    });
                    ui.add_space(2.0);
                }
            });

        // Drag-to-reorder: while a slide card is dragged, highlight the nearest
        // card under the pointer and move the slide on drop.
        if let Some(mut drag) = self.slide_drag.take() {
            let pointer = ui.input(|input| input.pointer.hover_pos());
            if let Some(pointer) = pointer {
                let mut best: Option<(usize, f32)> = None;
                for (index, rect) in &card_rects {
                    let distance = (pointer.y - rect.center().y).abs();
                    if best.is_none_or(|(_, current)| distance < current) {
                        best = Some((*index, distance));
                    }
                }
                drag.drop_target = best.map(|(index, _)| index);
                if let Some(target) = drag.drop_target
                    && let Some((_, rect)) = card_rects.iter().find(|(index, _)| *index == target)
                {
                    ui.painter().rect_stroke(
                        rect.expand(1.0),
                        CornerRadius::same(8),
                        Stroke::new(2.0, theme::accent()),
                        egui::StrokeKind::Outside,
                    );
                }
            }
            if drag.stopped {
                if let Some(to) = drag.drop_target
                    && drag.from != to
                {
                    let slide = self.project.slides.remove(drag.from);
                    let to = to.min(self.project.slides.len());
                    self.project.slides.insert(to, slide);
                    self.selected_slide = to.min(self.project.slides.len() - 1);
                    self.dirty = true;
                    self.status = format!("Moved slide to position {}.", to + 1);
                }
                // Drag finished: do not put the state back.
            } else {
                self.slide_drag = Some(drag);
            }
        }

        match slide_action {
            Some(SlideAction::Add) => self.add_slide(),
            Some(SlideAction::Duplicate(index)) => self.duplicate_slide(index),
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
            Some(ElementAction::Duplicate(id)) => self.duplicate_element(id),
            Some(ElementAction::Delete(id)) => self.delete_element(id),
            None => {}
        }
    }

    fn add_slide(&mut self) {
        let Some(id) = self.next_id_or_status() else {
            return;
        };
        let number = self.project.slides.len() + 1;
        self.project.slides.push(Slide {
            id,
            name: format!("Slide {number}"),
            background: Color::rgb(20, 24, 34),
            duration: 5.0,
            notes: String::new(),
            elements: Vec::new(),
        });
        self.select_slide(self.project.slides.len() - 1);
        self.dirty = true;
        self.status = "Added slide.".into();
    }

    fn add_element(&mut self, kind: ElementKind) {
        let Some(id) = self.next_id_or_status() else {
            return;
        };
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
                corner_radius: 0.0,
                shadow: false,
                keyframes: Vec::new(),
                body: None,
            });
        self.selected_element = Some(id);
        self.selected_keyframe = None;
        self.dirty = true;
    }

    fn duplicate_selected_element(&mut self) {
        if let Some(id) = self.selected_element {
            self.duplicate_element(id);
        } else {
            self.status = "Select an element before duplicating.".into();
        }
    }

    fn delete_selected_element(&mut self) {
        if let Some(id) = self.selected_element {
            self.delete_element(id);
        } else {
            self.status = "Select an element before deleting.".into();
        }
    }

    fn delete_element(&mut self, id: u64) {
        self.project.slides[self.selected_slide]
            .elements
            .retain(|element| element.id != id);
        if self.selected_element == Some(id) {
            self.selected_element = None;
            self.selected_keyframe = None;
        }
        self.dirty = true;
        self.status = "Deleted element.".into();
    }

    fn duplicate_slide(&mut self, index: usize) {
        let Some(original) = self.project.slides.get(index).cloned() else {
            return;
        };
        let Some(ids) = self.allocate_ids(original.elements.len() + 1) else {
            return;
        };
        let mut slide = original;
        slide.id = ids[0];
        slide.name = format!("{} copy", slide.name);
        for (element, id) in slide.elements.iter_mut().zip(ids.into_iter().skip(1)) {
            element.id = id;
        }
        self.project.slides.insert(index + 1, slide);
        self.select_slide(index + 1);
        self.dirty = true;
        self.status = "Duplicated slide.".into();
    }

    fn duplicate_element(&mut self, id: u64) {
        let slide = &self.project.slides[self.selected_slide];
        let Some(index) = slide.elements.iter().position(|element| element.id == id) else {
            return;
        };
        let mut element = slide.elements[index].clone();
        let Some(new_id) = self.next_id_or_status() else {
            return;
        };
        element.id = new_id;
        element.name = format!("{} copy", element.name);
        element.transform.x += 24.0;
        element.transform.y += 24.0;
        for keyframe in &mut element.keyframes {
            keyframe.transform.x += 24.0;
            keyframe.transform.y += 24.0;
        }
        self.project.slides[self.selected_slide]
            .elements
            .insert(index + 1, element);
        self.selected_element = Some(new_id);
        self.selected_keyframe = None;
        self.dirty = true;
        self.status = "Duplicated element.".into();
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
                ui.add_space(8.0);
                ui.label(theme::section_label("Speaker notes"));
                changed |= ui
                    .add(
                        egui::TextEdit::multiline(
                            &mut self.project.slides[self.selected_slide].notes,
                        )
                        .desired_rows(3)
                        .hint_text("Notes for the presenter (saved with this slide)"),
                    )
                    .changed();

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
                    if let ElementKind::Text {
                        text,
                        font_size,
                        style,
                    } = &mut element.kind
                    {
                        ui.add_space(4.0);
                        ui.label(theme::section_label("Text"));

                        // Clean text content editor
                        let text_edit = egui::TextEdit::multiline(text)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .hint_text("Enter your text here...");
                        changed |= ui.add(text_edit).changed();

                        ui.add_space(6.0);

                        // Font size and line spacing, one per row: drag_value rows span the
                        // full available width (label left, value right-aligned), so two of
                        // them cannot share a single horizontal row — the first would consume
                        // all the width and push the second past the panel edge, which makes
                        // the side panel ratchet wider every frame.
                        changed |= drag_value(ui, "Font size", font_size, 4.0..=300.0, 1.0);
                        changed |= drag_value(
                            ui,
                            "Line spacing",
                            &mut style.line_spacing,
                            0.5..=3.0,
                            0.05,
                        );

                        ui.add_space(4.0);

                        // Font family selector
                        ui.horizontal(|ui| {
                            ui.label(theme::muted("Font"));
                            let mut selected_family = style.font_family;
                            egui::ComboBox::from_id_salt("font_family")
                                .selected_text(selected_family.label())
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for family in FontFamily::ALL {
                                        ui.selectable_value(
                                            &mut selected_family,
                                            family,
                                            family.label(),
                                        );
                                    }
                                });
                            if selected_family != style.font_family {
                                style.font_family = selected_family;
                                changed = true;
                            }
                        });

                        ui.add_space(4.0);

                        // Font weight + style toggles
                        ui.horizontal(|ui| {
                            ui.label(theme::muted("Weight"));
                            let mut selected_weight = style.font_weight;
                            egui::ComboBox::from_id_salt("font_weight")
                                .selected_text(selected_weight.label())
                                .width(100.0)
                                .show_ui(ui, |ui| {
                                    for weight in FontWeight::ALL {
                                        ui.selectable_value(
                                            &mut selected_weight,
                                            weight,
                                            weight.label(),
                                        );
                                    }
                                });
                            if selected_weight != style.font_weight {
                                style.font_weight = selected_weight;
                                changed = true;
                            }
                            if ui
                                .checkbox(&mut style.italic, "I")
                                .on_hover_text("Italic")
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(&mut style.underline, "U")
                                .on_hover_text("Underline")
                                .changed()
                            {
                                changed = true;
                            }
                        });

                        ui.add_space(4.0);

                        // Text alignment buttons
                        ui.horizontal(|ui| {
                            ui.label(theme::muted("Align"));
                            for align in TextAlign::ALL {
                                let label = match align {
                                    TextAlign::Left => "Left",
                                    TextAlign::Center => "Center",
                                    TextAlign::Right => "Right",
                                };
                                if theme::mode_button(ui, label, style.align == align).clicked() {
                                    style.align = align;
                                    changed = true;
                                }
                            }
                        });

                        ui.add_space(4.0);

                        // Letter spacing
                        changed |= drag_value(
                            ui,
                            "Letter spacing",
                            &mut style.letter_spacing,
                            -5.0..=20.0,
                            0.5,
                        );

                        ui.add_space(4.0);
                    }
                    if matches!(&element.kind, ElementKind::Rectangle | ElementKind::Ellipse) {
                        changed |= ui.checkbox(&mut element.shadow, "Drop shadow").changed();
                    }
                    if matches!(&element.kind, ElementKind::Rectangle) {
                        let max_radius = (element
                            .transform
                            .width
                            .abs()
                            .min(element.transform.height.abs())
                            * 0.5)
                            .max(0.0);
                        changed |= drag_value(
                            ui,
                            "Corner radius",
                            &mut element.corner_radius,
                            0.0..=max_radius.max(200.0),
                            1.0,
                        );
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
                if theme::small_button(ui, "F1 Help")
                    .on_hover_text("Shortcuts and display settings")
                    .clicked()
                {
                    self.show_help = true;
                }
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
            if ui
                .add_enabled(!self.undo_stack.is_empty(), egui::Button::new("Undo"))
                .on_hover_text("Undo (Ctrl/Cmd+Z)")
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(!self.redo_stack.is_empty(), egui::Button::new("Redo"))
                .on_hover_text("Redo (Ctrl/Cmd+Shift+Z or Ctrl/Cmd+Y)")
                .clicked()
            {
                self.redo();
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
                    theme::accent_hover()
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
            Stroke::new(2.0, theme::accent()),
        );
        painter.circle_filled(Pos2::new(playhead_x, track_y), 5.0, theme::accent_hover());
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
                    theme::accent()
                },
            );
            ui.label(theme::muted(self.status.clone()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::muted(format!(
                    "Slide {} of {}   •   {} elements   •   Zoom {}%",
                    self.selected_slide + 1,
                    self.project.slides.len(),
                    self.project.slides[self.selected_slide].elements.len(),
                    (self.zoom * 100.0).round() as i32
                )));
            });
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
            .unwrap_or_else(|| "Click to select   •   Drag to move   •   Scroll to zoom".into());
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

        let available = ui.available_rect_before_wrap();
        let (response, painter) = ui.allocate_painter(available.size(), Sense::click_and_drag());
        let view = CanvasView::new_zoomed(
            response.rect,
            self.project.width,
            self.project.height,
            self.zoom,
            self.pan,
        );
        paint_canvas_backdrop(&painter, response.rect, self.show_grid);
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
        self.handle_canvas_zoom(&response, view, available);
        self.canvas_zoom_controls(ui, &response);
    }

    /// Mouse-wheel zoom toward the cursor and middle-mouse drag panning for
    /// the editor canvas. Other modes keep the simple fit-to-view.
    fn handle_canvas_zoom(
        &mut self,
        response: &egui::Response,
        view: CanvasView,
        available: egui::Rect,
    ) {
        let ctx = response.ctx.clone();
        let hover_pos = ctx.input(|input| input.pointer.hover_pos());
        let Some(pointer) = hover_pos else {
            return;
        };
        if !response.rect.contains(pointer) {
            return;
        }
        let (scroll, middle_down, delta, command) = ctx.input(|input| {
            (
                input.smooth_scroll_delta.y,
                input.pointer.button_down(egui::PointerButton::Middle),
                input.pointer.delta(),
                input.modifiers.command,
            )
        });
        if middle_down && delta != egui::Vec2::ZERO {
            self.pan += delta;
        }
        // Ctrl/Cmd+scroll is left to egui's built-in UI zoom.
        if scroll != 0.0 && !command {
            let factor = (1.0 + scroll * 0.0015).clamp(0.5, 2.0);
            let new_zoom = (self.zoom * factor).clamp(0.25, 8.0);
            if (new_zoom - self.zoom).abs() > f32::EPSILON {
                // Keep the model point under the cursor fixed on screen.
                let model = view.model_point(pointer);
                let fit = (available.width() / self.project.width.max(1) as f32)
                    .min(available.height() / self.project.height.max(1) as f32)
                    .max(0.0001);
                let new_scale = fit * new_zoom;
                let new_size = egui::Vec2::new(
                    self.project.width.max(1) as f32 * new_scale,
                    self.project.height.max(1) as f32 * new_scale,
                );
                let new_min = pointer - egui::Vec2::new(model.x * new_scale, model.y * new_scale);
                let new_center = new_min + new_size / 2.0;
                self.pan = new_center - available.center();
                self.zoom = new_zoom;
            }
        }
    }

    /// Floating zoom controls in the canvas's bottom-right corner.
    fn canvas_zoom_controls(&mut self, ui: &mut Ui, canvas: &egui::Response) {
        enum ZoomAction {
            Out,
            In,
            Fit,
        }
        let height = 28.0;
        let overlay = egui::Rect::from_min_size(
            canvas.rect.right_bottom() - Vec2::new(202.0, height + 14.0),
            Vec2::new(188.0, height),
        );
        let painter = ui.painter_at(overlay);
        painter.rect_filled(overlay, CornerRadius::same(8), theme::SURFACE);
        painter.rect_stroke(
            overlay,
            CornerRadius::same(8),
            Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Outside,
        );
        let percent = format!("{}%", (self.zoom * 100.0).round() as i32);
        let cells: [(&str, &str, ZoomAction); 4] = [
            ("−", "Zoom out (mouse wheel)", ZoomAction::Out),
            (percent.as_str(), "Reset zoom to fit", ZoomAction::Fit),
            ("+", "Zoom in (mouse wheel)", ZoomAction::In),
            ("Fit", "Fit canvas to view", ZoomAction::Fit),
        ];
        let cell_width = overlay.width() / 4.0;
        for (index, (label, tooltip, action)) in cells.iter().enumerate() {
            let cell = egui::Rect::from_min_size(
                overlay.min + Vec2::new(index as f32 * cell_width, 0.0),
                Vec2::new(cell_width, height),
            );
            let response = ui.interact(
                cell,
                ui.scope_id().with("zoom_control").with(index),
                Sense::click(),
            );
            if response.hovered() {
                painter.rect_filled(cell, CornerRadius::same(6), theme::SURFACE_HOVER);
            }
            painter.text(
                cell.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(11.5),
                theme::TEXT,
            );
            if response.clicked() {
                match action {
                    ZoomAction::Out => self.zoom = (self.zoom / 1.25).max(0.25),
                    ZoomAction::In => self.zoom = (self.zoom * 1.25).min(8.0),
                    ZoomAction::Fit => {
                        self.zoom = 1.0;
                        self.pan = egui::Vec2::ZERO;
                    }
                }
            }
            response.on_hover_text(*tooltip);
        }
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
                            canvas_id: response.id,
                        })
                });
            }
        }
        if response.dragged()
            && let Some(drag) = self.drag.clone()
        {
            let delta = response.total_drag_delta().unwrap_or_default() / view.scale;
            let snap_to_grid = self.snap_to_grid;
            let snap = move |value: f32| {
                if snap_to_grid {
                    (value / 16.0).round() * 16.0
                } else {
                    value
                }
            };
            let element = self.project.slides[self.selected_slide]
                .elements
                .iter_mut()
                .find(|element| element.id == drag.element_id);
            if let Some(element) = element {
                element.transform.x = snap(drag.original.transform.x + delta.x);
                element.transform.y = snap(drag.original.transform.y + delta.y);
                for (index, key) in element.keyframes.iter_mut().enumerate() {
                    if let Some(original) = drag.original.keyframes.get(index) {
                        key.transform.x = snap(original.transform.x + delta.x);
                        key.transform.y = snap(original.transform.y + delta.y);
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
        paint_canvas_backdrop(&painter, response.rect, self.show_grid);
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
        // Fade the incoming slide in from black for a smooth transition.
        if self.present_fade < 1.0 {
            let alpha = ((1.0 - self.present_fade).clamp(0.0, 1.0) * 255.0) as u8;
            painter.rect_filled(
                response.rect,
                CornerRadius::ZERO,
                Color32::from_black_alpha(alpha),
            );
        }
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
        if self.export.is_some() {
            self.status = "A video export is already in progress.".into();
            return;
        }
        if let Err(error) = self.project.validate() {
            self.status = format!("Fix the project before exporting: {error}");
            return;
        }
        let path = rfd::FileDialog::new()
            .add_filter("AVI video", &["avi"])
            .set_title("Export video")
            .set_file_name(format!("{}.avi", self.project.name))
            .save_file();
        let Some(path) = path else {
            return;
        };
        let path = match resolve_export_path(self.source_path.as_deref(), path) {
            Ok(path) => path,
            Err(error) => {
                self.status = format!("Export canceled: {error}");
                return;
            }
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
                    output_path: path.clone(),
                    frame: 0,
                    total: 0,
                });
                self.status = format!("Exporting to {}", path.display());
            }
            Err(error) => self.status = format!("Could not start video export: {error}"),
        }
    }

    fn ui_inner(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if self.mode == Mode::Present {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| self.present_canvas(ui));
            return;
        }

        // Animated aurora backdrop, painted first so the glass panels float
        // above it. Keep repainting while it is enabled so it stays alive.
        if theme::aurora_enabled() && !theme::settings().light_mode {
            let t = ui.input(|i| i.time) as f32;
            let rect = ui.max_rect();
            theme::paint_aurora(&ui.painter_at(rect), rect, t);
            ui.ctx().request_repaint();
        }

        egui::Panel::top("toolbar")
            .exact_size(54.0)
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
                // Defensive fallback: present mode is normally handled by the
                // early return above, but never panic on an unexpected mode.
                Mode::Present => self.present_canvas(ui),
            });
        self.export_window(ui);
    }

    fn help_window(&mut self, ui: &mut Ui) {
        if !self.show_help {
            return;
        }
        let mut open = self.show_help;
        egui::Window::new("Settings & shortcuts")
            .open(&mut open)
            .resizable(true)
            .default_width(420.0)
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    // --- Appearance ---
                    ui.label(theme::heading("Appearance"));
                    ui.add_space(4.0);

                    // Accent color swatches
                    ui.label(theme::section_label("Accent color"));
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        for accent in theme::Accent::ALL {
                            if theme::accent_swatch_button(
                                ui,
                                accent,
                                self.theme_settings.accent == accent,
                            )
                            .clicked()
                            {
                                self.theme_settings.accent = accent;
                                self.accent = accent;
                                theme::update_settings(|s| s.accent = accent);
                                theme::apply(ui.ctx());
                                ui.ctx().request_repaint();
                            }
                        }
                    });

                    ui.add_space(8.0);

                    // Corner style
                    ui.label(theme::section_label("Corner style"));
                    ui.horizontal(|ui| {
                        for style in theme::CornerStyle::ALL {
                            if theme::mode_button(
                                ui,
                                style.label(),
                                self.theme_settings.corner_style == style,
                            )
                            .clicked()
                            {
                                self.theme_settings.corner_style = style;
                                theme::update_settings(|s| s.corner_style = style);
                                theme::apply(ui.ctx());
                                ui.ctx().request_repaint();
                            }
                        }
                    });

                    ui.add_space(8.0);

                    // Density
                    ui.label(theme::section_label("Density"));
                    ui.horizontal(|ui| {
                        for density in theme::Density::ALL {
                            if theme::mode_button(
                                ui,
                                density.label(),
                                self.theme_settings.density == density,
                            )
                            .clicked()
                            {
                                self.theme_settings.density = density;
                                theme::update_settings(|s| s.density = density);
                                theme::apply(ui.ctx());
                                ui.ctx().request_repaint();
                            }
                        }
                    });

                    ui.add_space(8.0);

                    // UI scale
                    ui.horizontal(|ui| {
                        ui.label(theme::section_label("UI scale"));
                        let mut scale = self.theme_settings.ui_scale;
                        if ui
                            .add(
                                egui::Slider::new(&mut scale, 0.75..=1.5)
                                    .step_by(0.05)
                                    .suffix("x"),
                            )
                            .changed()
                        {
                            self.theme_settings.ui_scale = scale;
                            theme::update_settings(|s| s.ui_scale = scale);
                            theme::apply(ui.ctx());
                            ui.ctx().request_repaint();
                        }
                    });

                    ui.add_space(8.0);

                    // Light/dark mode
                    ui.horizontal(|ui| {
                        let mut light = self.theme_settings.light_mode;
                        if ui.checkbox(&mut light, "Light mode").changed() {
                            self.theme_settings.light_mode = light;
                            theme::update_settings(|s| s.light_mode = light);
                            theme::apply(ui.ctx());
                            ui.ctx().request_repaint();
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let mut aurora = theme::settings().aurora;
                        if ui
                            .checkbox(&mut aurora, "Animated aurora background")
                            .changed()
                        {
                            self.theme_settings.aurora = aurora;
                            theme::update_settings(|s| s.aurora = aurora);
                            ui.ctx().request_repaint();
                        }
                    });
                    ui.horizontal(|ui| {
                        let mut glass = theme::settings().glass;
                        if ui.checkbox(&mut glass, "Glass panels").changed() {
                            self.theme_settings.glass = glass;
                            theme::update_settings(|s| s.glass = glass);
                            ui.ctx().request_repaint();
                        }
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // --- Canvas ---
                    ui.label(theme::heading("Canvas"));
                    ui.add_space(4.0);
                    ui.checkbox(&mut self.show_grid, "Show canvas grid");
                    ui.checkbox(
                        &mut self.snap_to_grid,
                        "Snap dragged elements to a 16 px grid",
                    );

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // --- Keyboard shortcuts ---
                    ui.label(theme::heading("Keyboard shortcuts"));
                    ui.add_space(4.0);
                    egui::Grid::new("shortcut_grid")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            for (keys, action) in [
                                ("F1", "Show or hide this panel"),
                                ("Ctrl/Cmd+K", "Command palette: search every action"),
                                ("Ctrl/Cmd+S", "Save project"),
                                ("Ctrl/Cmd+Shift+S", "Save project as…"),
                                ("Ctrl/Cmd+O", "Open project"),
                                ("Ctrl/Cmd+N", "New project"),
                                ("Ctrl/Cmd+Z", "Undo"),
                                ("Ctrl/Cmd+Shift+Z / Y", "Redo"),
                                ("Ctrl/Cmd+D", "Duplicate selected element"),
                                ("Delete / Backspace", "Delete selected element"),
                                ("F5 / F6", "Present / play selected slide"),
                                ("Esc", "Return to editor or cancel dialog"),
                                ("Right / Space / Enter", "Next slide while presenting"),
                                ("Left / Page Up", "Previous slide while presenting"),
                                ("A/D or Left/Right", "Move while playing"),
                                ("Space / W / Up", "Jump while playing"),
                                ("R", "Reset while playing"),
                            ] {
                                ui.label(RichText::new(keys).monospace().color(theme::accent()));
                                ui.label(theme::muted(action));
                                ui.end_row();
                            }
                        });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // --- Mouse ---
                    ui.label(theme::heading("Mouse"));
                    ui.add_space(4.0);
                    egui::Grid::new("mouse_grid")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            for (gesture, action) in [
                                ("Scroll wheel over canvas", "Zoom toward the cursor"),
                                ("Middle-drag on canvas", "Pan the canvas"),
                                ("Right-click slide or element", "Context menu"),
                                ("Drag slide thumbnail", "Reorder slides"),
                            ] {
                                ui.label(RichText::new(gesture).monospace().color(theme::accent()));
                                ui.label(theme::muted(action));
                                ui.end_row();
                            }
                        });
                });
            });
        self.show_help = open;
    }

    fn handle_native_close(&mut self, ctx: &egui::Context) {
        if !ctx.input(|input| input.viewport().close_requested()) || self.close_approved {
            return;
        }
        self.refresh_dirty();
        if self.dirty {
            self.pending_action = Some(PendingAction::Close);
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn complete_pending_action(&mut self, ctx: &egui::Context) {
        match self.pending_action.take() {
            Some(PendingAction::Close) => {
                self.close_approved = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(PendingAction::New) => self.create_new_project(),
            Some(PendingAction::Open) => self.open_project(),
            None => {}
        }
    }

    fn pending_action_ui(&mut self, ui: &mut Ui) {
        let Some(action) = self.pending_action else {
            return;
        };
        let mut save = false;
        let mut discard = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::unique("unsaved_changes_modal"))
            .frame(theme::surface_frame())
            .show(ui.ctx(), |ui| {
                ui.label(RichText::new("Unsaved changes").size(18.0).strong());
                let destination = match action {
                    PendingAction::New => "create a new project",
                    PendingAction::Open => "open another project",
                    PendingAction::Close => "close Rustage",
                };
                ui.label(theme::muted(format!(
                    "Save your changes before you {destination}?"
                )));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "Save").clicked() {
                        save = true;
                    }
                    if theme::action_button(ui, "Discard").clicked() {
                        discard = true;
                    }
                    if theme::action_button(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        cancel |= response.should_close();

        if save {
            self.save_project(false);
            self.refresh_dirty();
            if !self.dirty {
                self.complete_pending_action(ui.ctx());
            }
        } else if discard {
            self.complete_pending_action(ui.ctx());
        } else if cancel {
            self.pending_action = None;
            self.close_approved = false;
        }
    }
}

impl eframe::App for RustageApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_native_close(ctx);
        self.logic_tick(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let continuous_before = self.continuous_id(ui.ctx());
        let before = (self.mode == Mode::Editor).then(|| self.project.clone());
        self.ui_inner(ui, frame);
        self.help_window(ui);
        self.command_palette_window(ui);
        self.pending_action_ui(ui);
        if let Some(before) = before {
            let continuous_after = self.continuous_id(ui.ctx());
            self.capture_history(before, continuous_before, continuous_after);
        } else {
            self.suppress_history = false;
            self.coalescing_active = false;
            self.coalescing_id = None;
            self.coalescing_drag = false;
            self.last_history_at = None;
            self.refresh_dirty();
        }
    }
}

pub fn run(project: Option<Project>, source_path: Option<PathBuf>) -> eframe::Result<()> {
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
        Box::new(move |cc| Ok(Box::new(RustageApp::new(project, source_path, cc)))),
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
            notes: String::new(),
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

fn resolve_export_path(source: Option<&Path>, chosen: PathBuf) -> Result<PathBuf, VideoError> {
    let output = ensure_extension(chosen, "avi");
    if let Some(source) = source {
        validate_export_paths(source, &output)?;
    }
    Ok(output)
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

fn paint_canvas_backdrop(painter: &egui::Painter, rect: Rect, show_grid: bool) {
    painter.rect_filled(rect, CornerRadius::same(10), theme::CANVAS_BG);
    if !show_grid {
        return;
    }
    // Figma-style dot grid instead of lines.
    let painter = painter.with_clip_rect(rect);
    let step = 28.0;
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        let mut x = rect.left() + step;
        while x < rect.right() {
            painter.circle_filled(Pos2::new(x, y), 1.1, theme::GRID);
            x += step;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_app(project: Project) -> RustageApp {
        RustageApp::with_source(Some(project), None)
    }

    #[test]
    fn command_palette_filters_by_label_group_and_empty_query() {
        let app = test_app(Project::demo());
        let all = app.commands();

        let all_indices = filter_command_indices(&all, "");
        assert_eq!(all_indices.len(), all.len());

        let zoom: Vec<CommandId> = filter_command_indices(&all, "zoom")
            .into_iter()
            .map(|index| all[index].id)
            .collect();
        assert_eq!(zoom, vec![CommandId::ZoomIn, CommandId::ZoomOut]);

        let view: Vec<CommandId> = filter_command_indices(&all, "VIEW")
            .into_iter()
            .map(|index| all[index].id)
            .collect();
        assert!(view.contains(&CommandId::ToggleGrid));
        assert!(view.contains(&CommandId::ZoomFit));
        assert!(!view.contains(&CommandId::SaveProject));

        assert!(filter_command_indices(&all, "no-such-command").is_empty());
    }

    #[test]
    fn command_runner_edits_project_and_view_state() {
        let mut app = test_app(Project::demo());
        let slides_before = app.project.slides.len();

        app.run_command(CommandId::AddSlide);
        assert_eq!(app.project.slides.len(), slides_before + 1);
        assert!(app.dirty);

        app.run_command(CommandId::DeleteSlide);
        assert_eq!(app.project.slides.len(), slides_before);

        app.run_command(CommandId::ZoomIn);
        assert!(app.zoom > 1.0);
        app.run_command(CommandId::ZoomOut);
        app.run_command(CommandId::ZoomOut);
        assert!(app.zoom < 1.0);
        app.run_command(CommandId::ZoomFit);
        assert_eq!(app.zoom, 1.0);
        assert_eq!(app.pan, egui::Vec2::ZERO);

        let grid = app.show_grid;
        app.run_command(CommandId::ToggleGrid);
        assert_eq!(app.show_grid, !grid);

        app.run_command(CommandId::ModePresent);
        assert_eq!(app.pending_mode, Some(Mode::Present));

        // DeleteSlide must keep at least one slide.
        while app.project.slides.len() > 1 {
            app.run_command(CommandId::DeleteSlide);
        }
        app.run_command(CommandId::DeleteSlide);
        assert_eq!(app.project.slides.len(), 1);
    }

    #[test]
    fn id_exhaustion_does_not_mutate_project_or_dirty_state() {
        let mut project = Project::new("IDs", 100, 100, 30);
        project.slides[0].id = u64::MAX;
        let mut app = test_app(project);
        let before = app.project.clone();

        app.add_slide();
        app.add_element(ElementKind::Rectangle);

        assert_eq!(app.project, before);
        assert!(!app.dirty);
        assert!(app.status.contains("exhausted"));
    }

    #[test]
    fn duplicate_slide_assigns_fresh_ids_and_preserves_the_original() {
        let mut project = Project::new("Duplicate", 100, 100, 30);
        project.slides[0].notes = "Presenter notes".into();
        project.slides[0].elements.push(Element::rectangle(
            10,
            "Box",
            Color::WHITE,
            Transform::default(),
        ));
        let original = project.clone();
        let mut app = test_app(project);

        app.duplicate_slide(0);

        assert_eq!(app.project.slides.len(), 2);
        assert_eq!(app.project.slides[0], original.slides[0]);
        let duplicate = &app.project.slides[1];
        assert_ne!(duplicate.id, original.slides[0].id);
        assert_ne!(duplicate.elements[0].id, original.slides[0].elements[0].id);
        assert_eq!(duplicate.notes, "Presenter notes");
        assert_eq!(app.selected_slide, 1);
        assert!(app.dirty);
        app.project.validate().unwrap();
    }

    #[test]
    fn duplicate_element_offsets_transform_and_preserves_keyframes() {
        let mut project = Project::new("Duplicate", 100, 100, 30);
        project.slides[0].elements.push(
            Element::rectangle(10, "Box", Color::WHITE, Transform::default()).with_keyframes(vec![
                Keyframe::new(1.0, Transform::default(), Easing::SmoothStep),
            ]),
        );
        let mut app = test_app(project);
        let original = app.project.slides[0].elements[0].clone();

        app.duplicate_element(10);

        let elements = &app.project.slides[0].elements;
        assert_eq!(elements.len(), 2);
        assert_eq!(elements[0], original);
        assert_ne!(elements[1].id, original.id);
        assert_eq!(elements[1].transform.x, original.transform.x + 24.0);
        assert_eq!(elements[1].transform.y, original.transform.y + 24.0);
        assert_eq!(elements[1].keyframes.len(), original.keyframes.len());
        assert_eq!(elements[1].keyframes[0].time, original.keyframes[0].time);
        assert_eq!(
            elements[1].keyframes[0].easing,
            original.keyframes[0].easing
        );
        assert_eq!(
            elements[1].keyframes[0].transform.x,
            original.keyframes[0].transform.x + 24.0
        );
        assert_eq!(app.selected_element, Some(elements[1].id));
        app.project.validate().unwrap();
    }

    fn request_native_close(ctx: &egui::Context) {
        ctx.input_mut(|input| {
            input
                .raw
                .viewports
                .get_mut(&input.raw.viewport_id)
                .unwrap()
                .events
                .push(egui::ViewportEvent::Close);
        });
    }

    fn viewport_commands(ctx: &egui::Context) -> Vec<egui::ViewportCommand> {
        ctx.viewport_for(ctx.viewport_id(), |viewport| viewport.commands.clone())
    }

    #[test]
    fn dirty_native_close_is_canceled_until_confirmed() {
        let ctx = egui::Context::default();
        let mut app = test_app(Project::new("Close", 100, 100, 30));
        app.project.name = "Unsaved".into();
        request_native_close(&ctx);

        app.handle_native_close(&ctx);

        assert!(matches!(app.pending_action, Some(PendingAction::Close)));
        assert!(!app.close_approved);
        assert!(matches!(
            viewport_commands(&ctx).as_slice(),
            [egui::ViewportCommand::CancelClose]
        ));

        let confirm_ctx = egui::Context::default();
        app.complete_pending_action(&confirm_ctx);
        assert!(app.pending_action.is_none());
        assert!(app.close_approved);
        assert!(matches!(
            viewport_commands(&confirm_ctx).as_slice(),
            [egui::ViewportCommand::Close]
        ));
    }

    #[test]
    fn clean_native_close_is_not_canceled() {
        let ctx = egui::Context::default();
        let mut app = test_app(Project::new("Close", 100, 100, 30));
        request_native_close(&ctx);

        app.handle_native_close(&ctx);

        assert!(app.pending_action.is_none());
        assert!(!app.close_approved);
        assert!(viewport_commands(&ctx).is_empty());
    }

    #[test]
    fn undo_redo_restores_project_and_saved_dirty_baseline() {
        let original = Project::new("History", 100, 100, 30);
        let mut app = test_app(original.clone());
        app.project.name = "Changed".into();
        app.capture_history(original.clone(), None, None);
        assert!(app.dirty);
        assert_eq!(app.undo_stack.len(), 1);

        let before_undo = app.project.clone();
        app.undo();
        app.capture_history(before_undo, None, None);
        assert_eq!(app.project, original);
        assert!(!app.dirty);
        assert_eq!(app.redo_stack.len(), 1);

        let before_redo = app.project.clone();
        app.redo();
        app.capture_history(before_redo, None, None);
        assert_eq!(app.project.name, "Changed");
        assert!(app.dirty);
        assert_eq!(app.undo_stack.len(), 1);
        assert!(app.redo_stack.is_empty());
    }

    #[test]
    fn replacing_project_clears_history_and_resets_the_baseline() {
        let original = Project::new("Original", 100, 100, 30);
        let mut app = test_app(original.clone());
        app.project.name = "Changed".into();
        app.capture_history(original, None, None);
        assert!(!app.undo_stack.is_empty());
        let before_replace = app.project.clone();

        app.replace_project(Project::new("Replacement", 200, 100, 30), None);
        app.capture_history(before_replace, None, None);

        assert!(app.undo_stack.is_empty());
        assert!(app.redo_stack.is_empty());
        assert!(!app.dirty);
        assert_eq!(app.project, app.saved_project);
    }

    #[test]
    fn logic_driven_edits_are_discrete_undoable_actions() {
        let mut project = Project::new("History", 100, 100, 30);
        project.slides[0].elements.push(Element::rectangle(
            10,
            "Box",
            Color::WHITE,
            Transform::default(),
        ));
        let original = project.clone();
        let mut app = test_app(project);
        app.selected_element = Some(10);

        app.record_edit(|app| app.duplicate_selected_element());
        assert_eq!(app.project.slides[0].elements.len(), 2);
        app.record_edit(|app| app.delete_selected_element());
        assert_eq!(app.project.slides[0].elements.len(), 1);
        assert_eq!(app.undo_stack.len(), 2);

        app.undo();
        assert_eq!(app.project.slides[0].elements.len(), 2);
        app.undo();
        assert_eq!(app.project, original);
        assert!(!app.dirty);
    }

    #[test]
    fn discrete_edit_then_drag_has_separate_undo_steps() {
        let original = Project::new("History", 100, 100, 30);
        let mut app = test_app(original);
        let drag_id = egui::Id::unique("discrete_then_drag");
        app.record_edit(|app| app.add_element(ElementKind::Rectangle));
        let after_add = app.project.clone();
        assert_eq!(app.undo_stack.len(), 1);
        let dragged = app.project.slides[0].elements[0].clone();
        app.drag = Some(DragState {
            element_id: dragged.id,
            original: dragged,
            canvas_id: drag_id,
        });

        let before_drag = app.project.clone();
        app.project.slides[0].elements[0].transform.x += 5.0;
        app.capture_history(before_drag, None, Some(drag_id));
        let before_second_delta = app.project.clone();
        app.project.slides[0].elements[0].transform.x += 5.0;
        app.capture_history(before_second_delta, Some(drag_id), Some(drag_id));
        let before_drag_end = app.project.clone();
        app.project.slides[0].elements[0].transform.x += 5.0;
        app.drag = None;
        app.capture_history(before_drag_end, Some(drag_id), None);

        assert_eq!(app.undo_stack.len(), 2);
        assert!(!app.coalescing_active);
        app.undo();
        assert_eq!(app.project, after_add);
        app.undo();
        assert_eq!(app.project.slides[0].elements.len(), 0);
        assert!(!app.dirty);
    }

    #[test]
    fn long_continuous_drag_remains_one_undo_step() {
        let mut project = Project::new("History", 100, 100, 30);
        project.slides[0].elements.push(Element::rectangle(
            10,
            "Box",
            Color::WHITE,
            Transform::default(),
        ));
        let original = project.clone();
        let mut app = test_app(project);
        let drag_id = egui::Id::unique("long_drag");
        let dragged = app.project.slides[0].elements[0].clone();
        app.drag = Some(DragState {
            element_id: dragged.id,
            original: dragged,
            canvas_id: drag_id,
        });

        let before_first = app.project.clone();
        app.project.slides[0].elements[0].transform.x += 10.0;
        app.capture_history(before_first, None, Some(drag_id));
        for _ in 0..3 {
            app.last_history_at = Some(Instant::now() - Duration::from_millis(300));
            let before = app.project.clone();
            app.project.slides[0].elements[0].transform.x += 10.0;
            app.capture_history(before, Some(drag_id), Some(drag_id));
            assert_eq!(app.undo_stack.len(), 1);
        }
        let before_end = app.project.clone();
        app.project.slides[0].elements[0].transform.x += 10.0;
        app.drag = None;
        app.capture_history(before_end, Some(drag_id), None);

        assert_eq!(app.undo_stack.len(), 1);
        assert!(!app.coalescing_active);
        assert!(app.last_history_at.is_none());
        app.undo();
        assert_eq!(app.project, original);
        assert!(!app.dirty);
    }

    #[test]
    fn different_text_widgets_have_independent_undo_sessions() {
        let original = Project::new("History", 100, 100, 30);
        let mut app = test_app(original.clone());
        let project_name_id = egui::Id::unique("project_name");
        let slide_name_id = egui::Id::unique("slide_name");

        let before_project_edit = app.project.clone();
        app.project.name = "Project edit".into();
        app.capture_history(before_project_edit, None, Some(project_name_id));
        let before_slide_edit = app.project.clone();
        app.project.slides[0].name = "Slide edit".into();
        app.capture_history(
            before_slide_edit.clone(),
            Some(project_name_id),
            Some(slide_name_id),
        );

        assert_eq!(app.undo_stack.len(), 2);
        app.undo();
        assert_eq!(app.project, before_slide_edit);
        assert_eq!(app.project.name, "Project edit");
        assert_eq!(app.project.slides[0].name, original.slides[0].name);
        app.undo();
        assert_eq!(app.project, original);
        assert!(!app.dirty);
    }

    #[test]
    fn text_focus_loss_does_not_coalesce_a_discrete_button_edit() {
        let original = Project::new("History", 100, 100, 30);
        let mut app = test_app(original.clone());
        let text_id = egui::Id::unique("text_then_button");

        let before_text = app.project.clone();
        app.project.name = "Text edit".into();
        app.capture_history(before_text, None, Some(text_id));
        let before_button = app.project.clone();
        app.add_element(ElementKind::Rectangle);
        app.capture_history(before_button.clone(), Some(text_id), None);

        assert_eq!(app.undo_stack.len(), 2);
        app.undo();
        assert_eq!(app.project, before_button);
        assert_eq!(app.project.name, "Text edit");
        assert!(app.project.slides[0].elements.is_empty());
        app.undo();
        assert_eq!(app.project, original);
    }

    #[test]
    fn save_resets_coalescing_so_undo_returns_to_the_saved_state() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("project.rustage");
        let original = Project::new("A", 100, 100, 30);
        let mut app = test_app(original.clone());
        app.project_path = Some(path);
        let text_id = egui::Id::unique("save_coalescing");

        let before_b = app.project.clone();
        app.project.name = "B".into();
        app.capture_history(before_b, None, Some(text_id));
        app.save_project(false);
        assert!(!app.dirty);
        assert!(app.last_history_at.is_none());

        let before_c = app.project.clone();
        app.project.name = "C".into();
        app.capture_history(before_c, None, Some(text_id));
        app.undo();

        assert_eq!(app.project.name, "B");
        assert!(!app.dirty);
    }

    #[test]
    fn cli_source_path_is_also_the_save_path() {
        let path = PathBuf::from("project.rustage");
        let app =
            RustageApp::with_source(Some(Project::new("CLI", 100, 100, 30)), Some(path.clone()));
        assert_eq!(app.project_path, Some(path.clone()));
        assert_eq!(app.source_path, Some(path));
    }

    #[test]
    fn save_during_export_rejects_output_aliases_but_allows_a_safe_path() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("movie.avi");
        std::fs::create_dir(directory.path().join("sub")).unwrap();
        let output_alias = directory.path().join("sub").join("..").join("movie.avi");
        let original_source = directory.path().join("original.rustage");
        let mut app = test_app(Project::new("Before", 100, 100, 30));
        app.source_path = Some(original_source.clone());
        app.project_path = Some(original_source.clone());
        app.project.name = "Changed".into();
        app.refresh_dirty();
        let (_sender, receiver) = channel();
        app.export = Some(ExportState {
            receiver,
            output_path: output.clone(),
            frame: 0,
            total: 1,
        });

        app.save_project_to(output_alias);

        assert!(!output.exists());
        assert_eq!(app.source_path, Some(original_source));
        assert!(app.dirty);
        assert!(app.status.contains("during video export"));

        let safe_path = directory.path().join("safe.rustage");
        app.save_project_to(safe_path.clone());
        assert!(!app.dirty);
        assert_eq!(app.source_path, Some(safe_path.clone()));
        assert_eq!(Project::load(safe_path).unwrap().name, "Changed");
    }

    #[test]
    fn gui_export_path_is_normalized_and_checked_before_worker_start() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("project.avi");
        Project::new("Source", 100, 100, 30).save(&source).unwrap();

        let result = resolve_export_path(Some(&source), directory.path().join("project"));
        assert!(matches!(result, Err(VideoError::SameFile { .. })));

        let output = resolve_export_path(Some(&source), directory.path().join("movie")).unwrap();
        assert_eq!(output, directory.path().join("movie.avi"));
        let output = resolve_export_path(None, directory.path().join("new-project")).unwrap();
        assert_eq!(output, directory.path().join("new-project.avi"));
    }
}
