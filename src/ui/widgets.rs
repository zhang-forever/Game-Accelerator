use super::{icons, theme};
use std::collections::VecDeque;

pub fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.label(
        egui::RichText::new(title)
            .size(15.0)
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
                        .size(12.5)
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
            ui.label(egui::RichText::new(text).size(11.5).color(fg));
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
                .size(25.0)
                .strong()
                .color(p.text_primary),
        );
        // Reserve a stable two-line detail area so every metric card in the
        // row keeps the same height regardless of optional readings.
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 36.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(36.0);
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
    ui.interact(
        inner.response.rect,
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
    let area_fill = theme::with_alpha(color, if p.is_dark { 38 } else { 28 });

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
    if points.len() == 1 {
        // A single sample renders as a full-width baseline with the endpoint
        // dot on the right until more history arrives.
        let y = points[0].y;
        if y < usable.bottom() {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(usable.left(), y),
                    egui::pos2(usable.right(), y),
                    egui::pos2(usable.right(), usable.bottom()),
                    egui::pos2(usable.left(), usable.bottom()),
                ],
                area_fill,
                egui::Stroke::NONE,
            ));
        }
        painter.line_segment(
            [egui::pos2(usable.left(), y), egui::pos2(usable.right(), y)],
            egui::Stroke::new(1.8_f32, color),
        );
        painter.circle_filled(egui::pos2(usable.right(), y), 2.4, color);
        return;
    }
    let last = points.last().copied();
    // Fill each segment separately so dips between peaks stay concave.
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        painter.add(egui::Shape::convex_polygon(
            vec![
                a,
                b,
                egui::pos2(b.x, usable.bottom()),
                egui::pos2(a.x, usable.bottom()),
            ],
            area_fill,
            egui::Stroke::NONE,
        ));
    }
    painter.add(egui::Shape::line(points, egui::Stroke::new(1.8_f32, color)));
    if let Some(last) = last {
        painter.circle_filled(last, 2.4, color);
    }
}

pub fn toggle_switch_response(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let p = theme::current(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(40.0, 24.0), egui::Sense::click());
    let on = ui.ctx().animate_bool(response.id, on);
    let off_track = if p.is_dark {
        p.surface_hover
    } else {
        egui::Color32::from_rgb(0xD4, 0xD4, 0xD8)
    };
    let color = if on > 0.5 { p.accent } else { off_track };
    ui.painter()
        .rect_filled(rect, egui::Rounding::same(12.0), color);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, on);
    let knob_color = if on > 0.5 { p.accent_fg } else { p.knob_off };
    let knob_center = egui::pos2(x, rect.center().y);
    ui.painter().circle_filled(knob_center, 8.0, knob_color);
    if !p.is_dark && on <= 0.5 {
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
                            .size(12.5)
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
                .size(12.5)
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
