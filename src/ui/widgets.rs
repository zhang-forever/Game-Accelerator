use super::{icons, theme};
use egui::Color32;
use std::collections::VecDeque;

pub fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.label(
        egui::RichText::new(title)
            .size(16.0)
            .strong()
            .color(theme::current(ui.ctx()).text_primary),
    );
    ui.add_space(8.0);
}

pub fn tinted_notice(ui: &mut egui::Ui, message: &str, fg: egui::Color32, bg: egui::Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(egui::Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
        .stroke(egui::Stroke::new(1.0_f32, theme::with_alpha(fg, 55)))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(message.trim_start_matches(['✓', '⚠', ' ']))
                        .size(13.0)
                        .color(fg),
                );
            });
        });
    ui.add_space(10.0);
}

/// Opaque semantic tint paired with a foreground color from the active palette.
fn semantic_bg(p: &theme::Palette, color: egui::Color32) -> egui::Color32 {
    if color == p.success {
        p.success_bg
    } else if color == p.warning {
        p.warning_bg
    } else if color == p.danger {
        p.danger_bg
    } else if color == p.accent || color == p.accent_text {
        p.accent_bg
    } else {
        p.surface
    }
}

pub fn notice(ui: &mut egui::Ui, message: &str, color: egui::Color32) {
    let p = theme::current(ui.ctx());
    let bg = semantic_bg(&p, color);
    tinted_notice(ui, message, color, bg);
}

pub fn pill_badge(ui: &mut egui::Ui, text: &str, fg: egui::Color32, bg: egui::Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(12.0).color(fg));
        });
}

pub fn status_badge(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    let p = theme::current(ui.ctx());
    let bg = semantic_bg(&p, color);
    pill_badge(ui, text, color, bg);
}

pub fn gauge_row(ui: &mut egui::Ui, label: &str, percent: f32) {
    let p = theme::current(ui.ctx());
    let percent = if percent.is_finite() {
        percent.clamp(0.0, 100.0)
    } else {
        0.0
    };
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(58.0, 20.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new(label)
                        .size(12.0)
                        .color(p.text_secondary),
                );
            },
        );
        let width = (ui.available_width() - 54.0).max(20.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 8.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, egui::Rounding::same(4.0), p.surface);
        let filled = rect.width() * percent / 100.0;
        if filled > 0.0 {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min, egui::vec2(filled, rect.height())),
                egui::Rounding::same(4.0),
                theme::gauge_color(ui, percent),
            );
        }
        ui.label(
            egui::RichText::new(format!("{percent:.0}%"))
                .size(12.0)
                .color(p.text_primary),
        );
    });
}

/// Compact metric tile. Returns the click response for the whole card.
pub fn metric_card(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    detail: &str,
    percent: Option<f32>,
    icon: icons::Icon,
) -> egui::Response {
    let p = theme::current(ui.ctx());
    let width = ui.available_width();
    let inner = theme::card_frame(ui).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.set_min_width((width - 32.0).max(10.0));
        ui.horizontal(|ui| {
            icons::show(ui, icon, 18.0, p.accent_text);
            ui.label(
                egui::RichText::new(label)
                    .size(12.0)
                    .color(p.text_secondary),
            );
        });
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(value)
                .size(26.0)
                .strong()
                .color(p.text_primary),
        );
        // Reserve a stable two-line detail area so every metric card in the
        // row keeps the same height regardless of optional readings.
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 32.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(32.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(detail)
                            .size(12.0)
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
            },
        );
        ui.add_space(2.0);
        if let Some(percent) = percent {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, egui::Rounding::same(2.0), p.surface);
            let width = rect.width() * (percent / 100.0).clamp(0.0, 1.0);
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min, egui::vec2(width, 4.0)),
                egui::Rounding::same(2.0),
                p.accent,
            );
        } else {
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
        }
    });
    let rect = inner.response.rect;
    ui.interact(
        rect,
        ui.id().with(("metric_card", label)),
        egui::Sense::click(),
    )
}

/// Rolling line chart with guide lines, a soft area fill, and a latest-value dot.
/// Percentage metrics scale against a constant 0-100 range.
pub fn sparkline(ui: &mut egui::Ui, samples: &VecDeque<f32>, color: egui::Color32, height: f32) {
    sparkline_with_min_scale(ui, samples, color, height, 100.0);
}

/// Rolling line chart whose vertical scale never drops below `min_scale`, so
/// small real-world rates stay readable and expand smoothly during bursts.
pub fn sparkline_with_min_scale(
    ui: &mut egui::Ui,
    samples: &VecDeque<f32>,
    color: egui::Color32,
    height: f32,
    min_scale: f32,
) {
    let p = theme::current(ui.ctx());
    let height = height.max(12.0);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    if rect.width() <= 4.0 {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        egui::Rounding::same(6.0),
        theme::with_alpha(p.surface, if p.is_dark { 180 } else { 200 }),
    );
    let mid_y = rect.center().y;
    painter.line_segment(
        [
            egui::pos2(rect.left() + 2.0, mid_y),
            egui::pos2(rect.right() - 2.0, mid_y),
        ],
        egui::Stroke::new(1.0_f32, p.divider),
    );

    let usable = rect.shrink2(egui::vec2(3.0, 3.0));
    if !usable.is_positive() {
        return;
    }
    let floor = if min_scale.is_finite() {
        min_scale.max(1.0)
    } else {
        1.0
    };
    let scale = samples
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .fold(floor, f32::max)
        .max(1.0);
    let point = |index: usize, value: f32| {
        let x = if samples.len() <= 1 {
            usable.right()
        } else {
            egui::lerp(
                usable.left()..=usable.right(),
                index as f32 / (samples.len() - 1) as f32,
            )
        };
        let normalized = (value / scale).clamp(0.0, 1.0);
        egui::pos2(x, usable.bottom() - usable.height() * normalized)
    };

    let points: Vec<egui::Pos2> = samples
        .iter()
        .enumerate()
        .map(|(index, value)| point(index, if value.is_finite() { *value } else { 0.0 }))
        .collect();
    if points.is_empty() {
        return;
    }
    let time = ui.ctx().input(|i| i.time) as f32;
    let pulse = ((time * 3.2).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    let dot_color = color;
    if points.len() == 1 {
        let y = points[0].y;
        if y < usable.bottom() {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(usable.left(), y),
                    egui::pos2(usable.right(), y),
                    egui::pos2(usable.right(), usable.bottom()),
                    egui::pos2(usable.left(), usable.bottom()),
                ],
                theme::with_alpha(color, if p.is_dark { 48 } else { 34 }),
                egui::Stroke::NONE,
            ));
        }
        painter.line_segment(
            [egui::pos2(usable.left(), y), egui::pos2(usable.right(), y)],
            egui::Stroke::new(1.8_f32, color),
        );
        paint_endpoint_dot(painter, egui::pos2(usable.right(), y), dot_color, pulse);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
        return;
    }
    let curve = smooth_curve(&points, usable);
    // Gradient area fill built from per-segment quads.
    let top_alpha = if p.is_dark { 36.0_f32 } else { 30.0 };
    let mut mesh = egui::Mesh::default();
    for pair in curve.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let top_a = mesh.vertices.len() as u32;
        mesh.colored_vertex(a, theme::with_alpha(color, top_alpha as u8));
        let top_b = mesh.vertices.len() as u32;
        mesh.colored_vertex(b, theme::with_alpha(color, top_alpha as u8));
        let bottom_a = mesh.vertices.len() as u32;
        mesh.colored_vertex(
            egui::pos2(a.x, usable.bottom()),
            theme::with_alpha(color, 0),
        );
        let bottom_b = mesh.vertices.len() as u32;
        mesh.colored_vertex(
            egui::pos2(b.x, usable.bottom()),
            theme::with_alpha(color, 0),
        );
        mesh.add_triangle(top_a, top_b, bottom_b);
        mesh.add_triangle(top_a, bottom_b, bottom_a);
    }
    painter.add(egui::Shape::mesh(mesh));
    // Soft glow under the main stroke.
    painter.add(egui::Shape::line(
        curve.clone(),
        egui::Stroke::new(
            5.0_f32,
            theme::with_alpha(color, if p.is_dark { 14 } else { 12 }),
        ),
    ));
    painter.add(egui::Shape::line(curve, egui::Stroke::new(1.8_f32, color)));
    if let Some(last) = points.last().copied() {
        paint_endpoint_dot(painter, last, dot_color, pulse);
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(200));
}

fn paint_endpoint_dot(
    painter: &egui::Painter,
    center: egui::Pos2,
    color: egui::Color32,
    pulse: f32,
) {
    painter.circle_filled(
        center,
        5.0 + 3.0 * pulse,
        theme::with_alpha(color, (34.0 * (1.0 - pulse * 0.6)) as u8),
    );
    painter.circle_filled(center, 2.4, color);
}

/// Catmull-Rom interpolation keeps the curve smooth without overshooting the
/// chart bounds.
fn smooth_curve(points: &[egui::Pos2], usable: egui::Rect) -> Vec<egui::Pos2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    const SUBDIVISIONS: usize = 6;
    let mut out = Vec::with_capacity(points.len() * SUBDIVISIONS);
    for index in 0..points.len() - 1 {
        let p0 = if index == 0 {
            points[0]
        } else {
            points[index - 1]
        };
        let p1 = points[index];
        let p2 = points[index + 1];
        let p3 = if index + 2 < points.len() {
            points[index + 2]
        } else {
            points[index + 1]
        };
        for step in 0..SUBDIVISIONS {
            let t = step as f32 / SUBDIVISIONS as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let y = 0.5
                * ((2.0 * p1.y)
                    + (-p0.y + p2.y) * t
                    + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
                    + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
            let x = egui::lerp(p1.x..=p2.x, t);
            out.push(egui::pos2(x, y.clamp(usable.top(), usable.bottom())));
        }
    }
    if let Some(last) = points.last() {
        out.push(*last);
    }
    out
}

#[derive(Clone, Copy)]
struct ToggleSpring {
    value: f32,
    velocity: f32,
    last_time: f64,
}

pub fn toggle_switch_response(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let p = theme::current(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(40.0, 24.0), egui::Sense::click());
    let now = ui.ctx().input(|i| i.time);
    let target = if on { 1.0 } else { 0.0 };
    let mut state = ui
        .ctx()
        .data(|data| data.get_temp::<ToggleSpring>(response.id))
        .unwrap_or(ToggleSpring {
            value: target,
            velocity: 0.0,
            last_time: now,
        });
    let dt = (now - state.last_time).clamp(0.0, 0.05) as f32;
    state.last_time = now;
    // Semi-implicit spring with slight overshoot for the jelly knob.
    const STIFFNESS: f32 = 420.0;
    const DAMPING: f32 = 20.0;
    let steps = ((dt / 0.004).ceil() as usize).clamp(1, 16);
    let h = dt / steps as f32;
    for _ in 0..steps {
        let force = (target - state.value) * STIFFNESS - state.velocity * DAMPING;
        state.velocity += force * h;
        state.value += state.velocity * h;
    }
    if (state.value - target).abs() < 0.001 && state.velocity.abs() < 0.01 {
        state.value = target;
        state.velocity = 0.0;
    } else {
        ui.ctx().request_repaint();
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(response.id, state));
    let t = state.value.clamp(0.0, 1.0);
    let off_track = if p.is_dark {
        p.surface_hover
    } else {
        egui::Color32::from_rgb(0xD4, 0xD4, 0xD8)
    };
    let color = theme::lerp_color(off_track, p.accent, t);
    ui.painter()
        .rect_filled(rect, egui::Rounding::same(12.0), color);
    let knob_x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, state.value);
    let knob_color = theme::lerp_color(p.knob_off, p.accent_fg, t);
    let knob_center = egui::pos2(knob_x, rect.center().y);
    let stretch = (state.velocity.abs() * 0.55).min(1.3);
    ui.painter()
        .circle_filled(knob_center, 8.0 + stretch, knob_color);
    if !p.is_dark && t < 0.5 {
        ui.painter().circle_stroke(
            knob_center,
            8.0,
            egui::Stroke::new(1.0_f32, theme::with_alpha(egui::Color32::BLACK, 32)),
        );
    }
    response
}

pub fn toggle_switch(ui: &mut egui::Ui, on: bool) -> bool {
    toggle_switch_response(ui, on).clicked()
}

pub fn toggle_row(ui: &mut egui::Ui, title: &str, description: &str, on: bool) -> bool {
    let p = theme::current(ui.ctx());
    let mut clicked = false;
    let text_width = (ui.available_width() - 142.0).max(120.0);
    let has_description = !description.trim().is_empty();
    let text_height = if has_description { 48.0 } else { 28.0 };
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(text_width, text_height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.label(
                    egui::RichText::new(title)
                        .size(14.0)
                        .strong()
                        .color(p.text_primary),
                );
                if has_description {
                    ui.label(
                        egui::RichText::new(description)
                            .size(13.0)
                            .color(p.text_primary),
                    );
                }
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            clicked = toggle_switch(ui, on);
            ui.label(
                egui::RichText::new(if on { "已开启" } else { "已关闭" })
                    .size(12.0)
                    .color(if on { p.success } else { p.text_secondary }),
            );
        });
    });
    clicked
}

pub fn setting_row(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    state: Option<bool>,
) -> Option<bool> {
    let p = theme::current(ui.ctx());
    if let Some(on) = state {
        return toggle_row(ui, title, description, on).then_some(!on);
    }
    let mut choice = None;
    ui.label(
        egui::RichText::new(title)
            .size(14.0)
            .strong()
            .color(p.text_primary),
    );
    if !description.trim().is_empty() {
        ui.label(
            egui::RichText::new(description)
                .size(13.0)
                .color(p.text_primary),
        );
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        status_badge(ui, "系统默认 / 状态未知", p.text_secondary);
        if ui.add(theme::secondary_button(ui, "开启")).clicked() {
            choice = Some(true);
        }
        if ui.add(theme::secondary_button(ui, "关闭")).clicked() {
            choice = Some(false);
        }
    });
    choice
}

/// Animated orb with orbiting particles used for active or busy states.
pub fn activity_orb(ui: &mut egui::Ui, color: egui::Color32, active: bool, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let radius = size * 0.28;
    let time = ui.ctx().input(|i| i.time) as f32;
    let pulse = if active {
        ((time * 2.4).sin() * 0.5 + 0.5).clamp(0.0, 1.0)
    } else {
        0.5
    };
    painter.circle_filled(
        center,
        radius * 1.9,
        theme::with_alpha(color, (26.0 + 18.0 * pulse) as u8),
    );
    painter.circle_filled(center, radius, color);
    painter.circle_filled(
        center,
        radius * 0.45,
        theme::with_alpha(Color32::WHITE, 190),
    );
    if active {
        for index in 0..3 {
            let angle = time * 2.6 + index as f32 * std::f32::consts::TAU / 3.0;
            let orbit = radius * 1.65;
            let pos = center + egui::vec2(angle.cos(), angle.sin()) * orbit;
            let alpha = (120.0 + 100.0 * (index as f32 * 0.3 + pulse * 0.4).sin()) as u8;
            painter.circle_filled(pos, size * 0.07, theme::with_alpha(color, alpha));
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
}
