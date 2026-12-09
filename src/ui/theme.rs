use egui::{Color32, FontFamily, FontId, Rounding, Stroke, TextStyle};
use serde::{Deserialize, Serialize};

/// Selectable color schemes. The persisted value is part of the user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiTheme {
    #[default]
    FluentDark,
    ShadcnDark,
    CatppuccinMocha,
}

impl UiTheme {
    pub const ALL: [UiTheme; 3] = [
        UiTheme::FluentDark,
        UiTheme::ShadcnDark,
        UiTheme::CatppuccinMocha,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UiTheme::FluentDark => "Fluent",
            UiTheme::ShadcnDark => "shadcn",
            UiTheme::CatppuccinMocha => "Catppuccin",
        }
    }
}

/// Semantic colors resolved from the active [`UiTheme`]. Widgets query the
/// palette each frame so a theme switch takes effect immediately.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,
    pub card_border: Color32,
    pub hero_bg: Color32,
    pub hero_border: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub accent: Color32,
    pub accent_bg: Color32,
    pub accent_fg: Color32,
    pub chart: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_dim: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

const FLUENT: Palette = Palette {
    bg: Color32::from_rgb(0x14, 0x16, 0x19),
    sidebar_bg: Color32::from_rgb(0x1A, 0x1D, 0x22),
    card_bg: Color32::from_rgb(0x20, 0x24, 0x2B),
    card_border: Color32::from_rgb(0x32, 0x38, 0x45),
    hero_bg: Color32::from_rgb(0x1A, 0x20, 0x29),
    hero_border: Color32::from_rgb(0x35, 0x50, 0x6B),
    surface: Color32::from_rgb(0x28, 0x2D, 0x37),
    surface_hover: Color32::from_rgb(0x32, 0x38, 0x46),
    accent: Color32::from_rgb(0x60, 0xCD, 0xFF),
    accent_bg: Color32::from_rgb(0x1C, 0x35, 0x48),
    accent_fg: Color32::from_rgb(0x0B, 0x12, 0x18),
    chart: Color32::from_rgb(0x60, 0xCD, 0xFF),
    text_primary: Color32::from_rgb(0xF3, 0xF5, 0xF8),
    text_secondary: Color32::from_rgb(0xA8, 0xB2, 0xC1),
    text_dim: Color32::from_rgb(0x73, 0x7F, 0x90),
    success: Color32::from_rgb(0x6C, 0xCB, 0x5F),
    warning: Color32::from_rgb(0xF2, 0xC9, 0x4C),
    danger: Color32::from_rgb(0xFF, 0x7B, 0x89),
};

const SHADCN: Palette = Palette {
    bg: Color32::from_rgb(0x09, 0x09, 0x0B),
    sidebar_bg: Color32::from_rgb(0x0E, 0x0E, 0x11),
    card_bg: Color32::from_rgb(0x13, 0x13, 0x16),
    card_border: Color32::from_rgb(0x27, 0x27, 0x2A),
    hero_bg: Color32::from_rgb(0x10, 0x10, 0x14),
    hero_border: Color32::from_rgb(0x34, 0x34, 0x3A),
    surface: Color32::from_rgb(0x1C, 0x1C, 0x21),
    surface_hover: Color32::from_rgb(0x27, 0x27, 0x2E),
    accent: Color32::from_rgb(0xFA, 0xFA, 0xFA),
    accent_bg: Color32::from_rgb(0x27, 0x27, 0x2A),
    accent_fg: Color32::from_rgb(0x09, 0x09, 0x0B),
    chart: Color32::from_rgb(0x38, 0xBD, 0xF8),
    text_primary: Color32::from_rgb(0xFA, 0xFA, 0xFA),
    text_secondary: Color32::from_rgb(0xA1, 0xA1, 0xAA),
    text_dim: Color32::from_rgb(0x71, 0x71, 0x7A),
    success: Color32::from_rgb(0x34, 0xD3, 0x99),
    warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
    danger: Color32::from_rgb(0xF8, 0x71, 0x71),
};

const CATPPUCCIN: Palette = Palette {
    bg: Color32::from_rgb(0x1E, 0x1E, 0x2E),
    sidebar_bg: Color32::from_rgb(0x18, 0x18, 0x25),
    card_bg: Color32::from_rgb(0x24, 0x26, 0x3A),
    card_border: Color32::from_rgb(0x45, 0x47, 0x5A),
    hero_bg: Color32::from_rgb(0x26, 0x28, 0x3C),
    hero_border: Color32::from_rgb(0x4A, 0x4C, 0x64),
    surface: Color32::from_rgb(0x31, 0x32, 0x44),
    surface_hover: Color32::from_rgb(0x3B, 0x3D, 0x54),
    accent: Color32::from_rgb(0xB4, 0xBE, 0xFE),
    accent_bg: Color32::from_rgb(0x2E, 0x31, 0x52),
    accent_fg: Color32::from_rgb(0x11, 0x11, 0x1B),
    chart: Color32::from_rgb(0x89, 0xB4, 0xFA),
    text_primary: Color32::from_rgb(0xCD, 0xD6, 0xF4),
    text_secondary: Color32::from_rgb(0xA6, 0xAD, 0xC8),
    text_dim: Color32::from_rgb(0x7F, 0x84, 0x9C),
    success: Color32::from_rgb(0xA6, 0xE3, 0xA1),
    warning: Color32::from_rgb(0xF9, 0xE2, 0xAF),
    danger: Color32::from_rgb(0xF3, 0x8B, 0xA8),
};

pub fn palette(theme: UiTheme) -> Palette {
    match theme {
        UiTheme::FluentDark => FLUENT,
        UiTheme::ShadcnDark => SHADCN,
        UiTheme::CatppuccinMocha => CATPPUCCIN,
    }
}

fn theme_id() -> egui::Id {
    egui::Id::new("game-accelerator-ui-theme")
}

/// Palette of the theme currently applied to `ctx`.
pub fn current(ctx: &egui::Context) -> Palette {
    let theme = ctx
        .data(|data| data.get_temp::<UiTheme>(theme_id()))
        .unwrap_or_default();
    palette(theme)
}

pub fn gauge_color(ui: &egui::Ui, percent: f32) -> Color32 {
    let p = current(ui.ctx());
    if percent >= 80.0 {
        p.danger
    } else if percent >= 60.0 {
        p.warning
    } else {
        p.accent
    }
}

pub fn card_frame(ui: &egui::Ui) -> egui::Frame {
    let p = current(ui.ctx());
    egui::Frame::none()
        .fill(p.card_bg)
        .rounding(Rounding::same(16.0))
        .inner_margin(egui::Margin::same(16.0))
        .stroke(Stroke::new(1.0, p.card_border))
}

pub fn primary_button(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let p = current(ui.ctx());
    egui::Button::new(
        egui::RichText::new(text)
            .size(14.0)
            .strong()
            .color(p.accent_fg),
    )
    .fill(p.accent)
    .rounding(Rounding::same(9.0))
    .min_size(egui::vec2(124.0, 40.0))
}

pub fn secondary_button(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let p = current(ui.ctx());
    egui::Button::new(egui::RichText::new(text).size(13.0).color(p.text_primary))
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.card_border))
        .rounding(Rounding::same(9.0))
        .min_size(egui::vec2(110.0, 38.0))
}

pub fn apply(ctx: &egui::Context, ui_theme: UiTheme) {
    let p = palette(ui_theme);
    ctx.data_mut(|data| data.insert_temp(theme_id(), ui_theme));

    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(26.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(14.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
    ]
    .into();
    let visuals = &mut style.visuals;
    *visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(p.text_primary);
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card_bg;
    visuals.extreme_bg_color = p.surface;
    visuals.faint_bg_color = p.surface;
    visuals.window_rounding = Rounding::same(14.0);
    visuals.menu_rounding = Rounding::same(10.0);
    visuals.window_stroke = Stroke::new(1.0, p.card_border);
    visuals.selection.bg_fill = p.accent_bg;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.widgets.noninteractive.bg_fill = p.card_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.card_bg;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_secondary);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.card_border);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        widget.rounding = Rounding::same(8.0);
        widget.fg_stroke = Stroke::new(1.0, p.text_primary);
        widget.bg_stroke = Stroke::new(1.0, p.card_border);
    }
    visuals.widgets.inactive.bg_fill = p.surface;
    visuals.widgets.inactive.weak_bg_fill = p.surface;
    visuals.widgets.hovered.bg_fill = p.surface_hover;
    visuals.widgets.hovered.weak_bg_fill = p.surface_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.active.bg_fill = p.accent_bg;
    visuals.widgets.active.weak_bg_fill = p.accent_bg;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.accent);
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style.spacing.interact_size.y = 34.0;
    style.spacing.window_margin = egui::Margin::same(20.0);
    ctx.set_style(style);
}
