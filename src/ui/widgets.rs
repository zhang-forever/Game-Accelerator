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

pub fn notice(ui: &mut egui::Ui, message: &str, color: egui::Color32) {
    egui::Frame::none()
        .fill(color.gamma_multiply(0.10))
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(14.0, 11.0))
        .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.3)))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(message.trim_start_matches(['✓', '⚠', ' ']))
                        .size(12.5)
                        .color(color),
                );
            });
        });
    ui.add_space(10.0);
}

pub fn status_badge(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    egui::Frame::none()
        .fill(color.gamma_multiply(0.12))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.0).color(color));
        });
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
            icons::show(ui, icon, 18.0, p.accent);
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
        ui.label(egui::RichText::new(detail).size(11.0).color(p.text_dim));
        if let Some(percent) = percent {
            ui.add_space(2.0);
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
        }
    });
    ui.interact(
        inner.response.rect,
        ui.id().with(("metric_card", label)),
        egui::Sense::click(),
    )
}

/// Rolling line chart with guide lines, a soft area fill, and a latest-value dot.
pub fn sparkline(ui: &mut egui::Ui, samples: &VecDeque<f32>, color: egui::Color32, height: f32) {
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
        p.surface.gamma_multiply(0.55),
    );
    for fraction in [0.5, 1.0] {
        let y = rect.bottom() - rect.height() * fraction;
        painter.line_segment(
            [
                egui::pos2(rect.left() + 2.0, y),
                egui::pos2(rect.right() - 2.0, y),
            ],
            egui::Stroke::new(1.0, p.card_border.gamma_multiply(0.7)),
        );
    }

    let usable = rect.shrink2(egui::vec2(3.0, 3.0));
    let scale = samples
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .fold(100.0_f32, f32::max)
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
    if let Some(last) = points.last() {
        painter.circle_filled(*last, 2.4, color);
    }
    if points.len() < 2 {
        return;
    }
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
            color.gamma_multiply(0.16),
            egui::Stroke::NONE,
        ));
    }
    painter.add(egui::Shape::line(points, egui::Stroke::new(1.8, color)));
}

pub fn toggle_switch(ui: &mut egui::Ui, on: bool) -> bool {
    let p = theme::current(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(40.0, 24.0), egui::Sense::click());
    let on = ui.ctx().animate_bool(response.id, on);
    let color = if on > 0.5 { p.accent } else { p.surface_hover };
    ui.painter()
        .rect_filled(rect, egui::Rounding::same(12.0), color);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, on);
    let knob_color = if on > 0.5 {
        p.accent_fg
    } else {
        p.text_primary
    };
    ui.painter()
        .circle_filled(egui::pos2(x, rect.center().y), 8.0, knob_color);
    response.clicked()
}

pub fn toggle_row(ui: &mut egui::Ui, title: &str, description: &str, on: bool) -> bool {
    let p = theme::current(ui.ctx());
    let mut clicked = false;
    let text_width = (ui.available_width() - 142.0).max(120.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(text_width, 48.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.label(
                    egui::RichText::new(title)
                        .size(14.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.label(
                    egui::RichText::new(description)
                        .size(12.0)
                        .color(p.text_secondary),
                );
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            clicked = toggle_switch(ui, on);
            ui.label(
                egui::RichText::new(if on { "已开启" } else { "已关闭" })
                    .size(12.0)
                    .color(if on { p.success } else { p.text_dim }),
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
    ui.label(
        egui::RichText::new(description)
            .size(12.0)
            .color(p.text_secondary),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        status_badge(ui, "系统默认 / 状态未知", p.text_dim);
        if ui.add(theme::secondary_button(ui, "开启")).clicked() {
            choice = Some(true);
        }
        if ui.add(theme::secondary_button(ui, "关闭")).clicked() {
            choice = Some(false);
        }
    });
    choice
}
