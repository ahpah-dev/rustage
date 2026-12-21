use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Frame, Margin, Response, RichText, Stroke,
    TextStyle, Ui, Vec2, WidgetText,
    style::{HandleShape, WidgetVisuals},
};
use serde::{Deserialize, Serialize};

// Professional neutral-dark palette (Linear/Raycast-style): near-black
// neutral surfaces, hairline borders, one accent used sparingly.
pub const APP_BG: Color32 = Color32::from_rgb(9, 9, 11);
pub const PANEL_BG: Color32 = Color32::from_rgb(15, 15, 18);
pub const SURFACE: Color32 = Color32::from_rgb(23, 23, 28);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(32, 32, 39);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(41, 41, 50);
pub const INPUT_BG: Color32 = Color32::from_rgb(11, 11, 14);
pub const BORDER: Color32 = Color32::from_rgb(39, 39, 46);
pub const GRID: Color32 = Color32::from_rgb(30, 30, 36);
pub const TEXT: Color32 = Color32::from_rgb(237, 237, 240);
pub const MUTED: Color32 = Color32::from_rgb(142, 142, 154);
pub const PURPLE: Color32 = Color32::from_rgb(167, 139, 250);
pub const WARNING: Color32 = Color32::from_rgb(251, 191, 36);
pub const DANGER: Color32 = Color32::from_rgb(251, 113, 133);
pub const CANVAS_BG: Color32 = Color32::from_rgb(7, 7, 9);

// ---------------------------------------------------------------------------
// Accent colors
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Accent {
    #[default]
    Teal,
    Violet,
    Amber,
    Rose,
    Blue,
    Green,
    Orange,
    Red,
    Cyan,
    Pink,
}

impl Accent {
    pub const ALL: [Self; 10] = [
        Self::Teal,
        Self::Violet,
        Self::Amber,
        Self::Rose,
        Self::Blue,
        Self::Green,
        Self::Orange,
        Self::Red,
        Self::Cyan,
        Self::Pink,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Teal => "Teal",
            Self::Violet => "Violet",
            Self::Amber => "Amber",
            Self::Rose => "Rose",
            Self::Blue => "Blue",
            Self::Green => "Green",
            Self::Orange => "Orange",
            Self::Red => "Red",
            Self::Cyan => "Cyan",
            Self::Pink => "Pink",
        }
    }

    pub fn swatch(self) -> Color32 {
        self.colors().0
    }

    fn colors(self) -> (Color32, Color32, Color32, Color32) {
        match self {
            Self::Teal => (
                Color32::from_rgb(45, 212, 191),
                Color32::from_rgb(94, 234, 212),
                Color32::from_rgb(19, 68, 67),
                Color32::from_rgb(20, 55, 60),
            ),
            Self::Violet => (
                Color32::from_rgb(167, 139, 250),
                Color32::from_rgb(196, 181, 253),
                Color32::from_rgb(76, 58, 120),
                Color32::from_rgb(56, 44, 86),
            ),
            Self::Amber => (
                Color32::from_rgb(251, 191, 36),
                Color32::from_rgb(252, 211, 77),
                Color32::from_rgb(107, 74, 18),
                Color32::from_rgb(74, 53, 18),
            ),
            Self::Rose => (
                Color32::from_rgb(251, 113, 133),
                Color32::from_rgb(253, 164, 175),
                Color32::from_rgb(120, 40, 55),
                Color32::from_rgb(86, 32, 44),
            ),
            Self::Blue => (
                Color32::from_rgb(96, 165, 250),
                Color32::from_rgb(147, 197, 253),
                Color32::from_rgb(30, 64, 120),
                Color32::from_rgb(24, 48, 86),
            ),
            Self::Green => (
                Color32::from_rgb(74, 222, 128),
                Color32::from_rgb(134, 239, 172),
                Color32::from_rgb(22, 80, 45),
                Color32::from_rgb(18, 60, 36),
            ),
            Self::Orange => (
                Color32::from_rgb(251, 146, 60),
                Color32::from_rgb(253, 186, 116),
                Color32::from_rgb(120, 53, 15),
                Color32::from_rgb(86, 40, 14),
            ),
            Self::Red => (
                Color32::from_rgb(248, 113, 113),
                Color32::from_rgb(252, 165, 165),
                Color32::from_rgb(127, 29, 29),
                Color32::from_rgb(86, 24, 24),
            ),
            Self::Cyan => (
                Color32::from_rgb(34, 211, 238),
                Color32::from_rgb(103, 232, 249),
                Color32::from_rgb(8, 74, 86),
                Color32::from_rgb(8, 55, 64),
            ),
            Self::Pink => (
                Color32::from_rgb(244, 114, 182),
                Color32::from_rgb(249, 168, 212),
                Color32::from_rgb(131, 24, 67),
                Color32::from_rgb(86, 20, 48),
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// Corner radius style
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CornerStyle {
    Sharp,
    #[default]
    Rounded,
    Soft,
    Pill,
}

impl CornerStyle {
    pub const ALL: [Self; 4] = [Self::Sharp, Self::Rounded, Self::Soft, Self::Pill];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sharp => "Sharp",
            Self::Rounded => "Rounded",
            Self::Soft => "Soft",
            Self::Pill => "Pill",
        }
    }

    pub fn radius(self) -> u8 {
        match self {
            Self::Sharp => 2,
            Self::Rounded => 6,
            Self::Soft => 10,
            Self::Pill => 18,
        }
    }

    pub fn window_radius(self) -> u8 {
        match self {
            Self::Sharp => 4,
            Self::Rounded => 12,
            Self::Soft => 16,
            Self::Pill => 24,
        }
    }
}

// ---------------------------------------------------------------------------
// Density
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl Density {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Comfortable, Self::Spacious];

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Comfortable => "Comfortable",
            Self::Spacious => "Spacious",
        }
    }

    pub fn item_spacing(self) -> Vec2 {
        match self {
            Self::Compact => Vec2::new(6.0, 4.0),
            Self::Comfortable => Vec2::new(8.0, 6.0),
            Self::Spacious => Vec2::new(12.0, 10.0),
        }
    }

    pub fn button_padding(self) -> Vec2 {
        match self {
            Self::Compact => Vec2::new(8.0, 4.0),
            Self::Comfortable => Vec2::new(12.0, 6.0),
            Self::Spacious => Vec2::new(16.0, 10.0),
        }
    }

    pub fn button_height(self) -> f32 {
        match self {
            Self::Compact => 26.0,
            Self::Comfortable => 32.0,
            Self::Spacious => 40.0,
        }
    }

    pub fn window_margin(self) -> i8 {
        match self {
            Self::Compact => 10,
            Self::Comfortable => 16,
            Self::Spacious => 22,
        }
    }

    pub fn panel_margin(self) -> (i8, i8) {
        match self {
            Self::Compact => (10, 6),
            Self::Comfortable => (14, 10),
            Self::Spacious => (20, 14),
        }
    }
}

// ---------------------------------------------------------------------------
// Theme settings (persisted in the app, applied globally)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeSettings {
    pub accent: Accent,
    pub corner_style: CornerStyle,
    pub density: Density,
    pub ui_scale: f32,
    pub light_mode: bool,
    /// Animated aurora gradient backdrop behind the glass panels (opt-in).
    #[serde(default)]
    pub aurora: bool,
    /// Translucent glass panel fills that let the aurora bleed through.
    #[serde(default = "default_true")]
    pub glass: bool,
}

fn default_true() -> bool {
    true
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            accent: Accent::Teal,
            corner_style: CornerStyle::Rounded,
            density: Density::Comfortable,
            ui_scale: 1.0,
            light_mode: false,
            aurora: false,
            glass: true,
        }
    }
}

static ACTIVE_SETTINGS: std::sync::RwLock<ThemeSettings> = std::sync::RwLock::new(ThemeSettings {
    accent: Accent::Teal,
    corner_style: CornerStyle::Rounded,
    density: Density::Comfortable,
    ui_scale: 1.0,
    light_mode: false,
    aurora: false,
    glass: true,
});

pub fn settings() -> ThemeSettings {
    *ACTIVE_SETTINGS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn update_settings(f: impl FnOnce(&mut ThemeSettings)) {
    let mut guard = ACTIVE_SETTINGS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut guard);
}

pub fn accent() -> Color32 {
    settings().accent.colors().0
}

pub fn accent_hover() -> Color32 {
    settings().accent.colors().1
}

pub fn accent_dim() -> Color32 {
    settings().accent.colors().2
}

pub fn selected_fill() -> Color32 {
    settings().accent.colors().3
}

pub fn corner_radius() -> u8 {
    settings().corner_style.radius()
}

pub fn aurora_enabled() -> bool {
    settings().aurora
}

/// Font family name for semi-bold UI text.
pub const BOLD_FAMILY: &str = "ui-bold";

/// Loads professional system fonts (Segoe UI / Consolas on Windows) over
/// egui's defaults, keeping the defaults as glyph fallbacks. Missing files
/// are skipped silently so other platforms keep the default fonts.
pub fn load_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_owned());
    let dir = format!("{windir}\\Fonts");
    let mut load = |name: &str, file: &str| -> bool {
        match std::fs::read(format!("{dir}\\{file}")) {
            Ok(bytes) => {
                fonts
                    .font_data
                    .insert(name.to_owned(), egui::FontData::from_owned(bytes).into());
                true
            }
            Err(_) => false,
        }
    };
    let has_ui = load("segoeui", "segoeui.ttf");
    let has_bold = load("segoeui-bold", "segoeuib.ttf");
    let has_mono = load("consolas", "consola.ttf");
    if has_ui {
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoeui".to_owned());
    }
    if has_mono {
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".to_owned());
    }
    let mut bold = Vec::new();
    if has_bold {
        bold.push("segoeui-bold".to_owned());
    }
    if has_ui {
        bold.push("segoeui".to_owned());
    }
    if let Some(defaults) = fonts.families.get(&egui::FontFamily::Proportional) {
        for family in defaults {
            if !bold.contains(family) {
                bold.push(family.clone());
            }
        }
    }
    fonts
        .families
        .insert(egui::FontFamily::Name(BOLD_FAMILY.into()), bold);
    ctx.set_fonts(fonts);
}

/// FontId using the semi-bold UI family.
pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(BOLD_FAMILY.into()))
}

pub fn glass_enabled() -> bool {
    settings().glass
}

/// Wraps a color with reduced alpha when glass panels are enabled.
fn glass_fill(base: Color32, alpha: u8) -> Color32 {
    if glass_enabled() {
        Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha)
    } else {
        base
    }
}

/// Color of the animated aurora backdrop at normalized position (nx, ny)
/// and time `t` (seconds). A dark base with three slowly orbiting colored
/// blobs: the active accent, violet, and blue.
fn aurora_color(nx: f32, ny: f32, t: f32) -> Color32 {
    let accent = accent();
    let blobs = [
        // (color, orbit speed x, orbit speed y, phase x, phase y, radius x, radius y, strength)
        (accent, 0.23, 0.17, 0.0, 0.0, 0.38, 0.30, 0.85),
        (PURPLE, 0.19, 0.13, 2.0, 1.0, 0.40, 0.28, 0.70),
        (
            Color32::from_rgb(56, 130, 246),
            0.11,
            0.21,
            4.0,
            3.0,
            0.42,
            0.35,
            0.60,
        ),
    ];
    let mut r = 10.0f32;
    let mut g = 14.0f32;
    let mut b = 32.0f32;
    for (color, sx, sy, px, py, rx, ry, strength) in blobs {
        let cx = 0.5 + rx * (t * sx + px).sin();
        let cy = 0.5 + ry * (t * sy + py).cos();
        let dx = (nx - cx) * 1.7;
        let dy = ny - cy;
        let d2 = dx * dx + dy * dy;
        let intensity = strength * (-d2 * 3.5).exp();
        r += color.r() as f32 * intensity;
        g += color.g() as f32 * intensity;
        b += color.b() as f32 * intensity;
    }
    // Vignette: darken the edges for depth.
    let edge = ((nx - 0.5) * (nx - 0.5) + (ny - 0.5) * (ny - 0.5)) * 1.2;
    let vignette = (1.0 - edge).clamp(0.45, 1.0);
    Color32::from_rgb(
        (r * vignette).clamp(0.0, 255.0) as u8,
        (g * vignette).clamp(0.0, 255.0) as u8,
        (b * vignette).clamp(0.0, 255.0) as u8,
    )
}

/// Paints the animated aurora backdrop over `rect`. Uses a grid of solid
/// cells whose colors follow a smooth function, so adjacent cells blend
/// seamlessly at this contrast level.
pub fn paint_aurora(painter: &egui::Painter, rect: egui::Rect, t: f32) {
    const COLS: usize = 48;
    const ROWS: usize = 28;
    let cell = rect.size() / egui::vec2(COLS as f32, ROWS as f32);
    for row in 0..ROWS {
        for col in 0..COLS {
            let nx = (col as f32 + 0.5) / COLS as f32;
            let ny = (row as f32 + 0.5) / ROWS as f32;
            let color = aurora_color(nx, ny, t);
            let min = rect.min + egui::vec2(col as f32 * cell.x, row as f32 * cell.y);
            let cell_rect = egui::Rect::from_min_size(min, cell).expand(0.6);
            painter.rect_filled(cell_rect, CornerRadius::ZERO, color);
        }
    }
}

/// Color with replaced alpha, for glow layers.
pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

// ---------------------------------------------------------------------------
// Light mode palette
// ---------------------------------------------------------------------------

fn palette(light: bool) -> Palette {
    if light {
        Palette {
            app_bg: Color32::from_rgb(245, 247, 250),
            panel_bg: Color32::from_rgb(255, 255, 255),
            surface: Color32::from_rgb(241, 245, 249),
            surface_hover: Color32::from_rgb(226, 232, 240),
            surface_active: Color32::from_rgb(203, 213, 225),
            input_bg: Color32::from_rgb(248, 250, 252),
            border: Color32::from_rgb(203, 213, 225),
            text: Color32::from_rgb(15, 23, 42),
            muted: Color32::from_rgb(100, 116, 139),
            canvas_bg: Color32::from_rgb(226, 232, 240),
        }
    } else {
        Palette {
            app_bg: APP_BG,
            panel_bg: PANEL_BG,
            surface: SURFACE,
            surface_hover: SURFACE_HOVER,
            surface_active: SURFACE_ACTIVE,
            input_bg: INPUT_BG,
            border: BORDER,
            text: TEXT,
            muted: MUTED,
            canvas_bg: CANVAS_BG,
        }
    }
}

struct Palette {
    app_bg: Color32,
    panel_bg: Color32,
    surface: Color32,
    surface_hover: Color32,
    surface_active: Color32,
    input_bg: Color32,
    border: Color32,
    text: Color32,
    muted: Color32,
    canvas_bg: Color32,
}

// ---------------------------------------------------------------------------
// Style application
// ---------------------------------------------------------------------------

pub fn apply(ctx: &egui::Context) {
    let s = settings();
    let p = palette(s.light_mode);
    let cr = s.corner_style.radius();
    let density = s.density;

    if s.light_mode {
        ctx.set_theme(egui::Theme::Light);
    } else {
        ctx.set_theme(egui::Theme::Dark);
    }

    // Apply UI scale as a multiplier on the native display scaling.
    // (set_pixels_per_point would override the OS scaling entirely, which
    // squishes fixed-width panels on HiDPI displays.)
    ctx.set_zoom_factor(s.ui_scale);

    let mut style = (*ctx.global_style()).clone();
    if s.light_mode {
        style.visuals = egui::Visuals::light();
    } else {
        style.visuals = egui::Visuals::dark();
    }
    style.visuals.override_text_color = Some(p.text);
    style.visuals.weak_text_color = Some(p.muted);
    style.visuals.panel_fill = p.app_bg;
    style.visuals.window_fill = p.panel_bg;
    style.visuals.window_stroke = Stroke::new(1.0, p.border);
    style.visuals.window_corner_radius = CornerRadius::same(s.corner_style.window_radius());
    style.visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 12],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(if s.light_mode { 40 } else { 140 }),
    };
    style.visuals.menu_corner_radius = CornerRadius::same(cr);
    style.visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if s.light_mode { 30 } else { 120 }),
    };
    style.visuals.faint_bg_color = p.surface;
    style.visuals.extreme_bg_color = p.input_bg;
    style.visuals.text_edit_bg_color = Some(p.input_bg);
    style.visuals.hyperlink_color = accent_hover();
    style.visuals.warn_fg_color = WARNING;
    style.visuals.error_fg_color = DANGER;
    style.visuals.selection.bg_fill = accent_dim();
    style.visuals.selection.stroke = Stroke::new(1.0, accent_hover());
    style.visuals.collapsing_header_frame = true;
    style.visuals.indent_has_left_vline = false;
    style.visuals.slider_trailing_fill = true;
    style.visuals.handle_shape = HandleShape::Circle;
    style.visuals.interact_cursor = Some(CursorIcon::PointingHand);
    style.visuals.grid.striped = false;

    style.visuals.widgets.noninteractive = widget_visuals(
        p.panel_bg,
        p.surface,
        Stroke::new(1.0, p.border),
        Stroke::new(1.0, p.text),
        cr,
    );
    // Ghost buttons: transparent until hover, hairline border (professional).
    style.visuals.widgets.inactive = widget_visuals(
        Color32::TRANSPARENT,
        Color32::TRANSPARENT,
        Stroke::new(1.0, p.border),
        Stroke::new(1.0, p.text),
        cr,
    );
    style.visuals.widgets.hovered = widget_visuals(
        p.surface_hover,
        p.surface_hover,
        Stroke::new(1.0, accent()),
        Stroke::new(1.0, accent_hover()),
        cr,
    );
    style.visuals.widgets.active = widget_visuals(
        p.surface_active,
        accent_dim(),
        Stroke::new(1.0, accent()),
        Stroke::new(1.5, accent_hover()),
        cr,
    );
    style.visuals.widgets.open = widget_visuals(
        p.surface_active,
        p.surface_active,
        Stroke::new(1.0, accent()),
        Stroke::new(1.0, accent_hover()),
        cr,
    );

    style.spacing.item_spacing = density.item_spacing();
    style.spacing.window_margin = Margin::same(density.window_margin());
    style.spacing.menu_margin = Margin::same(8);
    style.spacing.button_padding = density.button_padding();
    style.spacing.indent = 14.0;
    style.spacing.interact_size = Vec2::new(40.0, density.button_height().max(28.0));
    style.spacing.slider_width = 180.0;
    style.spacing.slider_rail_height = 6.0;
    style.spacing.combo_width = 140.0;
    style.spacing.text_edit_width = 240.0;
    style.spacing.icon_width = 16.0;
    style.spacing.icon_width_inner = 9.0;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.content_margin = Margin::same(4);

    let scale = s.ui_scale;
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.0 * scale));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.0 * scale));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.5 * scale));
    style
        .text_styles
        .insert(TextStyle::Heading, bold_font(19.0 * scale));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.0 * scale));
    style
        .text_styles
        .insert(TextStyle::Name("Section".into()), bold_font(10.0 * scale));
    style
        .text_styles
        .insert(TextStyle::Name("Heading2".into()), bold_font(15.0 * scale));
    style.text_styles.insert(
        TextStyle::Name("Heading3".into()),
        FontId::proportional(18.0 * scale),
    );

    ctx.set_global_style(style);
}

fn widget_visuals(
    bg_fill: Color32,
    weak_bg_fill: Color32,
    bg_stroke: Stroke,
    fg_stroke: Stroke,
    corner_radius: u8,
) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill,
        weak_bg_fill,
        bg_stroke,
        fg_stroke,
        corner_radius: CornerRadius::same(corner_radius),
        expansion: 0.0,
    }
}

// ---------------------------------------------------------------------------
// Frames (now density-aware)
// ---------------------------------------------------------------------------

pub fn panel_frame() -> Frame {
    let s = settings();
    let p = palette(s.light_mode);
    let (h, v) = s.density.panel_margin();
    Frame::new()
        .fill(glass_fill(p.panel_bg, 205))
        .stroke(Stroke::new(1.0, glass_fill(p.border, 200)))
        .inner_margin(Margin::symmetric(h, v))
}

pub fn toolbar_frame() -> Frame {
    let s = settings();
    let p = palette(s.light_mode);
    let (h, v) = s.density.panel_margin();
    Frame::new()
        .fill(glass_fill(p.panel_bg, 222))
        .stroke(Stroke::new(1.0, glass_fill(p.border, 200)))
        .inner_margin(Margin::symmetric(h + 2, v))
}

pub fn canvas_frame() -> Frame {
    let s = settings();
    let p = palette(s.light_mode);
    Frame::new()
        .fill(p.canvas_bg)
        .inner_margin(Margin::symmetric(16, 12))
}

pub fn surface_frame() -> Frame {
    let s = settings();
    let p = palette(s.light_mode);
    Frame::new()
        .fill(glass_fill(p.surface, 242))
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(s.corner_style.radius()))
        .inner_margin(Margin::same(10))
}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

fn text_color() -> Color32 {
    palette(settings().light_mode).text
}

fn muted_color() -> Color32 {
    palette(settings().light_mode).muted
}

/// Tracked uppercase micro-label for panel sections (professional style).
pub fn section_label(text: &str) -> RichText {
    RichText::new(text.to_uppercase())
        .font(bold_font(10.0))
        .color(muted_color())
}

pub fn heading(text: &str) -> RichText {
    RichText::new(text)
        .font(bold_font(15.0))
        .color(text_color())
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(muted_color())
}

pub fn badge(text: &str) -> RichText {
    RichText::new(text).font(bold_font(9.0)).color(accent())
}

/// Segmented control for mutually exclusive modes (macOS-style).
pub fn segmented(ui: &mut Ui, labels: &[&str], selected: usize) -> Option<usize> {
    let s = settings();
    let p = palette(s.light_mode);
    let mut clicked = None;
    egui::Frame::new()
        .fill(p.input_bg)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (index, label) in labels.iter().enumerate() {
                    let sel = index == selected;
                    let response = ui.add(
                        egui::Button::new(
                            RichText::new(*label).font(bold_font(11.5)).color(if sel {
                                p.text
                            } else {
                                p.muted
                            }),
                        )
                        .fill(if sel {
                            p.surface_active
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(62.0, 26.0))
                        .corner_radius(CornerRadius::same(6)),
                    );
                    if response.clicked() {
                        clicked = Some(index);
                    }
                }
            });
        });
    clicked
}

// ---------------------------------------------------------------------------
// Buttons (density-aware)
// ---------------------------------------------------------------------------

pub fn action_button(ui: &mut Ui, label: impl Into<WidgetText>) -> Response {
    let h = settings().density.button_height();
    ui.add(
        egui::Button::new(label)
            .min_size(Vec2::new(0.0, h))
            .corner_radius(CornerRadius::same(corner_radius())),
    )
}

pub fn small_button(ui: &mut Ui, label: impl Into<WidgetText>) -> Response {
    ui.add(
        egui::Button::new(label)
            .small()
            .min_size(Vec2::new(24.0, 24.0))
            .corner_radius(CornerRadius::same(corner_radius().min(5))),
    )
}

pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let s = settings();
    let h = s.density.button_height() + 2.0;
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(bold_font(12.5))
                .color(Color32::WHITE),
        )
        .fill(accent())
        .stroke(Stroke::NONE)
        .min_size(Vec2::new(0.0, h))
        .corner_radius(CornerRadius::same(20)),
    )
}

pub fn mode_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let h = settings().density.button_height();
    let button = egui::Button::new(RichText::new(label).strong().color(if selected {
        accent_hover()
    } else {
        muted_color()
    }))
    .selected(selected)
    .min_size(Vec2::new(0.0, h))
    .corner_radius(CornerRadius::same(corner_radius()));
    let button = if selected {
        button
            .fill(selected_fill())
            .stroke(Stroke::new(1.0, accent()))
    } else {
        button
    };
    ui.add(button)
}

pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    let h = settings().density.button_height();
    ui.add(
        egui::Button::new(RichText::new(label).color(DANGER))
            .min_size(Vec2::new(0.0, h))
            .corner_radius(CornerRadius::same(corner_radius())),
    )
}

pub fn accent_swatch_button(ui: &mut Ui, accent: Accent, selected: bool) -> Response {
    let color = accent.swatch();
    let size = Vec2::splat(28.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.hovered() || selected {
        ui.painter().rect_filled(
            rect.expand(2.0),
            CornerRadius::same(corner_radius() + 2),
            if selected {
                accent_hover()
            } else {
                color.linear_multiply(0.5)
            },
        );
    }
    ui.painter()
        .rect_filled(rect, CornerRadius::same(corner_radius()), color);
    if selected {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            CornerRadius::same(corner_radius() + 1),
            Stroke::new(2.0, text_color()),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_text(accent.label())
}
