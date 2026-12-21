use super::{theme, widgets};
use crate::app::{ActionTarget, GameAcceleratorApp};
use crate::core::gpu_manager;

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let snap = app.stats.lock().clone();

    egui::ScrollArea::vertical()
        .id_salt("gpu_preferences")
        .show(ui, |ui| {
            if app.action_busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new("正在应用设置，请稍候…")
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                });
                ui.add_space(8.0);
            }
            if let Some(message) = &app.gpu_status {
                widgets::notice(
                    ui,
                    message,
                    if message.starts_with('✓') {
                        p.success
                    } else {
                        p.warning
                    },
                );
            }
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "显卡概览");

                if !snap.gpu_detected {
                    ui.label(
                        egui::RichText::new("未检测到显卡")
                            .size(18.0)
                            .color(p.text_primary),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(
                            "未能通过 DXGI 或 nvidia-smi 检测到显卡。实时占用率与显存来自 Windows 性能计数器或 nvidia-smi；缺少这些数据时无法显示这里的监控信息。CPU 与内存监控仍可使用。",
                        )
                        .size(12.0)
                        .color(p.text_secondary),
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(if snap.gpu_name.is_empty() {
                                "显卡名称未返回"
                            } else {
                                &snap.gpu_name
                            })
                            .size(18.0)
                            .strong()
                            .color(p.text_primary),
                        );
                        if snap.gpu_available {
                            widgets::status_badge(ui, "监控中", p.success);
                        } else {
                            widgets::status_badge(ui, "已检测 · 无实时读数", p.warning);
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "驱动版本  {}",
                            if snap.gpu_driver.is_empty() {
                                "暂无信息"
                            } else {
                                &snap.gpu_driver
                            }
                        ))
                        .size(12.0)
                        .color(p.text_secondary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(if snap.gpu_available {
                            "占用率与显存来自 Windows 性能计数器，型号来自 DXGI；NVIDIA 显卡在 nvidia-smi 可用时补充温度与驱动信息。"
                        } else {
                            "已检测到显卡，但当前没有可用的实时占用率计数器（Windows 性能计数器或 nvidia-smi 未返回数据）。型号与专用显存来自 DXGI；NVIDIA 显卡在 nvidia-smi 可用时补充温度与驱动信息。"
                        })
                        .size(11.0)
                        .color(p.text_dim),
                    );
                    ui.add_space(14.0);

                    let usage = if snap.gpu_available {
                        format!("{:.0}%", snap.gpu_usage)
                    } else {
                        "—".to_string()
                    };
                    let temperature = if snap.gpu_temp > 0.0 {
                        format!("{:.0} °C", snap.gpu_temp)
                    } else {
                        "暂无读数".to_string()
                    };
                    ui.columns(2, |columns| {
                        gpu_metric(&mut columns[0], &usage, "GPU 使用率");
                        gpu_metric(&mut columns[1], &temperature, "GPU 温度");
                    });

                    ui.add_space(16.0);
                    if snap.gpu_available {
                        widgets::gauge_row(ui, "负载", snap.gpu_usage);
                        ui.add_space(10.0);
                    }
                    if snap.gpu_mem_total_mb > 0 {
                        widgets::gauge_row(
                            ui,
                            "显存",
                            snap.gpu_mem_used_mb as f32 / snap.gpu_mem_total_mb as f32 * 100.0,
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "已使用 {} MB  /  共 {} MB",
                                snap.gpu_mem_used_mb, snap.gpu_mem_total_mb
                            ))
                            .size(12.0)
                            .color(p.text_secondary),
                        );
                    }
                }
            });

            ui.add_space(14.0);
            detected_games_card(app, ui);

            ui.add_space(14.0);
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "手动指定其他游戏 EXE");
                ui.label(
                    egui::RichText::new(
                        "优先使用 Windows 识别的高性能显卡。请填写实际存在的游戏 EXE 完整路径。",
                    )
                    .size(12.0)
                    .color(p.text_secondary),
                );
                ui.add_space(14.0);
                ui.label(
                    egui::RichText::new("游戏 EXE 完整路径")
                        .size(14.0)
                        .color(p.text_primary),
                );
                ui.add_space(8.0);

                // The GPU preference always binds to its own path field so a
                // preset filename is never submitted as a registry value.
                let mut game = app.config.gpu_game_exe_path.clone().unwrap_or_default();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut game)
                            .hint_text("例如 E:\\Games\\game.exe")
                            .desired_width(ui.available_width()),
                    )
                    .changed()
                {
                    app.config.gpu_game_exe_path = if game.trim().is_empty() {
                        None
                    } else {
                        Some(game)
                    };
                }
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(
                        "预设中的文件名只用于识别进程。设置显卡偏好需要完整路径，并在设置后重新启动游戏。",
                    )
                    .size(12.0)
                    .color(p.text_secondary),
                );
                ui.add_space(16.0);

                if ui
                    .add_enabled(
                        !app.action_busy
                            && !app.is_boosting
                            && !app.is_restoring
                            && !app.game_scan_busy
                            && !app.process_refresh_busy,
                        theme::primary_button(ui, "设为高性能显卡"),
                    )
                    .clicked()
                {
                    let game = app.config.gpu_game_exe_path.clone().unwrap_or_default();
                    app.save_config();
                    app.start_action(ActionTarget::Gpu, move || {
                        gpu_manager::force_discrete_gpu_for_game(&game)
                    });
                }
            });

            ui.add_space(14.0);
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "驱动偏好");
                ui.label(
                    egui::RichText::new("NVIDIA 控制面板")
                        .size(14.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("管理 3D 设置  →  程序设置  →  选择游戏")
                        .size(12.0)
                        .color(p.accent_text),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(
                        "可在这里按游戏调整电源管理模式。可用选项与支持情况取决于显卡和驱动版本。",
                    )
                    .size(12.0)
                    .color(p.text_secondary),
                );
            });
            ui.add_space(4.0);
        });
}

fn detected_games_card(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let busy = app.action_busy
        || app.is_boosting
        || app.is_restoring
        || app.game_scan_busy
        || app.process_refresh_busy;
    let configured: Vec<bool> = app
        .detected_games
        .iter()
        .map(|game| {
            let key = gpu_manager::normalize_gpu_path(&game.exe_path.to_string_lossy());
            app.high_perf_gpu_paths.contains(&key)
        })
        .collect();
    let has_pending = configured.iter().any(|&configured| !configured);

    let mut rescan = false;
    let mut apply_all = false;
    let mut apply_one: Option<usize> = None;

    theme::card_frame(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("已扫描到的本机游戏（独立显卡首选项）")
                    .size(15.0)
                    .strong()
                    .color(p.text_primary),
            );
            widgets::status_badge(ui, &format!("{} 个", configured.len()), p.accent_text);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let rescan_button =
                    theme::secondary_button(ui, "重新扫描").min_size(egui::vec2(84.0, 30.0));
                if ui
                    .add_enabled(!app.game_scan_busy, rescan_button)
                    .on_hover_text("重新扫描本机常见游戏目录")
                    .clicked()
                {
                    rescan = true;
                }
                let all_button =
                    theme::primary_button(ui, "全部设为高性能").min_size(egui::vec2(124.0, 30.0));
                if ui
                    .add_enabled(!busy && has_pending, all_button)
                    .on_hover_text("为所有尚未配置的游戏设置 Windows 高性能显卡首选项")
                    .clicked()
                {
                    apply_all = true;
                }
            });
        });
        ui.add_space(10.0);

        if app.game_scan_busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new("正在扫描本机游戏目录…")
                        .size(12.0)
                        .color(p.text_secondary),
                );
            });
        } else if app.detected_games.is_empty() {
            ui.label(
                egui::RichText::new(
                    "未在本机常见游戏目录中发现游戏，可在下方手动填写游戏 EXE 完整路径。",
                )
                .size(12.0)
                .color(p.text_secondary),
            );
        } else {
            for (index, game) in app.detected_games.iter().enumerate() {
                let is_configured = configured[index];
                let path_text = game.exe_path.display().to_string();
                ui.horizontal(|ui| {
                    let right_width = 116.0;
                    let left_width = (ui.available_width() - right_width - 10.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_width, 44.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(left_width);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&game.display_name)
                                            .size(13.5)
                                            .strong()
                                            .color(p.text_primary),
                                    )
                                    .truncate(),
                                );
                                widgets::status_badge(ui, game.source, p.accent_text);
                            });
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&path_text).size(10.5).color(p.text_dim),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&path_text);
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if is_configured {
                            configured_badge(ui, p.success);
                        } else {
                            let button = theme::secondary_button(ui, "设为高性能")
                                .min_size(egui::vec2(98.0, 30.0));
                            if ui
                                .add_enabled(!busy, button)
                                .on_hover_text("为这个游戏设置 Windows 高性能显卡首选项")
                                .clicked()
                            {
                                apply_one = Some(index);
                            }
                        }
                    });
                });
                if index + 1 < app.detected_games.len() {
                    ui.add_space(8.0);
                }
            }
        }
    });

    if rescan {
        app.refresh_detected_games();
    }
    if let Some(index) = apply_one {
        if let Some(path) = app
            .detected_games
            .get(index)
            .map(|game| game.exe_path.display().to_string())
        {
            app.start_action(ActionTarget::Gpu, move || {
                gpu_manager::force_discrete_gpu_for_game(&path)
            });
        }
    }
    if apply_all {
        let pending_paths: Vec<String> = app
            .detected_games
            .iter()
            .zip(configured.iter())
            .filter(|(_, is_configured)| !**is_configured)
            .map(|(game, _)| game.exe_path.display().to_string())
            .collect();
        app.start_action(ActionTarget::Gpu, move || {
            gpu_manager::force_discrete_gpu_for_games(&pending_paths)
        });
    }
}

/// Green badge with a painted check mark, avoiding missing glyphs in the
/// bundled CJK fallback font.
fn configured_badge(ui: &mut egui::Ui, color: egui::Color32) {
    let p = theme::current(ui.ctx());
    egui::Frame::none()
        .fill(p.success_bg)
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let draw_check = |ui: &mut egui::Ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 11.0), egui::Sense::hover());
                    let stroke = egui::Stroke::new(1.6_f32, color);
                    ui.painter().line_segment(
                        [
                            egui::pos2(rect.left() + 0.5, rect.center().y + 1.0),
                            egui::pos2(rect.left() + 3.8, rect.bottom() - 1.5),
                        ],
                        stroke,
                    );
                    ui.painter().line_segment(
                        [
                            egui::pos2(rect.left() + 3.8, rect.bottom() - 1.5),
                            egui::pos2(rect.right() - 0.5, rect.top() + 1.5),
                        ],
                        stroke,
                    );
                };
                let draw_label = |ui: &mut egui::Ui| {
                    ui.label(egui::RichText::new("已设高性能").size(11.0).color(color));
                };
                if ui.layout().main_dir() == egui::Direction::RightToLeft {
                    // The parent row places the first widget on the right.
                    draw_label(ui);
                    draw_check(ui);
                } else {
                    draw_check(ui);
                    draw_label(ui);
                }
            });
        });
}

fn gpu_metric(ui: &mut egui::Ui, value: &str, label: &str) {
    let p = theme::current(ui.ctx());
    egui::Frame::none()
        .fill(p.surface)
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(value)
                    .size(26.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(label)
                    .size(12.0)
                    .color(p.text_secondary),
            );
        });
}
