use egui::{Color32, FontFamily, FontId, Rounding, Shadow, Stroke, TextStyle};
use serde::{Deserialize, Serialize};

/// Selectable color schemes. The persisted value is part of the user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiTheme {
    #[default]
    #[serde(alias = "LiquidGlass")]
    LiquidGlassDark,
    #[serde(alias = "AntDesignLight", alias = "ShadcnLight", alias = "ShadcnDark")]
    PureWhite,
    #[serde(
        alias = "LinearDark",
        alias = "GitHubDark",
        alias = "CatppuccinMocha",
        alias = "FluentDark"
    )]
    PureBlack,
}

impl UiTheme {
    pub const ALL: [UiTheme; 3] = [
        UiTheme::LiquidGlassDark,
        UiTheme::PureWhite,
        UiTheme::PureBlack,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UiTheme::LiquidGlassDark => "液态玻璃",
            UiTheme::PureWhite => "纯白",
            UiTheme::PureBlack => "纯黑",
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
    /// Animated highlight color for hover glow and flowing borders.
    pub glow: Color32,
    /// Translucent surfaces over an ambient gradient backdrop.
    pub glass: bool,
}

const fn rgb(red: u8, green: u8, blue: u8) -> Color32 {
    Color32::from_rgb(red, green, blue)
}

const PURE_WHITE: Palette = Palette {
    is_dark: false,
    bg: rgb(0xFF, 0xFF, 0xFF),
    sidebar_bg: rgb(0xFF, 0xFF, 0xFF),
    card_bg: rgb(0xFF, 0xFF, 0xFF),
    card_border: rgb(0xE4, 0xE4, 0xE7),
    divider: rgb(0xEA, 0xEA, 0xED),
    input_bg: rgb(0xFF, 0xFF, 0xFF),
    surface: rgb(0xF5, 0xF5, 0xF7),
    surface_hover: rgb(0xEB, 0xEB, 0xEF),
    accent: rgb(0x11, 0x11, 0x14),
    accent_text: rgb(0x11, 0x11, 0x14),
    accent_bg: rgb(0xEF, 0xEF, 0xF2),
    accent_fg: rgb(0xFF, 0xFF, 0xFF),
    chart: rgb(0x11, 0x11, 0x14),
    chart_ram: rgb(0x5A, 0x5A, 0x63),
    chart_gpu: rgb(0x8A, 0x8A, 0x94),
    text_primary: rgb(0x0A, 0x0A, 0x0C),
    text_secondary: rgb(0x44, 0x44, 0x4C),
    text_dim: rgb(0x70, 0x70, 0x7A),
    success: rgb(0x0E, 0x7A, 0x4A),
    success_bg: rgb(0xEC, 0xFD, 0xF3),
    warning: rgb(0xA8, 0x5A, 0x00),
    warning_bg: rgb(0xFF, 0xFB, 0xEB),
    danger: rgb(0xC9, 0x1D, 0x1D),
    danger_bg: rgb(0xFE, 0xF2, 0xF2),
    knob_off: Color32::WHITE,
    shadow_alpha: 10,
    glow: rgb(0x11, 0x11, 0x14),
    glass: false,
};

const PURE_BLACK: Palette = Palette {
    is_dark: true,
    bg: rgb(0x00, 0x00, 0x00),
    sidebar_bg: rgb(0x00, 0x00, 0x00),
    card_bg: rgb(0x0B, 0x0B, 0x0C),
    card_border: rgb(0x26, 0x26, 0x2A),
    divider: rgb(0x1C, 0x1C, 0x1F),
    input_bg: rgb(0x08, 0x08, 0x09),
    surface: rgb(0x14, 0x14, 0x16),
    surface_hover: rgb(0x20, 0x20, 0x23),
    accent: rgb(0xF5, 0xF5, 0xF5),
    accent_text: rgb(0xFF, 0xFF, 0xFF),
    accent_bg: rgb(0x1D, 0x1D, 0x20),
    accent_fg: rgb(0x00, 0x00, 0x00),
    chart: rgb(0xF5, 0xF5, 0xF5),
    chart_ram: rgb(0x9A, 0x9A, 0xA3),
    chart_gpu: rgb(0x6E, 0x6E, 0x78),
    text_primary: rgb(0xFA, 0xFA, 0xFA),
    text_secondary: rgb(0xA0, 0xA0, 0xA8),
    text_dim: rgb(0x6C, 0x6C, 0x74),
    success: rgb(0x4A, 0xDE, 0x80),
    success_bg: rgb(0x10, 0x24, 0x18),
    warning: rgb(0xFB, 0xBF, 0x24),
    warning_bg: rgb(0x26, 0x1E, 0x10),
    danger: rgb(0xF8, 0x71, 0x71),
    danger_bg: rgb(0x2A, 0x14, 0x16),
    knob_off: Color32::WHITE,
    shadow_alpha: 0,
    glow: rgb(0xFF, 0xFF, 0xFF),
    glass: false,
};

const LIQUID_GLASS_DARK: Palette = Palette {
    is_dark: true,
    bg: rgb(0x05, 0x08, 0x0F),
    sidebar_bg: rgb(0x0A, 0x10, 0x1C),
    card_bg: rgb(0x12, 0x1B, 0x2C),
    card_border: rgb(0x2E, 0x3D, 0x58),
    divider: rgb(0x1D, 0x27, 0x3A),
    input_bg: rgb(0x0B, 0x12, 0x20),
    surface: rgb(0x18, 0x23, 0x38),
    surface_hover: rgb(0x22, 0x31, 0x4C),
    accent: rgb(0x55, 0xC8, 0xFF),
    accent_text: rgb(0x86, 0xDD, 0xFF),
    accent_bg: rgb(0x12, 0x2C, 0x44),
    accent_fg: rgb(0x04, 0x12, 0x1C),
    chart: rgb(0x5A, 0xD4, 0xFF),
    chart_ram: rgb(0x9B, 0x8F, 0xFF),
    chart_gpu: rgb(0x62, 0xE2, 0xBB),
    text_primary: rgb(0xEE, 0xF4, 0xFF),
    text_secondary: rgb(0x9D, 0xAE, 0xC8),
    text_dim: rgb(0x6A, 0x7C, 0x99),
    success: rgb(0x4A, 0xE0, 0x9A),
    success_bg: rgb(0x10, 0x28, 0x22),
    warning: rgb(0xFF, 0xC8, 0x57),
    warning_bg: rgb(0x2D, 0x24, 0x12),
    danger: rgb(0xFF, 0x7A, 0x8A),
    danger_bg: rgb(0x30, 0x16, 0x1E),
    knob_off: Color32::WHITE,
    shadow_alpha: 0,
    glow: rgb(0x7A, 0xD8, 0xFF),
    glass: true,
};

pub fn palette(theme: UiTheme) -> Palette {
    match theme {
        UiTheme::LiquidGlassDark => LIQUID_GLASS_DARK,
        UiTheme::PureWhite => PURE_WHITE,
        UiTheme::PureBlack => PURE_BLACK,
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

pub fn card_frame(ui: &egui::Ui) -> CardFrame {
    let p = current(ui.ctx());
    let fill = if p.glass {
        with_alpha(p.card_bg, 150)
    } else {
        p.card_bg
    };
    let border = if p.glass {
        with_alpha(Color32::WHITE, 26)
    } else {
        p.card_border
    };
    let mut frame = egui::Frame::none()
        .fill(fill)
        .rounding(Rounding::same(12.0))
        .inner_margin(egui::Margin::same(16.0))
        .stroke(Stroke::new(1.0_f32, border));
    if !p.is_dark {
        frame = frame.shadow(Shadow {
            offset: egui::vec2(0.0, 2.0),
            blur: 10.0,
            spread: 0.0,
            color: Color32::from_black_alpha(p.shadow_alpha),
        });
    }
    CardFrame { frame, palette: p }
}

/// Card wrapper that adds hover glow and a flowing border highlight on top of
/// the standard framed surface.
pub struct CardFrame {
    frame: egui::Frame,
    palette: Palette,
}

impl CardFrame {
    pub fn inner_margin(mut self, margin: egui::Margin) -> Self {
        self.frame = self.frame.inner_margin(margin);
        self
    }

    pub fn show<R>(
        self,
        ui: &mut egui::Ui,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let response = self.frame.show(ui, add_contents);
        let rect = response.response.rect;
        let p = self.palette;
        let glow = if ui.ctx().input(|i| i.focused) && ui.is_rect_visible(rect) {
            let hovered = ui.is_enabled() && ui.rect_contains_pointer(rect);
            ui.ctx()
                .animate_bool_with_time(response.response.id.with("card_glow"), hovered, 0.18)
        } else {
            0.0
        };
        if glow > 0.01 {
            // Sweep once on transition. A stationary pointer needs no more frames.
            let flow = (glow < 1.0).then_some(glow);
            paint_glow_border(ui.painter(), rect, 12.0, p.glow, glow, flow);
        } else if p.glass {
            // Thin top highlight reads as a glass edge.
            ui.painter().line_segment(
                [
                    egui::pos2(rect.left() + 14.0, rect.top() + 1.0),
                    egui::pos2(rect.right() - 14.0, rect.top() + 1.0),
                ],
                Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 30)),
            );
        }
        response
    }
}

/// Multi-layer stroke that reads as a soft outer glow, with an optional
/// moving highlight segment along the top edge.
pub fn paint_glow_border(
    painter: &egui::Painter,
    rect: egui::Rect,
    rounding: f32,
    color: Color32,
    strength: f32,
    flow: Option<f32>,
) {
    let strength = strength.clamp(0.0, 1.0);
    let rounding = Rounding::same(rounding);
    for (width, alpha) in [(5.0_f32, 18.0_f32), (2.5, 42.0), (1.0, 150.0)] {
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(width, with_alpha(color, (alpha * strength) as u8)),
        );
    }
    if let Some(progress) = flow {
        let x = egui::lerp(rect.left() + 14.0..=rect.right() - 14.0, progress);
        let half = (rect.width() * 0.16).max(18.0);
        for (width, alpha) in [(6.0_f32, 30.0_f32), (2.5, 150.0)] {
            painter.line_segment(
                [
                    egui::pos2((x - half).max(rect.left() + 2.0), rect.top() + 0.5),
                    egui::pos2((x + half).min(rect.right() - 2.0), rect.top() + 0.5),
                ],
                Stroke::new(width, with_alpha(color, (alpha * strength) as u8)),
            );
        }
    }
}

/// Ambient gradient backdrop and soft color orbs for translucent themes.
/// Painted on the background layer so every panel shares one continuous scene.
pub fn paint_backdrop(ctx: &egui::Context) {
    let p = current(ctx);
    if !p.glass {
        return;
    }
    let rect = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::background());
    let mut mesh = egui::Mesh::default();
    let top_color = rgb(0x06, 0x0A, 0x13);
    let bottom_color = rgb(0x0B, 0x14, 0x25);
    let top = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top_color);
    let right_top = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.right_top(), top_color);
    let right_bottom = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.right_bottom(), bottom_color);
    let bottom = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_bottom(), bottom_color);
    mesh.add_triangle(top, right_top, right_bottom);
    mesh.add_triangle(top, right_bottom, bottom);
    painter.add(egui::Shape::mesh(mesh));
    let time = ctx.input(|i| i.time) as f32;
    let drift = (time * 0.15).sin() * 18.0;
    paint_soft_orb(
        &painter,
        egui::pos2(
            rect.left() + rect.width() * 0.14 + drift,
            rect.top() + rect.height() * 0.08,
        ),
        rect.width().max(rect.height()) * 0.55,
        rgb(0x22, 0x54, 0xA8),
        88.0,
    );
    paint_soft_orb(
        &painter,
        egui::pos2(
            rect.right() - rect.width() * 0.10 - drift,
            rect.bottom() - rect.height() * 0.05,
        ),
        rect.width().max(rect.height()) * 0.48,
        rgb(0x40, 0x30, 0x94),
        74.0,
    );
    if ctx.input(|i| i.focused) {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
}

/// Radial gradient disc rendered as a triangle fan to avoid visible rings.
fn paint_soft_orb(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    color: Color32,
    center_alpha: f32,
) {
    const SEGMENTS: usize = 48;
    let mut mesh = egui::Mesh::default();
    let center_idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, with_alpha(color, center_alpha as u8));
    let edge_color = with_alpha(color, 0);
    for step in 0..=SEGMENTS {
        let angle = step as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(
            center + egui::vec2(angle.cos(), angle.sin()) * radius,
            edge_color,
        );
    }
    for step in 0..SEGMENTS {
        mesh.add_triangle(
            center_idx,
            center_idx + 1 + step as u32,
            center_idx + 2 + step as u32,
        );
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Liquid-metal logo badge: animated gradient sheen over the accent fill.
pub fn liquid_metal_badge(painter: &egui::Painter, rect: egui::Rect, rounding: f32, time: f32) {
    let p = current(painter.ctx());
    painter.rect_filled(rect, Rounding::same(rounding), p.accent);
    let clip = painter.with_clip_rect(rect.shrink(1.0));
    let phase = (time * 0.35).sin() * 0.5 + 0.5;
    let band_center = egui::lerp(
        rect.left() - rect.width() * 0.4..=rect.right() + rect.width() * 0.4,
        phase,
    );
    let band_width = rect.width() * 0.55;
    let skew = rect.height() * 0.6;
    for (offset, alpha) in [(-0.35_f32, 26.0_f32), (0.0, 52.0), (0.35, 22.0)] {
        let cx = band_center + band_width * offset;
        let color = with_alpha(Color32::WHITE, alpha as u8);
        clip.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(cx - band_width * 0.5, rect.bottom()),
                egui::pos2(cx + band_width * 0.5, rect.bottom()),
                egui::pos2(cx + band_width * 0.5 + skew, rect.top()),
                egui::pos2(cx - band_width * 0.5 + skew, rect.top()),
            ],
            color,
            Stroke::NONE,
        ));
    }
    paint_glow_border(painter, rect, rounding, p.glow, 0.65, None);
    if p.glass && painter.ctx().input(|i| i.focused) {
        painter
            .ctx()
            .request_repaint_after(std::time::Duration::from_millis(120));
    }
}

pub fn primary_button(ui: &egui::Ui, text: &str) -> GlowButton {
    GlowButton::new(ui, text, true)
}

pub fn secondary_button(ui: &egui::Ui, text: &str) -> GlowButton {
    GlowButton::new(ui, text, false)
}

/// Button with hover shimmer, press feedback, glow and a click ripple.
pub struct GlowButton {
    text: String,
    primary: bool,
    min_size: egui::Vec2,
    palette: Palette,
}

impl GlowButton {
    fn new(ui: &egui::Ui, text: &str, primary: bool) -> Self {
        let p = current(ui.ctx());
        let min_size = if primary {
            egui::vec2(124.0, 40.0)
        } else {
            egui::vec2(110.0, 40.0)
        };
        Self {
            text: text.to_string(),
            primary,
            min_size,
            palette: p,
        }
    }

    pub fn min_size(mut self, size: egui::Vec2) -> Self {
        self.min_size = size;
        self
    }
}

impl egui::Widget for GlowButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let p = self.palette;
        let enabled = ui.is_enabled();
        let font = if self.primary {
            egui::FontId::proportional(14.0)
        } else {
            egui::FontId::proportional(13.0)
        };
        let text_color = if !enabled {
            p.text_dim
        } else if self.primary {
            p.accent_fg
        } else {
            p.text_primary
        };
        let galley =
            ui.fonts(|fonts| fonts.layout_no_wrap(self.text.clone(), font.clone(), text_color));
        let width = self
            .min_size
            .x
            .max(galley.size().x + if self.primary { 28.0 } else { 24.0 });
        let size = egui::vec2(width, self.min_size.y);
        let sense = if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(size, sense);
        let id = response.id;
        let animate = enabled && ui.is_rect_visible(rect) && ui.ctx().input(|i| i.focused);
        let (hover, press) = if animate {
            (
                ui.ctx()
                    .animate_bool_with_time(id.with("hover"), response.hovered(), 0.14),
                ui.ctx().animate_bool_with_time(
                    id.with("press"),
                    response.is_pointer_button_down_on(),
                    0.07,
                ),
            )
        } else {
            (0.0, 0.0)
        };
        let draw_rect = rect.shrink(press * 1.2);
        let rounding = Rounding::same(8.0);
        let painter = ui.painter();
        if self.primary {
            let base = if enabled { p.accent } else { p.surface };
            painter.rect_filled(draw_rect, rounding, base);
            if hover > 0.01 {
                painter.rect_filled(
                    draw_rect,
                    rounding,
                    with_alpha(Color32::WHITE, (18.0 * hover) as u8),
                );
                paint_glow_border(painter, draw_rect, 8.0, p.glow, hover, None);
            }
        } else {
            let fill = if enabled && hover > 0.5 {
                p.surface_hover
            } else {
                p.surface
            };
            painter.rect_filled(draw_rect, rounding, fill);
            let border = if hover > 0.01 {
                lerp_color(p.card_border, p.glow, hover)
            } else {
                p.card_border
            };
            painter.rect_stroke(draw_rect, rounding, Stroke::new(1.0_f32, border));
            if hover > 0.01 {
                paint_glow_border(painter, draw_rect, 8.0, p.glow, hover * 0.7, None);
            }
        }
        let highlight = if self.primary {
            p.accent_fg
        } else {
            p.text_primary
        };
        if hover > 0.01 && hover < 1.0 && response.hovered() {
            let phase = hover;
            let x = egui::lerp(
                draw_rect.left() - draw_rect.width() * 0.3
                    ..=draw_rect.right() + draw_rect.width() * 0.3,
                phase,
            );
            let band = (draw_rect.width() * 0.35).max(24.0);
            let clip = painter.with_clip_rect(draw_rect.shrink(1.0));
            clip.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x - band * 0.5, draw_rect.bottom()),
                    egui::pos2(x + band * 0.5, draw_rect.bottom()),
                    egui::pos2(x + band * 0.5 + draw_rect.height() * 0.5, draw_rect.top()),
                    egui::pos2(x - band * 0.5 + draw_rect.height() * 0.5, draw_rect.top()),
                ],
                with_alpha(highlight, (22.0 * hover) as u8),
                Stroke::NONE,
            ));
        }
        // Ripple on click.
        let ripple_id = id.with(("ripple", &self.text));
        if response.clicked() && enabled {
            let now = ui.ctx().input(|i| i.time);
            let origin = response
                .interact_pointer_pos()
                .map(|pos| pos - rect.min)
                .unwrap_or_else(|| rect.size() * 0.5);
            ui.ctx()
                .data_mut(|data| data.insert_temp(ripple_id, (now, origin)));
        }
        if animate {
            if let Some((started, origin)) = ui
                .ctx()
                .data(|data| data.get_temp::<(f64, egui::Vec2)>(ripple_id))
            {
                let elapsed = (ui.ctx().input(|i| i.time) - started) as f32;
                const RIPPLE_DURATION: f32 = 0.45;
                if (0.0..RIPPLE_DURATION).contains(&elapsed) {
                    let t = elapsed / RIPPLE_DURATION;
                    let max_radius = (size.x.max(size.y) * 0.9).max(24.0);
                    let radius = max_radius * ease_out_cubic(t);
                    let alpha = (70.0 * (1.0 - t)) as u8;
                    let clip = painter.with_clip_rect(draw_rect);
                    clip.circle_filled(rect.min + origin, radius, with_alpha(highlight, alpha));
                    ui.ctx().request_repaint();
                } else if elapsed >= RIPPLE_DURATION {
                    ui.ctx()
                        .data_mut(|data| data.remove::<(f64, egui::Vec2)>(ripple_id));
                }
            }
        }
        let text_pos = draw_rect.center() - galley.size() * 0.5;
        painter.galley(text_pos, galley, text_color);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &self.text)
        });
        response
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        egui::lerp(a.r() as f32..=b.r() as f32, t) as u8,
        egui::lerp(a.g() as f32..=b.g() as f32, t) as u8,
        egui::lerp(a.b() as f32..=b.b() as f32, t) as u8,
        egui::lerp(a.a() as f32..=b.a() as f32, t) as u8,
    )
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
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
    if p.glass {
        visuals.window_fill = with_alpha(p.card_bg, 238);
        visuals.extreme_bg_color = with_alpha(p.input_bg, 190);
        visuals.widgets.inactive.weak_bg_fill = with_alpha(p.surface, 170);
        visuals.widgets.inactive.bg_fill = visuals.widgets.inactive.weak_bg_fill;
        visuals.widgets.hovered.weak_bg_fill = with_alpha(p.surface_hover, 210);
        visuals.widgets.hovered.bg_fill = visuals.widgets.hovered.weak_bg_fill;
        visuals.widgets.open.weak_bg_fill = with_alpha(p.surface, 220);
        visuals.widgets.open.bg_fill = visuals.widgets.open.weak_bg_fill;
    }
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style.spacing.interact_size.y = 34.0;
    style.spacing.window_margin = egui::Margin::same(20.0);
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::widgets;
    use std::time::Duration;

    // Let egui finish its first-frame layout and hover transition before
    // inspecting requests made by the controls in a steady frame.
    fn settled_repaint_delay(theme: UiTheme, focused: bool, active: bool) -> Duration {
        let ctx = egui::Context::default();
        apply(&ctx, theme);
        let mut delay = Duration::ZERO;
        let mut hovered = false;
        for frame in 0..20 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 480.0),
                )),
                time: Some(frame as f64 * 0.05),
                focused,
                events: if frame == 1 {
                    vec![egui::Event::PointerMoved(egui::pos2(48.0, 48.0))]
                } else {
                    Vec::new()
                },
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                paint_backdrop(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    card_frame(ui).show(ui, |ui| {
                        hovered = ui.add(secondary_button(ui, "test")).hovered();
                        widgets::activity_orb(ui, Color32::WHITE, active, 26.0);
                        widgets::sparkline(ui, &[2.0, 5.0, 1.0].into(), Color32::WHITE, 24.0);
                    });
                });
            });
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        if focused {
            assert!(hovered, "test pointer should still hover the button");
        }
        delay
    }

    #[test]
    fn inactive_window_does_not_schedule_decorative_repaints() {
        assert_eq!(
            settled_repaint_delay(UiTheme::LiquidGlassDark, false, true),
            Duration::MAX
        );
    }

    #[test]
    fn stationary_hover_and_chart_allow_the_window_to_idle() {
        assert_eq!(
            settled_repaint_delay(UiTheme::PureWhite, true, false),
            Duration::MAX
        );
    }
}
