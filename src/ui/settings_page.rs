use super::process_page::add_names_to_list;
use super::{theme, widgets};
use crate::app::{GameAcceleratorApp, Page};
use crate::config::settings::ProfileField;
use crate::core::game_scanner::{DetectedGame, KnownGamePreset, KNOWN_GAMES};
use crate::core::process_manager::{
    is_protected_process, matches_process_name, normalize_exe_name,
};
use std::collections::HashSet;
use std::sync::{mpsc, LazyLock};

#[derive(Default)]
pub struct SettingsCache {
    picker: Option<GamePicker>,
    lists_version: Option<u64>,
    blacklist: Vec<(String, bool)>,
    invalid_count: usize,
    whitelist: Vec<WhitelistEntry>,
    user_count: usize,
}

struct GamePicker {
    previous_game: Option<String>,
    result: mpsc::Receiver<Result<Option<std::path::PathBuf>, String>>,
}

fn start_game_picker(app: &mut GameAcceleratorApp, ctx: &egui::Context) {
    let (sender, result) = mpsc::channel();
    let ctx = ctx.clone();
    let worker = std::thread::Builder::new()
        .name("game-picker".into())
        .spawn(move || {
            let selection = crate::core::file_dialog::pick_executable();
            if sender.send(selection).is_ok() {
                ctx.request_repaint();
            }
        });
    match worker {
        Ok(_) => {
            app.settings_cache.picker = Some(GamePicker {
                previous_game: app.config.selected_game.clone(),
                result,
            })
        }
        Err(error) => app.settings_status = Some(format!("⚠ 无法启动文件选择窗口：{error}")),
    }
}

pub(crate) fn poll_game_picker(app: &mut GameAcceleratorApp) {
    let Some(picker) = &app.settings_cache.picker else {
        return;
    };
    let result = match picker.result.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => return,
        Err(mpsc::TryRecvError::Disconnected) => Err("文件选择窗口意外退出".to_owned()),
    };
    let stale = app.config.selected_game != picker.previous_game;
    app.settings_cache.picker = None;
    match result {
        Ok(None) => {}
        Ok(Some(_)) if stale => {
            app.settings_status = Some("⚠ 当前游戏已更改，保留最新选择".to_owned())
        }
        Ok(Some(path)) => {
            app.config.selected_game = Some(path.display().to_string());
            app.save_config();
            if save_accepted(app) {
                app.settings_status = Some("✓ 已选择游戏可执行文件".to_owned());
            }
        }
        Err(error) => app.settings_status = Some(format!("⚠ {error}")),
    }
}

static DEFAULT_WHITELIST: LazyLock<HashSet<String>> = LazyLock::new(default_whitelist_names);

impl SettingsCache {
    fn refresh_lists(&mut self, config: &crate::config::AppConfig, version: u64) {
        if self.lists_version == Some(version) {
            return;
        }
        self.whitelist = sorted_whitelist_entries(&config.whitelist, &DEFAULT_WHITELIST);
        self.user_count = self
            .whitelist
            .iter()
            .take_while(|item| !item.is_default)
            .count();
        self.blacklist = config
            .blacklist
            .iter()
            .map(|name| {
                let ineffective =
                    is_protected_process(name) || matches_process_name(name, &config.whitelist);
                (name.clone(), ineffective)
            })
            .collect();
        self.blacklist
            .sort_by_cached_key(|(name, _)| name.to_lowercase());
        self.invalid_count = self
            .blacklist
            .iter()
            .filter(|(_, invalid)| *invalid)
            .count();
        self.lists_version = Some(version);
    }
}

const DETECTED_LIST_SCROLL_HEIGHT: f32 = 260.0;

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let snapshot = app.stats.lock().clone();
    if app.config_load_failed {
        widgets::notice(
            ui,
            "⚠ 原 config.toml 读取或解析失败，原文件已保留。点击「保存设置」或「恢复默认」会先备份原文件再写入新配置。",
            p.warning,
        );
        ui.add_space(8.0);
    }
    // Keep save controls visible while the preference cards scroll.
    let footer_height = 78.0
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
                let column_count = if ui.available_width() >= 700.0 { 4 } else { 2 };
                for chunk in KNOWN_GAMES.chunks(column_count) {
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
                                selected_preset = Some(preset);
                            }
                        }
                    });
                    ui.add_space(6.0);
                }

                if let Some(preset) = selected_preset {
                    if !preset.matches_exe(&selected_game) {
                        let had_background_cleanup = app.config.kill_background_processes;
                        if preset.is_competitive {
                            app.config.select_competitive_game(preset.exe_name);
                        } else {
                            app.config.select_game(preset.exe_name);
                        }
                        app.save_config();
                        if preset.is_competitive
                            && had_background_cleanup
                            && save_accepted(app)
                        {
                            app.settings_status = Some(
                                "提示：竞技预设默认关闭后台进程清理，以保护游戏与反作弊进程。"
                                    .to_string(),
                            );
                        }
                    }
                }

                ui.add_space(14.0);
                let current_name = current_game_label(app);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("当前游戏")
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                    widgets::status_badge(ui, &current_name, p.accent_text);
                });
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("选择常玩的游戏；竞技预设会自动关闭后台进程清理。")
                        .size(12.0)
                        .color(p.text_primary),
                );
                detected_games_section(app, ui);
            });

            ui.add_space(14.0);
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "一键加速选项");
                ui.label(
                    egui::RichText::new(
                        "以下选项仅在启动加速后生效，结束加速或退出时恢复原设置；关闭后台进程只处理清理名单中的程序，请先保存工作。",
                    )
                    .size(12.0)
                    .color(p.text_primary),
                );
                ui.add_space(14.0);

                let mut changed = false;
                changed |= config_row(
                    ui,
                    &mut app.config.enable_high_perf_power,
                    "高性能电源计划",
                    "",
                );
                row_separator(ui);
                changed |= config_row(
                    ui,
                    &mut app.config.enable_game_mode,
                    "Windows 游戏模式",
                    "",
                );
                row_separator(ui);
                changed |= config_row(
                    ui,
                    &mut app.config.kill_background_processes,
                    "关闭后台进程",
                    "只关闭清理名单中的程序，请先保存工作。",
                );
                row_separator(ui);
                changed |= config_row(
                    ui,
                    &mut app.config.set_high_priority,
                    "提升目标游戏优先级",
                    "",
                );
                if changed {
                    app.save_config();
                }
                row_separator(ui);
                game_profile_section(app, ui);
                row_separator(ui);
                blacklist_editor(app, ui);
                row_separator(ui);
                whitelist_editor(app, ui);
            });

            ui.add_space(14.0);
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "游戏可执行文件");
                ui.label(
                    egui::RichText::new("游戏 EXE 文件名或完整路径（支持任意游戏）")
                        .size(14.0)
                        .color(p.text_primary),
                );
                ui.add_space(8.0);
                let mut game = app.config.selected_game.clone().unwrap_or_default();
                let browsing = app.settings_cache.picker.is_some();
                ui.horizontal(|ui| {
                    const BROWSE_BUTTON_WIDTH: f32 = 104.0;
                    const ROW_GAP: f32 = 8.0;
                    let edit_width = (ui.available_width() - BROWSE_BUTTON_WIDTH - ROW_GAP).max(120.0);
                    let text_edit = egui::TextEdit::singleline(&mut game)
                        .hint_text("例如 game.exe 或 E:\\Games\\game.exe")
                        .desired_width(edit_width);
                    if ui.add(text_edit).changed() {
                        app.config.selected_game = if game.is_empty() {
                            None
                        } else {
                            Some(game.clone())
                        };
                    }
                    let label = if browsing { "选择中…" } else { "浏览 EXE…" };
                    if ui
                        .add_enabled(
                            !browsing,
                            theme::secondary_button(ui, label)
                                .min_size(egui::vec2(BROWSE_BUTTON_WIDTH, 32.0)),
                        )
                        .clicked()
                    {
                        start_game_picker(app, ui.ctx());
                    }
                });
            });

            ui.add_space(14.0);
            hardware_card(ui, &snapshot);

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
                        "应用启动后只进行监控，游戏结束后点击「停止加速」恢复原设置；部分操作需要管理员权限。",
                    )
                    .size(12.0)
                    .color(p.text_primary),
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

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        if ui
            .add(theme::primary_button(ui, "保存设置").min_size(egui::vec2(124.0, 40.0)))
            .clicked()
        {
            if app.config_load_failed {
                app.overwrite_config_with_backup();
            } else {
                app.save_config();
            }
        }
        if ui
            .add(theme::secondary_button(ui, "恢复默认").min_size(egui::vec2(124.0, 40.0)))
            .clicked()
        {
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
            } else if status == crate::app::SAVING_SETTINGS {
                p.accent_text
            } else {
                p.warning
            },
        );
    }
}

fn format_vram(mb: u64) -> String {
    if mb >= 1024 {
        let gb = mb as f64 / 1024.0;
        if (gb - gb.round()).abs() < 0.05 {
            format!("{gb:.0} GB")
        } else {
            format!("{gb:.1} GB")
        }
    } else {
        format!("{mb} MB")
    }
}

fn driver_summary(version: &str, date: &str) -> String {
    let version = version.trim();
    let date = date.trim();
    match (version.is_empty(), date.is_empty()) {
        (false, false) => format!("驱动 {version}，日期 {date}"),
        (false, true) => format!("驱动 {version}"),
        (true, false) => format!("驱动日期 {date}"),
        (true, true) => String::new(),
    }
}

fn hardware_card(ui: &mut egui::Ui, stats: &crate::monitor::SystemStats) {
    let p = theme::current(ui.ctx());
    theme::card_frame(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        widgets::section_header(ui, "本机硬件");
        ui.label(
            egui::RichText::new("启动时自动检测的 CPU、内存与显卡信息。")
                .size(12.0)
                .color(p.text_primary),
        );
        ui.add_space(10.0);

        let has_data = !stats.cpu_name.is_empty()
            || stats.ram_total_gb > 0.0
            || !stats.hardware_gpus.is_empty()
            || !stats.gpu_name.is_empty()
            || stats.gpu_detected;
        if !has_data {
            ui.label(
                egui::RichText::new("正在检测本机硬件…")
                    .size(13.0)
                    .color(p.text_secondary),
            );
            return;
        }

        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("处理器")
                    .size(13.0)
                    .color(p.text_secondary),
            );
            ui.label(
                egui::RichText::new(if stats.cpu_name.is_empty() {
                    "未识别"
                } else {
                    &stats.cpu_name
                })
                .size(13.0)
                .color(p.text_primary),
            );
            if stats.cpu_cores > 0 || stats.cpu_threads > 0 {
                ui.label(
                    egui::RichText::new(format!(
                        "{} 核 / {} 线程",
                        stats.cpu_cores, stats.cpu_threads
                    ))
                    .size(12.0)
                    .color(p.text_secondary),
                );
            }
        });
        if stats.ram_total_gb > 0.0 {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("内存")
                        .size(13.0)
                        .color(p.text_secondary),
                );
                ui.label(
                    egui::RichText::new(format!("{:.1} GB", stats.ram_total_gb))
                        .size(13.0)
                        .color(p.text_primary),
                );
            });
        }

        ui.add_space(10.0);
        ui.label(
            egui::RichText::new("显卡")
                .size(13.0)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(4.0);
        if !stats.hardware_gpus.is_empty() {
            for (index, gpu) in stats.hardware_gpus.iter().enumerate() {
                if index > 0 {
                    ui.add_space(4.0);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(if gpu.name.is_empty() {
                            "未识别显卡"
                        } else {
                            &gpu.name
                        })
                        .size(13.0)
                        .strong()
                        .color(p.text_primary),
                    );
                    if gpu.is_primary {
                        widgets::status_badge(ui, "当前监控", p.accent_text);
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "专用显存 {}",
                            format_vram(gpu.dedicated_vram_mb)
                        ))
                        .size(12.0)
                        .color(p.text_secondary),
                    );
                    let driver = driver_summary(&gpu.driver_version, &gpu.driver_date);
                    if !driver.is_empty() {
                        ui.label(
                            egui::RichText::new(driver)
                                .size(12.0)
                                .color(p.text_secondary),
                        );
                    }
                });
            }
        } else if !stats.gpu_name.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(&stats.gpu_name)
                        .size(13.0)
                        .strong()
                        .color(p.text_primary),
                );
                widgets::status_badge(ui, "当前监控", p.accent_text);
                if stats.gpu_mem_total_mb > 0 {
                    ui.label(
                        egui::RichText::new(format!(
                            "专用显存 {}",
                            format_vram(stats.gpu_mem_total_mb)
                        ))
                        .size(12.0)
                        .color(p.text_secondary),
                    );
                }
                let driver = driver_summary(&stats.gpu_driver, "");
                if !driver.is_empty() {
                    ui.label(
                        egui::RichText::new(driver)
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                }
            });
        } else {
            ui.label(
                egui::RichText::new("未检测到显卡")
                    .size(12.0)
                    .color(p.text_secondary),
            );
        }
    });
}

fn blacklist_editor(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    app.settings_cache
        .refresh_lists(&app.config, app.config_lists_version);
    let names = &app.settings_cache.blacklist;
    let total = names.len();
    let invalid_count = app.settings_cache.invalid_count;

    let mut cleanup_invalid = false;
    let mut clear_all = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(format!("清理名单 ({} 项)", total))
                .size(13.0)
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
                    .size(12.0)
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
                    .size(12.0)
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
        egui::RichText::new("仅在开启「关闭后台进程」并启动加速时生效。")
            .size(12.0)
            .color(p.text_primary),
    );
    ui.add_space(8.0);

    let mut remove = None;
    let mut toggle_expand = false;
    let collapsed = total > 6 && !app.settings_blacklist_expanded;
    let visible_count = if collapsed { 6 } else { total };
    if names.is_empty() {
        ui.label(
            egui::RichText::new("尚未添加清理名单")
                .size(12.0)
                .color(p.text_dim),
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            for (name, ineffective) in names.iter().take(visible_count) {
                let ineffective = *ineffective;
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
                egui::Button::new(egui::RichText::new(label).size(12.0).color(p.accent_text))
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
        for (name, invalid) in names {
            if *invalid {
                app.config.blacklist.remove(name);
            }
        }
        let removed = before - app.config.blacklist.len();
        app.settings_blacklist_expanded = false;
        finish_settings_change(app, &format!("✓ 已清理 {removed} 项无效名单"));
    }
    if clear_all {
        app.config.blacklist.clear();
        app.settings_blacklist_expanded = false;
        finish_settings_change(app, "✓ 已清空清理名单");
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

struct WhitelistEntry {
    name: String,
    is_default: bool,
}

fn default_whitelist_names() -> HashSet<String> {
    crate::config::AppConfig::default()
        .whitelist
        .iter()
        .map(|entry| normalize_exe_name(entry))
        .collect()
}

fn sorted_whitelist_entries(
    whitelist: &HashSet<String>,
    defaults: &HashSet<String>,
) -> Vec<WhitelistEntry> {
    let mut entries: Vec<WhitelistEntry> = whitelist
        .iter()
        .map(|name| WhitelistEntry {
            name: name.clone(),
            is_default: defaults.contains(&normalize_exe_name(name)),
        })
        .collect();
    entries.sort_by(|a, b| {
        a.is_default
            .cmp(&b.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries
}

// Action feedback describes the in-memory change. A later write error
// takes precedence when the app polls the save worker.
fn save_accepted(app: &GameAcceleratorApp) -> bool {
    app.settings_status
        .as_deref()
        .is_some_and(|status| status == crate::app::SAVING_SETTINGS || status.starts_with('✓'))
}

fn finish_settings_change(app: &mut GameAcceleratorApp, message: &str) {
    app.sync_process_list_flags();
    app.save_config();
    if save_accepted(app) {
        app.settings_status = Some(message.to_string());
    }
}

fn whitelist_editor(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let input_id = egui::Id::new("settings_whitelist_input");
    let expanded_id = egui::Id::new("settings_whitelist_expanded");
    let mut input = ui.data_mut(|data| data.get_temp_mut_or_default::<String>(input_id).clone());
    let mut expanded = ui.data_mut(|data| data.get_temp::<bool>(expanded_id).unwrap_or(false));

    app.settings_cache
        .refresh_lists(&app.config, app.config_lists_version);
    let entries = &app.settings_cache.whitelist;
    let total = entries.len();
    let user_count = app.settings_cache.user_count;
    let default_count = total - user_count;

    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(format!("保护名单（用户白名单）({} 项)", total))
                .size(13.0)
                .strong()
                .color(p.text_primary),
        );
        if user_count > 0 {
            widgets::status_badge(ui, &format!("自定义 {} 项", user_count), p.accent_text);
        }
        if default_count > 0 {
            widgets::status_badge(
                ui,
                &format!("默认只读 {} 项", default_count),
                p.text_secondary,
            );
        }
    });
    ui.add_space(3.0);
    ui.label(
        egui::RichText::new("名单中的进程不会被结束或清理；系统关键进程与游戏平台默认受保护。")
            .size(12.0)
            .color(p.text_primary),
    );
    ui.add_space(8.0);

    let mut remove: Option<String> = None;
    let collapsed = total > 6 && !expanded;
    let visible_count = if collapsed { 6 } else { total };
    if entries.is_empty() {
        ui.label(
            egui::RichText::new("保护名单为空")
                .size(12.0)
                .color(p.text_dim),
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            for entry in entries.iter().take(visible_count) {
                if entry.is_default {
                    let pill = egui::Button::new(
                        egui::RichText::new(&entry.name)
                            .size(12.0)
                            .color(p.text_dim),
                    )
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        theme::with_alpha(p.card_border, 160),
                    ))
                    .rounding(egui::Rounding::same(8.0));
                    ui.add(pill).on_hover_text("默认保护项，只读，不可移除");
                } else {
                    let mut text = egui::text::LayoutJob::default();
                    text.append(
                        &entry.name,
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
                        .stroke(egui::Stroke::new(1.0_f32, p.card_border))
                        .rounding(egui::Rounding::same(8.0));
                    if ui.add(pill).on_hover_text("从保护名单移除").clicked() {
                        remove = Some(entry.name.clone());
                    }
                }
            }
        });
        if total > 6 {
            ui.add_space(4.0);
            let label = if expanded {
                "收起 ▲".to_string()
            } else {
                format!("展开其余 {} 项 ▼", total - 6)
            };
            let toggle =
                egui::Button::new(egui::RichText::new(label).size(12.0).color(p.accent_text))
                    .fill(egui::Color32::TRANSPARENT)
                    .stroke(egui::Stroke::NONE)
                    .rounding(egui::Rounding::same(6.0))
                    .min_size(egui::vec2(96.0, 22.0));
            if ui.add(toggle).clicked() {
                expanded = !expanded;
            }
        }
    }

    ui.add_space(8.0);
    let mut add = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 96.0).max(80.0);
        let response = ui.add(
            egui::TextEdit::singleline(&mut input)
                .hint_text("输入进程名或路径，例如 chrome.exe")
                .desired_width(width),
        );
        add = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if ui
            .add(theme::secondary_button(ui, "添加").min_size(egui::vec2(64.0, 32.0)))
            .clicked()
        {
            add = true;
        }
    });

    if let Some(entry) = remove {
        let normalized = normalize_exe_name(&entry);
        if !normalized.is_empty() && !DEFAULT_WHITELIST.contains(&normalized) {
            let before = app.config.whitelist.len();
            app.config
                .whitelist
                .retain(|candidate| normalize_exe_name(candidate) != normalized);
            if app.config.whitelist.len() < before {
                finish_settings_change(app, "✓ 已从保护名单移除");
            }
        }
    }
    if add {
        let name = normalize_exe_name(&input);
        if name.is_empty() {
            app.settings_status = Some("⚠ 请输入进程名或可执行文件路径".to_string());
        } else if is_protected_process(&name) {
            app.settings_status = Some("⚠ 该进程属于内置受保护进程，无需加入保护名单".to_string());
        } else if matches_process_name(&name, &app.config.whitelist) {
            app.settings_status = Some("⚠ 该进程已在保护名单中".to_string());
        } else {
            let summary = add_names_to_list(
                &mut app.config.whitelist,
                &mut app.config.blacklist,
                &[name],
            );
            if summary.added > 0 {
                input.clear();
                let message = if summary.conflicts_removed > 0 {
                    format!(
                        "✓ 已加入保护名单，并从清理名单移除 {} 项冲突条目",
                        summary.conflicts_removed
                    )
                } else {
                    "✓ 已加入保护名单".to_string()
                };
                finish_settings_change(app, &message);
            } else if summary.already_listed > 0 {
                app.settings_status = Some("⚠ 该进程已在保护名单中".to_string());
            }
        }
    }

    ui.data_mut(|data| {
        data.insert_temp(input_id, input);
        data.insert_temp(expanded_id, expanded);
    });
}

fn selection_matches_detected(selected_game: &str, game: &DetectedGame) -> bool {
    let selected_name = normalize_exe_name(selected_game);
    if selected_name.is_empty() {
        return false;
    }
    if selected_name == normalize_exe_name(&game.exe_name) {
        return true;
    }
    let selected_path = selected_game
        .trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_lowercase();
    let game_path = game
        .exe_path
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase();
    selected_path == game_path
}

fn current_game_label(app: &GameAcceleratorApp) -> String {
    let selected_game = app.config.selected_game.clone().unwrap_or_default();
    if let Some(preset) = KNOWN_GAMES
        .iter()
        .find(|preset| preset.matches_exe(&selected_game))
    {
        return preset.display_name.to_string();
    }
    if let Some(game) = app
        .detected_games
        .iter()
        .find(|game| selection_matches_detected(&selected_game, game))
    {
        return game.display_name.clone();
    }
    if normalize_exe_name(&selected_game).is_empty() {
        "尚未选择".to_string()
    } else {
        "自定义游戏".to_string()
    }
}

fn detected_games_section(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new("已检测到的游戏")
                .size(13.0)
                .strong()
                .color(p.text_primary),
        );
        widgets::status_badge(
            ui,
            &format!("{} 个", app.detected_games.len()),
            p.accent_text,
        );
    });
    ui.add_space(4.0);
    if app.detected_games.is_empty() {
        ui.label(
            egui::RichText::new("尚未检测到已安装游戏，可在下方手动填写游戏 EXE。")
                .size(12.0)
                .color(p.text_secondary),
        );
        return;
    }
    let selected_game = app.config.selected_game.clone().unwrap_or_default();
    let clicked = if app.detected_games.len() > 4 {
        egui::ScrollArea::vertical()
            .id_salt("settings_detected_games")
            .max_height(DETECTED_LIST_SCROLL_HEIGHT)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                detected_games_rows(ui, &app.detected_games, &selected_game)
            })
            .inner
    } else {
        detected_games_rows(ui, &app.detected_games, &selected_game)
    };
    if let Some((exe_name, display_name, competitive)) = clicked {
        apply_detected_selection(app, &exe_name, &display_name, competitive);
    }
}

fn detected_games_rows(
    ui: &mut egui::Ui,
    games: &[DetectedGame],
    selected_game: &str,
) -> Option<(String, String, bool)> {
    let mut clicked = None;
    for (index, game) in games.iter().enumerate() {
        let selected = selection_matches_detected(selected_game, game);
        if detected_game_row(ui, game, selected) && !selected {
            let competitive = KNOWN_GAMES
                .iter()
                .any(|preset| preset.is_competitive && preset.matches_exe(&game.exe_name));
            clicked = Some((
                game.exe_name.clone(),
                game.display_name.clone(),
                competitive,
            ));
        }
        if index + 1 < games.len() {
            ui.add_space(6.0);
        }
    }
    clicked
}

fn detected_game_row(ui: &mut egui::Ui, game: &DetectedGame, selected: bool) -> bool {
    let p = theme::current(ui.ctx());
    let width = ui.available_width();
    let frame = egui::Frame::none()
        .fill(if selected { p.accent_bg } else { p.card_bg })
        .stroke(egui::Stroke::new(
            1.0_f32,
            if selected { p.accent } else { p.divider },
        ))
        .rounding(egui::Rounding::same(8.0))
        .inner_margin(egui::Margin::same(8.0))
        .show(ui, |ui| {
            ui.set_min_width((width - 16.0).max(60.0));
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(&game.display_name)
                        .size(13.0)
                        .strong()
                        .color(p.text_primary),
                );
                widgets::status_badge(ui, game.source, p.accent_text);
                if selected {
                    widgets::status_badge(ui, "已选择", p.accent_text);
                }
            });
            let path_text = game.exe_path.display().to_string();
            ui.add(
                egui::Label::new(egui::RichText::new(&path_text).size(12.0).color(p.text_dim))
                    .truncate(),
            )
            .on_hover_text(path_text);
        });
    let response = ui.interact(
        frame.response.rect,
        ui.make_persistent_id(("settings_detected_game", &game.id, &game.exe_path)),
        egui::Sense::click(),
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn apply_detected_selection(
    app: &mut GameAcceleratorApp,
    exe_name: &str,
    display_name: &str,
    competitive: bool,
) {
    if competitive {
        app.config.select_competitive_game(exe_name);
    } else {
        app.config.select_game(exe_name);
    }
    app.save_config();
    if save_accepted(app) {
        app.settings_status = Some(format!("✓ 已选择 {}", display_name));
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

fn profile_row_description(override_value: Option<bool>, global: bool) -> String {
    let label = |value: bool| if value { "开启" } else { "关闭" };
    match override_value {
        Some(value) => format!("当前游戏：{}（全局默认：{}）", label(value), label(global)),
        None => format!("跟随全局默认：{}", label(global)),
    }
}

fn game_profile_section(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let selected_game = app.config.selected_game.clone().unwrap_or_default();
    let key = crate::config::AppConfig::profile_key_for_game(&selected_game);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new("当前游戏配置")
                .size(13.0)
                .strong()
                .color(p.text_primary),
        );
        match &key {
            Some(key) => {
                widgets::status_badge(
                    ui,
                    crate::app::game_display_name(&selected_game),
                    p.accent_text,
                );
                widgets::status_badge(ui, key, p.text_secondary);
                if app.config.has_custom_profile(&selected_game) {
                    widgets::status_badge(ui, "已自定义", p.accent_text);
                } else {
                    widgets::status_badge(ui, "跟随全局默认", p.text_secondary);
                }
            }
            None => {
                widgets::status_badge(ui, "尚未选择游戏", p.text_secondary);
            }
        }
    });
    if key.is_none() {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("请先选择或填写游戏；「关闭后台进程」始终为全局设置。")
                .size(12.0)
                .color(p.text_primary),
        );
        return;
    }

    let profile = app
        .config
        .profile_for_selected()
        .cloned()
        .unwrap_or_default();
    let customized = !profile.is_empty();
    ui.add_space(3.0);
    ui.label(
        egui::RichText::new("以下选项仅对当前游戏生效，未自定义项跟随全局默认。")
            .size(12.0)
            .color(p.text_primary),
    );
    ui.add_space(6.0);

    let mut profile_changed = false;
    let high_perf = app.config.effective_high_perf_power();
    let game_mode = app.config.effective_game_mode();
    let high_priority = app.config.effective_high_priority();

    if widgets::toggle_row(
        ui,
        "高性能电源计划",
        &profile_row_description(
            profile.enable_high_perf_power,
            app.config.enable_high_perf_power,
        ),
        high_perf,
    ) {
        app.config.set_profile_override(
            &selected_game,
            ProfileField::HighPerfPower,
            Some(!high_perf),
        );
        profile_changed = true;
    }
    row_separator(ui);
    if widgets::toggle_row(
        ui,
        "Windows 游戏模式",
        &profile_row_description(profile.enable_game_mode, app.config.enable_game_mode),
        game_mode,
    ) {
        app.config
            .set_profile_override(&selected_game, ProfileField::GameMode, Some(!game_mode));
        profile_changed = true;
    }
    row_separator(ui);
    if widgets::toggle_row(
        ui,
        "目标游戏优先级",
        &profile_row_description(profile.set_high_priority, app.config.set_high_priority),
        high_priority,
    ) {
        app.config.set_profile_override(
            &selected_game,
            ProfileField::HighPriority,
            Some(!high_priority),
        );
        profile_changed = true;
    }

    ui.add_space(10.0);
    if customized
        && ui
            .add(theme::secondary_button(ui, "恢复跟随全局默认"))
            .clicked()
    {
        app.config.clear_profile(&selected_game);
        profile_changed = true;
    }

    if profile_changed {
        app.save_config();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_cache_tracks_invalid_entries_and_whitelist_edits() {
        let mut config = crate::config::AppConfig::default();
        config.blacklist.clear();
        config
            .blacklist
            .extend(["custom-app.exe".to_string(), "system".to_string()]);
        config.whitelist.clear();
        let mut cache = SettingsCache::default();
        cache.refresh_lists(&config, 0);
        assert_eq!(cache.invalid_count, 1);
        assert_eq!(cache.user_count, 0);
        config.whitelist.insert("CUSTOM-APP.EXE".to_owned());
        cache.refresh_lists(&config, 1);
        assert_eq!(cache.invalid_count, 2);
        assert_eq!(cache.user_count, 1);
        assert_eq!(cache.blacklist[0].0, "custom-app.exe");
    }

    #[test]
    fn whitelist_entries_place_user_items_before_read_only_defaults() {
        let defaults = default_whitelist_names();
        let mut whitelist = HashSet::new();
        whitelist.insert("System".to_string());
        whitelist.insert("svchost.exe".to_string());
        whitelist.insert("custom-tool.exe".to_string());

        let entries = sorted_whitelist_entries(&whitelist, &defaults);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "custom-tool.exe");
        assert!(!entries[0].is_default);
        assert!(entries[1].is_default);
        assert!(entries[2].is_default);
    }

    #[test]
    fn formats_gpu_memory_and_driver_summary() {
        assert_eq!(format_vram(8192), "8 GB");
        assert_eq!(format_vram(1536), "1.5 GB");
        assert_eq!(format_vram(512), "512 MB");
        assert_eq!(
            driver_summary("31.0.15.3699", "10-12-2023"),
            "驱动 31.0.15.3699，日期 10-12-2023"
        );
        assert_eq!(driver_summary("31.0.15.3699", ""), "驱动 31.0.15.3699");
        assert_eq!(driver_summary("", "10-12-2023"), "驱动日期 10-12-2023");
        assert_eq!(driver_summary("", " "), "");
    }

    #[test]
    fn detected_selection_matches_exe_name_or_full_path() {
        let game = DetectedGame {
            id: "custom-game".to_string(),
            display_name: "Custom Game".to_string(),
            exe_name: "CustomGame.exe".to_string(),
            exe_path: std::path::PathBuf::from(r"D:\Games\Custom Game\CustomGame.exe"),
            source: "Steam",
            is_competitive: false,
        };
        assert!(selection_matches_detected("customgame.exe", &game));
        assert!(selection_matches_detected(
            r"d:/games/custom game/customgame.exe",
            &game
        ));
        assert!(!selection_matches_detected("other.exe", &game));
        assert!(!selection_matches_detected("", &game));
    }
}
