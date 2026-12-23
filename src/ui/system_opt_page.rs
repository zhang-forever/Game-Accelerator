use super::{theme, widgets};
use crate::app::{ActionTarget, GameAcceleratorApp};
use crate::core::startup_manager::{self, StartupItem, StartupScope};
use crate::core::{disk_optimizer, game_mode, power_manager};

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if ui
            .add(tab_button(ui, "系统设置", !app.sysopt_startup_tab))
            .clicked()
        {
            app.sysopt_startup_tab = false;
        }
        if ui
            .add(tab_button(ui, "开机启动项", app.sysopt_startup_tab))
            .clicked()
        {
            app.sysopt_startup_tab = true;
        }
    });
    ui.add_space(14.0);
    if app.sysopt_startup_tab {
        show_startup_items(app, ui);
    } else {
        show_system_settings(app, ui);
    }
}

fn tab_button(ui: &egui::Ui, label: &str, selected: bool) -> egui::Button<'static> {
    let p = theme::current(ui.ctx());
    egui::Button::new(egui::RichText::new(label).size(14.0).color(if selected {
        p.accent_text
    } else {
        p.text_secondary
    }))
    .fill(if selected { p.accent_bg } else { p.card_bg })
    .stroke(egui::Stroke::new(
        1.0_f32,
        if selected { p.accent } else { p.divider },
    ))
    .rounding(egui::Rounding::same(8.0))
    .min_size(egui::vec2(104.0, 36.0))
}

fn show_system_settings(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let snap = app.stats.lock().clone();
    let enabled = snap.flags_ready
        && !app.action_busy
        && !app.is_boosting
        && !app.is_restoring
        && !app.session_active();

    egui::ScrollArea::vertical()
        .id_salt("system_preferences")
        .show(ui, |ui| {
            widgets::notice(
                ui,
                "此页修改会持续生效；一键加速的临时设置在停止加速时恢复。",
                p.accent_text,
            );
            ui.add_space(14.0);

            if let Some(message) = &app.sysopt_status {
                widgets::notice(
                    ui,
                    message,
                    if message.starts_with('✓') {
                        p.success
                    } else {
                        p.warning
                    },
                );
                ui.add_space(12.0);
            }
            if !snap.flags_ready {
                ui.horizontal(|ui| {
                    widgets::activity_orb(ui, p.accent, true, 18.0);
                    ui.label(
                        egui::RichText::new("正在读取当前系统设置…")
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                });
                ui.add_space(12.0);
            }
            for error in &snap.settings_query_errors {
                widgets::notice(ui, error, p.warning);
                ui.add_space(12.0);
            }
            if app.action_busy {
                ui.horizontal(|ui| {
                    widgets::activity_orb(ui, p.accent, true, 18.0);
                    ui.label(
                        egui::RichText::new("正在应用设置，请稍候…")
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                });
                ui.add_space(12.0);
            }
            if app.session_active() {
                widgets::notice(
                    ui,
                    "加速进行中，请先在「性能概览」停止加速，再手动修改。",
                    p.warning,
                );
                ui.add_space(12.0);
            }

            ui.add_enabled_ui(enabled, |ui| {
                theme::card_frame(ui).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    widgets::section_header(ui, "游戏体验");

                    if let Some(enable) = widgets::setting_row(
                        ui,
                        "高性能电源计划",
                        "提高性能，但会增加耗电和发热。",
                        snap.power_high_perf,
                    ) {
                        app.start_action(ActionTarget::System, move || {
                            if enable {
                                power_manager::set_high_performance()
                                    .map(|_| "✓ 已切换到高性能计划".to_string())
                            } else {
                                power_manager::set_balanced()
                                    .map(|_| "✓ 已切换到平衡计划".to_string())
                            }
                        });
                    }
                    row_separator(ui);

                    if let Some(enable) = widgets::setting_row(
                        ui,
                        "Windows 游戏模式",
                        "减少后台干扰，专注游戏。",
                        snap.game_mode_on,
                    ) {
                        app.start_action(ActionTarget::System, move || {
                            if enable {
                                game_mode::enable_game_mode()
                                    .map(|_| "✓ 已开启 Windows 游戏模式".to_string())
                            } else {
                                game_mode::disable_game_mode()
                                    .map(|_| "✓ 已关闭 Windows 游戏模式".to_string())
                            }
                        });
                    }
                    row_separator(ui);

                    if let Some(enable) = widgets::setting_row(
                        ui,
                        "手柄按钮打开 Game Bar",
                        "允许手柄按钮打开 Game Bar；Win+G 仍可随时使用。",
                        snap.game_bar_on,
                    ) {
                        app.start_action(ActionTarget::System, move || {
                            game_mode::toggle_game_bar(enable).map(|_| {
                                if enable {
                                    "✓ 已允许手柄按钮打开 Game Bar".to_string()
                                } else {
                                    "✓ 已关闭手柄按钮打开 Game Bar".to_string()
                                }
                            })
                        });
                    }
                });

                ui.add_space(14.0);
                theme::card_frame(ui).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    widgets::section_header(ui, "硬件与系统服务");
                    ui.horizontal_wrapped(|ui| {
                        widgets::status_badge(ui, "需要管理员权限", p.warning);
                        ui.label(
                            egui::RichText::new("部分设置需重启生效")
                                .size(12.0)
                                .color(p.text_primary),
                        );
                    });
                    ui.add_space(16.0);

                    if let Some(enable) = widgets::setting_row(
                        ui,
                        "硬件加速 GPU 调度",
                        "修改后需重启电脑，效果取决于硬件和游戏。",
                        snap.hw_gpu_sched_on,
                    ) {
                        app.start_action(ActionTarget::System, move || {
                            game_mode::toggle_hardware_gpu_scheduling(enable)
                                .map(|_| "✓ GPU 调度设置已写入，重启后生效".to_string())
                        });
                    }
                    row_separator(ui);

                    if let Some(pause) = widgets::setting_row(
                        ui,
                        "暂停磁盘索引",
                        "暂停后系统搜索会变慢，可随时恢复。",
                        snap.search_indexer_running.map(|running| !running),
                    ) {
                        app.start_action(ActionTarget::System, move || {
                            if pause {
                                disk_optimizer::stop_windows_search_service()
                                    .map(|_| "✓ 已暂停 Windows Search 服务".to_string())
                            } else {
                                disk_optimizer::start_windows_search_service()
                                    .map(|_| "✓ 已恢复 Windows Search 服务".to_string())
                            }
                        });
                    }
                });
            });
            ui.add_space(14.0);
            diagnostics_card(app, ui);
            ui.add_space(4.0);
        });
}

fn diagnostics_card(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    theme::card_frame(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        widgets::section_header(ui, "诊断与日志");
        ui.label(
            egui::RichText::new(format!(
                "诊断报告路径：{}",
                crate::cli::default_diagnostics_path().display()
            ))
            .size(12.0)
            .color(p.text_secondary),
        );
        ui.label(
            egui::RichText::new(format!(
                "错误日志：{}",
                crate::error_log::log_path().display()
            ))
            .size(12.0)
            .color(p.text_secondary),
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "仅收集运行信息，不会更改系统设置；报告包含本机路径，分享前请检查。",
            )
            .size(12.0)
            .color(p.text_secondary),
        );
        ui.add_space(10.0);
        let busy =
            app.action_busy || app.is_boosting || app.is_restoring || app.process_refresh_busy;
        let button_label = if app.action_busy {
            "正在执行…"
        } else {
            "生成诊断报告"
        };
        if ui
            .add_enabled(
                !busy,
                theme::secondary_button(ui, button_label).min_size(egui::vec2(140.0, 34.0)),
            )
            .clicked()
        {
            let path = crate::cli::default_diagnostics_path();
            app.start_action(ActionTarget::Diagnostics, move || {
                crate::cli::write_diagnostics(&path)?;
                Ok(format!(
                    "✓ 诊断报告已生成：{}（包含机器路径与系统信息）",
                    path.display()
                ))
            });
        }
        if let Some(status) = &app.diagnostics_status {
            ui.add_space(8.0);
            let color = if status.starts_with('✓') {
                p.success
            } else {
                p.warning
            };
            ui.label(egui::RichText::new(status).size(12.0).color(color));
        }
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(12.0);
        ui.label(
            egui::RichText::new("最近加速会话")
                .size(13.0)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(6.0);
        if app.session_history.is_empty() {
            ui.label(
                egui::RichText::new("暂无加速会话记录。")
                    .size(12.0)
                    .color(p.text_secondary),
            );
        } else {
            for record in app.session_history.iter().rev().take(5) {
                show_session_record(ui, record);
            }
        }
    });
}

fn show_session_record(ui: &mut egui::Ui, record: &crate::session_ledger::SessionRecord) {
    let p = theme::current(ui.ctx());
    let game = record
        .game
        .as_deref()
        .filter(|game| !game.trim().is_empty())
        .map(crate::app::game_display_name)
        .unwrap_or("未选择游戏");
    let (result_label, color) = match record.result.as_str() {
        crate::session_ledger::RESULT_CLEAN => ("已正常恢复", p.success),
        crate::session_ledger::RESULT_RESTORE_ERRORS => ("恢复未完成", p.warning),
        crate::session_ledger::RESULT_ABNORMAL => ("异常退出", p.warning),
        other => (other, p.warning),
    };
    let finished = if record.finished.trim().is_empty() {
        "未知时间"
    } else {
        record.finished.as_str()
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(format!("{} · {}", finished, game))
                .size(12.0)
                .color(p.text_primary),
        );
        widgets::pill_badge(
            ui,
            result_label,
            color,
            if color == p.success {
                p.success_bg
            } else {
                p.warning_bg
            },
        );
        ui.label(
            egui::RichText::new(format!("用时 {} 秒", record.duration_seconds))
                .size(12.0)
                .color(p.text_secondary),
        );
    });
    let mut detail = format!("选项：{}", record.options.summary());
    if !record.applied.is_empty() {
        detail.push_str(&format!(" · 已应用：{}", record.applied.join("、")));
    }
    ui.label(
        egui::RichText::new(detail)
            .size(12.0)
            .color(p.text_secondary),
    );
    if !record.errors.is_empty() {
        ui.label(
            egui::RichText::new(format!("错误：{}", record.errors.join("；")))
                .size(12.0)
                .color(p.warning),
        );
    }
    ui.add_space(6.0);
}

fn row_separator(ui: &mut egui::Ui) {
    ui.add_space(14.0);
    ui.separator();
    ui.add_space(14.0);
}

/// Reset together with the startup snapshot. Only a filter edit rebuilds indices.
#[derive(Default)]
pub struct StartupCache {
    enabled_count: Option<usize>,
    filter: Option<String>,
    visible: Vec<usize>,
}

impl StartupCache {
    fn visible_indices(&mut self, items: &[StartupItem], filter: &str) -> &[usize] {
        if self.filter.as_deref() != Some(filter) {
            let query = filter.to_lowercase();
            self.visible.clear();
            self.visible
                .extend(items.iter().enumerate().filter_map(|(index, item)| {
                    (query.is_empty()
                        || item.name.to_lowercase().contains(&query)
                        || item.command.to_lowercase().contains(&query))
                    .then_some(index)
                }));
            self.filter = Some(filter.to_owned());
        }
        &self.visible
    }
}

fn show_startup_items(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    if !app.startup_initialized && !app.startup_refresh_busy {
        app.refresh_startup_items();
    }
    let enabled_count = *app
        .startup_cache
        .enabled_count
        .get_or_insert_with(|| app.startup_items.iter().filter(|item| item.enabled).count());

    theme::card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let search_width = (ui.available_width() - 300.0).max(160.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.startup_filter)
                    .font(egui::FontId::proportional(14.0))
                    .hint_text("搜索启动项名称或命令…")
                    .desired_width(search_width),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let refresh_label = if app.startup_refresh_busy {
                    "读取中…"
                } else {
                    "刷新列表"
                };
                if ui
                    .add_enabled(
                        !app.startup_refresh_busy,
                        theme::secondary_button(ui, refresh_label)
                            .min_size(egui::vec2(100.0, 36.0)),
                    )
                    .clicked()
                {
                    app.refresh_startup_items();
                }
                ui.label(
                    egui::RichText::new(format!(
                        "共 {} 项 · 已启用 {} 项",
                        app.startup_items.len(),
                        enabled_count
                    ))
                    .size(12.0)
                    .color(p.text_secondary),
                );
            });
        });
    });
    ui.add_space(12.0);
    widgets::notice(ui, "禁用不会删除启动项，可随时重新开启。", p.accent_text);
    if let Some(message) = &app.sysopt_status {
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
    if app.startup_refresh_busy && !app.startup_initialized {
        ui.horizontal(|ui| {
            widgets::activity_orb(ui, p.accent, true, 18.0);
            ui.label(
                egui::RichText::new("正在读取开机启动项…")
                    .size(12.0)
                    .color(p.text_secondary),
            );
        });
        ui.add_space(12.0);
    }

    let session_active = app.session_active();
    let visible = app
        .startup_cache
        .visible_indices(&app.startup_items, &app.startup_filter);
    let busy_locked = app.action_busy
        || app.is_boosting
        || app.is_restoring
        || app.process_refresh_busy
        || session_active
        || app.startup_refresh_busy;
    let mut action = None;

    theme::card_frame(ui)
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if visible.is_empty() {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    let (title, detail) = if app.startup_refresh_busy {
                        ("正在读取开机启动项…", "请稍候")
                    } else if app.startup_items.is_empty() {
                        ("未发现开机启动项", "暂无需要管理的开机启动项。")
                    } else {
                        ("没有匹配的启动项", "尝试其他名称或命令关键词。")
                    };
                    ui.label(egui::RichText::new(title).size(14.0).color(p.text_primary));
                    ui.label(
                        egui::RichText::new(detail)
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                });
                ui.add_space(18.0);
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("startup_items")
                .auto_shrink([false, false])
                .show_rows(ui, STARTUP_ROW_HEIGHT, visible.len(), |ui, range| {
                    for index in range {
                        let item = &app.startup_items[visible[index]];
                        if index > 0 {
                            let start = ui.next_widget_position();
                            ui.painter().hline(
                                start.x..=start.x + ui.available_width(),
                                start.y,
                                egui::Stroke::new(1.0, p.divider),
                            );
                        }
                        let needs_admin = item.scope == StartupScope::LocalMachine && !app.is_admin;
                        let locked = busy_locked || needs_admin;
                        let tooltip = if needs_admin {
                            "系统级启动项需要管理员权限，请先在右上角提权重启"
                        } else if session_active {
                            "当前加速会话运行中，请先在「性能概览」停止并恢复后再修改。"
                        } else if busy_locked {
                            "当前有任务正在执行，请稍后再试。"
                        } else {
                            "切换后立即生效，不会删除原启动项。"
                        };
                        let id = (item.scope as u8, item.registry_view_wow64, &item.name);
                        if let Some(request) = ui
                            .push_id(id, |ui| startup_row(ui, item, locked, tooltip))
                            .inner
                        {
                            action = Some(request);
                        }
                    }
                });
        });

    match action {
        Some(StartupAction::ShowLocation(path)) => app.open_process_location(&path),
        Some(StartupAction::Toggle(item)) => {
            app.start_action(ActionTarget::System, move || {
                startup_manager::set_startup_enabled(&item, !item.enabled)
            });
        }
        None => {}
    }
}

enum StartupAction {
    ShowLocation(std::path::PathBuf),
    Toggle(StartupItem),
}

const STARTUP_CONTENT_HEIGHT: f32 = 46.0;
const STARTUP_ROW_PADDING: f32 = 8.0;
const STARTUP_ROW_HEIGHT: f32 = STARTUP_CONTENT_HEIGHT + 2.0 * STARTUP_ROW_PADDING;

fn startup_row(
    ui: &mut egui::Ui,
    item: &StartupItem,
    locked: bool,
    tooltip: &str,
) -> Option<StartupAction> {
    let p = theme::current(ui.ctx());
    let mut action = None;
    egui::Frame::none()
        .inner_margin(egui::Margin::symmetric(4.0, STARTUP_ROW_PADDING))
        .show(ui, |ui| {
            ui.set_min_height(STARTUP_CONTENT_HEIGHT);
            ui.horizontal(|ui| {
                let controls_width = if item.exe_path.is_some() {
                    188.0
                } else {
                    116.0
                };
                let text_width = (ui.available_width() - controls_width).max(180.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(text_width, STARTUP_CONTENT_HEIGHT),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| startup_item_info(ui, item),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let toggled = ui
                        .add_enabled_ui(!locked, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (label, color) = if item.enabled {
                                    ("已启用", if locked { p.text_secondary } else { p.success })
                                } else {
                                    ("已禁用", p.text_secondary)
                                };
                                ui.label(egui::RichText::new(label).size(12.0).color(color));
                                widgets::toggle_switch_response(ui, item.enabled)
                                    .on_hover_text(tooltip)
                                    .on_disabled_hover_text(tooltip)
                                    .clicked()
                            })
                            .inner
                        })
                        .inner;
                    if toggled && !locked {
                        action = Some(StartupAction::Toggle(item.clone()));
                    }
                    if let Some(path) = &item.exe_path {
                        let button =
                            theme::secondary_button(ui, "位置").min_size(egui::vec2(64.0, 32.0));
                        if ui
                            .add(button)
                            .on_hover_text("在资源管理器中显示程序位置")
                            .clicked()
                        {
                            action = Some(StartupAction::ShowLocation(path.clone()));
                        }
                    }
                });
            });
        });
    action
}

fn startup_item_info(ui: &mut egui::Ui, item: &StartupItem) {
    let p = theme::current(ui.ctx());
    // The default interactive row is taller than this two-line text area.
    ui.spacing_mut().interact_size.y = 20.0;
    ui.spacing_mut().item_spacing.y = 3.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let name_width = (ui.available_width() - 96.0).max(48.0);
        ui.allocate_ui_with_layout(
            egui::vec2(name_width, 20.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_max_width(name_width);
                let name = egui::RichText::new(&item.name)
                    .size(13.0)
                    .strong()
                    .color(p.text_primary);
                ui.add(egui::Label::new(name).truncate())
                    .on_hover_text(&item.name);
            },
        );
        match item.scope {
            StartupScope::CurrentUser => {
                widgets::pill_badge(ui, "当前用户", p.accent_text, p.accent_bg)
            }
            StartupScope::LocalMachine if item.registry_view_wow64 => {
                widgets::pill_badge(ui, "系统 · 32 位", p.text_secondary, p.surface)
            }
            StartupScope::LocalMachine => {
                widgets::pill_badge(ui, "系统", p.text_secondary, p.surface)
            }
        }
    });
    let command = egui::RichText::new(&item.command)
        .size(12.0)
        .color(p.text_secondary);
    ui.add(egui::Label::new(command).truncate())
        .on_hover_text(&item.command);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_rows_keep_fixed_height_with_long_text_and_controls() {
        let item = StartupItem {
            name: "Startup ".repeat(60),
            command: "cmd ".repeat(90),
            scope: StartupScope::LocalMachine,
            registry_view_wow64: true,
            enabled: true,
            exe_path: Some("app.exe".into()),
        };
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::UiTheme::PureWhite);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(526.0, 340.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let width = ui.available_width();
                let rect = ui
                    .push_id("row", |ui| startup_row(ui, &item, true, "locked"))
                    .response
                    .rect;
                assert!((rect.height() - STARTUP_ROW_HEIGHT).abs() < 0.5, "{rect:?}");
                assert!(rect.width() <= width + 0.5, "{rect:?}");
            });
        });
    }

    #[test]
    fn startup_search_indexes_names_and_commands_across_filter_edits() {
        let items = ["Editor", "Browser"].map(|name| StartupItem {
            name: name.to_owned(),
            command: format!("{name}.exe --launch"),
            scope: StartupScope::CurrentUser,
            registry_view_wow64: false,
            enabled: true,
            exe_path: None,
        });
        let mut cache = StartupCache::default();
        assert_eq!(cache.visible_indices(&items, "BROWSER"), &[1]);
        assert_eq!(cache.visible_indices(&items, "tor.exe"), &[0]);
        assert!(cache.visible_indices(&items, "none").is_empty());
        assert_eq!(cache.visible_indices(&items, ""), &[0, 1]);
    }
}
