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
                "此页的修改会直接写入 Windows 并持续生效。一键加速的临时设置，请在「性能概览」停止并恢复。",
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
                    ui.spinner();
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
                    ui.spinner();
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
                    "当前加速会话正在管理电源和游戏模式，请先在「性能概览」停止并恢复，再手动修改。",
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
                        "使用机器支持的计划。可能增加耗电和温度，效果请在游戏中比较。",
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
                        "使用 Windows 内置游戏模式。",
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
                        "控制手柄按钮是否呼出 Game Bar。Win+G 和工具栏本身仍然可用。",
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
                            egui::RichText::new("请按实际需要调整")
                                .size(12.0)
                                .color(p.text_secondary),
                        );
                    });
                    ui.add_space(16.0);

                    if let Some(enable) = widgets::setting_row(
                        ui,
                        "硬件加速 GPU 调度",
                        "需要硬件与驱动支持，修改后重启电脑生效。不保证每款游戏都受益。",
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
                        "停止或启动 Windows Search 服务。暂停会影响系统搜索。",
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
            ui.add_space(4.0);
        });
}

fn row_separator(ui: &mut egui::Ui) {
    ui.add_space(14.0);
    ui.separator();
    ui.add_space(14.0);
}

fn show_startup_items(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    if !app.startup_initialized && !app.startup_refresh_busy {
        app.refresh_startup_items();
    }
    let enabled_count = app.startup_items.iter().filter(|item| item.enabled).count();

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
                    .color(p.text_dim),
                );
            });
        });
    });
    ui.add_space(12.0);
    widgets::notice(
        ui,
        "禁用启动项使用 Windows 标准 StartupApproved 机制，不会删除原启动项，随时可重新开启。",
        p.accent_text,
    );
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
            ui.spinner();
            ui.label(
                egui::RichText::new("正在读取开机启动项…")
                    .size(12.0)
                    .color(p.text_secondary),
            );
        });
        ui.add_space(12.0);
    }

    let filter = app.startup_filter.to_lowercase();
    let visible: Vec<StartupItem> = app
        .startup_items
        .iter()
        .filter(|item| {
            filter.is_empty()
                || item.name.to_lowercase().contains(&filter)
                || item.command.to_lowercase().contains(&filter)
        })
        .cloned()
        .collect();
    let busy_locked = app.action_busy
        || app.is_boosting
        || app.is_restoring
        || app.process_refresh_busy
        || app.session_active()
        || app.startup_refresh_busy;
    let mut pending_toggle: Option<(StartupItem, bool)> = None;
    let mut location_request: Option<std::path::PathBuf> = None;

    egui::ScrollArea::vertical()
        .id_salt("startup_items")
        .auto_shrink([false, false])
        .show(ui, |ui| {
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
                                ("未发现开机启动项", "当前用户和系统级 Run 注册表项为空。")
                            } else {
                                ("没有匹配的启动项", "尝试其他名称或命令关键词。")
                            };
                            ui.label(egui::RichText::new(title).size(14.0).color(p.text_primary));
                            ui.label(egui::RichText::new(detail).size(12.0).color(p.text_dim));
                        });
                        ui.add_space(18.0);
                    }
                    for (index, item) in visible.iter().enumerate() {
                        if index > 0 {
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(10.0);
                        }
                        let needs_admin = item.scope == StartupScope::LocalMachine && !app.is_admin;
                        let locked = busy_locked || needs_admin;
                        let tooltip = if needs_admin {
                            "系统级启动项需要管理员权限，请先在右上角提权重启"
                        } else if app.session_active() {
                            "当前加速会话运行中，请先在「性能概览」停止并恢复后再修改。"
                        } else if busy_locked {
                            "当前有任务正在执行，请稍后再试。"
                        } else {
                            "切换后立即生效，不会删除原启动项。"
                        };
                        ui.push_id(
                            (item.scope as u8, item.registry_view_wow64, &item.name),
                            |ui| {
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(4.0, 4.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let controls_width = if item.exe_path.is_some() {
                                                176.0
                                            } else {
                                                112.0
                                            };
                                            let text_width =
                                                (ui.available_width() - controls_width).max(180.0);
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(text_width, 46.0),
                                                egui::Layout::top_down(egui::Align::Min),
                                                |ui| {
                                                    ui.set_max_width(text_width);
                                                    ui.spacing_mut().item_spacing.y = 3.0;
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 6.0;
                                                        let pill_width = 88.0;
                                                        let name_width = (ui.available_width()
                                                            - pill_width)
                                                            .max(48.0);
                                                        ui.allocate_ui_with_layout(
                                                            egui::vec2(name_width, 20.0),
                                                            egui::Layout::left_to_right(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.set_max_width(name_width);
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(
                                                                            &item.name,
                                                                        )
                                                                        .size(13.5)
                                                                        .strong()
                                                                        .color(p.text_primary),
                                                                    )
                                                                    .truncate(),
                                                                )
                                                                .on_hover_text(&item.name);
                                                            },
                                                        );
                                                        if item.scope == StartupScope::CurrentUser {
                                                            widgets::pill_badge(
                                                                ui,
                                                                "当前用户",
                                                                p.accent_text,
                                                                p.accent_bg,
                                                            );
                                                        } else if item.registry_view_wow64 {
                                                            widgets::pill_badge(
                                                                ui,
                                                                "系统 · 32 位",
                                                                p.text_secondary,
                                                                p.surface,
                                                            );
                                                        } else {
                                                            widgets::pill_badge(
                                                                ui,
                                                                "系统",
                                                                p.text_secondary,
                                                                p.surface,
                                                            );
                                                        }
                                                    });
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&item.command)
                                                                .size(11.5)
                                                                .color(p.text_dim),
                                                        )
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(&item.command);
                                                },
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.x = 8.0;
                                                    let toggled = ui
                                                        .add_enabled_ui(!locked, |ui| {
                                                            ui.horizontal(|ui| {
                                                                ui.spacing_mut().item_spacing.x =
                                                                    6.0;
                                                                ui.label(
                                                                    egui::RichText::new(
                                                                        if item.enabled {
                                                                            "已启用"
                                                                        } else {
                                                                            "已禁用"
                                                                        },
                                                                    )
                                                                    .size(12.0)
                                                                    .color(
                                                                        if item.enabled && !locked {
                                                                            p.success
                                                                        } else {
                                                                            p.text_dim
                                                                        },
                                                                    ),
                                                                );
                                                                widgets::toggle_switch_response(
                                                                    ui,
                                                                    item.enabled,
                                                                )
                                                                .on_hover_text(tooltip)
                                                                .on_disabled_hover_text(tooltip)
                                                                .clicked()
                                                            })
                                                            .inner
                                                        })
                                                        .inner;
                                                    if toggled && !locked {
                                                        pending_toggle =
                                                            Some((item.clone(), !item.enabled));
                                                    }
                                                    if let Some(path) = &item.exe_path {
                                                        let button =
                                                            theme::secondary_button(ui, "位置")
                                                                .min_size(egui::vec2(64.0, 32.0));
                                                        if ui
                                                            .add(button)
                                                            .on_hover_text(
                                                                "在资源管理器中显示程序位置",
                                                            )
                                                            .clicked()
                                                        {
                                                            location_request = Some(path.clone());
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                    });
                            },
                        );
                    }
                });
        });

    if let Some(path) = location_request {
        app.open_process_location(&path);
    }
    if let Some((item, enable)) = pending_toggle {
        app.start_action(ActionTarget::System, move || {
            startup_manager::set_startup_enabled(&item, enable)
        });
    }
}
