use egui::{Color32, FontFamily, FontId, Rounding, Shadow, Stroke, TextStyle};
use serde::{Deserialize, Serialize};

/// Selectable color schemes modeled on widely used open-source design systems.
/// The persisted value is part of the user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiTheme {
    #[default]
    AntDesignLight,
    #[serde(alias = "ShadcnDark")]
    ShadcnLight,
    #[serde(alias = "CatppuccinMocha")]
    LinearDark,
    #[serde(alias = "FluentDark")]
    GitHubDark,
}

impl UiTheme {
    pub const ALL: [UiTheme; 4] = [
        UiTheme::AntDesignLight,
        UiTheme::ShadcnLight,
        UiTheme::LinearDark,
        UiTheme::GitHubDark,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UiTheme::AntDesignLight => "Ant Design",
            UiTheme::ShadcnLight => "shadcn",
            UiTheme::LinearDark => "Linear",
            UiTheme::GitHubDark => "GitHub",
        }
    }
}

/// Semantic colors resolved from the active [`UiTheme`]. Widgets query the
/// palette each frame so a theme switch takes effect immediately.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,
    pub card_border: Color32,
    pub divider: Color32,
    pub input_bg: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub accent: Color32,
    /// High-contrast accent foreground for text and icons on tinted or card
    /// backgrounds; solid fills keep using `accent`.
    pub accent_text: Color32,
    pub accent_bg: Color32,
    pub accent_fg: Color32,
    /// CPU curve.
    pub chart: Color32,
    /// RAM curve: cohesive companion color, not a competing signal hue.
    pub chart_ram: Color32,
    /// GPU curve: cohesive companion color, not a competing signal hue.
    pub chart_gpu: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_dim: Color32,
    pub success: Color32,
    pub success_bg: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    /// Toggle knob when the switch is off: always crisp white.
    pub knob_off: Color32,
    /// Subtle card shadow opacity in light mode; zero in dark mode.
    pub shadow_alpha: u8,
}

const fn rgb(red: u8, green: u8, blue: u8) -> Color32 {
    Color32::from_rgb(red, green, blue)
}

const ANT_DESIGN_LIGHT: Palette = Palette {
    is_dark: false,
    bg: rgb(0xEE, 0xF0, 0xF3),
    sidebar_bg: rgb(0xFF, 0xFF, 0xFF),
    card_bg: rgb(0xFF, 0xFF, 0xFF),
    card_border: rgb(0xD5, 0xDA, 0xE2),
    divider: rgb(0xD8, 0xDD, 0xE4),
    input_bg: rgb(0xFF, 0xFF, 0xFF),
    surface: rgb(0xF1, 0xF2, 0xF4),
    surface_hover: rgb(0xE2, 0xE6, 0xEC),
    accent: rgb(0x16, 0x77, 0xFF),
    accent_text: rgb(0x16, 0x77, 0xFF),
    accent_bg: rgb(0xE6, 0xF4, 0xFF),
    accent_fg: rgb(0xFF, 0xFF, 0xFF),
    chart: rgb(0x16, 0x77, 0xFF),
    chart_ram: rgb(0x59, 0x7E, 0xF7),
    chart_gpu: rgb(0x13, 0xC2, 0xC2),
    text_primary: rgb(0x14, 0x14, 0x14),
    text_secondary: rgb(0x3F, 0x3F, 0x3F),
    text_dim: rgb(0x5C, 0x5C, 0x5C),
    success: rgb(0x38, 0x9E, 0x0D),
    success_bg: rgb(0xF6, 0xFF, 0xED),
    warning: rgb(0xD4, 0x88, 0x06),
    warning_bg: rgb(0xFF, 0xFB, 0xE6),
    danger: rgb(0xCF, 0x13, 0x22),
    danger_bg: rgb(0xFF, 0xF1, 0xF0),
    knob_off: Color32::WHITE,
    shadow_alpha: 12,
};

const SHADCN_LIGHT: Palette = Palette {
    is_dark: false,
    bg: rgb(0xF2, 0xF2, 0xF4),
    sidebar_bg: rgb(0xFF, 0xFF, 0xFF),
    card_bg: rgb(0xFF, 0xFF, 0xFF),
    card_border: rgb(0xD1, 0xD1, 0xD8),
    divider: rgb(0xD4, 0xD4, 0xDB),
    input_bg: rgb(0xFF, 0xFF, 0xFF),
    surface: rgb(0xF1, 0xF1, 0xF3),
    surface_hover: rgb(0xE0, 0xE0, 0xE5),
    accent: rgb(0x18, 0x18, 0x1B),
    accent_text: rgb(0x18, 0x18, 0x1B),
    accent_bg: rgb(0xEC, 0xEC, 0xEF),
    accent_fg: rgb(0xFA, 0xFA, 0xFA),
    chart: rgb(0x18, 0x18, 0x1B),
    chart_ram: rgb(0x52, 0x52, 0x5B),
    chart_gpu: rgb(0x64, 0x74, 0x8B),
    text_primary: rgb(0x09, 0x09, 0x0B),
    text_secondary: rgb(0x3F, 0x3F, 0x46),
    text_dim: rgb(0x52, 0x52, 0x5B),
    success: rgb(0x04, 0x78, 0x57),
    success_bg: rgb(0xEC, 0xFD, 0xF5),
    warning: rgb(0xB4, 0x53, 0x09),
    warning_bg: rgb(0xFF, 0xFB, 0xEB),
    danger: rgb(0xDC, 0x26, 0x26),
    danger_bg: rgb(0xFE, 0xF2, 0xF2),
    knob_off: Color32::WHITE,
    shadow_alpha: 10,
};

const LINEAR_DARK: Palette = Palette {
    is_dark: true,
    bg: rgb(0x08, 0x09, 0x0A),
    sidebar_bg: rgb(0x0F, 0x10, 0x11),
    card_bg: rgb(0x14, 0x15, 0x16),
    card_border: rgb(0x23, 0x25, 0x2A),
    divider: rgb(0x1F, 0x21, 0x26),
    input_bg: rgb(0x0F, 0x10, 0x11),
    surface: rgb(0x1C, 0x1D, 0x21),
    surface_hover: rgb(0x26, 0x28, 0x2E),
    accent: rgb(0x5E, 0x6A, 0xD2),
    accent_text: rgb(0x8E, 0x98, 0xF5),
    accent_bg: rgb(0x1F, 0x22, 0x3A),
    accent_fg: rgb(0xFF, 0xFF, 0xFF),
    chart: rgb(0x7C, 0x86, 0xE8),
    chart_ram: rgb(0x94, 0xA3, 0xB8),
    chart_gpu: rgb(0x64, 0x74, 0x8B),
    text_primary: rgb(0xF7, 0xF8, 0xF8),
    text_secondary: rgb(0x9C, 0xA1, 0xAA),
    text_dim: rgb(0x6B, 0x70, 0x78),
    success: rgb(0x4A, 0xDE, 0x80),
    success_bg: rgb(0x13, 0x26, 0x1B),
    warning: rgb(0xFB, 0xBF, 0x24),
    warning_bg: rgb(0x29, 0x21, 0x12),
    danger: rgb(0xF8, 0x71, 0x71),
    danger_bg: rgb(0x2A, 0x15, 0x18),
    knob_off: Color32::WHITE,
    shadow_alpha: 0,
};

const GITHUB_DARK: Palette = Palette {
    is_dark: true,
    bg: rgb(0x0D, 0x11, 0x17),
    sidebar_bg: rgb(0x01, 0x04, 0x09),
    card_bg: rgb(0x16, 0x1B, 0x22),
    card_border: rgb(0x30, 0x36, 0x3D),
    divider: rgb(0x21, 0x26, 0x2D),
    input_bg: rgb(0x0D, 0x11, 0x17),
    surface: rgb(0x21, 0x26, 0x2D),
    surface_hover: rgb(0x30, 0x36, 0x3D),
    accent: rgb(0x2F, 0x81, 0xF7),
    accent_text: rgb(0x58, 0xA6, 0xFF),
    accent_bg: rgb(0x17, 0x25, 0x3B),
    accent_fg: rgb(0xFF, 0xFF, 0xFF),
    chart: rgb(0x58, 0xA6, 0xFF),
    chart_ram: rgb(0x8B, 0x94, 0x9E),
    chart_gpu: rgb(0x3F, 0xB9, 0x50),
    text_primary: rgb(0xE6, 0xED, 0xF3),
    text_secondary: rgb(0x8B, 0x94, 0x9E),
    text_dim: rgb(0x6E, 0x76, 0x81),
    success: rgb(0x3F, 0xB9, 0x50),
    success_bg: rgb(0x12, 0x26, 0x1E),
    warning: rgb(0xD2, 0x99, 0x22),
    warning_bg: rgb(0x27, 0x20, 0x11),
    danger: rgb(0xF8, 0x51, 0x49),
    danger_bg: rgb(0x2D, 0x16, 0x19),
    knob_off: Color32::WHITE,
    shadow_alpha: 0,
};

pub fn palette(theme: UiTheme) -> Palette {
    match theme {
        UiTheme::AntDesignLight => ANT_DESIGN_LIGHT,
        UiTheme::ShadcnLight => SHADCN_LIGHT,
        UiTheme::LinearDark => LINEAR_DARK,
        UiTheme::GitHubDark => GITHUB_DARK,
    }
}

/// Apply an explicit alpha channel without introducing color fringes. This
/// behaves predictably on both light and dark canvases.
pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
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
    let frame = egui::Frame::none()
        .fill(p.card_bg)
        .rounding(Rounding::same(12.0))
        .inner_margin(egui::Margin::same(16.0))
        .stroke(Stroke::new(1.0_f32, p.card_border));
    if p.is_dark {
        frame
    } else {
        frame.shadow(Shadow {
            offset: egui::vec2(0.0, 2.0),
            blur: 10.0,
            spread: 0.0,
            color: Color32::from_black_alpha(p.shadow_alpha),
        })
    }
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
    .rounding(Rounding::same(8.0))
    .min_size(egui::vec2(124.0, 40.0))
}

pub fn secondary_button(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let p = current(ui.ctx());
    egui::Button::new(egui::RichText::new(text).size(13.0).color(p.text_primary))
        .rounding(Rounding::same(8.0))
        .min_size(egui::vec2(110.0, 38.0))
}

pub fn apply(ctx: &egui::Context, ui_theme: UiTheme) {
    let p = palette(ui_theme);
    ctx.data_mut(|data| data.insert_temp(theme_id(), ui_theme));

    ctx.set_theme(if p.is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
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
    *visuals = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card_bg;
    visuals.extreme_bg_color = p.input_bg;
    visuals.faint_bg_color = p.surface;
    visuals.window_rounding = Rounding::same(14.0);
    visuals.menu_rounding = Rounding::same(10.0);
    visuals.window_stroke = Stroke::new(1.0_f32, p.card_border);
    let window_shadow = if p.is_dark {
        Shadow {
            offset: egui::vec2(0.0, 6.0),
            blur: 18.0,
            spread: 0.0,
            color: Color32::from_black_alpha(72),
        }
    } else {
        Shadow {
            offset: egui::vec2(0.0, 8.0),
            blur: 24.0,
            spread: 0.0,
            color: Color32::from_black_alpha(28),
        }
    };
    visuals.window_shadow = window_shadow;
    visuals.popup_shadow = window_shadow;
    visuals.selection.bg_fill = if !p.is_dark && p.accent_bg == p.surface {
        p.surface_hover
    } else {
        p.accent_bg
    };
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.widgets.noninteractive.bg_fill = p.card_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.card_bg;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.divider);
    visuals.widgets.noninteractive.rounding = Rounding::same(8.0);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.rounding = Rounding::same(8.0);
        widget.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
        widget.bg_stroke = Stroke::new(1.0_f32, p.card_border);
    }
    visuals.widgets.inactive.weak_bg_fill = if p.is_dark { p.surface } else { p.card_bg };
    visuals.widgets.inactive.bg_fill = visuals.widgets.inactive.weak_bg_fill;
    visuals.widgets.inactive.bg_stroke =
        Stroke::new(1.0_f32, if p.is_dark { p.card_border } else { p.divider });
    visuals.widgets.hovered.weak_bg_fill = if p.is_dark {
        p.surface_hover
    } else {
        p.surface
    };
    visuals.widgets.hovered.bg_fill = visuals.widgets.hovered.weak_bg_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.card_border);
    visuals.widgets.active.bg_fill = p.accent_bg;
    visuals.widgets.active.weak_bg_fill = p.accent_bg;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.bg_fill = p.surface;
    visuals.widgets.open.weak_bg_fill = p.surface;
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style.spacing.interact_size.y = 34.0;
    style.spacing.window_margin = egui::Margin::same(20.0);
    ctx.set_style(style);
}
