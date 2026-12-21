use super::{theme, widgets};
use crate::app::{GameAcceleratorApp, Page};
use crate::core::game_scanner::{KnownGamePreset, KNOWN_GAMES};
use crate::core::process_manager::{
    is_protected_process, matches_process_name, normalize_exe_name,
};

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    if app.config_load_failed {
        widgets::notice(
            ui,
            "⚠ 原 config.toml 读取或解析失败，原文件已保留。点击「保存设置」或「恢复默认」会先备份原文件再写入新配置。",
            p.warning,
        );
        ui.add_space(8.0);
    }
    // Keep save controls visible while the preference cards scroll.
    let footer_height = 58.0
        + app.settings_status.as_ref().map_or(0.0, |message| {
            ui.painter()
                .layout(
                    message.clone(),
                    egui::FontId::proportional(12.0),
                    p.text_primary,
                    (ui.available_width() - 32.0).max(1.0),
                )
                .size()
                .y
                + 38.0
        });
    egui::ScrollArea::vertical()
        .id_salt("settings_preferences")
        .max_height((ui.available_height() - footer_height).max(0.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "常玩的游戏");

                let selected_game = app.config.selected_game.clone().unwrap_or_default();
                let mut selected_preset: Option<&KnownGamePreset> = None;
                let presets: Vec<&KnownGamePreset> = KNOWN_GAMES
                    .iter()
                    .filter(|preset| preset.is_competitive)
                    .collect();
                let column_count = if ui.available_width() >= 700.0 { 4 } else { 2 };
                for chunk in presets.chunks(column_count) {
                    ui.columns(column_count, |columns| {
                        for (index, preset) in chunk.iter().enumerate() {
                            if index >= columns.len() {
                                break;
                            }
                            let installed = app
                                .detected_games
                                .iter()
                                .find(|game| game.id == preset.id)
                                .map(|game| game.exe_path.display().to_string());
                            if preset_button(
                                &mut columns[index],
                                preset.display_name,
                                preset.subtitle,
                                preset.matches_exe(&selected_game),
                                installed.as_deref(),
                            ) {
                                selected_preset = Some(*preset);
                            }
                        }
                    });
                    ui.add_space(6.0);
                }

                if let Some(preset) = selected_preset {
                    if !preset.matches_exe(&selected_game) {
                        let had_background_cleanup = app.config.kill_background_processes;
                        app.config.select_competitive_game(preset.exe_name);
                        app.save_config();
                        if had_background_cleanup
                            && app
                                .settings_status
                                .as_deref()
                                .is_some_and(|status| status.starts_with('✓'))
                        {
                            app.settings_status = Some(
                                "提示：竞技预设默认关闭后台进程清理，以保护游戏与反作弊进程。"
                                    .to_string(),
                            );
                        }
                    }
                }

                ui.add_space(14.0);
                let current_game = app.config.selected_game.clone().unwrap_or_default();
                let current_file = normalize_exe_name(&current_game);
                let current_name = KNOWN_GAMES
                    .iter()
                    .find(|preset| preset.matches_exe(&current_game))
                    .map(|preset| preset.display_name)
                    .unwrap_or(if current_file.is_empty() {
                        "尚未选择"
                    } else {
                        "自定义游戏"
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("当前游戏")
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                    widgets::status_badge(ui, current_name, p.accent_text);
                });
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(
                        "预设选择后自动保存。保留游戏、反作弊、语音和同步进程，不裁剪内存；优先级提升需手动开启。",
                    )
                    .size(12.0)
                    .color(p.text_secondary),
                );
            });

            ui.add_space(14.0);
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "一键加速选项");
                ui.label(
                    egui::RichText::new(
                        "这些选项只影响「启动加速」后的临时会话，结束时会恢复原设置；系统优化页的修改才会持续生效。",
                    )
                    .size(12.0)
                    .color(p.text_secondary),
                );
                ui.add_space(14.0);

                let mut changed = false;
                changed |= config_row(
                    ui,
                    &mut app.config.enable_high_perf_power,
                    "高性能电源计划",
                    "使用机器支持的高性能计划；停止加速或正常退出时恢复原计划。",
                );
                row_separator(ui);
                changed |= config_row(
                    ui,
                    &mut app.config.enable_game_mode,
                    "Windows 游戏模式",
                    "启用系统内置游戏模式；停止加速或正常退出时恢复原值。",
                );
                row_separator(ui);
                changed |= config_row(
                    ui,
                    &mut app.config.kill_background_processes,
                    "关闭后台进程",
                    "仅处理明确加入清理名单的程序。关闭前请保存工作，默认不启用。",
                );
                row_separator(ui);
                changed |= config_row(
                    ui,
                    &mut app.config.set_high_priority,
                    "提升目标游戏优先级",
                    "仅将当前目标游戏的运行进程设为高于正常优先级；在游戏运行时开始加速生效，停止或退出时恢复。",
                );
                if changed {
                    app.save_config();
                }
                ui.add_space(12.0);
                blacklist_editor(app, ui);
            });

            ui.add_space(14.0);
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "游戏可执行文件");
                ui.label(
                    egui::RichText::new("游戏 EXE 文件名或完整路径")
                        .size(14.0)
                        .color(p.text_primary),
                );
                ui.add_space(8.0);
                let mut game = app.config.selected_game.clone().unwrap_or_default();
                let text_edit = egui::TextEdit::singleline(&mut game)
                    .hint_text("例如 game.exe 或 E:\\Games\\game.exe")
                    .desired_width(ui.available_width());
                if ui.add(text_edit).changed() {
                    app.config.selected_game = if game.is_empty() { None } else { Some(game) };
                }
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(
                        "文件名用于识别游戏进程。若要设置显卡偏好，请在「显卡设置」页填写完整路径。",
                    )
                    .size(12.0)
                    .color(p.text_secondary),
                );
            });

            ui.add_space(14.0);
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "应用信息");
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Game Accelerator")
                            .size(14.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    widgets::status_badge(
                        ui,
                        concat!("v", env!("CARGO_PKG_VERSION")),
                        p.text_secondary,
                    );
                });
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(
                        "应用启动后只进行监控。游戏结束后，点击「停止加速」恢复原设置。部分系统操作需要管理员权限。",
                    )
                    .size(12.0)
                    .color(p.text_secondary),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(format!(
                        "配置文件：{}",
                        crate::config::AppConfig::config_path().display()
                    ))
                    .size(12.0)
                    .color(p.text_dim),
                );
            });
            ui.add_space(4.0);
        });

    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        if ui.add(theme::primary_button(ui, "保存设置")).clicked() {
            if app.config_load_failed {
                app.overwrite_config_with_backup();
            } else {
                app.save_config();
            }
        }
        if ui.add(theme::secondary_button(ui, "恢复默认")).clicked() {
            app.config = crate::config::AppConfig::default();
            theme::apply(ui.ctx(), app.config.ui_theme);
            app.sync_process_list_flags();
            if app.config_load_failed {
                app.overwrite_config_with_backup();
            } else {
                app.save_config();
            }
        }
    });

    if let Some(status) = &app.settings_status {
        let p = theme::current(ui.ctx());
        ui.add_space(8.0);
        widgets::notice(
            ui,
            status,
            if status.starts_with('✓') {
                p.success
            } else {
                p.warning
            },
        );
    }
}

fn blacklist_editor(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let whitelist = app.config.whitelist.clone();
    let is_ineffective =
        |name: &str| is_protected_process(name) || matches_process_name(name, &whitelist);
    let mut names: Vec<String> = app.config.blacklist.iter().cloned().collect();
    names.sort_by_key(|name| name.to_lowercase());
    let total = names.len();
    let invalid_count = names.iter().filter(|name| is_ineffective(name)).count();

    let mut cleanup_invalid = false;
    let mut clear_all = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(format!("清理名单 ({} 项)", total))
                .size(12.5)
                .strong()
                .color(p.text_primary),
        );
        if invalid_count > 0 {
            widgets::status_badge(
                ui,
                &format!("含 {} 项受保护/白名单", invalid_count),
                p.warning,
            );
            let cleanup = egui::Button::new(
                egui::RichText::new("清理无效项")
                    .size(11.5)
                    .color(p.warning),
            )
            .fill(p.warning_bg)
            .stroke(egui::Stroke::new(1.0_f32, theme::with_alpha(p.warning, 80)))
            .rounding(egui::Rounding::same(6.0))
            .min_size(egui::vec2(78.0, 24.0));
            if ui.add(cleanup).clicked() {
                clear_all = false;
                cleanup_invalid = true;
            }
        }
        if total > 0 {
            let clear = egui::Button::new(
                egui::RichText::new("一键清空")
                    .size(11.5)
                    .color(p.text_secondary),
            )
            .fill(p.surface)
            .stroke(egui::Stroke::new(1.0_f32, p.card_border))
            .rounding(egui::Rounding::same(6.0))
            .min_size(egui::vec2(70.0, 24.0));
            if ui.add(clear).clicked() {
                cleanup_invalid = false;
                clear_all = true;
            }
        }
    });
    ui.add_space(3.0);
    ui.label(
        egui::RichText::new("仅在开启「关闭后台进程」且启动加速时生效")
            .size(11.0)
            .color(p.text_dim),
    );
    ui.add_space(8.0);

    let mut remove = None;
    let mut toggle_expand = false;
    let collapsed = total > 6 && !app.settings_blacklist_expanded;
    let visible_count = if collapsed { 6 } else { total };
    if names.is_empty() {
        ui.label(
            egui::RichText::new("尚未添加清理名单")
                .size(11.5)
                .color(p.text_dim),
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            for name in names.iter().take(visible_count) {
                let ineffective = is_ineffective(name);
                let mut text = egui::text::LayoutJob::default();
                text.append(
                    name,
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(11.5),
                        color: if ineffective {
                            p.warning
                        } else {
                            p.text_secondary
                        },
                        ..Default::default()
                    },
                );
                text.append(
                    "  ×",
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(11.5),
                        color: p.danger,
                        ..Default::default()
                    },
                );
                let pill = egui::Button::new(text)
                    .fill(if ineffective { p.warning_bg } else { p.surface })
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if ineffective {
                            theme::with_alpha(p.warning, 75)
                        } else {
                            p.card_border
                        },
                    ))
                    .rounding(egui::Rounding::same(8.0));
                let response = ui.add(pill);
                let response = if ineffective {
                    response.on_hover_text("受保护或已在白名单中，加速时不会关闭")
                } else {
                    response.on_hover_text("从清理名单移除")
                };
                if response.clicked() {
                    remove = Some(name.clone());
                }
            }
        });
        if total > 6 {
            ui.add_space(4.0);
            let label = if app.settings_blacklist_expanded {
                "收起 ▲".to_string()
            } else {
                format!("展开其余 {} 项 ▼", total - 6)
            };
            let toggle =
                egui::Button::new(egui::RichText::new(label).size(11.5).color(p.accent_text))
                    .fill(egui::Color32::TRANSPARENT)
                    .stroke(egui::Stroke::NONE)
                    .rounding(egui::Rounding::same(6.0))
                    .min_size(egui::vec2(96.0, 22.0));
            if ui.add(toggle).clicked() {
                toggle_expand = true;
            }
        }
    }

    ui.add_space(8.0);
    let mut add = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 232.0).max(80.0);
        let input = ui.add(
            egui::TextEdit::singleline(&mut app.blacklist_input)
                .hint_text("输入进程名，例如 chrome.exe")
                .desired_width(width),
        );
        add = input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if ui
            .add(theme::secondary_button(ui, "添加").min_size(egui::vec2(64.0, 32.0)))
            .clicked()
        {
            add = true;
        }
        if ui
            .add(theme::secondary_button(ui, "从进程管理选择").min_size(egui::vec2(126.0, 32.0)))
            .clicked()
        {
            app.current_page = Page::Process;
            app.process_view = crate::app::ProcessView::List;
        }
    });

    if toggle_expand {
        app.settings_blacklist_expanded = !app.settings_blacklist_expanded;
    }
    if cleanup_invalid {
        let before = app.config.blacklist.len();
        app.config.blacklist.retain(|entry| !is_ineffective(entry));
        let removed = before - app.config.blacklist.len();
        app.settings_blacklist_expanded = false;
        app.sync_process_list_flags();
        app.save_config();
        if app
            .settings_status
            .as_deref()
            .is_some_and(|status| status.starts_with('✓'))
        {
            app.settings_status = Some(format!("✓ 已清理 {removed} 项无效名单"));
        }
    }
    if clear_all {
        app.config.blacklist.clear();
        app.settings_blacklist_expanded = false;
        app.sync_process_list_flags();
        app.save_config();
        if app
            .settings_status
            .as_deref()
            .is_some_and(|status| status.starts_with('✓'))
        {
            app.settings_status = Some("✓ 已清空清理名单".to_string());
        }
    }
    if let Some(name) = remove {
        let name = normalize_exe_name(&name);
        app.config
            .blacklist
            .retain(|entry| normalize_exe_name(entry) != name);
        app.sync_process_list_flags();
        app.save_config();
    }
    if add {
        let name = normalize_exe_name(&app.blacklist_input);
        if !name.is_empty() {
            let whitelisted = matches_process_name(&name, &app.config.whitelist);
            let protected = is_protected_process(&name);
            if whitelisted || protected {
                app.settings_status =
                    Some("⚠ 该进程属于受保护或白名单程序，不会加入清理名单".to_string());
            } else if !matches_process_name(&name, &app.config.blacklist) {
                app.config.blacklist.insert(name);
                app.blacklist_input.clear();
                app.sync_process_list_flags();
                app.save_config();
            }
        }
    }
}

fn preset_button(
    ui: &mut egui::Ui,
    name: &str,
    subtitle: &str,
    selected: bool,
    installed_path: Option<&str>,
) -> bool {
    let p = theme::current(ui.ctx());
    let mut text = egui::text::LayoutJob::default();
    text.append(
        name,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(14.0),
            color: p.text_primary,
            ..Default::default()
        },
    );
    text.append(
        &format!("\n{}", if selected { "已选择" } else { subtitle }),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(11.0),
            color: if selected {
                p.accent_text
            } else {
                p.text_secondary
            },
            ..Default::default()
        },
    );
    if let Some(path) = installed_path {
        text.append(
            &format!("\n{}", installed_hint(path)),
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(10.0),
                color: p.success,
                ..Default::default()
            },
        );
    }
    let response = ui.add_sized(
        egui::vec2(ui.available_width(), 82.0),
        egui::Button::new(text)
            .fill(if selected { p.accent_bg } else { p.card_bg })
            .stroke(egui::Stroke::new(
                1.0_f32,
                if selected { p.accent } else { p.divider },
            ))
            .rounding(egui::Rounding::same(12.0)),
    );
    let response = if let Some(path) = installed_path {
        response.on_hover_text(format!("已检测到安装路径：{path}"))
    } else {
        response
    };
    response.clicked()
}

fn installed_hint(path: &str) -> String {
    let mut chars = path.chars();
    match (chars.next(), chars.next()) {
        (Some(drive), Some(':')) if drive.is_ascii_alphabetic() => {
            format!("已安装 · {}:", drive.to_ascii_uppercase())
        }
        _ => "已安装".to_string(),
    }
}

fn config_row(ui: &mut egui::Ui, checked: &mut bool, title: &str, description: &str) -> bool {
    if widgets::toggle_row(ui, title, description, *checked) {
        *checked = !*checked;
        return true;
    }
    false
}

fn row_separator(ui: &mut egui::Ui) {
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(12.0);
}
