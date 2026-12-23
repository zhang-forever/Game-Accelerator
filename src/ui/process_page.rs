use super::{theme, widgets};
use crate::app::{GameAcceleratorApp, ProcessInfo, ProcessSort, ProcessView};
use crate::core::process_category::{self, Category};
use crate::core::process_manager::{
    is_protected_process, matches_process_name, normalize_exe_name,
};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

/// Memory threshold below which the advanced list may hide small processes.
const SMALL_PROCESS_MB: u64 = 50;
const PROCESS_LIST_LIMIT: usize = 200;
const TABLE_ROW_HEIGHT: f32 = 40.0;
const CHILD_ROW_HEIGHT: f32 = 34.0;
const TABLE_ROW_PADDING: f32 = 8.0;
const TABLE_ROW_MARGIN_Y: f32 = 4.0;
const TABLE_ROW_TOTAL_HEIGHT: f32 = TABLE_ROW_HEIGHT + TABLE_ROW_MARGIN_Y * 2.0;
const NAME_MIN_WIDTH: f32 = 104.0;
const STATUS_BADGE_INSET: f32 = 8.0;
/// The action column keeps enough width for "位置", "清理名单" and "结束"
/// buttons on one row so they never overlap the status badge.
const ACTIONS_MIN_WIDTH: f32 = 166.0;
const SELECTION_COLUMN_WIDTH: f32 = 30.0;
const FLAT_FIXED_COLUMNS: [f32; 6] = [50.0, 48.0, 56.0, 74.0, 74.0, 172.0];

#[derive(Clone, Copy, Default)]
struct ProcessCloseFlags {
    can_close: bool,
    hard_protected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ProcessKey {
    pid: u32,
    start_time: u64,
}

impl ProcessKey {
    fn from_process(process: &ProcessInfo) -> Self {
        Self {
            pid: process.pid,
            start_time: process.start_time,
        }
    }
}

#[derive(Clone, Copy)]
enum BulkAction {
    Close,
    AddToBlacklist,
    AddToWhitelist,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListAddSummary {
    pub added: usize,
    pub already_listed: usize,
    pub conflicts_removed: usize,
    pub invalid: usize,
    pub protected_skipped: usize,
}

/// Cached derived process views keyed by list/config versions and controls.
#[derive(Default)]
pub struct ProcessCache {
    tree_key: Option<TreeCacheKey>,
    tree_groups: Vec<ProcessGroup>,
    tree_matching_count: usize,
    tree_total_groups: usize,
    flat_key: Option<FlatCacheKey>,
    flat_indices: Vec<usize>,
    flat_matching_count: usize,
    category_key: Option<(u64, u64)>,
    categories: Vec<CachedCategory>,
    close_flags_key: Option<(u64, u64)>,
    close_flags: Vec<ProcessCloseFlags>,
    selection_version: Option<u64>,
    selected: HashSet<ProcessKey>,
    show_all_processes: bool,
}

#[derive(PartialEq, Eq)]
struct TreeCacheKey {
    process_list_version: u64,
    config_lists_version: u64,
    sort: ProcessSort,
    hide_small: bool,
    filter: String,
}

#[derive(PartialEq, Eq)]
struct FlatCacheKey {
    process_list_version: u64,
    config_lists_version: u64,
    sort: ProcessSort,
    hide_small: bool,
    filter: String,
}

struct CachedCategory {
    category: Category,
    process_count: usize,
    total_memory_mb: u64,
    process_names: Vec<String>,
    closeable_count: usize,
    top_process_names: Vec<String>,
}

fn compute_process_close_flags(
    processes: &[ProcessInfo],
    whitelist: &HashSet<String>,
) -> Vec<ProcessCloseFlags> {
    let normalized_whitelist: HashSet<String> = whitelist
        .iter()
        .map(|entry| normalize_exe_name(entry))
        .collect();
    let self_pid = std::process::id();
    processes
        .iter()
        .map(|process| {
            let hard_protected = is_protected_process(&process.name);
            let can_close = !process.is_protected
                && process.pid != 0
                && process.pid != self_pid
                && !hard_protected
                && !normalized_whitelist.contains(&normalize_exe_name(&process.name));
            ProcessCloseFlags {
                can_close,
                hard_protected,
            }
        })
        .collect()
}

fn update_process_close_flags(app: &mut GameAcceleratorApp) {
    let key = (app.process_list_version, app.config_lists_version);
    if app.process_cache.close_flags_key == Some(key) {
        return;
    }
    app.process_cache.close_flags =
        compute_process_close_flags(&app.process_list, &app.config.whitelist);
    app.process_cache.close_flags_key = Some(key);
}

fn prune_selection(
    selected: &mut HashSet<ProcessKey>,
    processes: &[ProcessInfo],
    close_flags: &[ProcessCloseFlags],
) {
    if selected.is_empty() {
        return;
    }
    let valid: HashSet<ProcessKey> = processes
        .iter()
        .enumerate()
        .filter(|(index, _)| close_flags.get(*index).is_some_and(|flags| flags.can_close))
        .map(|(_, process)| ProcessKey::from_process(process))
        .collect();
    selected.retain(|key| valid.contains(key));
}

fn sync_selection(app: &mut GameAcceleratorApp) {
    let list_version = app.process_list_version;
    if app.process_cache.selection_version != Some(list_version) {
        app.process_cache.selected.clear();
        app.process_cache.selection_version = Some(list_version);
    }
    prune_selection(
        &mut app.process_cache.selected,
        &app.process_list,
        &app.process_cache.close_flags,
    );
}

/// Add normalized names to a config list while removing conflicting entries
/// from the opposite list. Returns per-name outcome counts for status messages.
pub(crate) fn add_names_to_list(
    target: &mut HashSet<String>,
    conflicting: &mut HashSet<String>,
    raw_names: &[String],
) -> ListAddSummary {
    let mut summary = ListAddSummary::default();
    for raw in raw_names {
        let name = normalize_exe_name(raw);
        if name.is_empty() {
            summary.invalid += 1;
            continue;
        }
        if matches_process_name(&name, target) {
            summary.already_listed += 1;
            continue;
        }
        let before = conflicting.len();
        conflicting.retain(|entry| normalize_exe_name(entry) != name);
        summary.conflicts_removed += before - conflicting.len();
        target.insert(name);
        summary.added += 1;
    }
    summary
}

pub fn show(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    ui.horizontal(|ui| {
        for (view, label) in [
            (ProcessView::Categories, "分类概览"),
            (ProcessView::Tree, "进程树"),
            (ProcessView::List, "进程列表"),
        ] {
            let selected = app.process_view == view;
            if ui.add(view_button(ui, label, selected)).clicked() && !selected {
                app.process_view = view;
            }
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

    update_process_close_flags(app);
    sync_selection(app);
    match app.process_view {
        ProcessView::Categories => show_categories(app, ui),
        ProcessView::Tree => show_tree(app, ui),
        ProcessView::List => show_advanced(app, ui),
    }
    show_close_confirmation(app, ui);
}

fn update_category_cache(app: &mut GameAcceleratorApp) {
    let key = (app.process_list_version, app.config_lists_version);
    if app.process_cache.category_key == Some(key) {
        return;
    }
    app.process_cache.categories =
        process_category::group_processes(&app.process_list, &app.config)
            .into_iter()
            .map(|group| CachedCategory {
                category: group.category,
                process_count: group.process_count,
                total_memory_mb: group.total_memory_mb,
                process_names: group.process_names,
                closeable_count: group.closeable_count,
                top_process_names: group.top_process_names,
            })
            .collect();
    app.process_cache.category_key = Some(key);
}

fn show_categories(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    update_category_cache(app);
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
                    app.process_cache.categories.len(),
                    app.process_list.len()
                ))
                .size(12.0)
                .color(p.text_secondary),
            );
        });
    });
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new("关闭前会先确认程序名单，请先保存工作。")
            .size(13.0)
            .color(p.text_primary),
    );
    ui.add_space(14.0);

    egui::ScrollArea::vertical()
        .id_salt("process_categories")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for group in &app.process_cache.categories {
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
                                            .color(p.text_primary),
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
                                            .size(12.0)
                                            .color(p.text_secondary),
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

/// Processes grouped by executable basename for the tree view.
#[derive(Clone, Debug)]
struct ProcessGroup {
    key: String,
    display_name: String,
    count: usize,
    total_cpu: f32,
    total_memory_mb: u64,
    total_disk_kib_s: f32,
    exe_path: Option<PathBuf>,
    has_protected: bool,
    hard_protected: bool,
    is_whitelisted: bool,
    is_blacklisted: bool,
    closeable_count: usize,
    processes: Vec<ProcessInfo>,
    closeable: Vec<bool>,
}

fn build_process_groups(
    processes: &[ProcessInfo],
    config: &crate::config::AppConfig,
    sort: ProcessSort,
) -> Vec<ProcessGroup> {
    let mut map: BTreeMap<String, ProcessGroup> = BTreeMap::new();
    for process in processes {
        let key = normalize_exe_name(&process.name);
        let group = map.entry(key.clone()).or_insert_with(|| ProcessGroup {
            key,
            display_name: process.name.clone(),
            count: 0,
            total_cpu: 0.0,
            total_memory_mb: 0,
            total_disk_kib_s: 0.0,
            exe_path: None,
            has_protected: false,
            hard_protected: is_protected_process(&process.name),
            is_whitelisted: false,
            is_blacklisted: false,
            closeable_count: 0,
            processes: Vec::new(),
            closeable: Vec::new(),
        });
        group.count += 1;
        group.total_cpu += process.cpu_usage;
        group.total_memory_mb = group.total_memory_mb.saturating_add(process.memory_mb);
        group.total_disk_kib_s += process.disk_read_kib_s + process.disk_write_kib_s;
        if group.exe_path.is_none() {
            group.exe_path = process.exe_path.clone();
        }
        group.has_protected |= process.is_protected;
        group.is_whitelisted |= process.is_whitelisted;
        group.is_blacklisted |= process.is_blacklisted;
        group.processes.push(process.clone());
    }
    let mut groups: Vec<ProcessGroup> = map.into_values().collect();
    for group in &mut groups {
        group.processes.sort_by(|a, b| {
            b.memory_mb
                .cmp(&a.memory_mb)
                .then_with(|| a.pid.cmp(&b.pid))
        });
        group.closeable = group
            .processes
            .iter()
            .map(|process| process.can_close(config))
            .collect();
        group.closeable_count = group
            .closeable
            .iter()
            .filter(|&&can_close| can_close)
            .count();
    }
    sort_process_groups(&mut groups, sort);
    groups
}

/// Finite metric helper so `f32::total_cmp` never sees NaN or infinities.
fn finite_metric(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

fn sort_process_groups(groups: &mut [ProcessGroup], sort: ProcessSort) {
    match sort {
        ProcessSort::MemoryDesc => groups.sort_by(|a, b| {
            b.total_memory_mb
                .cmp(&a.total_memory_mb)
                .then_with(|| a.key.cmp(&b.key))
        }),
        ProcessSort::CpuDesc => groups.sort_by(|a, b| {
            finite_metric(b.total_cpu)
                .total_cmp(&finite_metric(a.total_cpu))
                .then_with(|| a.key.cmp(&b.key))
        }),
        ProcessSort::DiskDesc => groups.sort_by(|a, b| {
            finite_metric(b.total_disk_kib_s)
                .total_cmp(&finite_metric(a.total_disk_kib_s))
                .then_with(|| a.key.cmp(&b.key))
        }),
        ProcessSort::NameAsc => groups.sort_by(|a, b| {
            a.display_name
                .to_lowercase()
                .cmp(&b.display_name.to_lowercase())
                .then_with(|| a.key.cmp(&b.key))
        }),
    }
}

fn tree_group_matches(group: &ProcessGroup, filter: &str, hide_small: bool) -> bool {
    let matches_filter = filter.is_empty() || group.display_name.to_lowercase().contains(filter);
    let matches_size = !hide_small || group.total_memory_mb >= SMALL_PROCESS_MB;
    matches_filter && matches_size
}

/// Compact disk throughput label shared by the tree rows and flat list.
pub fn format_rate_kib(kib_per_s: f32) -> String {
    let value = if kib_per_s.is_finite() {
        kib_per_s.max(0.0)
    } else {
        0.0
    };
    if value >= 1024.0 {
        format!("{:.1} MB/s", value / 1024.0)
    } else if value >= 100.0 {
        format!("{value:.0} KB/s")
    } else {
        format!("{value:.1} KB/s")
    }
}

/// Renders the search and sort controls. Returns true when any control changed
/// during this frame.
fn show_table_controls(
    app: &mut GameAcceleratorApp,
    ui: &mut egui::Ui,
    summary: &str,
    search_hint: &str,
) -> bool {
    let p = theme::current(ui.ctx());
    let changed = theme::card_frame(ui)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut changed = false;
            ui.horizontal(|ui| {
                let search_width = (ui.available_width() - 174.0).max(160.0);
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut app.process_filter)
                            .font(egui::FontId::proportional(14.0))
                            .hint_text(search_hint)
                            .desired_width(search_width),
                    )
                    .changed();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(summary)
                            .size(12.0)
                            .color(p.text_secondary),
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
                for (sort, label) in [
                    (ProcessSort::MemoryDesc, "内存 ↓"),
                    (ProcessSort::CpuDesc, "CPU ↓"),
                    (ProcessSort::DiskDesc, "磁盘 ↓"),
                    (ProcessSort::NameAsc, "名称 A-Z"),
                ] {
                    if sort_button(ui, app, sort, label) {
                        changed = true;
                    }
                }
                ui.add_space(8.0);
                changed |= ui
                    .checkbox(
                        &mut app.process_hide_small,
                        egui::RichText::new(format!("隐藏小进程（< {} MB）", SMALL_PROCESS_MB))
                            .size(12.0)
                            .color(p.text_secondary),
                    )
                    .on_hover_text("仅隐藏列表中内存占用不足 50 MB 的进程，不会关闭它们。")
                    .changed();
            });
            changed
        })
        .inner;
    ui.add_space(14.0);
    changed
}

fn process_status_badge(ui: &mut egui::Ui, protected: bool, whitelisted: bool, blacklisted: bool) {
    let p = theme::current(ui.ctx());
    if protected {
        widgets::pill_badge(ui, "受保护", p.text_secondary, p.surface);
    } else if whitelisted {
        widgets::pill_badge(ui, "白名单", p.accent_text, p.accent_bg);
    } else if blacklisted {
        widgets::pill_badge(ui, "清理名单", p.warning, p.warning_bg);
    } else {
        widgets::pill_badge(ui, "运行中", p.text_secondary, p.surface);
    }
}

fn compact_actions(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.x = 3.0;
    ui.spacing_mut().button_padding = egui::vec2(7.0, 4.0);
}

fn end_button(ui: &egui::Ui) -> egui::Button<'static> {
    let p = theme::current(ui.ctx());
    egui::Button::new(egui::RichText::new("结束").size(12.0).color(p.danger))
        .fill(p.danger_bg)
        .stroke(egui::Stroke::new(1.0_f32, theme::with_alpha(p.danger, 60)))
        .rounding(egui::Rounding::same(8.0))
        .min_size(egui::vec2(44.0, 28.0))
}

fn clean_list_button(ui: &egui::Ui, blacklisted: bool) -> egui::Button<'static> {
    let p = theme::current(ui.ctx());
    let label = if blacklisted {
        "移出清理"
    } else {
        "+ 清理名单"
    };
    egui::Button::new(egui::RichText::new(label).size(12.0).color(if blacklisted {
        p.text_secondary
    } else {
        p.accent_text
    }))
    .fill(p.surface)
    .stroke(egui::Stroke::new(1.0_f32, p.card_border))
    .rounding(egui::Rounding::same(8.0))
    .min_size(egui::vec2(72.0, 28.0))
}

fn location_button(ui: &egui::Ui) -> egui::Button<'static> {
    let p = theme::current(ui.ctx());
    egui::Button::new(egui::RichText::new("位置").size(12.0).color(p.accent_text))
        .fill(p.surface)
        .stroke(egui::Stroke::new(1.0_f32, p.card_border))
        .rounding(egui::Rounding::same(8.0))
        .min_size(egui::vec2(40.0, 28.0))
}

fn bulk_action_button(ui: &egui::Ui, label: &str, danger: bool) -> egui::Button<'static> {
    let p = theme::current(ui.ctx());
    let (color, fill, stroke) = if danger {
        (p.danger, p.danger_bg, theme::with_alpha(p.danger, 60))
    } else {
        (p.text_primary, p.surface, p.card_border)
    };
    egui::Button::new(egui::RichText::new(label).size(12.0).color(color))
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, stroke))
        .rounding(egui::Rounding::same(8.0))
        .min_size(egui::vec2(0.0, 30.0))
}

fn limit_toggle_button(ui: &egui::Ui, label: &str) -> egui::Button<'static> {
    let p = theme::current(ui.ctx());
    egui::Button::new(egui::RichText::new(label).size(12.0).color(p.accent_text))
        .fill(p.surface)
        .stroke(egui::Stroke::new(1.0_f32, p.card_border))
        .rounding(egui::Rounding::same(6.0))
        .min_size(egui::vec2(72.0, 22.0))
}

fn update_tree_cache(app: &mut GameAcceleratorApp) {
    let unchanged = app.process_cache.tree_key.as_ref().is_some_and(|key| {
        key.process_list_version == app.process_list_version
            && key.config_lists_version == app.config_lists_version
            && key.sort == app.process_sort
            && key.hide_small == app.process_hide_small
            && key.filter == app.process_filter
    });
    if unchanged {
        return;
    }
    let key = TreeCacheKey {
        process_list_version: app.process_list_version,
        config_lists_version: app.config_lists_version,
        sort: app.process_sort,
        hide_small: app.process_hide_small,
        filter: app.process_filter.clone(),
    };
    let filter_lower = key.filter.to_lowercase();
    let groups = build_process_groups(&app.process_list, &app.config, key.sort);
    let total_groups = groups.len();
    let visible: Vec<ProcessGroup> = groups
        .into_iter()
        .filter(|group| tree_group_matches(group, &filter_lower, key.hide_small))
        .collect();
    app.process_cache.tree_matching_count = visible.len();
    app.process_cache.tree_total_groups = total_groups;
    app.process_cache.tree_groups = visible;
    app.process_cache.tree_key = Some(key);
}

fn show_tree(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    update_tree_cache(app);
    let (matching_count, total_groups) = (
        app.process_cache.tree_matching_count,
        app.process_cache.tree_total_groups,
    );
    if show_table_controls(
        app,
        ui,
        &format!("{} / {} 个应用", matching_count, total_groups),
        "搜索应用名称…",
    ) {
        update_tree_cache(app);
    }
    let mut kill_request: Option<Vec<ProcessInfo>> = None;
    let mut blacklist_toggle: Option<(String, bool)> = None;
    let mut location_request: Option<PathBuf> = None;
    let mut group_toggle: Option<String> = None;

    theme::card_frame(ui)
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("process_tree_table")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let row_width = ui.available_width();
                    let widths = tree_table_widths(row_width - TABLE_ROW_PADDING * 2.0);
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(TABLE_ROW_PADDING, 4.0))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.horizontal(|ui| {
                                header_cell(ui, "应用名称", widths[0], 28.0, false);
                                header_cell(ui, "CPU %", widths[1], 28.0, true);
                                header_cell(ui, "内存 MB", widths[2], 28.0, true);
                                header_cell(ui, "磁盘", widths[3], 28.0, true);
                                header_cell(ui, "状态", widths[4], 28.0, false);
                                header_cell(ui, "操作", widths[5], 28.0, true);
                            });
                        });
                    ui.separator();
                    ui.add_space(4.0);

                    if app.process_cache.tree_groups.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("没有匹配的应用")
                                    .size(14.0)
                                    .color(p.text_primary),
                            );
                            ui.label(
                                egui::RichText::new("尝试其他名称，或关闭“隐藏小进程”。")
                                    .size(12.0)
                                    .color(p.text_secondary),
                            );
                        });
                        ui.add_space(20.0);
                    }

                    for group in &app.process_cache.tree_groups {
                        let expanded = group.count > 1
                            && app.process_expanded_groups.contains(&group.key);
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
                                        tree_group_name_cell(ui, group, expanded, &mut group_toggle);
                                    });
                                    table_cell(ui, widths[1], TABLE_ROW_HEIGHT, true, |ui| {
                                        number_label(
                                            ui,
                                            &format!("{:.1}", group.total_cpu),
                                            if group.total_cpu > 30.0 {
                                                p.warning
                                            } else {
                                                p.text_secondary
                                            },
                                        );
                                    });
                                    table_cell(ui, widths[2], TABLE_ROW_HEIGHT, true, |ui| {
                                        number_label(
                                            ui,
                                            &group.total_memory_mb.to_string(),
                                            if group.total_memory_mb > 500 {
                                                p.warning
                                            } else {
                                                p.text_secondary
                                            },
                                        );
                                    });
                                    table_cell(ui, widths[3], TABLE_ROW_HEIGHT, true, |ui| {
                                        number_label(
                                            ui,
                                            &format_rate_kib(group.total_disk_kib_s),
                                            p.text_secondary,
                                        );
                                    });
                                    table_cell(ui, widths[4], TABLE_ROW_HEIGHT, false, |ui| {
                                        ui.add_space(STATUS_BADGE_INSET);
                                        process_status_badge(
                                            ui,
                                            group.has_protected,
                                            group.is_whitelisted,
                                            group.is_blacklisted,
                                        );
                                    });
                                    table_cell(ui, widths[5], TABLE_ROW_HEIGHT, true, |ui| {
                                        compact_actions(ui);
                                        let can_close = group.closeable_count > 0;
                                        if ui
                                            .add_enabled(can_close, end_button(ui))
                                            .on_hover_text(if group.count > 1 {
                                                "查看确认窗口后结束该应用的全部可关闭进程。"
                                            } else {
                                                "查看确认窗口后结束此进程。"
                                            })
                                            .on_disabled_hover_text(
                                                "该应用没有可关闭的进程或全部受保护。",
                                            )
                                            .clicked()
                                        {
                                            kill_request = Some(
                                                group
                                                    .processes
                                                    .iter()
                                                    .filter(|process| process.can_close(&app.config))
                                                    .cloned()
                                                    .collect(),
                                            );
                                        }
                                        if !group.has_protected
                                            && !group.is_whitelisted
                                            && !group.hard_protected
                                            && ui
                                                .add(clean_list_button(ui, group.is_blacklisted))
                                                .on_hover_text(if group.is_blacklisted {
                                                    "从清理名单移除，下次加速不再关闭此进程。"
                                                } else {
                                                    "加入清理名单，开启「关闭后台进程」后加速时关闭。"
                                                })
                                                .clicked()
                                        {
                                            blacklist_toggle = Some((
                                                group.display_name.clone(),
                                                !group.is_blacklisted,
                                            ));
                                        }
                                        let has_location = group.exe_path.is_some();
                                        if ui
                                            .add_enabled(has_location, location_button(ui))
                                            .on_hover_text("在资源管理器中显示程序位置")
                                            .on_disabled_hover_text("未能读取该程序的完整路径")
                                            .clicked()
                                        {
                                            if let Some(path) = &group.exe_path {
                                                location_request = Some(path.clone());
                                            }
                                        }
                                    });
                                });
                            });
                        ui.add_space(2.0);

                        if expanded {
                            for (child, can_close) in group
                                .processes
                                .iter()
                                .zip(group.closeable.iter().copied())
                            {
                                let child_rect = egui::Rect::from_min_size(
                                    ui.next_widget_position(),
                                    egui::vec2(row_width, CHILD_ROW_HEIGHT + 4.0),
                                );
                                let child_hovered = ui
                                    .input(|input| input.pointer.hover_pos())
                                    .is_some_and(|position| child_rect.contains(position));
                                egui::Frame::none()
                                    .fill(if child_hovered {
                                        p.surface_hover
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    })
                                    .rounding(egui::Rounding::same(8.0))
                                    .inner_margin(egui::Margin::symmetric(TABLE_ROW_PADDING, 2.0))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.x = 0.0;
                                        ui.horizontal(|ui| {
                                            table_cell(
                                                ui,
                                                widths[0],
                                                CHILD_ROW_HEIGHT,
                                                false,
                                                |ui| {
                                                    ui.add_space(22.0);
                                                    let label = ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(format!(
                                                                "└ PID {}",
                                                                child.pid
                                                            ))
                                                            .size(12.0)
                                                            .monospace()
                                                            .color(p.text_secondary),
                                                        )
                                                        .truncate(),
                                                    );
                                                    if let Some(parent) = child.parent_pid {
                                                        label.on_hover_text(format!(
                                                            "父进程 PID: {}",
                                                            parent
                                                        ));
                                                    }
                                                },
                                            );
                                            table_cell(
                                                ui,
                                                widths[1],
                                                CHILD_ROW_HEIGHT,
                                                true,
                                                |ui| {
                                                    number_label(
                                                        ui,
                                                        &format!("{:.1}", child.cpu_usage),
                                                        if child.cpu_usage > 30.0 {
                                                            p.warning
                                                        } else {
                                                            p.text_secondary
                                                        },
                                                    );
                                                },
                                            );
                                            table_cell(
                                                ui,
                                                widths[2],
                                                CHILD_ROW_HEIGHT,
                                                true,
                                                |ui| {
                                                    number_label(
                                                        ui,
                                                        &child.memory_mb.to_string(),
                                                        if child.memory_mb > 500 {
                                                            p.warning
                                                        } else {
                                                            p.text_secondary
                                                        },
                                                    );
                                                },
                                            );
                                            table_cell(
                                                ui,
                                                widths[3],
                                                CHILD_ROW_HEIGHT,
                                                true,
                                                |ui| {
                                                    number_label(
                                                        ui,
                                                        &format_rate_kib(
                                                            child.disk_read_kib_s
                                                                + child.disk_write_kib_s,
                                                        ),
                                                        p.text_secondary,
                                                    );
                                                },
                                            );
                                            table_cell(
                                                ui,
                                                widths[4],
                                                CHILD_ROW_HEIGHT,
                                                false,
                                                |_ui| {},
                                            );
                                            table_cell(
                                                ui,
                                                widths[5],
                                                CHILD_ROW_HEIGHT,
                                                true,
                                                |ui| {
                                                    compact_actions(ui);
                                                    if ui
                                                        .add_enabled(can_close, end_button(ui))
                                                        .on_hover_text(
                                                            "查看确认窗口后结束此进程。",
                                                        )
                                                        .on_disabled_hover_text(
                                                            "受保护和白名单进程不会被关闭。",
                                                        )
                                                        .clicked()
                                                    {
                                                        kill_request = Some(vec![child.clone()]);
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(2.0);
                            }
                        }
                    }
                });
        });

    if let Some(key) = group_toggle {
        if !app.process_expanded_groups.remove(&key) {
            app.process_expanded_groups.insert(key);
        }
    }
    if let Some(path) = location_request {
        app.open_process_location(&path);
    }
    if let Some((name, add)) = blacklist_toggle {
        apply_blacklist_toggle(app, &name, add);
    }
    if let Some(processes) = kill_request {
        app.process_close_request = Some(processes);
    }
}

fn tree_group_name_cell(
    ui: &mut egui::Ui,
    group: &ProcessGroup,
    expanded: bool,
    group_toggle: &mut Option<String>,
) {
    let p = theme::current(ui.ctx());
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.spacing_mut().button_padding = egui::vec2(4.0, 2.0);
    if group.count > 1 {
        let toggle = egui::Button::new(
            egui::RichText::new(if expanded { "▼" } else { "▶" })
                .size(11.0)
                .color(p.text_secondary),
        )
        .fill(egui::Color32::TRANSPARENT)
        .stroke(egui::Stroke::NONE)
        .rounding(egui::Rounding::same(8.0))
        .min_size(egui::vec2(18.0, 24.0));
        if ui
            .add(toggle)
            .on_hover_text(if expanded {
                "收起子进程"
            } else {
                "展开子进程"
            })
            .clicked()
        {
            *group_toggle = Some(group.key.clone());
        }
    } else {
        ui.add_space(18.0);
    }
    let badge_width = if group.count > 1 { 44.0 } else { 0.0 };
    let name_width = (ui.available_width() - badge_width).max(24.0);
    ui.allocate_ui_with_layout(
        egui::vec2(name_width, 22.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_max_width(name_width);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&group.display_name)
                        .size(14.0)
                        .color(p.text_primary),
                )
                .truncate(),
            )
            .on_hover_text(&group.display_name);
        },
    );
    if group.count > 1 {
        widgets::pill_badge(
            ui,
            &format!("({})", group.count),
            p.text_secondary,
            p.surface,
        );
    }
}

fn apply_blacklist_toggle(app: &mut GameAcceleratorApp, name: &str, add: bool) {
    let name = normalize_exe_name(name);
    if name.is_empty() {
        return;
    }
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

fn apply_list_add(
    app: &mut GameAcceleratorApp,
    to_whitelist: bool,
    raw_names: &[String],
) -> ListAddSummary {
    let eligible: Vec<String> = raw_names
        .iter()
        .filter(|name| !is_protected_process(name))
        .cloned()
        .collect();
    let protected_skipped = raw_names.len() - eligible.len();
    let mut summary = if to_whitelist {
        add_names_to_list(
            &mut app.config.whitelist,
            &mut app.config.blacklist,
            &eligible,
        )
    } else {
        add_names_to_list(
            &mut app.config.blacklist,
            &mut app.config.whitelist,
            &eligible,
        )
    };
    summary.protected_skipped = protected_skipped;
    if summary.added > 0 || summary.conflicts_removed > 0 {
        app.sync_process_list_flags();
        app.save_config();
    }
    summary
}

fn selected_process_names(app: &GameAcceleratorApp) -> Vec<String> {
    app.process_list
        .iter()
        .filter(|process| {
            app.process_cache
                .selected
                .contains(&ProcessKey::from_process(process))
        })
        .map(|process| process.name.clone())
        .collect()
}

fn selected_closeable_processes(app: &GameAcceleratorApp) -> Vec<ProcessInfo> {
    app.process_list
        .iter()
        .enumerate()
        .filter(|(index, process)| {
            app.process_cache
                .selected
                .contains(&ProcessKey::from_process(process))
                && app
                    .process_cache
                    .close_flags
                    .get(*index)
                    .is_some_and(|flags| flags.can_close)
        })
        .map(|(_, process)| process.clone())
        .collect()
}

fn format_bulk_list_status(
    list_label: &str,
    conflict_label: &str,
    summary: ListAddSummary,
) -> String {
    if summary.added == 0 {
        if summary.protected_skipped > 0 {
            return format!(
                "⚠ {} 项受保护进程不可加入{}",
                summary.protected_skipped, list_label
            );
        }
        if summary.invalid > 0 {
            return format!("⚠ 所选进程名称无效，无法加入{list_label}");
        }
        if summary.already_listed > 0 {
            return format!("⚠ 所选进程已在{list_label}中");
        }
        return format!("⚠ 未添加任何进程到{list_label}");
    }
    let mut message = format!("✓ 已将 {} 项加入{list_label}", summary.added);
    if summary.conflicts_removed > 0 {
        message.push_str(&format!(
            "，并从{conflict_label}移除 {} 项",
            summary.conflicts_removed
        ));
    }
    if summary.already_listed > 0 {
        message.push_str(&format!("，跳过 {} 项已存在", summary.already_listed));
    }
    if summary.protected_skipped > 0 {
        message.push_str(&format!(
            "，跳过 {} 项受保护进程",
            summary.protected_skipped
        ));
    }
    message
}

fn update_flat_cache(app: &mut GameAcceleratorApp) {
    let unchanged = app.process_cache.flat_key.as_ref().is_some_and(|key| {
        key.process_list_version == app.process_list_version
            && key.config_lists_version == app.config_lists_version
            && key.sort == app.process_sort
            && key.hide_small == app.process_hide_small
            && key.filter == app.process_filter
    });
    if unchanged {
        return;
    }
    let key = FlatCacheKey {
        process_list_version: app.process_list_version,
        config_lists_version: app.config_lists_version,
        sort: app.process_sort,
        hide_small: app.process_hide_small,
        filter: app.process_filter.clone(),
    };
    let filter_lower = key.filter.to_lowercase();
    let mut indices: Vec<usize> = app
        .process_list
        .iter()
        .enumerate()
        .filter(|(_, process)| {
            filter_lower.is_empty() || process.name.to_lowercase().contains(&filter_lower)
        })
        .filter(|(_, process)| !key.hide_small || process.memory_mb >= SMALL_PROCESS_MB)
        .map(|(index, _)| index)
        .collect();
    sort_process_indices(&mut indices, &app.process_list, key.sort);
    app.process_cache.flat_matching_count = indices.len();
    app.process_cache.flat_indices = indices;
    app.process_cache.flat_key = Some(key);
}

fn sort_process_indices(indices: &mut [usize], processes: &[ProcessInfo], sort: ProcessSort) {
    match sort {
        ProcessSort::MemoryDesc => {
            indices.sort_by_key(|&index| std::cmp::Reverse(processes[index].memory_mb))
        }
        ProcessSort::CpuDesc => indices.sort_by(|&a, &b| {
            finite_metric(processes[b].cpu_usage).total_cmp(&finite_metric(processes[a].cpu_usage))
        }),
        ProcessSort::DiskDesc => indices.sort_by(|&a, &b| {
            let a_disk = finite_metric(processes[a].disk_read_kib_s)
                + finite_metric(processes[a].disk_write_kib_s);
            let b_disk = finite_metric(processes[b].disk_read_kib_s)
                + finite_metric(processes[b].disk_write_kib_s);
            b_disk.total_cmp(&a_disk)
        }),
        ProcessSort::NameAsc => indices.sort_by(|&a, &b| {
            processes[a]
                .name
                .to_lowercase()
                .cmp(&processes[b].name.to_lowercase())
                .then_with(|| processes[a].pid.cmp(&processes[b].pid))
        }),
    }
}

fn flat_table_header(ui: &mut egui::Ui, widths: &[f32; 8]) {
    let response = egui::Frame::none()
        .inner_margin(egui::Margin::symmetric(
            TABLE_ROW_PADDING,
            TABLE_ROW_MARGIN_Y,
        ))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                header_cell(ui, "", widths[0], TABLE_ROW_HEIGHT, false);
                header_cell(ui, "进程名称", widths[1], TABLE_ROW_HEIGHT, false);
                header_cell(ui, "PID", widths[2], TABLE_ROW_HEIGHT, true);
                header_cell(ui, "CPU %", widths[3], TABLE_ROW_HEIGHT, true);
                header_cell(ui, "内存 MB", widths[4], TABLE_ROW_HEIGHT, true);
                header_cell(ui, "磁盘", widths[5], TABLE_ROW_HEIGHT, true);
                header_cell(ui, "状态", widths[6], TABLE_ROW_HEIGHT, false);
                header_cell(ui, "操作", widths[7], TABLE_ROW_HEIGHT, true);
            });
        });
    ui.painter().hline(
        response.response.rect.x_range(),
        response.response.rect.bottom(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

fn show_advanced(app: &mut GameAcceleratorApp, ui: &mut egui::Ui) {
    let p = theme::current(ui.ctx());
    update_flat_cache(app);
    let matching_count = app.process_cache.flat_matching_count;
    let displayed_count = if app.process_cache.show_all_processes {
        matching_count
    } else {
        matching_count.min(PROCESS_LIST_LIMIT)
    };
    if show_table_controls(
        app,
        ui,
        &format!("{} / {} 个进程", displayed_count, app.process_list.len()),
        "搜索进程名称…",
    ) {
        update_flat_cache(app);
    }
    let matching_count = app.process_cache.flat_matching_count;
    let show_all = app.process_cache.show_all_processes;
    let mut kill_request: Option<(u32, String)> = None;
    let mut blacklist_toggle: Option<(String, bool)> = None;
    let mut location_request: Option<PathBuf> = None;
    let mut selection_toggle: Option<(ProcessKey, bool)> = None;
    let mut bulk_action: Option<BulkAction> = None;
    let mut clear_selection = false;
    let mut show_all_toggle: Option<bool> = None;

    let selected_count = app.process_cache.selected.len();
    if selected_count > 0 {
        theme::card_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!("已选择 {} 项", selected_count))
                        .size(13.0)
                        .strong()
                        .color(p.text_primary),
                );
                if ui
                    .add(bulk_action_button(
                        ui,
                        &format!("结束所选 ({selected_count})"),
                        true,
                    ))
                    .clicked()
                {
                    bulk_action = Some(BulkAction::Close);
                }
                if ui
                    .add(bulk_action_button(ui, "加入清理名单", false))
                    .clicked()
                {
                    bulk_action = Some(BulkAction::AddToBlacklist);
                }
                if ui
                    .add(bulk_action_button(ui, "加入保护名单", false))
                    .clicked()
                {
                    bulk_action = Some(BulkAction::AddToWhitelist);
                }
                if ui.add(bulk_action_button(ui, "取消选择", false)).clicked() {
                    clear_selection = true;
                }
            });
        });
        ui.add_space(10.0);
    }

    theme::card_frame(ui)
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if matching_count == 0 {
                egui::ScrollArea::vertical()
                    .id_salt("process_table")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let row_width = ui.available_width();
                        let widths = table_widths(row_width - TABLE_ROW_PADDING * 2.0);
                        flat_table_header(ui, &widths);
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
                                    .color(p.text_secondary),
                            );
                        });
                        ui.add_space(20.0);
                    });
                return;
            }

            let visible_rows = if show_all {
                matching_count
            } else {
                matching_count.min(PROCESS_LIST_LIMIT)
            };
            let has_footer = matching_count > PROCESS_LIST_LIMIT;
            let total_rows = 1 + visible_rows + usize::from(has_footer);
            egui::ScrollArea::vertical()
                .id_salt("process_table")
                .auto_shrink([false, false])
                .show_rows(
                    ui,
                    TABLE_ROW_TOTAL_HEIGHT,
                    total_rows,
                    |ui, row_range| {
                        let row_width = ui.available_width();
                        let widths = table_widths(row_width - TABLE_ROW_PADDING * 2.0);
                        for row in row_range {
                            if row == 0 {
                                flat_table_header(ui, &widths);
                                continue;
                            }
                            if row > visible_rows {
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let label = if show_all {
                                        format!("已显示全部 {} 项。", matching_count)
                                    } else {
                                        format!(
                                            "仅显示前 {} 项（共 {} 项）。",
                                            PROCESS_LIST_LIMIT, matching_count
                                        )
                                    };
                                    ui.label(
                                        egui::RichText::new(label).size(12.0).color(p.text_secondary),
                                    );
                                    let toggle_label = if show_all {
                                        format!("仅显示前 {} 项", PROCESS_LIST_LIMIT)
                                    } else {
                                        "显示全部".to_string()
                                    };
                                    if ui
                                        .add(limit_toggle_button(ui, &toggle_label))
                                        .clicked()
                                    {
                                        show_all_toggle = Some(!show_all);
                                    }
                                });
                                continue;
                            }
                            let index = app.process_cache.flat_indices[row - 1];
                            let process = &app.process_list[index];
                            let flags = app
                                .process_cache
                                .close_flags
                                .get(index)
                                .copied()
                                .unwrap_or_default();
                            let key = ProcessKey::from_process(process);
                            let selected = app.process_cache.selected.contains(&key);
                            let row_rect = egui::Rect::from_min_size(
                                ui.next_widget_position(),
                                egui::vec2(row_width, TABLE_ROW_TOTAL_HEIGHT),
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
                                .inner_margin(egui::Margin::symmetric(
                                    TABLE_ROW_PADDING,
                                    TABLE_ROW_MARGIN_Y,
                                ))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    ui.horizontal(|ui| {
                                        table_cell(ui, widths[0], TABLE_ROW_HEIGHT, false, |ui| {
                                            let mut checked = selected;
                                            let response = ui
                                                .add_enabled(
                                                    flags.can_close,
                                                    egui::Checkbox::without_text(&mut checked),
                                                )
                                                .on_hover_text("选择用于批量操作")
                                                .on_disabled_hover_text(
                                                    "受保护和白名单进程不可选择",
                                                );
                                            if response.changed() {
                                                selection_toggle = Some((key, checked));
                                            }
                                        });
                                        table_cell(ui, widths[1], TABLE_ROW_HEIGHT, false, |ui| {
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
                                        table_cell(ui, widths[2], TABLE_ROW_HEIGHT, true, |ui| {
                                            number_label(ui, &process.pid.to_string(), p.text_secondary);
                                        });
                                        table_cell(ui, widths[3], TABLE_ROW_HEIGHT, true, |ui| {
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
                                        table_cell(ui, widths[4], TABLE_ROW_HEIGHT, true, |ui| {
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
                                        table_cell(ui, widths[5], TABLE_ROW_HEIGHT, true, |ui| {
                                            number_label(
                                                ui,
                                                &format_rate_kib(
                                                    process.disk_read_kib_s
                                                        + process.disk_write_kib_s,
                                                ),
                                                p.text_secondary,
                                            );
                                        });
                                        table_cell(ui, widths[6], TABLE_ROW_HEIGHT, false, |ui| {
                                            ui.add_space(STATUS_BADGE_INSET);
                                            process_status_badge(
                                                ui,
                                                process.is_protected,
                                                process.is_whitelisted,
                                                process.is_blacklisted,
                                            );
                                        });
                                        table_cell(ui, widths[7], TABLE_ROW_HEIGHT, true, |ui| {
                                            compact_actions(ui);
                                            let can_close = flags.can_close;
                                            if ui
                                                .add_enabled(can_close, end_button(ui))
                                                .on_hover_text("查看确认窗口后结束此进程。")
                                                .on_disabled_hover_text(
                                                    "受保护和白名单进程不会被关闭。",
                                                )
                                                .clicked()
                                            {
                                                kill_request =
                                                    Some((process.pid, process.name.clone()));
                                            }
                                            if !flags.hard_protected
                                                && !process.is_whitelisted
                                                && ui
                                                    .add(clean_list_button(
                                                        ui,
                                                        process.is_blacklisted,
                                                    ))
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
                                            let has_location = process.exe_path.is_some();
                                            if ui
                                                .add_enabled(has_location, location_button(ui))
                                                .on_hover_text("在资源管理器中显示程序位置")
                                                .on_disabled_hover_text("未能读取该程序的完整路径")
                                                .clicked()
                                            {
                                                if let Some(path) = &process.exe_path {
                                                    location_request = Some(path.clone());
                                                }
                                            }
                                        });
                                    });
                                });
                        }
                    },
                );
        });

    if let Some((key, selected)) = selection_toggle {
        if selected {
            app.process_cache.selected.insert(key);
        } else {
            app.process_cache.selected.remove(&key);
        }
    }
    if let Some(show_all) = show_all_toggle {
        app.process_cache.show_all_processes = show_all;
    }
    if let Some(action) = bulk_action {
        match action {
            BulkAction::Close => {
                let processes = selected_closeable_processes(app);
                if processes.is_empty() {
                    app.process_status = Some("⚠ 所选进程当前不可关闭".to_string());
                } else {
                    app.process_close_request = Some(processes);
                }
            }
            BulkAction::AddToBlacklist => {
                let names = selected_process_names(app);
                let summary = apply_list_add(app, false, &names);
                app.process_cache.selected.clear();
                app.process_status = Some(format_bulk_list_status("清理名单", "保护名单", summary));
            }
            BulkAction::AddToWhitelist => {
                let names = selected_process_names(app);
                let summary = apply_list_add(app, true, &names);
                app.process_cache.selected.clear();
                app.process_status = Some(format_bulk_list_status("保护名单", "清理名单", summary));
            }
        }
    }
    if clear_selection {
        app.process_cache.selected.clear();
    }
    if let Some(path) = location_request {
        app.open_process_location(&path);
    }
    if let Some((name, add)) = blacklist_toggle {
        apply_blacklist_toggle(app, &name, add);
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
    let Some(processes) = app.process_close_request.take() else {
        return;
    };
    let mut open = true;
    let mut confirm = false;
    let mut cancel = false;
    let mut has_closeable = false;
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
                        if !process.can_close(&app.config) {
                            continue;
                        }
                        has_closeable = true;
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
                                            .color(p.text_secondary),
                                    );
                                },
                            );
                        });
                    }
                });
            if !has_closeable {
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
                        has_closeable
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
        let mut retained = processes;
        retained.retain(|process| process.can_close(&app.config));
        app.process_cache.selected.clear();
        app.close_processes(retained);
    } else if !cancel && open {
        app.process_close_request = Some(processes);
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
        1.0_f32,
        if selected { p.accent } else { p.divider },
    ))
    .rounding(egui::Rounding::same(8.0))
    .min_size(egui::vec2(104.0, 36.0))
}

fn sort_button(
    ui: &mut egui::Ui,
    app: &mut GameAcceleratorApp,
    sort: ProcessSort,
    label: &str,
) -> bool {
    let selected = app.process_sort == sort;
    let button = view_button(ui, label, selected).min_size(egui::vec2(76.0, 30.0));
    if ui.add(button).clicked() && !selected {
        app.process_sort = sort;
        true
    } else {
        false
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
fn table_widths(total_width: f32) -> [f32; 8] {
    let total_width = total_width.max(0.0);
    let columns = FLAT_FIXED_COLUMNS;
    let selection_total = SELECTION_COLUMN_WIDTH;
    let column_total: f32 = columns.iter().sum::<f32>() + selection_total;
    let other_total: f32 = columns[..5].iter().sum::<f32>() + selection_total;
    let name_width = (total_width - column_total)
        .max(NAME_MIN_WIDTH)
        .min(total_width);
    let remaining = (total_width - name_width).max(0.0);
    let (scale, actions) = if remaining >= column_total {
        (1.0, columns[5])
    } else {
        let actions = (remaining - other_total).clamp(ACTIONS_MIN_WIDTH.min(remaining), columns[5]);
        let scale = ((remaining - actions) / other_total).clamp(0.0, 1.0);
        (scale, actions)
    };
    [
        selection_total * scale,
        name_width,
        columns[0] * scale,
        columns[1] * scale,
        columns[2] * scale,
        columns[3] * scale,
        columns[4] * scale,
        actions,
    ]
}

fn tree_table_widths(total_width: f32) -> [f32; 6] {
    let total_width = total_width.max(0.0);
    let columns = [50.0, 60.0, 78.0, 80.0, 176.0];
    let column_total: f32 = columns.iter().sum();
    let name_width = (total_width - column_total)
        .max(NAME_MIN_WIDTH)
        .min(total_width);
    let scale = ((total_width - name_width) / column_total).clamp(0.0, 1.0);
    [
        name_width,
        columns[0] * scale,
        columns[1] * scale,
        columns[2] * scale,
        columns[3] * scale,
        columns[4] * scale,
    ]
}

fn header_cell(ui: &mut egui::Ui, text: &str, width: f32, height: f32, right_aligned: bool) {
    let p = theme::current(ui.ctx());
    table_cell(ui, width, height, right_aligned, |ui| {
        if text == "状态" {
            ui.add_space(STATUS_BADGE_INSET);
        }
        ui.add(
            egui::Label::new(egui::RichText::new(text).size(12.0).color(p.text_secondary))
                .truncate(),
        );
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    fn process(name: &str, pid: u32, memory_mb: u64) -> ProcessInfo {
        ProcessInfo {
            name: name.to_string(),
            pid,
            start_time: 0,
            cpu_usage: 0.0,
            memory_mb,
            is_whitelisted: false,
            is_blacklisted: false,
            is_protected: false,
            parent_pid: None,
            exe_path: None,
            disk_read_kib_s: 0.0,
            disk_write_kib_s: 0.0,
        }
    }

    #[test]
    fn groups_aggregate_metadata_and_sort_children_by_memory() {
        let mut config = AppConfig::default();
        config.whitelist.clear();
        config.whitelist.insert("notepad.exe".to_string());

        let mut chrome_a = process("chrome.exe", 10, 30);
        chrome_a.cpu_usage = 5.0;
        chrome_a.disk_read_kib_s = 100.0;
        chrome_a.disk_write_kib_s = 50.0;

        let mut chrome_b = process("chrome.exe", 11, 60);
        chrome_b.cpu_usage = 2.0;
        chrome_b.disk_read_kib_s = 200.0;
        chrome_b.disk_write_kib_s = 25.0;
        chrome_b.exe_path = Some(PathBuf::from(r"C:\Apps\chrome.exe"));

        let mut chrome_c = process("CHROME.EXE", 12, 10);
        chrome_c.cpu_usage = 1.0;

        let notepad = process("notepad.exe", 20, 160);
        let mut notepad_flags = notepad.clone();
        notepad_flags.is_whitelisted = true;
        let mut alpha = process("alpha.exe", 30, 50);
        alpha.cpu_usage = 20.0;
        alpha.disk_read_kib_s = 5.0;
        let with_flags = vec![chrome_a, chrome_b, chrome_c, notepad_flags, alpha];
        let groups = build_process_groups(&with_flags, &config, ProcessSort::MemoryDesc);
        assert_eq!(
            groups
                .iter()
                .map(|group| group.display_name.as_str())
                .collect::<Vec<_>>(),
            ["notepad.exe", "chrome.exe", "alpha.exe"]
        );
        let chrome = &groups[1];
        assert_eq!(chrome.key, "chrome.exe");
        assert_eq!(chrome.count, 3);
        assert!((chrome.total_cpu - 8.0).abs() < 0.01);
        assert_eq!(chrome.total_memory_mb, 100);
        assert!((chrome.total_disk_kib_s - 375.0).abs() < 0.01);
        assert_eq!(chrome.exe_path, Some(PathBuf::from(r"C:\Apps\chrome.exe")));
        assert_eq!(chrome.closeable_count, 3);
        assert!(!chrome.has_protected && !chrome.is_whitelisted && !chrome.is_blacklisted);
        assert_eq!(
            chrome
                .processes
                .iter()
                .map(|child| child.pid)
                .collect::<Vec<_>>(),
            [11, 10, 12]
        );
        let notepad = &groups[0];
        assert!(notepad.is_whitelisted);
        assert_eq!(notepad.closeable_count, 0);

        let by_cpu = build_process_groups(&with_flags, &config, ProcessSort::CpuDesc);
        assert_eq!(
            by_cpu
                .iter()
                .map(|group| group.display_name.as_str())
                .collect::<Vec<_>>(),
            ["alpha.exe", "chrome.exe", "notepad.exe"]
        );
        let by_disk = build_process_groups(&with_flags, &config, ProcessSort::DiskDesc);
        assert_eq!(
            by_disk
                .iter()
                .map(|group| group.display_name.as_str())
                .collect::<Vec<_>>(),
            ["chrome.exe", "alpha.exe", "notepad.exe"]
        );
        let by_name = build_process_groups(&with_flags, &config, ProcessSort::NameAsc);
        assert_eq!(
            by_name
                .iter()
                .map(|group| group.display_name.as_str())
                .collect::<Vec<_>>(),
            ["alpha.exe", "chrome.exe", "notepad.exe"]
        );
    }

    #[test]
    fn tree_size_filter_uses_total_group_memory() {
        let mut config = AppConfig::default();
        config.whitelist.clear();
        let mut processes = Vec::new();
        for index in 0..10u32 {
            let mut entry = process("chrome.exe", 100 + index, 30);
            entry.cpu_usage = 1.0;
            processes.push(entry);
        }
        processes.push(process("tiny.exe", 200, 20));
        let groups = build_process_groups(&processes, &config, ProcessSort::MemoryDesc);
        let chrome = groups
            .iter()
            .find(|group| group.key == "chrome.exe")
            .unwrap();
        let tiny = groups.iter().find(|group| group.key == "tiny.exe").unwrap();
        assert_eq!(chrome.total_memory_mb, 300);
        assert!(tree_group_matches(chrome, "", true));
        assert!(!tree_group_matches(tiny, "", true));
        assert!(tree_group_matches(tiny, "", false));
        assert!(tree_group_matches(chrome, "chr", true));
        assert!(!tree_group_matches(chrome, "tiny", true));
    }

    #[test]
    fn rate_labels_switch_units_cleanly() {
        assert_eq!(format_rate_kib(0.0), "0.0 KB/s");
        assert_eq!(format_rate_kib(99.94), "99.9 KB/s");
        assert_eq!(format_rate_kib(100.0), "100 KB/s");
        assert_eq!(format_rate_kib(2048.0), "2.0 MB/s");
        assert_eq!(format_rate_kib(f32::NAN), "0.0 KB/s");
    }

    #[test]
    fn flat_table_widths_keep_actions_above_floor_at_small_window() {
        for total in [480.0, 520.0, 560.0, 590.0, 640.0, 800.0] {
            let widths = table_widths(total);
            assert!(
                widths[7] >= ACTIONS_MIN_WIDTH || total - widths[1] < ACTIONS_MIN_WIDTH,
                "total {total}: {widths:?}"
            );
            assert!(
                widths[1] >= NAME_MIN_WIDTH.min(total),
                "total {total}: {widths:?}"
            );
            assert!(
                widths[0] > 0.0 && widths[0] <= SELECTION_COLUMN_WIDTH,
                "total {total}: {widths:?}"
            );
            let sum: f32 = widths.iter().sum();
            assert!(sum <= total + 0.01, "total {total}: {widths:?}");
        }
        let widths = table_widths(590.0);
        assert!(widths[7] >= ACTIONS_MIN_WIDTH, "{widths:?}");
    }

    #[test]
    fn non_finite_metrics_do_not_break_sorting() {
        let mut nan = process("nan.exe", 1, 50);
        nan.cpu_usage = f32::NAN;
        nan.disk_read_kib_s = f32::INFINITY;
        let mut normal = process("normal.exe", 2, 40);
        normal.cpu_usage = 5.0;
        normal.disk_write_kib_s = 10.0;
        let list = vec![nan, normal];
        let mut indices = vec![0, 1];
        sort_process_indices(&mut indices, &list, ProcessSort::CpuDesc);
        assert_eq!(list[indices[0]].name, "normal.exe");
        indices = vec![0, 1];
        sort_process_indices(&mut indices, &list, ProcessSort::DiskDesc);
        assert_eq!(list[indices[0]].name, "normal.exe");
    }

    #[test]
    fn flat_disk_sort_orders_by_combined_throughput() {
        let mut first = process("first.exe", 1, 0);
        first.disk_read_kib_s = 10.0;
        first.disk_write_kib_s = 20.0;
        let mut second = process("second.exe", 2, 0);
        second.disk_read_kib_s = 5.0;
        second.disk_write_kib_s = 100.0;
        let list = vec![first, second];
        let mut indices = vec![0, 1];
        sort_process_indices(&mut indices, &list, ProcessSort::DiskDesc);
        assert_eq!(
            indices
                .iter()
                .map(|&index| list[index].name.as_str())
                .collect::<Vec<_>>(),
            ["second.exe", "first.exe"]
        );
    }

    #[test]
    fn name_sort_ties_break_by_pid() {
        let list = vec![
            process("Same.exe", 30, 10),
            process("same.exe", 10, 10),
            process("alpha.exe", 50, 10),
        ];
        let mut indices = vec![0, 1, 2];
        sort_process_indices(&mut indices, &list, ProcessSort::NameAsc);
        assert_eq!(
            indices
                .iter()
                .map(|&index| list[index].pid)
                .collect::<Vec<_>>(),
            [50, 10, 30]
        );
    }

    #[test]
    fn cached_close_flags_match_process_can_close() {
        let mut config = AppConfig::default();
        config.whitelist.clear();
        config.whitelist.insert(r"C:\Tools\KEEP.EXE".to_string());
        config.whitelist.insert("  \"quoted.exe\" ".to_string());

        let mut protected = process("game.exe", 10, 10);
        protected.is_protected = true;
        let hard_protected = process("csrss.exe", 20, 10);
        let idle = process("idle.exe", 0, 10);
        let self_pid = process("self.exe", std::process::id(), 10);
        let whitelisted = process("keep.exe", 30, 10);
        let quoted = process("QUOTED.EXE", 40, 10);
        let ordinary = process("app.exe", 50, 10);
        let list = vec![
            protected,
            hard_protected,
            idle,
            self_pid,
            whitelisted,
            quoted,
            ordinary,
        ];
        let flags = compute_process_close_flags(&list, &config.whitelist);
        assert_eq!(flags.len(), list.len());
        for (process, flags) in list.iter().zip(&flags) {
            assert_eq!(
                flags.can_close,
                process.can_close(&config),
                "{}",
                process.name
            );
            assert_eq!(flags.hard_protected, is_protected_process(&process.name));
        }
        assert!(!flags[0].can_close);
        assert!(flags[1].hard_protected && !flags[1].can_close);
        assert!(!flags[2].can_close);
        assert!(!flags[3].can_close);
        assert!(!flags[4].can_close);
        assert!(!flags[5].can_close);
        assert!(flags[6].can_close);
    }

    #[test]
    fn list_add_normalizes_deduplicates_and_removes_conflicts() {
        let mut target = HashSet::new();
        target.insert("existing.exe".to_string());
        let mut conflicting = HashSet::new();
        conflicting.insert("Game.EXE".to_string());
        conflicting.insert(r"C:\Tools\other.exe".to_string());
        let summary = add_names_to_list(
            &mut target,
            &mut conflicting,
            &[
                " game.exe ".to_string(),
                "EXISTING.EXE".to_string(),
                "  ".to_string(),
                "new.exe".to_string(),
            ],
        );
        assert_eq!(summary.added, 2);
        assert_eq!(summary.already_listed, 1);
        assert_eq!(summary.conflicts_removed, 1);
        assert_eq!(summary.invalid, 1);
        assert!(target.contains("game.exe"));
        assert!(target.contains("new.exe"));
        assert!(!conflicting.contains("Game.EXE"));
        assert!(conflicting.contains(r"C:\Tools\other.exe"));

        let mut whitelist = HashSet::new();
        let mut blacklist = HashSet::new();
        blacklist.insert("Keep.EXE".to_string());
        let summary = add_names_to_list(&mut whitelist, &mut blacklist, &["KEEP.exe".to_string()]);
        assert_eq!(summary.added, 1);
        assert_eq!(summary.conflicts_removed, 1);
        assert!(whitelist.contains("keep.exe"));
        assert!(blacklist.is_empty());
    }

    #[test]
    fn selection_prunes_stale_and_non_closeable_entries() {
        let mut config = AppConfig::default();
        config.whitelist.clear();
        config.whitelist.insert("keep.exe".to_string());

        let first_pid = std::process::id().wrapping_add(10_000);
        let keep_pid = first_pid.wrapping_add(1);
        let mut first = process("first.exe", first_pid, 10);
        first.start_time = 1000;
        let mut keep = process("keep.exe", keep_pid, 10);
        keep.start_time = 2000;
        let mut second = process("second.exe", first_pid, 10);
        second.start_time = 2001;
        let list = vec![first, keep, second];
        let flags = compute_process_close_flags(&list, &config.whitelist);

        let mut selected = HashSet::new();
        selected.insert(ProcessKey {
            pid: first_pid,
            start_time: 1000,
        });
        selected.insert(ProcessKey {
            pid: keep_pid,
            start_time: 2000,
        });
        selected.insert(ProcessKey {
            pid: first_pid,
            start_time: 999,
        });

        prune_selection(&mut selected, &list, &flags);
        assert_eq!(selected.len(), 1);
        assert!(selected.contains(&ProcessKey {
            pid: first_pid,
            start_time: 1000,
        }));
    }

    #[test]
    fn bulk_list_status_reports_conflicts_and_skips() {
        let summary = ListAddSummary {
            added: 2,
            conflicts_removed: 1,
            ..Default::default()
        };
        assert_eq!(
            format_bulk_list_status("清理名单", "保护名单", summary),
            "✓ 已将 2 项加入清理名单，并从保护名单移除 1 项"
        );
        let skipped = ListAddSummary {
            protected_skipped: 3,
            ..Default::default()
        };
        assert_eq!(
            format_bulk_list_status("保护名单", "清理名单", skipped),
            "⚠ 3 项受保护进程不可加入保护名单"
        );
    }
}
