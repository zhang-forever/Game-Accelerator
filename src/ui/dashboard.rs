use super::{icons::Icon, theme, widgets};
use crate::app::{game_display_name, GameAcceleratorApp, Page};
use crate::core::game_scanner::{DetectedGame, KNOWN_GAMES};
use crate::core::process_manager::{
    normalize_exe_name, normalized_game_is_running, preset_matches_normalized,
};
use crate::monitor::SystemStats;
use egui::Color32;
use std::collections::VecDeque;

const MAX_HERO_GAME_PILLS: usize = 6;

enum GameSelection {
    Competitive(String),
    Generic(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TelemetryTab {
    Curves,
    DiskNetwork,
    Threads,
}

/// Disk charts keep a 10 MB/s floor and network charts a 64 KB/s floor so
/// small real-world rates remain readable and expand smoothly during bursts.
const DISK_CHART_MIN_SCALE_MB_S: f32 = 10.0;
const NET_CHART_MIN_SCALE_KB_S: f32 = 64.0;

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    const CARD_GAP: f32 = 16.0;
    egui::ScrollArea::vertical()
        .id_salt("overview_content")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let stats = app.stats.lock().clone();
            session_card(app, &stats, ui);
            ui.add_space(CARD_GAP);
            metric_row(app, &stats, ui);
            ui.add_space(CARD_GAP);
            let previous_spacing = ui.spacing().item_spacing.x;
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            if ui.available_width() < 700.0 {
                telemetry_card(&stats, ui);
                ui.add_space(CARD_GAP);
                system_status_card(app, &stats, ui);
            } else {
                ui.columns(2, |cols| {
                    telemetry_card(&stats, &mut cols[0]);
                    system_status_card(app, &stats, &mut cols[1]);
                });
            }
            ui.spacing_mut().item_spacing.x = previous_spacing;
        });
}

/// Compare an already-normalized executable basename with a raw name or path
/// without lowercasing the candidate for the common ASCII case.
fn normalized_basename_matches(normalized: &str, value: &str) -> bool {
    let basename = value
        .trim()
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default();
    if basename.is_ascii() && normalized.is_ascii() {
        normalized.eq_ignore_ascii_case(basename)
    } else {
        basename.to_lowercase() == normalized
    }
}

fn session_card(app: &mut GameAcceleratorApp, stats: &SystemStats, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let active = app.session_active();
    let busy = app.is_boosting
        || app.is_restoring
        || app.action_busy
        || app.process_refresh_busy
        || app.priority_watch_busy;
    let selected_file = normalize_exe_name(app.config.selected_game.as_deref().unwrap_or_default());
    let selected_game = app
        .config
        .selected_game
        .as_deref()
        .filter(|game| !game.trim().is_empty())
        .map(|game| game_display_name(game).to_string());
    let custom_profile = app
        .config
        .selected_game
        .as_deref()
        .is_some_and(|game| app.config.has_custom_profile(game));
    let width = ui.available_width();
    let response = theme::card_frame(ui).show(ui, |ui| {
        ui.set_min_width((width - 32.0).max(10.0));
        ui.horizontal(|ui| {
            let text_width = (ui.available_width() - 214.0).max(200.0);
            ui.vertical(|ui| {
                ui.set_width(text_width);
                ui.set_max_width(text_width);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal_wrapped(|ui| {
                    let game_running = selected_game.is_some()
                        && normalized_game_is_running(&selected_file, &stats.running_process_names);
                    let (status, fg, bg) = if app.is_restoring {
                        ("正在恢复原设置".to_string(), p.warning, p.warning_bg)
                    } else if app.is_boosting {
                        ("正在准备…".to_string(), p.accent_text, p.accent_bg)
                    } else if active {
                        (
                            format!("加速中 · {}", app.session_elapsed_label()),
                            p.success,
                            p.success_bg,
                        )
                    } else if let Some(name) = selected_game.as_deref() {
                        if game_running {
                            (format!("{name} 运行中"), p.success, p.success_bg)
                        } else {
                            (format!("等待 {name} 启动"), p.text_secondary, p.surface)
                        }
                    } else {
                        ("选择游戏后开始".to_string(), p.text_secondary, p.surface)
                    };
                    widgets::activity_orb(
                        ui,
                        fg,
                        active || app.is_boosting || app.is_restoring,
                        14.0,
                    );
                    widgets::pill_badge(ui, &status, fg, bg);
                    if custom_profile {
                        widgets::pill_badge(ui, "已自定义", p.accent_text, p.accent_bg);
                    }
                });
                ui.label(
                    egui::RichText::new(if app.is_restoring {
                        "正在恢复原设置"
                    } else if app.is_boosting {
                        "正在准备游戏会话"
                    } else if active {
                        "游戏加速中"
                    } else {
                        "准备好，开始游戏"
                    })
                    .size(24.0)
                    .strong()
                    .color(p.text_primary),
                );
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    let mut clicked_selection: Option<GameSelection> = None;
                    let mut open_settings = false;
                    for preset in KNOWN_GAMES.iter().filter(|preset| preset.is_competitive) {
                        let detected = app.detected_games.iter().find(|game| game.id == preset.id);
                        let selected = preset_matches_normalized(preset, &selected_file);
                        let response = preset_pill(
                            ui,
                            preset.display_name,
                            selected,
                            !busy && !active,
                            detected.is_some(),
                        );
                        let response = if let Some(game) = detected {
                            response.on_hover_ui(|ui| {
                                ui.set_max_width(ui.spacing().tooltip_width);
                                ui.label(format!("已检测到安装路径：{}", game.exe_path.display()));
                            })
                        } else {
                            response
                        };
                        if response.clicked() && !selected {
                            clicked_selection.get_or_insert_with(|| {
                                GameSelection::Competitive(preset.exe_name.to_string())
                            });
                        }
                    }
                    let mut shown_detected = 0usize;
                    let mut hidden_games = 0usize;
                    let mut selected_shown = false;
                    let mut selected_hidden_game: Option<&DetectedGame> = None;
                    for game in &app.detected_games {
                        if KNOWN_GAMES
                            .iter()
                            .any(|preset| preset.is_competitive && preset.id == game.id)
                        {
                            continue;
                        }
                        let selected = normalized_basename_matches(&selected_file, &game.exe_name)
                            || normalized_basename_matches(
                                &selected_file,
                                &game.exe_path.to_string_lossy(),
                            );
                        if shown_detected < MAX_HERO_GAME_PILLS {
                            let response = detected_game_pill(ui, game, selected, !busy && !active);
                            if response.clicked() && !selected {
                                clicked_selection.get_or_insert_with(|| {
                                    GameSelection::Generic(game.exe_name.clone())
                                });
                            }
                            shown_detected += 1;
                            selected_shown |= selected;
                        } else if selected && !selected_shown {
                            selected_hidden_game = Some(game);
                        } else {
                            hidden_games += 1;
                        }
                    }
                    if let Some(game) = selected_hidden_game {
                        let _ = detected_game_pill(ui, game, true, !busy && !active);
                    }
                    if hidden_games > 0 {
                        let response =
                            preset_pill(ui, &format!("+{hidden_games} 个游戏"), false, true, false)
                                .on_hover_text("在偏好设置中查看全部已检测到的游戏");
                        if response.clicked() {
                            open_settings = true;
                        }
                    }
                    if let Some(selection) = clicked_selection {
                        match selection {
                            GameSelection::Competitive(exe) => {
                                app.config.select_competitive_game(&exe);
                            }
                            GameSelection::Generic(exe) => {
                                app.config.select_game(&exe);
                            }
                        }
                        app.save_config();
                    }
                    if open_settings {
                        app.current_page = Page::Settings;
                    }
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.vertical_centered(|ui| {
                    ui.set_min_width(200.0);
                    if active {
                        if ui
                            .add_enabled(
                                !busy,
                                theme::primary_button(ui, "停止加速")
                                    .min_size(egui::vec2(186.0, 44.0)),
                            )
                            .clicked()
                        {
                            app.restore_boost();
                        }
                    } else if ui
                        .add_enabled(
                            !busy,
                            theme::primary_button(ui, "启动加速").min_size(egui::vec2(186.0, 44.0)),
                        )
                        .clicked()
                    {
                        app.start_boost();
                    }
                });
            });
        });
        if let Some(result) = &app.boost_result {
            ui.add_space(6.0);
            for message in &result.messages {
                ui.label(
                    egui::RichText::new(message)
                        .size(12.0)
                        .color(p.text_secondary),
                );
            }
            for error in &result.errors {
                ui.label(egui::RichText::new(error).size(12.0).color(p.warning));
            }
            if let Some(time) = &app.last_boost_time {
                ui.label(
                    egui::RichText::new(format!("上次操作 · {time}"))
                        .size(12.0)
                        .color(p.text_secondary),
                );
            }
        }
    });
    if active {
        let rect = response.response.rect;
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, rect.top() + 10.0),
                egui::pos2(rect.left() + 4.0, rect.bottom() - 10.0),
            ),
            egui::Rounding::same(2.0),
            p.success,
        );
    }
}

fn detected_game_pill(
    ui: &mut egui::Ui,
    game: &DetectedGame,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    preset_pill(ui, &game.display_name, selected, enabled, true).on_hover_ui(|ui| {
        ui.set_max_width(ui.spacing().tooltip_width);
        ui.label(format!("已检测到安装路径：{}", game.exe_path.display()));
    })
}

fn preset_pill(
    ui: &mut egui::Ui,
    name: &str,
    selected: bool,
    enabled: bool,
    detected: bool,
) -> egui::Response {
    let p = theme::current(ui.ctx());
    let mut label = egui::text::LayoutJob::default();
    if detected {
        label.append(
            "● ",
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(8.5),
                color: p.success,
                valign: egui::Align::Center,
                ..Default::default()
            },
        );
    }
    label.append(
        name,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(12.0),
            color: if selected {
                p.accent_text
            } else {
                p.text_secondary
            },
            valign: egui::Align::Center,
            ..Default::default()
        },
    );
    let button = egui::Button::new(label)
        .fill(if selected { p.accent_bg } else { p.card_bg })
        .stroke(egui::Stroke::new(
            1.0_f32,
            if selected { p.accent } else { p.divider },
        ))
        .rounding(egui::Rounding::same(7.0))
        .min_size(egui::vec2(84.0, 28.0));
    ui.add_enabled(enabled, button)
}

fn metric_row(app: &mut GameAcceleratorApp, stats: &SystemStats, ui: &mut egui::Ui) {
    const CARD_GAP: f32 = 16.0;
    let previous_spacing = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = CARD_GAP;
    let cpu_ram = |cols: &mut [egui::Ui]| {
        let frequency = stats
            .cpu_frequency_mhz
            .map(|mhz| format!(" · {}", format_cpu_frequency(mhz)))
            .unwrap_or_default();
        let mut cpu_detail = format!(
            "{} 核 {} 线程{}",
            stats.cpu_cores, stats.cpu_threads, frequency
        );
        let mut cpu_extra: Vec<String> = Vec::new();
        if let Some(power) = stats.cpu_power_w {
            cpu_extra.push(format!("{power:.0} W"));
        }
        if let Some(temperature) = stats.cpu_temperature_c {
            cpu_extra.push(format!("热区 {temperature:.0}°C"));
        }
        if !cpu_extra.is_empty() {
            cpu_detail.push('\n');
            cpu_detail.push_str(&cpu_extra.join(" · "));
        }
        let _ = widgets::metric_card(
            &mut cols[0],
            "CPU",
            &format!("{:.0}%", stats.cpu_usage_total),
            &cpu_detail,
            Some(stats.cpu_usage_total),
            Icon::Cpu,
        );
        let _ = widgets::metric_card(
            &mut cols[1],
            "内存",
            &format!("{:.1} GB", stats.ram_used_gb),
            &format!(
                "共 {:.0} GB · {:.0}% 已用",
                stats.ram_total_gb, stats.ram_usage_percent
            ),
            Some(stats.ram_usage_percent),
            Icon::Ram,
        );
    };
    let mut gpu_processes = |cols: &mut [egui::Ui]| {
        let _ = widgets::metric_card(
            &mut cols[0],
            "显卡",
            &if stats.gpu_available {
                format!("{:.0}%", stats.gpu_usage)
            } else {
                "—".to_string()
            },
            &if stats.gpu_temp > 0.0 {
                format!("{:.0}°C", stats.gpu_temp)
            } else {
                "暂无温度读数".to_string()
            },
            stats.gpu_available.then_some(stats.gpu_usage),
            Icon::Gpu,
        );
        if widgets::metric_card(
            &mut cols[1],
            "运行进程",
            &stats.process_count.to_string(),
            "点击管理进程 →",
            None,
            Icon::Processes,
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        {
            app.current_page = Page::Process;
        }
    };
    const MIN_TILE_WIDTH: f32 = 172.0;
    if ui.available_width() < MIN_TILE_WIDTH * 4.0 + CARD_GAP * 3.0 {
        ui.columns(2, cpu_ram);
        ui.add_space(CARD_GAP);
        ui.columns(2, gpu_processes);
    } else {
        ui.columns(4, |cols| {
            cpu_ram(&mut cols[..2]);
            gpu_processes(&mut cols[2..]);
        });
    }
    ui.spacing_mut().item_spacing.x = previous_spacing;
}

fn telemetry_card(stats: &SystemStats, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let width = ui.available_width();
    let tab_id = egui::Id::new("dashboard_telemetry_tab");
    let mut tab = ui.data(|data| {
        data.get_temp::<TelemetryTab>(tab_id)
            .unwrap_or(TelemetryTab::Curves)
    });

    theme::card_frame(ui).show(ui, |ui| {
        ui.set_min_width((width - 32.0).max(10.0));
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(
            egui::RichText::new("实时负载趋势 / CPU 核心")
                .size(15.0)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            if tab_pill(ui, "实时曲线", tab == TelemetryTab::Curves) {
                tab = TelemetryTab::Curves;
            }
            if tab_pill(ui, "磁盘与网络", tab == TelemetryTab::DiskNetwork) {
                tab = TelemetryTab::DiskNetwork;
            }
            if tab_pill(ui, "线程负载", tab == TelemetryTab::Threads) {
                tab = TelemetryTab::Threads;
            }
        });
        ui.data_mut(|data| data.insert_temp(tab_id, tab));
        match tab {
            TelemetryTab::Curves => {
                series_row(
                    ui,
                    "CPU",
                    &stats.cpu_history,
                    stats.cpu_usage_total,
                    p.chart,
                );
                series_row(
                    ui,
                    "内存",
                    &stats.ram_history,
                    stats.ram_usage_percent,
                    p.chart_ram,
                );
                if stats.gpu_available {
                    series_row(
                        ui,
                        "显卡",
                        &stats.gpu_history,
                        stats.gpu_usage,
                        p.chart_gpu,
                    );
                }
            }
            TelemetryTab::DiskNetwork => {
                let compact = ui.available_width() < 360.0;
                if stats.disk_available {
                    let read = sanitize_rate(stats.disk_read_mb_s);
                    let write = sanitize_rate(stats.disk_write_mb_s);
                    let disk_value = format!("读 {read:.1} MB/s · 写 {write:.1} MB/s");
                    let disk_peak_text =
                        format!("峰值 {:.1} MB/s", peak_sample(&stats.disk_history));
                    series_row_with(
                        ui,
                        DISK_LABEL,
                        &stats.disk_history,
                        (&disk_value, &disk_peak_text),
                        p.chart,
                        DISK_CHART_MIN_SCALE_MB_S,
                        compact,
                    );
                } else {
                    ui.label(egui::RichText::new(format!("{DISK_LABEL} · 暂无读数")).size(12.0).color(p.text_secondary));
                }
                let rx = sanitize_rate(stats.net_rx_kb_s);
                let tx = sanitize_rate(stats.net_tx_kb_s);
                let net_value = format!("下载 {} · 上传 {}", format_net_rate(rx), format_net_rate(tx));
                let net_peak_text = format!(
                    "峰值 {}",
                    format_net_rate(peak_sample(&stats.net_history))
                );
                series_row_with(
                    ui,
                    "网络吞吐",
                    &stats.net_history,
                    (&net_value, &net_peak_text),
                    p.chart_gpu,
                    NET_CHART_MIN_SCALE_KB_S,
                    compact,
                );
            }
            TelemetryTab::Threads => {
                ui.label(
                    egui::RichText::new(&stats.cpu_name)
                        .size(12.0)
                        .color(p.text_secondary),
                );
                egui::ScrollArea::vertical()
                    .id_salt("thread_loads")
                    .max_height(196.0)
                    .show(ui, |ui| {
                        if stats.cpu_usage_per_core.is_empty() {
                            ui.label(
                                egui::RichText::new("正在采集资源信息…")
                                    .size(12.0)
                                    .color(p.text_secondary),
                            );
                        }
                        for (row, usages) in stats.cpu_usage_per_core.chunks(2).enumerate() {
                            ui.columns(2, |columns| {
                                for (column, percent) in usages.iter().enumerate() {
                                    let ui = &mut columns[column];
                                    let width = ui.available_width();
                                    egui::Frame::none()
                                        .fill(p.surface)
                                        .rounding(egui::Rounding::same(8.0))
                                        .inner_margin(egui::Margin::same(8.0))
                                        .show(ui, |ui| {
                                            ui.set_min_width((width - 16.0).max(30.0));
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "线程 {:02}",
                                                        row * 2 + column + 1
                                                    ))
                                                    .size(12.0)
                                                    .color(p.text_secondary),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.label(
                                                            egui::RichText::new(format!(
                                                                "{percent:.0}%"
                                                            ))
                                                            .size(12.0)
                                                            .strong()
                                                            .color(theme::gauge_color(ui, *percent)),
                                                        );
                                                    },
                                                );
                                            });
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(ui.available_width(), 3.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                egui::Rounding::same(2.0),
                                                p.card_bg,
                                            );
                                            ui.painter().rect_filled(
                                                egui::Rect::from_min_size(
                                                    rect.min,
                                                    egui::vec2(
                                                        rect.width()
                                                            * (*percent / 100.0).clamp(0.0, 1.0),
                                                        3.0,
                                                    ),
                                                ),
                                                egui::Rounding::same(2.0),
                                                theme::gauge_color(ui, *percent),
                                            );
                                        });
                                }
                            });
                            ui.add_space(4.0);
                        }
                    });
            }
        }
    });
}

const DISK_LABEL: &str = if cfg!(windows) {
    "物理磁盘"
} else {
    "进程 I/O 合计"
};

fn sanitize_rate(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn peak_sample(samples: &VecDeque<f32>) -> f32 {
    samples
        .iter()
        .copied()
        .filter(|sample| sample.is_finite())
        .fold(0.0_f32, f32::max)
}

/// Network throughput keeps compact units for small rates and promotes to
/// MB/s once a value crosses 1024 KB/s.
fn format_net_rate(kb_per_s: f32) -> String {
    let value = sanitize_rate(kb_per_s);
    if value >= 1024.0 {
        format!("{:.1} MB/s", value / 1024.0)
    } else if value >= 10.0 {
        format!("{value:.0} KB/s")
    } else {
        format!("{value:.1} KB/s")
    }
}

fn series_row(ui: &mut egui::Ui, label: &str, samples: &VecDeque<f32>, value: f32, color: Color32) {
    let peak = peak_sample(samples);
    series_header(
        ui,
        label,
        &format!("{value:.0}%"),
        &format!("峰值 {peak:.0}%"),
    );
    widgets::sparkline(ui, samples, color, 20.0);
}

fn series_row_with(
    ui: &mut egui::Ui,
    label: &str,
    samples: &VecDeque<f32>,
    texts: (&str, &str),
    color: Color32,
    min_scale: f32,
    compact: bool,
) {
    let (value_text, peak_text) = texts;
    if compact {
        let p = theme::current(ui.ctx());
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                egui::RichText::new(label)
                    .size(12.0)
                    .color(p.text_secondary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(value_text)
                        .size(12.0)
                        .strong()
                        .color(p.text_primary),
                );
            });
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(peak_text)
                    .size(11.0)
                    .color(p.text_secondary),
            );
        });
    } else {
        series_header(ui, label, value_text, peak_text);
    }
    widgets::sparkline_with_min_scale(ui, samples, color, 20.0, min_scale);
}

fn series_header(ui: &mut egui::Ui, label: &str, value_text: &str, peak_text: &str) {
    let p = theme::current(ui.ctx());
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            egui::RichText::new(label)
                .size(12.0)
                .color(p.text_secondary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(value_text)
                    .size(12.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui.label(
                egui::RichText::new(peak_text)
                    .size(12.0)
                    .color(p.text_secondary),
            );
        });
    });
}

fn tab_pill(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let p = theme::current(ui.ctx());
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(12.0).color(if selected {
            p.accent_text
        } else {
            p.text_secondary
        }))
        .fill(if selected {
            p.surface
        } else {
            egui::Color32::TRANSPARENT
        })
        .stroke(if selected {
            egui::Stroke::new(1.0_f32, p.divider)
        } else {
            egui::Stroke::NONE
        })
        .rounding(egui::Rounding::same(6.0))
        .min_size(egui::vec2(68.0, 24.0)),
    )
    .clicked()
}

fn compact_gpu_name(name: &str) -> &str {
    name.strip_prefix("NVIDIA GeForce ").unwrap_or(name)
}

fn format_cpu_frequency(mhz: f32) -> String {
    if mhz >= 1000.0 {
        format!("{:.2} GHz", mhz / 1000.0)
    } else {
        format!("{mhz:.0} MHz")
    }
}

fn system_status_card(app: &mut GameAcceleratorApp, stats: &SystemStats, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let width = ui.available_width();
    theme::card_frame(ui).show(ui, |ui| {
        ui.set_min_width((width - 32.0).max(10.0));
        ui.spacing_mut().item_spacing.y = 3.0;
        widgets::section_header(ui, "内存与显卡状态");
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(if width < 340.0 && !stats.gpu_name.is_empty() {
                    compact_gpu_name(&stats.gpu_name)
                } else if stats.gpu_name.is_empty() && (stats.gpu_detected || stats.gpu_available) {
                    "显卡（未识别型号）"
                } else if stats.gpu_name.is_empty() {
                    "等待显卡信息"
                } else {
                    &stats.gpu_name
                })
                .size(12.0)
                .color(p.text_secondary),
            );
            if stats.gpu_available {
                let thermal = match (stats.gpu_driver.is_empty(), stats.gpu_temp > 0.0) {
                    (false, true) => {
                        format!("{} · {:.0}°C", stats.gpu_driver, stats.gpu_temp)
                    }
                    (false, false) => stats.gpu_driver.clone(),
                    (true, true) => format!("{:.0}°C", stats.gpu_temp),
                    (true, false) => String::new(),
                };
                if !thermal.is_empty() {
                    if stats.gpu_temp >= 80.0 {
                        widgets::pill_badge(ui, &thermal, p.warning, p.warning_bg);
                    } else {
                        widgets::pill_badge(ui, &thermal, p.text_secondary, p.surface);
                    }
                }
                let peak = stats
                    .gpu_history
                    .iter()
                    .copied()
                    .filter(|sample| sample.is_finite())
                    .fold(0.0_f32, f32::max);
                widgets::pill_badge(
                    ui,
                    &format!("峰值 {:.0}%", peak),
                    p.text_secondary,
                    p.surface,
                );
            }
        });
        ui.add_space(2.0);
        widgets::gauge_row(ui, "内存", stats.ram_usage_percent);
        ui.label(
            egui::RichText::new(format!(
                "{:.1} / {:.1} GB",
                stats.ram_used_gb, stats.ram_total_gb
            ))
            .size(12.0)
            .color(p.text_secondary),
        );
        ui.add_space(1.0);
        if stats.gpu_mem_total_mb > 0 {
            let vram = stats.gpu_mem_used_mb as f32 / stats.gpu_mem_total_mb as f32 * 100.0;
            widgets::gauge_row(ui, "显存", vram);
            ui.label(
                egui::RichText::new(format!(
                    "{} / {} MB",
                    stats.gpu_mem_used_mb, stats.gpu_mem_total_mb
                ))
                .size(12.0)
                .color(p.text_secondary),
            );
        } else if stats.gpu_detected || stats.gpu_available {
            ui.label(
                egui::RichText::new("暂无显存读数")
                    .size(12.0)
                    .color(p.text_secondary),
            );
        } else {
            ui.label(
                egui::RichText::new("当前没有 GPU 监控读数")
                    .size(12.0)
                    .color(p.text_secondary),
            );
        }
        ui.add_space(2.0);
        let disk = if stats.disk_available {
            format!(
                "读 {:.1} / 写 {:.1} MB/s",
                sanitize_rate(stats.disk_read_mb_s),
                sanitize_rate(stats.disk_write_mb_s)
            )
        } else {
            "暂无读数".to_owned()
        };
        let summary = format!(
            "{DISK_LABEL} {disk} · 网络 ↓ {} ↑ {}",
            format_net_rate(stats.net_rx_kb_s),
            format_net_rate(stats.net_tx_kb_s),
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(&summary)
                    .size(12.0)
                    .color(p.text_secondary),
            )
            .truncate(),
        )
        .on_hover_text(summary);
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(theme::secondary_button(ui, "进程管理").min_size(egui::vec2(96.0, 32.0)))
                .clicked()
            {
                app.current_page = Page::Process;
            }
            if ui
                .add(theme::secondary_button(ui, "显卡设置").min_size(egui::vec2(96.0, 32.0)))
                .clicked()
            {
                app.current_page = Page::Gpu;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn running(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| normalize_exe_name(name)).collect()
    }

    #[test]
    fn selected_game_detection_matches_crossfire_alias() {
        use crate::core::process_manager::selected_game_is_running;
        assert!(selected_game_is_running(
            "crossfire.exe",
            &running(&["crossfire_x64.exe"])
        ));
        assert!(selected_game_is_running(
            "crossfire_x64.exe",
            &running(&["crossfire.exe"])
        ));
        assert!(selected_game_is_running(
            "D:\\Games\\crossfire.exe",
            &running(&["crossfire_x64.exe"])
        ));
        assert!(selected_game_is_running(
            "League of Legends.exe",
            &running(&["League of Legends.exe"])
        ));
        assert!(!selected_game_is_running(
            "crossfire.exe",
            &running(&["notepad.exe"])
        ));
        assert!(!selected_game_is_running(
            "custom_game.exe",
            &running(&["other.exe"])
        ));
    }

    #[test]
    fn normalized_basename_comparison_handles_paths_case_and_quotes() {
        let selected = normalize_exe_name(r#" "D:\Games\My Game.exe" "#);
        assert!(normalized_basename_matches(&selected, "My Game.exe"));
        assert!(normalized_basename_matches(
            &selected,
            r"C:\Other\MY GAME.EXE"
        ));
        assert!(!normalized_basename_matches(&selected, "game.exe"));
        assert!(!normalized_basename_matches(&selected, ""));
    }
}
