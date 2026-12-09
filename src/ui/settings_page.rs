use super::{theme, widgets};
use crate::app::{GameAcceleratorApp, Page};
use crate::core::process_manager::{
    is_protected_process, matches_process_name, normalize_exe_name,
};

const GAME_PRESETS: [(&str, &str, &str); 3] = [
    ("无畏契约", "VALORANT", "VALORANT-Win64-Shipping.exe"),
    ("英雄联盟", "LEAGUE OF LEGENDS", "League of Legends.exe"),
    ("穿越火线", "CROSSFIRE", "crossfire.exe"),
];

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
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

                let selected_file =
                    normalize_exe_name(app.config.selected_game.as_deref().unwrap_or_default());
                let mut selected_preset = None;

                if ui.available_width() >= 440.0 {
                    ui.columns(3, |columns| {
                        for (index, &(name, subtitle, exe)) in GAME_PRESETS.iter().enumerate() {
                            let selected = selected_file == normalize_exe_name(exe);
                            if preset_button(&mut columns[index], name, subtitle, selected) {
                                selected_preset = Some(exe);
                            }
                        }
                    });
                } else {
                    for &(name, subtitle, exe) in &GAME_PRESETS {
                        let selected = selected_file == normalize_exe_name(exe);
                        if preset_button(ui, name, subtitle, selected) {
                            selected_preset = Some(exe);
                        }
                        ui.add_space(6.0);
                    }
                }

                if let Some(exe) = selected_preset {
                    let changed = selected_file != normalize_exe_name(exe);
                    if changed {
                        let had_background_cleanup = app.config.kill_background_processes;
                        app.config.select_competitive_game(exe);
                        app.save_config();
                        if had_background_cleanup {
                            app.settings_status = Some(
                                "提示：竞技预设默认关闭后台进程清理，以保护游戏与反作弊进程。"
                                    .to_string(),
                            );
                        }
                    }
                }

                ui.add_space(14.0);
                let current_game = app.config.selected_game.as_deref().unwrap_or_default();
                let current_file = normalize_exe_name(current_game);
                let current_name = GAME_PRESETS
                    .iter()
                    .find(|(_, _, exe)| current_file == normalize_exe_name(exe))
                    .map(|(name, _, _)| *name)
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
                    widgets::status_badge(ui, current_name, p.accent);
                });
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(
                        "预设选择后自动保存。保留游戏、反作弊、语音和同步进程，不裁剪内存或提升优先级。",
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
            app.save_config();
        }
        if ui.add(theme::secondary_button(ui, "恢复默认")).clicked() {
            app.config = crate::config::AppConfig::default();
            theme::apply(ui.ctx(), app.config.ui_theme);
            app.sync_process_list_flags();
            app.save_config();
        }
    });

    if let Some(status) = &app.settings_status {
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
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new("清理名单")
                .size(12.5)
                .strong()
                .color(p.text_primary),
        );
        ui.label(
            egui::RichText::new("仅在开启「关闭后台进程」且启动加速时生效")
                .size(11.0)
                .color(p.text_dim),
        );
    });
    ui.add_space(8.0);

    let mut remove = None;
    let mut names: Vec<String> = app.config.blacklist.iter().cloned().collect();
    names.sort_by_key(|name| name.to_lowercase());
    if names.is_empty() {
        ui.label(
            egui::RichText::new("尚未添加清理名单")
                .size(11.5)
                .color(p.text_dim),
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            for name in names {
                let mut text = egui::text::LayoutJob::default();
                text.append(
                    &name,
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(11.5),
                        color: p.text_secondary,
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
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1.0, p.card_border))
                    .rounding(egui::Rounding::same(8.0));
                if ui.add(pill).on_hover_text("从清理名单移除").clicked() {
                    remove = Some(name.clone());
                }
            }
        });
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
            app.process_advanced = true;
        }
    });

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

fn preset_button(ui: &mut egui::Ui, name: &str, subtitle: &str, selected: bool) -> bool {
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
            color: if selected { p.accent } else { p.text_secondary },
            ..Default::default()
        },
    );
    ui.add_sized(
        egui::vec2(ui.available_width(), 76.0),
        egui::Button::new(text)
            .fill(if selected { p.accent_bg } else { p.surface })
            .stroke(egui::Stroke::new(
                1.0,
                if selected { p.accent } else { p.card_border },
            ))
            .rounding(egui::Rounding::same(12.0)),
    )
    .clicked()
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
