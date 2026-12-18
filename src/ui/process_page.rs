use super::{theme, widgets};
use crate::app::{GameAcceleratorApp, ProcessInfo, ProcessSort};
use crate::core::process_category::{self, Category};
use crate::core::process_manager::{
    is_protected_process, matches_process_name, normalize_exe_name,
};
use std::collections::HashSet;

/// Memory threshold below which the advanced list may hide small processes.
const SMALL_PROCESS_MB: u64 = 50;
const PROCESS_LIST_LIMIT: usize = 200;
const TABLE_ROW_HEIGHT: f32 = 40.0;
const TABLE_ROW_PADDING: f32 = 8.0;

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    app.sync_process_list_flags();
    let p = theme::current(ui.ctx());
    ui.horizontal(|ui| {
        let overview = view_button(ui, "分类概览", !app.process_advanced);
        if ui.add(overview).clicked() {
            app.process_advanced = false;
        }
        let list = view_button(ui, "进程列表", app.process_advanced);
        if ui.add(list).clicked() {
            app.process_advanced = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(
                    !app.process_refresh_busy,
                    theme::secondary_button(
                        ui,
                        if app.process_refresh_busy {
                            "读取中…"
                        } else {
                            "刷新列表"
                        },
                    )
                    .min_size(egui::vec2(100.0, 36.0)),
                )
                .clicked()
            {
                refresh_process_list(app);
            }
            widgets::status_badge(ui, "关键进程已保护", p.accent_text);
        });
    });
    ui.add_space(14.0);

    // Keep the initial load and refresh on the app's existing background worker.
    if !app.process_list_initialized && !app.process_refresh_busy {
        refresh_process_list(app);
    }
    if app.process_refresh_busy {
        widgets::notice(ui, "正在读取进程列表…", p.accent_text);
        ui.add_space(12.0);
    } else if app.process_list_initialized && app.process_list.is_empty() {
        widgets::notice(ui, "暂无进程数据，请点击刷新重试。", p.text_secondary);
        ui.add_space(12.0);
    }

    if let Some(ref message) = app.process_status {
        let color = if message.starts_with('✓') {
            p.success
        } else {
            p.warning
        };
        widgets::notice(ui, message, color);
        ui.add_space(12.0);
    }

    if app.process_advanced {
        show_advanced(app, ui);
    } else {
        show_categories(app, ui);
    }
    show_close_confirmation(app, ui);
}

fn show_categories(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let groups = process_category::group_processes(&app.process_list, &app.config);
    let mut close_request: Option<(Category, Vec<String>)> = None;

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("按用途分组")
                .size(14.0)
                .strong()
                .color(p.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{} 类程序 · {} 个进程",
                    groups.len(),
                    app.process_list.len()
                ))
                .size(12.0)
                .color(p.text_dim),
            );
        });
    });
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new("关闭前会显示程序名单，请先保存工作。")
            .size(12.0)
            .color(p.text_secondary),
    );
    ui.add_space(14.0);

    egui::ScrollArea::vertical()
        .id_salt("process_categories")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for group in &groups {
                let category = group.category;
                let closeable = category != Category::System && group.closeable_count > 0;

                theme::card_frame(ui).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.horizontal(|ui| {
                        let details_width = (ui.available_width() - 176.0).max(120.0);
                        category_marker(ui, category);
                        ui.allocate_ui_with_layout(
                            egui::vec2(details_width, 80.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_max_width(details_width);
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.label(
                                    egui::RichText::new(category.display_name())
                                        .size(16.0)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(category_description(category))
                                            .size(12.0)
                                            .color(p.text_dim),
                                    )
                                    .truncate(),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} 个进程 · {} MB 内存 · 可关闭 {} 个",
                                        group.process_count,
                                        group.total_memory_mb,
                                        group.closeable_count
                                    ))
                                    .size(12.0)
                                    .color(p.text_secondary),
                                );
                                if !group.top_process_names.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "主要程序：{}",
                                                group.top_process_names.join(", ")
                                            ))
                                            .size(11.0)
                                            .color(p.text_dim),
                                        )
                                        .truncate(),
                                    );
                                }
                            },
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let button = theme::secondary_button(
                                ui,
                                if closeable {
                                    "查看并关闭"
                                } else {
                                    "均受保护"
                                },
                            )
                            .min_size(egui::vec2(108.0, 36.0));
                            if ui
                                .add_enabled(closeable, button)
                                .on_hover_text(if closeable {
                                    "先查看程序名单，再确认结束。"
                                } else {
                                    "该分组中的程序均受保护或已在白名单中。"
                                })
                                .clicked()
                            {
                                close_request = Some((category, group.process_names.clone()));
                            }
                        });
                    });
                });
                ui.add_space(12.0);
            }
        });

    if let Some((_category, names)) = close_request {
        let names: HashSet<String> = names
            .into_iter()
            .map(|name| normalize_exe_name(&name))
            .collect();
        app.process_close_request = Some(
            app.process_list
                .iter()
                .filter(|process| process.can_close(&app.config))
                .filter(|process| matches_process_name(&process.name, &names))
                .cloned()
                .collect(),
        );
    }
}

fn show_advanced(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let filter = app.process_filter.to_lowercase();
    let matching_count = app
        .process_list
        .iter()
        .filter(|process| filter.is_empty() || process.name.to_lowercase().contains(&filter))
        .filter(|process| !app.process_hide_small || process.memory_mb >= SMALL_PROCESS_MB)
        .count();

    theme::card_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let search_width = (ui.available_width() - 174.0).max(160.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.process_filter)
                    .font(egui::FontId::proportional(14.0))
                    .hint_text("搜索进程名称…")
                    .desired_width(search_width),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} / {} 个进程",
                        matching_count.min(PROCESS_LIST_LIMIT),
                        app.process_list.len()
                    ))
                    .size(12.0)
                    .color(p.text_dim),
                );
            });
        });
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("排序")
                    .size(12.0)
                    .color(p.text_secondary),
            );
            sort_button(ui, app, ProcessSort::MemoryDesc, "内存 ↓");
            sort_button(ui, app, ProcessSort::CpuDesc, "CPU ↓");
            sort_button(ui, app, ProcessSort::NameAsc, "名称 A-Z");
            ui.add_space(8.0);
            ui.checkbox(
                &mut app.process_hide_small,
                egui::RichText::new(format!("隐藏小进程（< {} MB）", SMALL_PROCESS_MB))
                    .size(12.0)
                    .color(p.text_secondary),
            )
            .on_hover_text("仅隐藏列表中内存占用不足 50 MB 的进程，不会关闭它们。");
        });
    });
    ui.add_space(14.0);

    // Sorting and display limits retain the existing list behavior.
    let filter = app.process_filter.to_lowercase();
    sort_processes(&mut app.process_list, app.process_sort);
    let processes: Vec<ProcessInfo> = app
        .process_list
        .iter()
        .filter(|process| filter.is_empty() || process.name.to_lowercase().contains(&filter))
        .filter(|process| !app.process_hide_small || process.memory_mb >= SMALL_PROCESS_MB)
        .take(PROCESS_LIST_LIMIT)
        .cloned()
        .collect();
    let mut kill_request: Option<(u32, String)> = None;
    let mut blacklist_toggle: Option<(String, bool)> = None;

    theme::card_frame(ui)
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("process_table")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let row_width = ui.available_width();
                    let widths = table_widths(row_width - TABLE_ROW_PADDING * 2.0);
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(TABLE_ROW_PADDING, 4.0))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.horizontal(|ui| {
                                header_cell(ui, "进程名称", widths[0], false);
                                header_cell(ui, "PID", widths[1], true);
                                header_cell(ui, "CPU %", widths[2], true);
                                header_cell(ui, "内存 MB", widths[3], true);
                                header_cell(ui, "状态", widths[4], false);
                                header_cell(ui, "操作", widths[5], true);
                            });
                        });
                    ui.separator();
                    ui.add_space(4.0);

                    if processes.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("没有匹配的进程")
                                    .size(14.0)
                                    .color(p.text_primary),
                            );
                            ui.label(
                                egui::RichText::new("尝试其他名称，或关闭“隐藏小进程”。")
                                    .size(12.0)
                                    .color(p.text_dim),
                            );
                        });
                        ui.add_space(20.0);
                    }

                    for process in &processes {
                        let row_rect = egui::Rect::from_min_size(
                            ui.next_widget_position(),
                            egui::vec2(row_width, TABLE_ROW_HEIGHT + 8.0),
                        );
                        let hovered = ui
                            .input(|input| input.pointer.hover_pos())
                            .is_some_and(|position| row_rect.contains(position));
                        egui::Frame::none()
                            .fill(if hovered {
                                p.surface_hover
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .rounding(egui::Rounding::same(10.0))
                            .inner_margin(egui::Margin::symmetric(TABLE_ROW_PADDING, 4.0))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.horizontal(|ui| {
                                    table_cell(ui, widths[0], TABLE_ROW_HEIGHT, false, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&process.name)
                                                    .size(14.0)
                                                    .color(p.text_primary),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&process.name);
                                    });
                                    table_cell(ui, widths[1], TABLE_ROW_HEIGHT, true, |ui| {
                                        number_label(ui, &process.pid.to_string(), p.text_dim);
                                    });
                                    table_cell(ui, widths[2], TABLE_ROW_HEIGHT, true, |ui| {
                                        number_label(
                                            ui,
                                            &format!("{:.1}", process.cpu_usage),
                                            if process.cpu_usage > 30.0 {
                                                p.warning
                                            } else {
                                                p.text_secondary
                                            },
                                        );
                                    });
                                    table_cell(ui, widths[3], TABLE_ROW_HEIGHT, true, |ui| {
                                        number_label(
                                            ui,
                                            &process.memory_mb.to_string(),
                                            if process.memory_mb > 500 {
                                                p.warning
                                            } else {
                                                p.text_secondary
                                            },
                                        );
                                    });
                                    table_cell(ui, widths[4], TABLE_ROW_HEIGHT, false, |ui| {
                                        ui.add_space(16.0);
                                        if process.is_protected {
                                            widgets::pill_badge(
                                                ui,
                                                "受保护",
                                                p.text_secondary,
                                                p.surface,
                                            );
                                        } else if process.is_whitelisted {
                                            widgets::pill_badge(
                                                ui,
                                                "白名单",
                                                p.accent_text,
                                                p.accent_bg,
                                            );
                                        } else if process.is_blacklisted {
                                            widgets::pill_badge(
                                                ui,
                                                "清理名单",
                                                p.warning,
                                                p.warning_bg,
                                            );
                                        } else {
                                            widgets::pill_badge(
                                                ui,
                                                "运行中",
                                                p.text_dim,
                                                p.surface,
                                            );
                                        }
                                    });
                                    table_cell(ui, widths[5], TABLE_ROW_HEIGHT, true, |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let button = egui::Button::new(
                                            egui::RichText::new("结束")
                                                .size(12.0)
                                                .color(p.danger),
                                        )
                                        .fill(p.danger_bg)
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            theme::with_alpha(p.danger, 60),
                                        ))
                                        .rounding(egui::Rounding::same(8.0))
                                        .min_size(egui::vec2(58.0, 28.0));
                                        if ui
                                            .add_enabled(process.can_close(&app.config), button)
                                            .on_hover_text(if !process.can_close(&app.config) {
                                                "受保护和白名单进程不会被关闭。"
                                            } else {
                                                "查看确认窗口后结束此进程。"
                                            })
                                            .clicked()
                                        {
                                            kill_request =
                                                Some((process.pid, process.name.clone()));
                                        }
                                        if !is_protected_process(&process.name)
                                            && !process.is_whitelisted
                                        {
                                            let label = if process.is_blacklisted {
                                                "移出清理"
                                            } else {
                                                "+ 清理名单"
                                            };
                                            let clean_button = egui::Button::new(
                                                egui::RichText::new(label).size(11.0).color(
                                                    if process.is_blacklisted {
                                                        p.text_secondary
                                                    } else {
                                                        p.accent_text
                                                    },
                                                ),
                                            )
                                            .fill(p.surface)
                                            .stroke(egui::Stroke::new(1.0, p.card_border))
                                            .rounding(egui::Rounding::same(8.0))
                                            .min_size(egui::vec2(96.0, 28.0));
                                            if ui
                                                .add(clean_button)
                                                .on_hover_text(if process.is_blacklisted {
                                                    "从清理名单移除，下次加速不再关闭此进程。"
                                                } else {
                                                    "加入清理名单，开启「关闭后台进程」后加速时关闭。"
                                                })
                                                .clicked()
                                            {
                                                blacklist_toggle = Some((
                                                    process.name.clone(),
                                                    !process.is_blacklisted,
                                                ));
                                            }
                                        }
                                    });
                                });
                            });
                        ui.add_space(2.0);
                    }
                    if matching_count > PROCESS_LIST_LIMIT {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "当前展示前 {} 项，可用搜索缩小范围。",
                                PROCESS_LIST_LIMIT
                            ))
                            .size(12.0)
                            .color(p.text_dim),
                        );
                    }
                });
        });

    if let Some((name, add)) = blacklist_toggle {
        let name = normalize_exe_name(&name);
        if !name.is_empty() {
            if add {
                if !is_protected_process(&name)
                    && !matches_process_name(&name, &app.config.whitelist)
                    && !matches_process_name(&name, &app.config.blacklist)
                {
                    app.config.blacklist.insert(name);
                }
            } else {
                app.config
                    .blacklist
                    .retain(|entry| normalize_exe_name(entry) != name);
            }
            app.sync_process_list_flags();
            app.save_config();
        }
    }
    if let Some((pid, _name)) = kill_request {
        app.process_close_request = Some(
            app.process_list
                .iter()
                .filter(|process| process.pid == pid && process.can_close(&app.config))
                .cloned()
                .collect(),
        );
    }
}

fn refresh_process_list(app: &mut GameAcceleratorApp) {
    app.refresh_processes();
}

fn show_close_confirmation(app: &mut GameAcceleratorApp, ui: &egui::Ui) {
    let p = theme::current(ui.ctx());
    let Some(mut processes) = app.process_close_request.clone() else {
        return;
    };
    processes.retain(|process| process.can_close(&app.config));
    let mut open = true;
    let mut confirm = false;
    let mut cancel = false;
    egui::Window::new("确认关闭进程")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(440.0)
        .show(ui.ctx(), |ui| {
            widgets::notice(
                ui,
                "将强制结束下面的程序，未保存的内容可能丢失。",
                p.warning,
            );
            ui.add_space(14.0);
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| {
                    for process in &processes {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&process.name)
                                        .size(14.0)
                                        .color(p.text_primary),
                                )
                                .truncate(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("PID {}", process.pid))
                                            .size(12.0)
                                            .monospace()
                                            .color(p.text_dim),
                                    );
                                },
                            );
                        });
                    }
                });
            if processes.is_empty() {
                ui.label(
                    egui::RichText::new("没有可关闭的进程。受保护和白名单程序已保留。")
                        .size(12.0)
                        .color(p.text_secondary),
                );
            }
            ui.add_space(18.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                confirm = ui
                    .add_enabled(
                        !processes.is_empty()
                            && !app.process_refresh_busy
                            && !app.is_boosting
                            && !app.is_restoring
                            && !app.action_busy,
                        theme::primary_button(ui, "确认结束"),
                    )
                    .clicked();
                cancel = ui.add(theme::secondary_button(ui, "取消")).clicked();
            });
        });
    if confirm {
        app.close_processes(processes);
    }
    if confirm || cancel || !open {
        app.process_close_request = None;
    }
}

fn sort_processes(list: &mut [ProcessInfo], sort: ProcessSort) {
    match sort {
        ProcessSort::MemoryDesc => list.sort_by_key(|process| std::cmp::Reverse(process.memory_mb)),
        ProcessSort::CpuDesc => list.sort_by(|a, b| {
            b.cpu_usage
                .partial_cmp(&a.cpu_usage)
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        ProcessSort::NameAsc => list.sort_by_key(|process| process.name.to_lowercase()),
    }
}

fn view_button(ui: &egui::Ui, label: &str, selected: bool) -> egui::Button<'static> {
    let p = theme::current(ui.ctx());
    egui::Button::new(egui::RichText::new(label).size(14.0).color(if selected {
        p.accent_text
    } else {
        p.text_secondary
    }))
    .fill(if selected { p.accent_bg } else { p.card_bg })
    .stroke(egui::Stroke::new(
        1.0,
        if selected { p.accent } else { p.divider },
    ))
    .rounding(egui::Rounding::same(8.0))
    .min_size(egui::vec2(104.0, 36.0))
}

fn sort_button(ui: &mut egui::Ui, app: &mut GameAcceleratorApp, sort: ProcessSort, label: &str) {
    let selected = app.process_sort == sort;
    let button = view_button(ui, label, selected).min_size(egui::vec2(76.0, 30.0));
    if ui.add(button).clicked() {
        app.process_sort = sort;
    }
}

fn category_marker(ui: &mut egui::Ui, category: Category) {
    let p = theme::current(ui.ctx());
    let label = category.marker();
    let system = category == Category::System;
    let color = if system {
        p.text_secondary
    } else {
        p.accent_text
    };
    let fill = if system { p.surface } else { p.accent_bg };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::Rounding::same(10.0), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.0),
        color,
    );
}

fn category_description(category: Category) -> &'static str {
    match category {
        Category::Browser => "网页浏览与网页应用",
        Category::Chat => "即时通讯与语音聊天",
        Category::Office => "文档、表格与阅读器",
        Category::CloudSync => "文件备份与同步",
        Category::Updater => "安装与自动更新任务",
        Category::Media => "音乐与视频播放",
        Category::GameLauncher => "游戏、平台客户端与反作弊服务",
        Category::Developer => "编辑器、终端与开发工具",
        Category::System => "Windows 系统、安全与关键服务",
        Category::Other => "未分类的桌面与后台应用",
    }
}

/// Stable column widths keep changing numeric values from shifting the table.
fn table_widths(total_width: f32) -> [f32; 6] {
    let total_width = total_width.max(0.0);
    let fixed_width = 476.0;
    let name_width = (total_width - fixed_width).max(120.0).min(total_width);
    let scale = ((total_width - name_width) / fixed_width).clamp(0.0, 1.0);
    [
        name_width,
        56.0 * scale,
        66.0 * scale,
        84.0 * scale,
        92.0 * scale,
        178.0 * scale,
    ]
}

fn header_cell(ui: &mut egui::Ui, text: &str, width: f32, right_aligned: bool) {
    let p = theme::current(ui.ctx());
    table_cell(ui, width, 28.0, right_aligned, |ui| {
        if text == "状态" {
            ui.add_space(16.0);
        }
        ui.add(egui::Label::new(egui::RichText::new(text).size(12.0).color(p.text_dim)).truncate());
    });
}

fn number_label(ui: &mut egui::Ui, value: &str, color: egui::Color32) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(value)
                .size(12.0)
                .monospace()
                .color(color),
        )
        .truncate(),
    );
}

fn table_cell(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    right_aligned: bool,
    content: impl FnOnce(&mut egui::Ui),
) {
    let layout = if right_aligned {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    ui.allocate_ui_with_layout(egui::vec2(width, height), layout, |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        content(ui);
    });
}
