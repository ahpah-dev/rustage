use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Frame, Margin, Response, RichText, Stroke,
    TextStyle, Ui, Vec2, WidgetText,
    style::{HandleShape, WidgetVisuals},
};

pub const APP_BG: Color32 = Color32::from_rgb(8, 12, 18);
pub const PANEL_BG: Color32 = Color32::from_rgb(14, 20, 29);
pub const SURFACE: Color32 = Color32::from_rgb(21, 29, 41);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(30, 41, 56);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(35, 50, 65);
pub const INPUT_BG: Color32 = Color32::from_rgb(10, 15, 23);
pub const BORDER: Color32 = Color32::from_rgb(42, 55, 71);
pub const GRID: Color32 = Color32::from_rgb(17, 25, 35);
pub const TEXT: Color32 = Color32::from_rgb(226, 232, 240);
pub const MUTED: Color32 = Color32::from_rgb(139, 152, 171);
pub const ACCENT: Color32 = Color32::from_rgb(45, 212, 191);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(94, 234, 212);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(19, 68, 67);
pub const SELECTED: Color32 = Color32::from_rgb(20, 55, 60);
pub const PURPLE: Color32 = Color32::from_rgb(167, 139, 250);
pub const WARNING: Color32 = Color32::from_rgb(251, 191, 36);
pub const DANGER: Color32 = Color32::from_rgb(251, 113, 133);
pub const CANVAS_BG: Color32 = Color32::from_rgb(6, 9, 14);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Teal,
    Violet,
    Amber,
}

impl Accent {
    pub const ALL: [Self; 3] = [Self::Teal, Self::Violet, Self::Amber];

    pub fn label(self) -> &'static str {
        match self {
            Self::Teal => "Teal",
            Self::Violet => "Violet",
            Self::Amber => "Amber",
        }
    }

    fn colors(self) -> (Color32, Color32, Color32, Color32) {
        match self {
            Self::Teal => (ACCENT, ACCENT_HOVER, ACCENT_DIM, SELECTED),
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
        }
    }
}

static ACTIVE_ACCENT: std::sync::RwLock<Accent> = std::sync::RwLock::new(Accent::Teal);

pub fn set_accent(accent: Accent) {
    *ACTIVE_ACCENT
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = accent;
}

fn active_accent() -> Accent {
    *ACTIVE_ACCENT
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn accent() -> Color32 {
    active_accent().colors().0
}

pub fn accent_hover() -> Color32 {
    active_accent().colors().1
}

pub fn accent_dim() -> Color32 {
    active_accent().colors().2
}

pub fn selected_fill() -> Color32 {
    active_accent().colors().3
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.global_style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.weak_text_color = Some(MUTED);
    style.visuals.panel_fill = APP_BG;
    style.visuals.window_fill = PANEL_BG;
    style.visuals.window_stroke = Stroke::new(1.0, BORDER);
    style.visuals.window_corner_radius = CornerRadius::same(12);
    style.visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 12],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    style.visuals.menu_corner_radius = CornerRadius::same(8);
    style.visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    style.visuals.faint_bg_color = SURFACE;
    style.visuals.extreme_bg_color = INPUT_BG;
    style.visuals.text_edit_bg_color = Some(INPUT_BG);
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
        PANEL_BG,
        SURFACE,
        Stroke::new(1.0, BORDER),
        Stroke::new(1.0, TEXT),
        6,
    );
    style.visuals.widgets.inactive = widget_visuals(
        SURFACE,
        SURFACE,
        Stroke::new(1.0, BORDER),
        Stroke::new(1.0, TEXT),
        6,
    );
    style.visuals.widgets.hovered = widget_visuals(
        SURFACE_HOVER,
        SURFACE_HOVER,
        Stroke::new(1.0, accent()),
        Stroke::new(1.0, accent_hover()),
        6,
    );
    style.visuals.widgets.active = widget_visuals(
        SURFACE_ACTIVE,
        accent_dim(),
        Stroke::new(1.0, accent()),
        Stroke::new(1.5, accent_hover()),
        6,
    );
    style.visuals.widgets.open = widget_visuals(
        SURFACE_ACTIVE,
        SURFACE_ACTIVE,
        Stroke::new(1.0, accent()),
        Stroke::new(1.0, accent_hover()),
        6,
    );

    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.window_margin = Margin::same(16);
    style.spacing.menu_margin = Margin::same(8);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.indent = 14.0;
    style.spacing.interact_size = Vec2::new(40.0, 30.0);
    style.spacing.slider_width = 180.0;
    style.spacing.slider_rail_height = 6.0;
    style.spacing.combo_width = 140.0;
    style.spacing.text_edit_width = 240.0;
    style.spacing.icon_width = 16.0;
    style.spacing.icon_width_inner = 9.0;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.content_margin = Margin::same(4);

    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(12.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(20.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::proportional(13.0));
    style.text_styles.insert(
        TextStyle::Name("Section".into()),
        FontId::proportional(11.0),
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

pub fn panel_frame() -> Frame {
    Frame::new()
        .fill(PANEL_BG)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(Margin::symmetric(14, 10))
}

pub fn toolbar_frame() -> Frame {
    Frame::new()
        .fill(PANEL_BG)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(Margin::symmetric(16, 10))
}

pub fn canvas_frame() -> Frame {
    Frame::new()
        .fill(CANVAS_BG)
        .inner_margin(Margin::symmetric(16, 12))
}

pub fn surface_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
}

pub fn section_label(text: &str) -> RichText {
    RichText::new(text)
        .text_style(TextStyle::Name("Section".into()))
        .strong()
        .color(MUTED)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(MUTED)
}

pub fn badge(text: &str) -> RichText {
    RichText::new(text).size(10.0).strong().color(accent())
}

pub fn action_button(ui: &mut Ui, label: impl Into<WidgetText>) -> Response {
    ui.add(
        egui::Button::new(label)
            .min_size(Vec2::new(0.0, 32.0))
            .corner_radius(CornerRadius::same(6)),
    )
}

pub fn small_button(ui: &mut Ui, label: impl Into<WidgetText>) -> Response {
    ui.add(
        egui::Button::new(label)
            .small()
            .min_size(Vec2::new(24.0, 24.0))
            .corner_radius(CornerRadius::same(5)),
    )
}

pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).strong().color(APP_BG))
            .fill(accent())
            .stroke(Stroke::new(1.0, accent()))
            .min_size(Vec2::new(0.0, 34.0))
            .corner_radius(CornerRadius::same(7)),
    )
}

pub fn mode_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let button = egui::Button::new(RichText::new(label).strong().color(if selected {
        accent_hover()
    } else {
        MUTED
    }))
    .selected(selected)
    .min_size(Vec2::new(0.0, 32.0))
    .corner_radius(CornerRadius::same(6));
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
    ui.add(
        egui::Button::new(RichText::new(label).color(DANGER))
            .min_size(Vec2::new(0.0, 32.0))
            .corner_radius(CornerRadius::same(6)),
    )
}
