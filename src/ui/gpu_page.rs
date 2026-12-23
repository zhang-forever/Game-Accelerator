use super::{theme, widgets};
use crate::app::{ActionTarget, GameAcceleratorApp};
use crate::core::gpu_manager::{self, GpuBatchSummary, GpuPreferenceState};
use crate::monitor::SystemStats;
use std::collections::HashSet;
use std::time::{Duration, Instant};

use std::sync::Arc;

#[derive(Default)]
pub struct GpuCache {
    snapshot: Arc<GpuPageCache>,
    worker: Option<std::thread::JoinHandle<GpuPageCache>>,
    input: String,
    changed_at: Option<Instant>,
}

#[derive(Default)]
struct GpuPageCache {
    generation: u64,
    updated: Option<Instant>,
    manual_path: String,
    detected_states: Vec<Result<GpuPreferenceState, String>>,
    manual_state: Option<Result<GpuPreferenceState, String>>,
    manual_validation: Option<Result<(), String>>,
    backup_paths: HashSet<String>,
    last_batch: Option<GpuBatchSummary>,
    pending_paths: Vec<String>,
}

impl GpuCache {
    pub(crate) fn ready(&self) -> bool {
        self.snapshot.updated.is_some()
    }
}

#[derive(Clone, Default)]
struct GpuDialogs {
    apply_all_paths: Option<Vec<String>>,
    undo_batch: Option<GpuBatchSummary>,
}

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    let snap = app.stats.lock().clone();
    let cache = page_cache(app, ui.ctx());
    let dialog_id = egui::Id::new("gpu_page_dialogs");
    let mut dialogs = ui.data(|data| data.get_temp::<GpuDialogs>(dialog_id).unwrap_or_default());

    egui::ScrollArea::vertical()
        .id_salt("gpu_preferences")
        .show(ui, |ui| {
            if app.action_busy {
                ui.horizontal(|ui| {
                    widgets::activity_orb(ui, p.accent, true, 18.0);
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
                ui.label(
                    egui::RichText::new("自动识别本机显卡，并为游戏设置高性能显卡。")
                        .size(12.0)
                        .color(p.text_primary),
                );
                ui.add_space(10.0);

                if !snap.gpu_detected && snap.hardware_gpus.is_empty() && snap.gpu_name.is_empty() {
                    ui.label(
                        egui::RichText::new("未检测到显卡")
                            .size(18.0)
                            .color(p.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("CPU 与内存监控仍可使用。")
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
                    let hardware_driver = snap
                        .hardware_gpus
                        .iter()
                        .find(|gpu| gpu.is_primary)
                        .map(|gpu| gpu.driver_version.trim())
                        .filter(|version| !version.is_empty());
                    let driver = if snap.gpu_driver.trim().is_empty() {
                        hardware_driver.unwrap_or("")
                    } else {
                        snap.gpu_driver.trim()
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "驱动版本  {}",
                            if driver.is_empty() {
                                "暂无信息"
                            } else {
                                driver
                            }
                        ))
                        .size(12.0)
                        .color(p.text_secondary),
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
                    if !snap.hardware_gpus.is_empty() {
                        ui.add_space(14.0);
                        detected_adapters_list(ui, &snap);
                    }
                }
            });

            ui.add_space(14.0);
            detected_games_card(app, ui, &cache, &mut dialogs);

            ui.add_space(14.0);
            theme::card_frame(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                widgets::section_header(ui, "手动指定其他游戏 EXE");
                ui.label(
                    egui::RichText::new("指定其他游戏使用高性能显卡，设置后需重新启动游戏生效。")
                        .size(12.0)
                        .color(p.text_primary),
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
                        Some(game.clone())
                    };
                }
                let validation = if cache.manual_path == game {
                    cache.manual_validation.as_ref()
                } else {
                    if !game.trim().is_empty() {
                        ui.label("正在检查路径…");
                    }
                    None
                };
                if let Some(result) = validation {
                    ui.add_space(4.0);
                    match result {
                        Ok(()) => {
                            ui.label(
                                egui::RichText::new("✓ 路径有效")
                                    .size(12.0)
                                    .color(p.success),
                            );
                        }
                        Err(error) => {
                            ui.label(
                                egui::RichText::new(format!("⚠ {error}"))
                                    .size(12.0)
                                    .color(p.danger),
                            );
                        }
                    }
                }
                ui.add_space(8.0);
                let manual_state = if cache.manual_path == game {
                    cache.manual_state.as_ref()
                } else {
                    None
                };
                if let Some(state) = manual_state {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("当前状态")
                                .size(12.0)
                                .color(p.text_secondary),
                        );
                        preference_badge(ui, state);
                    });
                }
                ui.add_space(16.0);

                let busy = is_busy(app);
                let can_set = !busy && matches!(validation, Some(Ok(())));
                let manual_restorable = cache.manual_path == game
                    && cache.manual_state.as_ref().is_some_and(is_high_perf_state)
                    && cache
                        .backup_paths
                        .contains(&gpu_manager::normalize_gpu_path(&game));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(can_set, theme::primary_button(ui, "设为高性能显卡"))
                        .clicked()
                    {
                        let game = app.config.gpu_game_exe_path.clone().unwrap_or_default();
                        app.save_config();
                        app.start_action(ActionTarget::Gpu, move || {
                            gpu_manager::force_discrete_gpu_for_game(&game)
                        });
                    }
                    if manual_restorable
                        && ui
                            .add_enabled(!busy, theme::secondary_button(ui, "恢复原设置"))
                            .on_hover_text("撤销为此游戏设置的高性能显卡偏好，恢复原始注册表值")
                            .clicked()
                    {
                        let path = app.config.gpu_game_exe_path.clone().unwrap_or_default();
                        app.start_action(ActionTarget::Gpu, move || {
                            gpu_manager::restore_game_gpu_preference(&path)
                        });
                    }
                });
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
                    egui::RichText::new("可在 NVIDIA 控制面板中按游戏调整电源管理模式。")
                        .size(12.0)
                        .color(p.text_primary),
                );
            });
            ui.add_space(4.0);
        });

    show_dialogs(app, ui.ctx(), &mut dialogs);
    ui.data_mut(|data| data.insert_temp(dialog_id, dialogs));
}

fn page_cache(app: &mut GameAcceleratorApp, ctx: &egui::Context) -> Arc<GpuPageCache> {
    let generation = app.game_scan_generation;
    let input = app.config.gpu_game_exe_path.as_deref().unwrap_or_default();
    let cache = &mut app.gpu_cache;
    if cache.input != input {
        cache.input = input.to_owned();
        cache.changed_at = Some(Instant::now());
    }
    if cache
        .worker
        .as_ref()
        .is_some_and(|worker| worker.is_finished())
    {
        match cache.worker.take().unwrap().join() {
            Ok(snapshot) if snapshot.generation == generation && snapshot.manual_path == input => {
                cache.snapshot = Arc::new(snapshot);
            }
            Ok(_) => {}
            Err(_) => app.gpu_status = Some("⚠ 读取显卡偏好的任务已中断".into()),
        }
    }
    if cache.ready() && (app.game_scan_busy || cache.snapshot.generation != generation) {
        cache.snapshot = Arc::default();
    }
    let snapshot = &cache.snapshot;
    let fresh = snapshot.manual_path == input
        && snapshot
            .updated
            .is_some_and(|at| at.elapsed() < Duration::from_secs(15));
    if !app.action_busy && !app.game_scan_busy && cache.worker.is_none() && !fresh {
        let delay = Duration::from_millis(250);
        if let Some(remaining) = cache
            .changed_at
            .and_then(|at| delay.checked_sub(at.elapsed()))
        {
            ctx.request_repaint_after(remaining);
        } else {
            let paths = app
                .detected_games
                .iter()
                .map(|g| g.exe_path.display().to_string())
                .collect();
            let manual = input.to_owned();
            let ctx = ctx.clone();
            cache.worker = Some(std::thread::spawn(move || {
                let snapshot = load_snapshot(generation, paths, manual);
                ctx.request_repaint();
                snapshot
            }));
        }
    }
    Arc::clone(snapshot)
}

fn load_snapshot(generation: u64, mut paths: Vec<String>, manual_path: String) -> GpuPageCache {
    let manual_validation = (!manual_path.trim().is_empty()).then(|| {
        paths.push(manual_path.clone());
        gpu_manager::validate_game_exe_path(&manual_path).map(|_| ())
    });
    let mut detected_states = gpu_manager::read_gpu_preferences(&paths);
    let manual_state = if manual_validation.is_some() {
        detected_states.pop()
    } else {
        None
    };
    let pending_paths = paths
        .into_iter()
        .zip(&detected_states)
        .filter(|(_, state)| state.is_ok() && !is_high_perf_state(state))
        .map(|(path, _)| path)
        .collect();
    let (backup_paths, last_batch) = gpu_manager::gpu_undo_snapshot();
    GpuPageCache {
        generation,
        updated: Some(Instant::now()),
        manual_path,
        detected_states,
        manual_state,
        manual_validation,
        backup_paths,
        last_batch,
        pending_paths,
    }
}

fn is_busy(app: &GameAcceleratorApp) -> bool {
    app.action_busy
        || app.is_boosting
        || app.is_restoring
        || app.game_scan_busy
        || app.process_refresh_busy
}

fn detected_games_card(
    app: &mut GameAcceleratorApp,
    ui: &mut egui::Ui,
    cache: &GpuPageCache,
    dialogs: &mut GpuDialogs,
) {
    let p = theme::current(ui.ctx());
    let busy = is_busy(app) || cache.updated.is_none();
    let has_pending = !cache.pending_paths.is_empty();

    let mut rescan = false;
    let mut apply_one: Option<usize> = None;
    let mut restore_one: Option<usize> = None;

    theme::card_frame(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new("已扫描到的本机游戏（独立显卡首选项）")
                    .size(15.0)
                    .strong()
                    .color(p.text_primary),
            );
            widgets::status_badge(
                ui,
                &format!("{} 个", app.detected_games.len()),
                p.accent_text,
            );
            if ui.available_width() < 355.0 {
                ui.end_row();
            }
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
                    .on_hover_text("为所有尚未设为高性能的游戏选择 Windows 高性能显卡")
                    .clicked()
                {
                    dialogs.apply_all_paths = Some(cache.pending_paths.clone());
                }
                if let Some(summary) = &cache.last_batch {
                    let undo_button = theme::secondary_button(ui, "撤销上次批量")
                        .min_size(egui::vec2(108.0, 30.0));
                    if ui
                        .add_enabled(!busy, undo_button)
                        .on_hover_text("查看并撤销上次批量设置的原始 GPU 偏好")
                        .clicked()
                    {
                        dialogs.undo_batch = Some(summary.clone());
                    }
                }
            });
        });
        ui.add_space(10.0);

        if app.game_scan_busy {
            ui.horizontal(|ui| {
                widgets::activity_orb(ui, p.accent, true, 18.0);
                ui.label(
                    egui::RichText::new("正在扫描本机游戏目录…")
                        .size(12.0)
                        .color(p.text_secondary),
                );
            });
        } else if cache.updated.is_none() {
            ui.label("正在读取显卡偏好…");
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
                let state = cache.detected_states.get(index);
                let high_perf = state.is_some_and(is_high_perf_state);
                let path_text = game.exe_path.display().to_string();
                let normalized = gpu_manager::normalize_gpu_path(&path_text);
                let has_backup = cache.backup_paths.contains(&normalized);
                ui.horizontal(|ui| {
                    let right_width = 236.0;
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
                                            .size(13.0)
                                            .strong()
                                            .color(p.text_primary),
                                    )
                                    .truncate(),
                                );
                                widgets::status_badge(ui, game.source, p.accent_text);
                            });
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&path_text).size(12.0).color(p.text_dim),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&path_text);
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if high_perf && has_backup {
                            let button = theme::secondary_button(ui, "恢复原设置")
                                .min_size(egui::vec2(96.0, 30.0));
                            if ui
                                .add_enabled(!busy, button)
                                .on_hover_text("撤销为此游戏设置的高性能显卡偏好，恢复原始注册表值")
                                .clicked()
                            {
                                restore_one = Some(index);
                            }
                        } else if !high_perf {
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
                        if let Some(state) = state {
                            preference_badge(ui, state);
                        }
                    });
                });
                if index + 1 < app.detected_games.len() {
                    ui.add_space(8.0);
                }
            }
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new("设置后需重新启动游戏生效。")
                    .size(12.0)
                    .color(p.text_primary),
            );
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
    if let Some(index) = restore_one {
        if let Some(path) = app
            .detected_games
            .get(index)
            .map(|game| game.exe_path.display().to_string())
        {
            app.start_action(ActionTarget::Gpu, move || {
                gpu_manager::restore_game_gpu_preference(&path)
            });
        }
    }
}

fn show_dialogs(app: &mut GameAcceleratorApp, ctx: &egui::Context, dialogs: &mut GpuDialogs) {
    let p = theme::current(ctx);
    if let Some(paths) = dialogs.apply_all_paths.clone() {
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("确认批量设置高性能显卡")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                widgets::notice(
                    ui,
                    &format!(
                        "将为以下 {} 个游戏设置 Windows 高性能显卡首选项，设置后需重新启动游戏生效。已设高性能的游戏不会重复设置。",
                        paths.len()
                    ),
                    p.warning,
                );
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for path in &paths {
                            ui.label(
                                egui::RichText::new(path).size(12.0).color(p.text_secondary),
                            );
                        }
                    });
                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    confirm = ui
                        .add_enabled(!is_busy(app), theme::primary_button(ui, "确认设置"))
                        .clicked();
                    cancel = ui.add(theme::secondary_button(ui, "取消")).clicked();
                });
            });
        if confirm && !is_busy(app) {
            let paths_to_apply = paths;
            app.start_action(ActionTarget::Gpu, move || {
                gpu_manager::force_discrete_gpu_for_games(&paths_to_apply)
            });
            dialogs.apply_all_paths = None;
        } else if cancel || !open {
            dialogs.apply_all_paths = None;
        }
    }

    if let Some(summary) = dialogs.undo_batch.clone() {
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("确认撤销批量设置")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                widgets::notice(
                    ui,
                    &format!(
                        "将撤销上次批量设置，恢复以下 {} 个游戏的原始 GPU 偏好；已被其他程序修改的游戏会被跳过，不会覆盖当前设置。",
                        summary.count
                    ),
                    p.warning,
                );
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for path in &summary.paths {
                            ui.label(
                                egui::RichText::new(path).size(12.0).color(p.text_secondary),
                            );
                        }
                    });
                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    confirm = ui
                        .add_enabled(!is_busy(app), theme::primary_button(ui, "确认撤销"))
                        .clicked();
                    cancel = ui.add(theme::secondary_button(ui, "取消")).clicked();
                });
            });
        if confirm && !is_busy(app) {
            app.start_action(ActionTarget::Gpu, gpu_manager::undo_last_gpu_batch);
            dialogs.undo_batch = None;
        } else if cancel || !open {
            dialogs.undo_batch = None;
        }
    }
}

fn is_high_perf_state(state: &Result<GpuPreferenceState, String>) -> bool {
    matches!(state, Ok(GpuPreferenceState::HighPerformance))
}

fn preference_badge(ui: &mut egui::Ui, state: &Result<GpuPreferenceState, String>) {
    let p = theme::current(ui.ctx());
    match state {
        Ok(GpuPreferenceState::HighPerformance) => configured_badge(ui, p.success),
        Ok(GpuPreferenceState::PowerSaving) => {
            widgets::status_badge(ui, GpuPreferenceState::PowerSaving.label(), p.warning);
        }
        Ok(GpuPreferenceState::WindowsDefault) => {
            widgets::status_badge(
                ui,
                GpuPreferenceState::WindowsDefault.label(),
                p.text_secondary,
            );
        }
        Ok(GpuPreferenceState::Custom) => {
            widgets::status_badge(ui, GpuPreferenceState::Custom.label(), p.accent_text);
        }
        Ok(GpuPreferenceState::UnsupportedType) => {
            widgets::status_badge(ui, GpuPreferenceState::UnsupportedType.label(), p.danger);
        }
        Err(_) => {
            widgets::status_badge(ui, "读取失败", p.danger);
        }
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
                    ui.label(egui::RichText::new("已设高性能").size(12.0).color(color));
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

fn detected_adapters_list(ui: &mut egui::Ui, snap: &SystemStats) {
    let p = theme::current(ui.ctx());
    let gpus = &snap.hardware_gpus;
    if gpus.is_empty() {
        return;
    }
    if gpus.len() > 1 {
        ui.label(
            egui::RichText::new(format!("检测到 {} 块显卡", gpus.len()))
                .size(13.0)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(4.0);
    }
    let any_primary = gpus.iter().any(|gpu| gpu.is_primary);
    for (index, gpu) in gpus.iter().enumerate() {
        if index > 0 {
            ui.add_space(4.0);
        }
        let monitored = if any_primary {
            gpu.is_primary
        } else {
            gpu.name == snap.gpu_name
        };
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
            if monitored {
                widgets::status_badge(ui, "当前监控", p.accent_text);
            }
            let mut details = vec![format!("专用显存 {}", format_vram(gpu.dedicated_vram_mb))];
            let version = gpu.driver_version.trim();
            if !version.is_empty() {
                details.push(format!("驱动 {version}"));
            }
            ui.label(
                egui::RichText::new(details.join(" · "))
                    .size(12.0)
                    .color(p.text_secondary),
            );
        });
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
