mod config_writer;
mod priority_watch;
mod session_recovery;

pub(crate) const SAVING_SETTINGS: &str = "正在保存设置…";

use crate::config::AppConfig;
use crate::core::game_scanner::DetectedGame;
use crate::core::startup_manager::StartupItem;
use crate::core::{BoostResult, BoostSession};
use crate::monitor::{MonitorControl, SystemStats};
use crate::session_ledger;
use crate::ui::theme::{self, UiTheme};
use crate::ui::{dashboard, gpu_page, process_page, settings_page, system_opt_page};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

type BackgroundResult<T> = Arc<Mutex<Option<T>>>;
type ActionUpdate = (ActionTarget, Result<String, String>);
type ProcessUpdate = (
    Vec<crate::core::process_manager::ProcessInfo>,
    Option<String>,
);
type GameScanUpdate = (Vec<DetectedGame>, HashSet<String>, u64);

const ACTIVE_REPAINT_INTERVAL: Duration = Duration::from_millis(500);
const MINIMIZED_REPAINT_INTERVAL: Duration = Duration::from_secs(2);

/// Navigation pages available in the application sidebar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Dashboard,
    Process,
    Gpu,
    SystemOpt,
    Settings,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Dashboard => "性能概览",
            Page::Process => "进程管理",
            Page::Gpu => "显卡设置",
            Page::SystemOpt => "系统优化",
            Page::Settings => "偏好设置",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Page::Dashboard => "查看电脑状态，一键启动或停止游戏加速。",
            Page::Process => "查看正在运行的程序，关闭不需要的后台任务。",
            Page::Gpu => "查看显卡实时状态，为游戏选择高性能显卡。",
            Page::SystemOpt => "按需调整游戏模式与系统优化，修改后会持续生效。",
            Page::Settings => "选择常玩的游戏，设置一键加速的内容。",
        }
    }
}

/// Top-level application state, implementing [`eframe::App`] for the egui
/// immediate-mode GUI. Holds the current page, shared system stats, boost
/// state, process list, and configuration.
pub struct GameAcceleratorApp {
    pub current_page: Page,
    pub stats: Arc<Mutex<Arc<SystemStats>>>,
    pub config: AppConfig,
    pub boost_result: Option<BoostResult>,
    pub last_boost_time: Option<String>,
    pub process_list: Vec<ProcessInfo>,
    pub process_filter: String,
    pub process_sort: ProcessSort,
    pub process_status: Option<String>,
    pub process_view: ProcessView,
    pub process_expanded_groups: HashSet<String>,
    pub process_hide_small: bool,
    pub process_close_request: Option<Vec<ProcessInfo>>,
    pub process_refresh_busy: bool,
    pub process_list_initialized: bool,
    pub startup_items: Vec<StartupItem>,
    pub startup_cache: crate::ui::system_opt_page::StartupCache,
    pub settings_cache: crate::ui::settings_page::SettingsCache,
    pub startup_filter: String,
    pub startup_refresh_busy: bool,
    pub startup_initialized: bool,
    pub sysopt_startup_tab: bool,
    pub gpu_status: Option<String>,
    pub sysopt_status: Option<String>,
    pub is_boosting: bool,
    pub is_admin: bool,
    pub settings_status: Option<String>,
    pub config_load_failed: bool,
    config_writer: config_writer::ConfigWriter,
    elevation: Option<std::thread::JoinHandle<Result<bool, String>>>,
    session_lock: Option<std::fs::File>,
    pub config_lists_version: u64,
    pub process_list_version: u64,
    pub process_cache: crate::ui::process_page::ProcessCache,
    pub is_restoring: bool,
    pub action_busy: bool,
    pub boost_session: Option<BoostSession>,
    pub boost_session_running: bool,
    pub boost_started_at: Option<Instant>,
    pub session_history: Vec<session_ledger::SessionRecord>,
    pub startup_marker: Option<session_ledger::ActiveMarker>,
    pub diagnostics_status: Option<String>,
    active_marker: Option<session_ledger::ActiveMarker>,
    ledger_path: std::path::PathBuf,
    marker_path: std::path::PathBuf,
    pub blacklist_input: String,
    pub settings_blacklist_expanded: bool,
    pub detected_games: Vec<DetectedGame>,
    pub high_perf_gpu_paths: HashSet<String>,
    pub game_scan_busy: bool,
    pub game_scan_initialized: bool,
    pub(crate) game_scan_generation: u64,
    pub gpu_cache: gpu_page::GpuCache,
    boost_channel: BackgroundResult<BoostUpdate>,
    priority_watcher: priority_watch::PriorityWatcher,
    pub priority_watch_busy: bool,
    action_channel: BackgroundResult<ActionUpdate>,
    location_channel: BackgroundResult<(LocationTarget, Result<(), String>)>,
    location_busy: bool,
    monitor_control: Arc<MonitorControl>,
    close_after_work: bool,
    exit_ready: bool,
    smoke_test: Option<crate::smoke_test::SmokeTest>,
    process_channel: BackgroundResult<ProcessUpdate>,
    game_scan_channel: BackgroundResult<GameScanUpdate>,
    startup_channel: BackgroundResult<Result<Vec<StartupItem>, String>>,
}

enum BoostUpdate {
    Started(BoostResult, BoostSession),
    Restored(BoostSession, Vec<String>),
}

#[derive(Clone, Copy)]
pub enum ActionTarget {
    System,
    Gpu,
    Diagnostics,
}

#[derive(Clone, Copy)]
enum LocationTarget {
    Process,
    System,
}

/// Presentation mode for the process management page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProcessView {
    Categories,
    Tree,
    List,
}

/// Sorting mode for the advanced process list view.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProcessSort {
    MemoryDesc,
    CpuDesc,
    DiskDesc,
    NameAsc,
}

/// UI-side process information, extending the core `ProcessInfo` with
/// whitelist/blacklist membership flags for rendering status badges.
#[derive(Clone, Debug)]
pub struct ProcessInfo {
    pub name: String,
    pub pid: u32,
    pub start_time: u64,
    pub cpu_usage: f32,
    pub memory_mb: u64,
    pub is_whitelisted: bool,
    pub is_blacklisted: bool,
    pub is_protected: bool,
    pub parent_pid: Option<u32>,
    pub exe_path: Option<std::path::PathBuf>,
    pub disk_read_kib_s: f32,
    pub disk_write_kib_s: f32,
}

impl ProcessInfo {
    #[cfg(test)]
    fn refresh_membership(&mut self, config: &AppConfig) {
        use crate::core::process_manager::matches_process_name;
        self.is_whitelisted = matches_process_name(&self.name, &config.whitelist);
        self.is_blacklisted = matches_process_name(&self.name, &config.blacklist);
    }

    pub fn can_close(&self, config: &AppConfig) -> bool {
        !self.is_protected
            && self.pid != 0
            && self.pid != std::process::id()
            && !crate::core::process_manager::is_protected_process(&self.name)
            && !crate::core::process_manager::matches_process_name(&self.name, &config.whitelist)
    }
}

impl GameAcceleratorApp {
    /// Create a new application instance. Loads persisted configuration,
    /// applies the saved theme, spawns the background system monitor thread,
    /// and checks for administrator privileges.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        smoke_directory: Option<std::path::PathBuf>,
    ) -> Self {
        let (config, config_load_failed, settings_status) = match AppConfig::load() {
            Ok(config) => (config, false, None),
            Err(error) => (AppConfig::default(), true, Some(format!("⚠ {}", error))),
        };
        theme::apply(&cc.egui_ctx, config.ui_theme);

        let stats = Arc::new(Mutex::new(Arc::new(SystemStats::default())));
        let monitor_control = Arc::new(MonitorControl::default());

        let stats_clone = stats.clone();
        let control_clone = monitor_control.clone();
        std::thread::spawn(move || {
            crate::monitor::run_monitor(stats_clone, control_clone);
        });

        let ledger_path = session_ledger::ledger_path();
        let marker_path = session_ledger::marker_path();
        let session_history = session_ledger::load_records(&ledger_path);
        let startup_marker = session_ledger::load_marker(&marker_path);

        let mut app = Self {
            current_page: Page::Dashboard,
            stats,
            config,
            boost_result: None,
            last_boost_time: None,
            process_list: Vec::new(),
            process_filter: String::new(),
            process_sort: ProcessSort::MemoryDesc,
            process_status: None,
            process_view: ProcessView::Categories,
            process_expanded_groups: HashSet::new(),
            process_hide_small: true,
            process_close_request: None,
            process_refresh_busy: false,
            process_list_initialized: false,
            startup_items: Vec::new(),
            startup_cache: Default::default(),
            settings_cache: Default::default(),
            startup_filter: String::new(),
            startup_refresh_busy: false,
            startup_initialized: false,
            sysopt_startup_tab: false,
            gpu_status: None,
            sysopt_status: None,
            is_boosting: false,
            is_admin: crate::core::elevation::is_elevated(),
            boost_channel: Arc::new(Mutex::new(None)),
            priority_watcher: priority_watch::PriorityWatcher::new(),
            priority_watch_busy: false,
            settings_status,
            config_load_failed,
            config_writer: Default::default(),
            elevation: None,
            session_lock: None,
            config_lists_version: 0,
            process_list_version: 0,
            process_cache: crate::ui::process_page::ProcessCache::default(),
            is_restoring: false,
            action_busy: false,
            boost_session: None,
            boost_session_running: false,
            boost_started_at: None,
            session_history,
            startup_marker,
            diagnostics_status: None,
            active_marker: None,
            ledger_path,
            marker_path,
            blacklist_input: String::new(),
            settings_blacklist_expanded: false,
            detected_games: Vec::new(),
            high_perf_gpu_paths: HashSet::new(),
            game_scan_busy: false,
            game_scan_initialized: false,
            game_scan_generation: 0,
            gpu_cache: Default::default(),
            action_channel: Arc::new(Mutex::new(None)),
            location_channel: Arc::new(Mutex::new(None)),
            location_busy: false,
            monitor_control,
            close_after_work: false,
            exit_ready: false,
            smoke_test: smoke_directory.map(crate::smoke_test::SmokeTest::new),
            process_channel: Arc::new(Mutex::new(None)),
            game_scan_channel: Arc::new(Mutex::new(None)),
            startup_channel: Arc::new(Mutex::new(None)),
        };
        app.refresh_detected_games();
        app
    }

    /// Start a read-only background scan of local game libraries and the
    /// current Windows high-performance GPU preferences.
    pub fn refresh_detected_games(&mut self) {
        if self.close_after_work || self.exit_ready || self.game_scan_busy {
            return;
        }
        self.game_scan_busy = true;
        self.game_scan_generation = self.game_scan_generation.wrapping_add(1);
        let generation = self.game_scan_generation;
        let channel = self.game_scan_channel.clone();
        std::thread::spawn(move || {
            let games = crate::core::game_scanner::scan_local_games();
            let paths = crate::core::gpu_manager::read_high_perf_gpu_paths();
            *channel.lock() = Some((games, paths, generation));
        });
    }

    fn poll_game_scan(&mut self) {
        let update = self.game_scan_channel.lock().take();
        if let Some((games, paths, generation)) = update {
            self.game_scan_busy = false;
            if generation != self.game_scan_generation {
                // A newer GPU preference write invalidated this snapshot.
                self.refresh_detected_games();
                return;
            }
            self.detected_games = games;
            self.high_perf_gpu_paths = paths;
            self.game_scan_initialized = true;
        }
    }

    /// Kick off the boost in a background thread so the UI never blocks on the
    /// external commands and system operations it runs.
    pub fn start_boost(&mut self) {
        if self.close_after_work || self.exit_ready || self.smoke_test.is_some() {
            return;
        }
        if self.is_boosting
            || self.is_restoring
            || self.action_busy
            || self.process_refresh_busy
            || self.priority_watcher.is_busy()
            || self.session_active()
        {
            return;
        }
        if self
            .sysopt_status
            .as_deref()
            .is_some_and(|status| status.contains("加速会话已结束"))
        {
            self.sysopt_status = None;
        }
        if !self.claim_session(false) {
            return;
        }
        self.is_boosting = true;
        self.priority_watcher.reset_for_session();
        self.sync_priority_watch_busy();

        let mut marker = self.current_session_marker(session_ledger::local_timestamp());
        self.active_marker = Some(marker.clone());
        let path = self.marker_path.clone();

        let config = self.config.effective_boost_config();
        let game = config.selected_game.clone();
        let channel = self.boost_channel.clone();

        std::thread::spawn(move || {
            let (result, session) = match session_ledger::write_marker(&path, &marker) {
                Ok(()) => crate::core::run_boost(&config, game.as_deref(), |recovery| {
                    marker.recovery = Some(recovery);
                    session_ledger::write_marker(&path, &marker)
                }),
                Err(error) => (
                    BoostResult {
                        errors: vec![format!("无法建立会话恢复记录，未启动加速：{error}")],
                        ..Default::default()
                    },
                    BoostSession::default(),
                ),
            };
            *channel.lock() = Some(BoostUpdate::Started(result, session));
        });
    }

    /// Poll the boost channel; if the background thread finished, move its result
    /// into the app state. Called once per frame.
    pub fn poll_boost(&mut self) {
        let done = self.boost_channel.lock().take();
        match done {
            Some(BoostUpdate::Started(result, session)) => {
                // A completed session remains active even when the requested
                // settings were already enabled. Otherwise another click can
                // repeat irreversible process closures. A fully failed start
                // with nothing to restore may be retried immediately.
                let active = session.has_changes()
                    || result.errors.is_empty()
                    || result.processes_killed > 0;
                if active {
                    self.boost_session_running = true;
                    self.boost_started_at = Some(Instant::now());
                }
                self.boost_result = Some(result);
                let priority_applied = session.has_priority_changes();
                if priority_applied {
                    // Settings may have changed while the worker was running.
                    let selected_game = self
                        .active_marker
                        .as_ref()
                        .and_then(|marker| marker.game.as_deref())
                        .or(self.config.selected_game.as_deref());
                    // Boost already raised the running game; skip the watcher's
                    // redundant first scan until those process instances exit.
                    self.priority_watcher.mark_started_from_boost(
                        selected_game,
                        session.priority_changes(),
                        Instant::now(),
                    );
                }
                self.boost_session = active.then_some(session);
                if active {
                    if self.active_marker.is_none() {
                        self.active_marker =
                            Some(self.current_session_marker(session_ledger::local_timestamp()));
                    }
                    if let Some(marker) = self.active_marker.as_mut() {
                        marker.recovery =
                            self.boost_session.as_ref().and_then(BoostSession::recovery);
                        marker.applied = applied_changes(self.boost_result.as_ref());
                    }
                    self.persist_active_marker();
                } else {
                    self.active_marker = None;
                    session_ledger::clear_marker(&self.marker_path);
                    self.session_lock = None;
                }
                if priority_applied {
                    self.sync_priority_watch_busy();
                }
                self.sysopt_status = None;
                self.last_boost_time = Some(format_clock_time());
                self.is_boosting = false;
                self.monitor_control.request_refresh();
            }
            Some(BoostUpdate::Restored(session, errors)) => {
                self.boost_session = if errors.is_empty() {
                    None
                } else {
                    Some(session)
                };
                self.is_restoring = false;
                if errors.is_empty() {
                    self.finish_session_ledger(session_ledger::RESULT_CLEAN, Vec::new(), false);
                    self.boost_session_running = false;
                    self.boost_started_at = None;
                    self.boost_result = None;
                    self.priority_watcher.reset_for_session();
                    self.sync_priority_watch_busy();
                    self.sysopt_status = Some("✓ 加速会话已结束，原设置已恢复".to_string());
                } else {
                    self.finish_session_ledger(
                        session_ledger::RESULT_RESTORE_ERRORS,
                        errors.clone(),
                        true,
                    );
                    self.close_after_work = false;
                    self.sysopt_status =
                        Some(format!("⚠ 恢复未完成，请重试：{}", errors.join("；")));
                }
                self.monitor_control.request_refresh();
            }
            None => {}
        }
    }

    pub fn session_active(&self) -> bool {
        self.boost_session.is_some() || self.boost_session_running
    }

    pub fn has_restorable_changes(&self) -> bool {
        self.boost_session
            .as_ref()
            .is_some_and(BoostSession::has_changes)
    }

    /// Elapsed active-session time formatted as `MM:SS`.
    pub fn session_elapsed_label(&self) -> String {
        let seconds = self
            .boost_started_at
            .map_or(0, |started| started.elapsed().as_secs());
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }

    fn sync_priority_watch_busy(&mut self) {
        self.priority_watch_busy = self.priority_watcher.is_busy();
    }

    /// Apply the game priority option whenever the selected game is running
    /// during an active session, including a later relaunch in that session.
    fn watch_game_priority(&mut self) {
        if !self.session_active() && !self.priority_watcher.is_busy() {
            return;
        }
        let game = self
            .config
            .selected_game
            .as_deref()
            .filter(|game| !game.trim().is_empty());
        let enabled = self.config.effective_high_priority();
        let request = priority_watch::WatchContext {
            enabled,
            session_active: self.session_active(),
            blocked: self.is_boosting
                || self.is_restoring
                || self.boost_started_at.is_none()
                || self.action_busy
                || self.process_refresh_busy
                || self.close_after_work
                || self.exit_ready
                || self.smoke_test.is_some(),
            game,
            game_running: &|game| {
                let stats = self.stats.lock();
                crate::core::process_manager::selected_game_is_running(
                    game,
                    &stats.running_process_names,
                )
            },
            now: Instant::now(),
        };
        self.priority_watcher.watch(request);
        self.sync_priority_watch_busy();
    }

    fn poll_priority_watch(&mut self) {
        let event = self.priority_watcher.poll(Instant::now());
        self.sync_priority_watch_busy();
        if let Some(event) = event {
            let missing_session = self.boost_session.is_none();
            priority_watch::apply_event(event, &mut self.boost_session, &mut self.boost_result);
            if missing_session && self.has_restorable_changes() {
                // Hand orphaned writes to the normal asynchronous restore path.
                self.restore_boost();
                return;
            }
            if self.active_marker.is_some() {
                if let Some(marker) = self.active_marker.as_mut() {
                    marker.applied = applied_changes(self.boost_result.as_ref());
                }
                self.persist_active_marker();
            }
        }
    }

    pub fn restore_boost(&mut self) {
        if self.is_boosting
            || self.is_restoring
            || self.action_busy
            || self.priority_watcher.is_busy()
            || !self.session_active()
            || self.process_refresh_busy
        {
            return;
        }
        if !self.has_restorable_changes() {
            self.finish_session_ledger(session_ledger::RESULT_CLEAN, Vec::new(), false);
            self.boost_session_running = false;
            self.boost_started_at = None;
            self.boost_session = None;
            self.boost_result = None;
            self.priority_watcher.reset_for_session();
            self.sync_priority_watch_busy();
            self.sysopt_status = Some("✓ 加速会话已结束（本次未更改系统默认项）".to_string());
            return;
        }
        let Some(mut session) = self.boost_session.take() else {
            return;
        };
        self.is_restoring = true;
        let channel = self.boost_channel.clone();
        std::thread::spawn(move || {
            let errors = session.restore();
            *channel.lock() = Some(BoostUpdate::Restored(session, errors));
        });
    }

    fn current_session_marker(&self, started: String) -> session_ledger::ActiveMarker {
        let effective = self.config.effective_boost_config();
        session_ledger::ActiveMarker {
            recovery: None,
            started,
            game: self.config.selected_game.clone(),
            options: session_ledger::SessionOptions::from_config(&effective),
            applied: planned_changes(&effective),
            errors: Vec::new(),
        }
    }

    fn persist_active_marker(&mut self) {
        let Some(marker) = self.active_marker.as_ref() else {
            return;
        };
        if let Err(error) = session_ledger::write_marker(&self.marker_path, marker) {
            crate::error_log::log_error("session-ledger", &error);
        }
    }

    fn finish_session_ledger(&mut self, result: &str, errors: Vec<String>, keep_marker: bool) {
        let existing = self.active_marker.take();
        let mut marker = existing
            .unwrap_or_else(|| self.current_session_marker(session_ledger::local_timestamp()));
        let record = session_ledger::SessionRecord {
            started: marker.started.clone(),
            finished: session_ledger::local_timestamp(),
            game: marker.game.clone(),
            options: marker.options.clone(),
            applied: marker.applied.clone(),
            result: result.to_string(),
            errors: errors.clone(),
            duration_seconds: self
                .boost_started_at
                .map_or(0, |started| started.elapsed().as_secs()),
        };
        match session_ledger::append_record(&self.ledger_path, record.clone()) {
            Ok(records) => self.session_history = records,
            Err(error) => {
                crate::error_log::log_error("session-ledger", &error);
                self.session_history.push(record);
                if self.session_history.len() > session_ledger::MAX_RECORDS {
                    let excess = self.session_history.len() - session_ledger::MAX_RECORDS;
                    self.session_history.drain(..excess);
                }
            }
        }
        if keep_marker {
            marker.recovery = self.boost_session.as_ref().and_then(BoostSession::recovery);
            marker.errors = errors;
            if let Err(error) = session_ledger::write_marker(&self.marker_path, &marker) {
                crate::error_log::log_error("session-ledger", &error);
            }
            self.active_marker = Some(marker);
        } else {
            session_ledger::clear_marker(&self.marker_path);
            self.active_marker = None;
            self.session_lock = None;
        }
    }

    /// Acknowledge the previous-session warning and clear its marker when no
    /// new session currently owns the marker file.
    pub fn dismiss_startup_marker(&mut self) {
        if self.active_marker.is_none() && !self.claim_session(true) {
            return;
        }
        self.startup_marker = None;
        if self.active_marker.is_none() {
            session_ledger::clear_marker(&self.marker_path);
            self.session_lock = None;
        }
    }

    pub fn start_action(
        &mut self,
        target: ActionTarget,
        action: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) {
        if self.close_after_work || self.exit_ready || self.smoke_test.is_some() {
            return;
        }
        if self.action_busy || self.is_boosting || self.is_restoring || self.process_refresh_busy {
            return;
        }
        self.action_busy = true;
        let channel = self.action_channel.clone();
        std::thread::spawn(move || {
            *channel.lock() = Some((target, action()));
        });
    }

    pub fn save_config(&mut self) {
        if self.close_after_work || self.exit_ready || self.smoke_test.is_some() {
            return;
        }
        if self.config_load_failed && !self.config_writer.busy() {
            self.settings_status = Some(
                "⚠ 原配置文件未能正常加载，已保留；请到「偏好设置」点击「保存设置」或「恢复默认」以备份后覆盖"
                    .to_string(),
            );
            return;
        }
        self.queue_config(false);
    }

    /// Only explicit saves can replace a malformed file after backing it up.
    pub fn overwrite_config_with_backup(&mut self) {
        if !self.close_after_work && !self.exit_ready && self.smoke_test.is_none() {
            self.queue_config(true);
        }
    }

    fn poll_action(&mut self) {
        let done = self.action_channel.lock().take();
        if let Some((target, result)) = done {
            let status = Some(match result {
                Ok(message) if message.starts_with(['✓', '⚠']) => message,
                Ok(message) => format!("✓ {}", message),
                Err(error) => format!("⚠ {}", error),
            });
            let refresh_startup =
                matches!(target, ActionTarget::System) && self.startup_initialized;
            match target {
                ActionTarget::System => self.sysopt_status = status,
                ActionTarget::Gpu => {
                    self.gpu_status = status;
                    self.game_scan_generation = self.game_scan_generation.wrapping_add(1);
                    if !self.game_scan_busy {
                        self.refresh_detected_games();
                    }
                }
                ActionTarget::Diagnostics => self.diagnostics_status = status,
            }
            self.action_busy = false;
            self.monitor_control.request_refresh();
            if refresh_startup && !self.close_after_work && !self.exit_ready {
                self.refresh_startup_items();
            }
        }
    }

    /// Load startup entries on a worker thread so registry enumeration never
    /// blocks the UI frame.
    pub fn refresh_startup_items(&mut self) {
        if self.close_after_work || self.exit_ready || self.startup_refresh_busy {
            return;
        }
        self.startup_refresh_busy = true;
        let channel = self.startup_channel.clone();
        std::thread::spawn(move || {
            *channel.lock() = Some(crate::core::startup_manager::list_startup_items());
        });
    }

    fn poll_startup_items(&mut self) {
        let done = self.startup_channel.lock().take();
        if let Some(result) = done {
            self.startup_refresh_busy = false;
            match result {
                Ok(items) => {
                    self.startup_items = items;
                    self.startup_cache = Default::default();
                }
                Err(error) => {
                    self.sysopt_status = Some(format!("⚠ {}", error));
                }
            }
            self.startup_initialized = true;
        }
    }

    /// Open Explorer with the executable selected. The filesystem checks and
    /// Explorer launch run on a worker thread so slow paths never stall a frame.
    pub fn open_process_location(&mut self, path: &std::path::Path) {
        if self.smoke_test.is_some()
            || self.close_after_work
            || self.exit_ready
            || self.location_busy
        {
            return;
        }
        self.location_busy = true;
        let target = if self.current_page == Page::SystemOpt {
            LocationTarget::System
        } else {
            LocationTarget::Process
        };
        let path = path.to_path_buf();
        let channel = self.location_channel.clone();
        std::thread::spawn(move || {
            let result = crate::core::process_location::open_process_location(&path);
            *channel.lock() = Some((target, result));
        });
    }

    fn poll_location(&mut self) {
        let done = self.location_channel.lock().take();
        if let Some((target, result)) = done {
            self.location_busy = false;
            let message = match result {
                Ok(()) => "✓ 已在资源管理器中定位程序文件".to_string(),
                Err(error) => format!("⚠ {}", error),
            };
            match target {
                LocationTarget::System => self.sysopt_status = Some(message),
                LocationTarget::Process => self.process_status = Some(message),
            }
        }
    }

    pub fn refresh_processes(&mut self) {
        if self.close_after_work || self.exit_ready {
            return;
        }
        if self.process_refresh_busy {
            return;
        }
        self.process_refresh_busy = true;
        let channel = self.process_channel.clone();
        std::thread::spawn(move || {
            *channel.lock() = Some((crate::core::process_manager::get_process_list(), None));
        });
    }

    pub fn close_processes(&mut self, processes: Vec<ProcessInfo>) {
        if self.close_after_work || self.exit_ready || self.smoke_test.is_some() {
            return;
        }
        if self.process_refresh_busy || self.is_boosting || self.is_restoring || self.action_busy {
            return;
        }
        self.process_refresh_busy = true;
        let channel = self.process_channel.clone();
        let whitelist = self.config.whitelist.clone();
        // Recheck the live configuration even if a caller supplies stale rows.
        let processes: Vec<_> = processes
            .into_iter()
            .filter(|process| process.can_close(&self.config))
            .map(|process| (process.pid, process.name, process.start_time))
            .collect();
        std::thread::spawn(move || {
            let report =
                crate::core::process_manager::close_selected_processes(processes, &whitelist);
            let killed = report.closed;
            let failures = report.failures;
            let status = if failures.is_empty() {
                format!("✓ 已结束 {} 个已选择的进程", killed)
            } else {
                format!("⚠ 已结束 {} 个进程；{}", killed, failures.join("；"))
            };
            *channel.lock() = Some((
                crate::core::process_manager::get_process_list(),
                Some(status),
            ));
        });
    }

    fn poll_processes(&mut self) {
        let done = self.process_channel.lock().take();
        if let Some((processes, status)) = done {
            self.process_list = processes
                .into_iter()
                .map(|process| ProcessInfo {
                    is_whitelisted: false,
                    is_blacklisted: false,
                    is_protected: process.is_protected,
                    name: process.name,
                    pid: process.pid,
                    start_time: process.start_time,
                    cpu_usage: process.cpu_usage,
                    memory_mb: process.memory_mb,
                    parent_pid: process.parent_pid,
                    exe_path: process.exe_path,
                    disk_read_kib_s: process.disk_read_kib_s,
                    disk_write_kib_s: process.disk_write_kib_s,
                })
                .collect();
            self.process_list_version = self.process_list_version.wrapping_add(1);
            self.sync_process_list_flags();
            if status.is_some() {
                self.process_status = status;
            }
            self.process_refresh_busy = false;
            self.process_list_initialized = true;
        }
    }

    /// Recompute whitelist and blacklist membership for every listed process.
    pub fn sync_process_list_flags(&mut self) {
        use crate::core::process_manager::normalize_exe_name;
        let whitelist: HashSet<String> = self
            .config
            .whitelist
            .iter()
            .map(|entry| normalize_exe_name(entry))
            .collect();
        let blacklist: HashSet<String> = self
            .config
            .blacklist
            .iter()
            .map(|entry| normalize_exe_name(entry))
            .collect();
        for process in &mut self.process_list {
            let name = normalize_exe_name(&process.name);
            process.is_whitelisted = whitelist.contains(&name);
            process.is_blacklisted = blacklist.contains(&name);
        }
        self.config_lists_version = self.config_lists_version.wrapping_add(1);
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let p = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            let left_width = (ui.available_width() - 360.0).max(140.0);
            ui.vertical(|ui| {
                ui.set_width(left_width);
                ui.set_max_width(left_width);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(
                    egui::RichText::new(self.current_page.title())
                        .size(22.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(self.current_page.description())
                            .size(13.0)
                            .color(p.text_primary),
                    )
                    .truncate(),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_restart = !self.config_writer.busy()
                    && !self.is_boosting
                    && !self.is_restoring
                    && !self.action_busy
                    && !self.process_refresh_busy
                    && !self.priority_watcher.is_busy()
                    && !self.session_active();
                if self.is_admin {
                    crate::ui::widgets::status_badge(ui, "管理员模式", p.success);
                } else if ui
                    .add_enabled(
                        can_restart,
                        theme::secondary_button(ui, "普通权限 · 提权重启")
                            .min_size(egui::vec2(142.0, 30.0)),
                    )
                    .on_hover_text("大部分功能无需管理员权限；修改系统设置或权限不足时再提权重启。")
                    .clicked()
                {
                    self.elevation = Some(std::thread::spawn(
                        crate::core::elevation::try_elevate_if_needed,
                    ));
                }

                let selector_fill = if p.glass {
                    theme::with_alpha(p.surface, 150)
                } else {
                    p.surface
                };
                let selector_stroke = if p.glass {
                    theme::with_alpha(egui::Color32::WHITE, 26)
                } else {
                    p.divider
                };
                egui::Frame::none()
                    .fill(selector_fill)
                    .stroke(egui::Stroke::new(1.0_f32, selector_stroke))
                    .rounding(egui::Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(2.0))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.spacing_mut().button_padding = egui::vec2(7.0, 3.0);
                        ui.spacing_mut().interact_size.y = 26.0;
                        // In the inherited right-to-left flow, iterating the
                        // themes in reverse keeps them left-to-right on screen.
                        for choice in UiTheme::ALL.into_iter().rev() {
                            let selected = self.config.ui_theme == choice;
                            let fill = if selected {
                                if p.is_dark {
                                    p.surface_hover
                                } else {
                                    p.card_bg
                                }
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            let button = egui::Button::new(
                                egui::RichText::new(choice.label())
                                    .size(12.0)
                                    .color(if selected {
                                        p.text_primary
                                    } else {
                                        p.text_secondary
                                    }),
                            )
                            .fill(fill)
                            .stroke(if selected {
                                egui::Stroke::new(1.0_f32, p.card_border)
                            } else {
                                egui::Stroke::NONE
                            })
                            .rounding(egui::Rounding::same(6.0))
                            .min_size(egui::vec2(0.0, 26.0));
                            if ui.add(button).clicked() && !selected {
                                self.config.ui_theme = choice;
                                theme::apply(ui.ctx(), choice);
                                self.save_config();
                            }
                        }
                    });
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(10.0);
    }
}

/// Requested system changes derived from the active configuration.
fn planned_changes(config: &AppConfig) -> Vec<String> {
    let mut changes = Vec::new();
    if config.enable_high_perf_power {
        changes.push("切换高性能电源计划".to_string());
    }
    if config.enable_game_mode {
        changes.push("开启 Windows 游戏模式".to_string());
    }
    if config.set_high_priority {
        changes.push("提升目标游戏进程优先级".to_string());
    }
    if config.kill_background_processes {
        changes.push("关闭黑名单后台进程".to_string());
    }
    if config.clean_memory {
        changes.push("清理内存工作集".to_string());
    }
    changes
}

/// Actual changes reported by the latest boost result.
fn applied_changes(result: Option<&BoostResult>) -> Vec<String> {
    let Some(result) = result else {
        return Vec::new();
    };
    let mut changes = Vec::new();
    if result.power_plan_changed {
        changes.push("已切换高性能电源计划".to_string());
    }
    if result.game_mode_enabled {
        changes.push("已开启 Windows 游戏模式".to_string());
    }
    if result.priority_boosted {
        changes.push("已提升游戏进程优先级".to_string());
    }
    if result.processes_killed > 0 {
        changes.push(format!("已关闭 {} 个后台进程", result.processes_killed));
    }
    if result.memory_freed_mb > 0 {
        changes.push(format!("已释放 {} MB 内存", result.memory_freed_mb));
    }
    changes
}

fn startup_marker_banner(ui: &mut egui::Ui, marker: &session_ledger::ActiveMarker) -> (bool, bool) {
    let p = theme::current(ui.ctx());
    let started = if marker.started.trim().is_empty() {
        "未知时间"
    } else {
        marker.started.as_str()
    };
    let game = marker
        .game
        .as_deref()
        .filter(|game| !game.trim().is_empty())
        .map(game_display_name)
        .unwrap_or("未选择目标游戏");
    let mut message = format!(
        "上次加速会话（{} · {}）未完成恢复，电源计划、Windows 游戏模式或目标游戏优先级可能仍保持加速状态。",
        game, started
    );
    if !marker.errors.is_empty() {
        message.push_str(&format!("记录的恢复错误：{}", marker.errors.join("；")));
    }
    let mut dismissed = false;
    let mut recover = false;
    ui.add_space(10.0);
    egui::Frame::none()
        .fill(p.warning_bg)
        .rounding(egui::Rounding::same(8.0))
        .stroke(egui::Stroke::new(1.0_f32, theme::with_alpha(p.warning, 55)))
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(message).size(13.0).color(p.warning));
                let label = if marker.recovery.is_some() {
                    recover = ui
                        .add(theme::primary_button(ui, "恢复电源与游戏模式"))
                        .clicked();
                    "放弃恢复并清除记录"
                } else {
                    "知道了"
                };
                if ui.add(theme::secondary_button(ui, label)).clicked() {
                    dismissed = true;
                }
            });
        });
    ui.add_space(4.0);
    (dismissed, recover)
}

/// Local wall-clock timestamp for the "last action" label.
#[cfg(windows)]
fn format_clock_time() -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: `GetLocalTime` writes every field of the aligned `SYSTEMTIME`
    // before returning, so the value is fully initialized when read.
    let time = unsafe {
        let mut time = std::mem::MaybeUninit::<SYSTEMTIME>::uninit();
        GetLocalTime(time.as_mut_ptr());
        time.assume_init()
    };
    format!("{:02}:{:02}:{:02}", time.wHour, time.wMinute, time.wSecond)
}

#[cfg(not(windows))]
fn format_clock_time() -> String {
    let utc_seconds = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        % 86400;
    format!(
        "{:02}:{:02}:{:02} UTC",
        utc_seconds / 3600,
        (utc_seconds % 3600) / 60,
        utc_seconds % 60
    )
}

/// Friendly preset name for a process basename or executable path.
pub fn game_display_name(game: &str) -> &str {
    let trimmed = game.trim().trim_matches('"');
    let file = trimmed.rsplit(['\\', '/']).next().unwrap_or_default();
    if file.eq_ignore_ascii_case("valorant-win64-shipping.exe") {
        "无畏契约"
    } else if file.eq_ignore_ascii_case("league of legends.exe") {
        "英雄联盟"
    } else if file.eq_ignore_ascii_case("crossfire.exe")
        || file.eq_ignore_ascii_case("crossfire_x64.exe")
    {
        "穿越火线"
    } else if file.eq_ignore_ascii_case("nzmclient.exe") {
        "逆战：未来"
    } else if file.eq_ignore_ascii_case("cs2.exe") {
        "CS2"
    } else {
        game.rsplit(['\\', '/']).next().unwrap_or(game)
    }
}

impl eframe::App for GameAcceleratorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let minimized = ctx.input(|input| input.viewport().minimized.unwrap_or(false));
        self.monitor_control.set_reduced(minimized);
        ctx.request_repaint_after(if minimized {
            MINIMIZED_REPAINT_INTERVAL
        } else {
            ACTIVE_REPAINT_INTERVAL
        });

        // Pick up the result of any in-flight background boost.
        self.poll_boost();
        self.poll_config_writer(false);
        if self
            .elevation
            .as_ref()
            .is_some_and(|worker| worker.is_finished())
        {
            match self.elevation.take().unwrap().join() {
                Ok(Ok(true)) => self.close_after_work = true,
                Ok(Ok(false)) => {}
                Ok(Err(error)) => self.sysopt_status = Some(format!("⚠ {error}")),
                Err(_) => self.sysopt_status = Some("⚠ 提权任务意外中断".into()),
            }
        }
        self.poll_action();
        self.poll_location();
        self.poll_processes();
        self.poll_game_scan();
        self.poll_startup_items();
        crate::ui::settings_page::poll_game_picker(self);
        self.watch_game_priority();
        self.poll_priority_watch();
        if self.smoke_test.is_some() {
            let stats = self.stats.lock().clone();
            if let Some(test) = &mut self.smoke_test {
                match test.poll(ctx, &stats) {
                    Ok(Some(page)) => {
                        self.current_page = page;
                        if page == Page::Process {
                            self.process_view = test.process_view();
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        eprintln!("{}", error);
                        std::process::exit(1);
                    }
                }
            }
        }

        // Wait for in-flight changes and restore them before a normal close.
        // An active session with nothing to restore does not delay closing.
        if !self.exit_ready
            && ctx.input(|input| input.viewport().close_requested())
            && (self.is_boosting
                || self.is_restoring
                || self.action_busy
                || self.process_refresh_busy
                || self.priority_watcher.is_busy()
                || self.config_writer.busy()
                || self.elevation.is_some()
                || self.has_restorable_changes())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_after_work = true;
            self.process_close_request = None;
        }
        if self.close_after_work
            && !self.config_writer.busy()
            && self.elevation.is_none()
            && !self.is_boosting
            && !self.is_restoring
            && !self.action_busy
            && !self.process_refresh_busy
            && !self.priority_watcher.is_busy()
        {
            if self.has_restorable_changes() {
                self.restore_boost();
            } else {
                self.exit_ready = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        // Keep worker completion and close/restore handling alive when hidden.
        if minimized && self.smoke_test.is_none() {
            return;
        }
        theme::paint_backdrop(ctx);
        let sidebar_palette = theme::current(ctx);
        let sidebar_fill = if sidebar_palette.glass {
            theme::with_alpha(sidebar_palette.sidebar_bg, 140)
        } else {
            sidebar_palette.sidebar_bg
        };
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(208.0)
            .frame(
                egui::Frame::none()
                    .fill(sidebar_fill)
                    .inner_margin(egui::Margin::symmetric(16.0, 22.0)),
            )
            .show(ctx, |ui| {
                if self.close_after_work || self.exit_ready || self.elevation.is_some() {
                    ui.disable();
                }
                let p = theme::current(ui.ctx());
                let panel_rect = ui.clip_rect();
                ui.painter().vline(
                    panel_rect.right() - 0.5,
                    panel_rect.y_range(),
                    egui::Stroke::new(1.0_f32, p.card_border),
                );
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                    let time = ui.ctx().input(|input| input.time) as f32;
                    theme::liquid_metal_badge(ui.painter(), rect, 10.0, time);
                    crate::ui::icons::paint(
                        ui.painter(),
                        rect.shrink(8.0),
                        crate::ui::icons::Icon::AppLogo,
                        p.accent_fg,
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("游戏加速器")
                                .size(17.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(
                            egui::RichText::new("GAME ACCELERATOR")
                                .size(11.0)
                                .color(p.text_secondary),
                        );
                    });
                });
                ui.add_space(28.0);
                for (page, icon) in [
                    (Page::Dashboard, crate::ui::icons::Icon::Overview),
                    (Page::Process, crate::ui::icons::Icon::Processes),
                    (Page::Gpu, crate::ui::icons::Icon::Gpu),
                    (Page::SystemOpt, crate::ui::icons::Icon::Sliders),
                    (Page::Settings, crate::ui::icons::Icon::Settings),
                ] {
                    if navigation_row(ui, page.title(), icon, self.current_page == page).clicked() {
                        self.current_page = page;
                    }
                    ui.add_space(5.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.label(
                        egui::RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION")))
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                    ui.add_space(10.0);
                    let card_width = ui.available_width();
                    ui.allocate_ui_with_layout(
                        egui::vec2(card_width, 58.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::Frame::none()
                                .fill(p.card_bg)
                                .rounding(egui::Rounding::same(10.0))
                                .stroke(egui::Stroke::new(1.0_f32, p.divider))
                                .inner_margin(egui::Margin::same(12.0))
                                .show(ui, |ui| {
                                    ui.set_min_width((card_width - 24.0).max(10.0));
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    ui.horizontal(|ui| {
                                        crate::ui::widgets::activity_orb(
                                            ui,
                                            p.success,
                                            self.session_active(),
                                            12.0,
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(if self.session_active() {
                                                    format!(
                                                        "加速中 · {}",
                                                        self.session_elapsed_label()
                                                    )
                                                } else {
                                                    "资源监控运行中".to_string()
                                                })
                                                .size(12.0)
                                                .color(p.text_secondary),
                                            )
                                            .truncate(),
                                        );
                                    });
                                    let detail = if self.session_active() {
                                        self.config
                                            .selected_game
                                            .as_deref()
                                            .map(|game| {
                                                format!("目标游戏 · {}", game_display_name(game))
                                            })
                                            .unwrap_or_else(|| "系统优化进行中".to_string())
                                    } else {
                                        self.config
                                            .selected_game
                                            .as_deref()
                                            .map(|game| {
                                                format!("目标游戏 · {}", game_display_name(game))
                                            })
                                            .unwrap_or_else(|| "手动启动 · 按需优化".to_string())
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(detail)
                                                .size(12.0)
                                                .color(p.text_secondary),
                                        )
                                        .truncate(),
                                    );
                                });
                        },
                    );
                });
            });

        let central_palette = theme::current(ctx);
        let central_fill = if central_palette.glass {
            egui::Color32::TRANSPARENT
        } else {
            central_palette.bg
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(central_fill)
                    .inner_margin(egui::Margin::symmetric(28.0, 20.0)),
            )
            .show(ctx, |ui| {
                if self.close_after_work || self.exit_ready || self.elevation.is_some() {
                    ui.disable();
                }
                self.top_bar(ui);
                if let Some(marker) = &self.startup_marker {
                    let (dismiss, recover) = startup_marker_banner(ui, marker);
                    if recover {
                        self.recover_previous_session();
                    } else if dismiss {
                        self.dismiss_startup_marker();
                    }
                }
                if let Some(status) = &self.sysopt_status {
                    if self.current_page != Page::SystemOpt {
                        let color = if status.starts_with('✓') {
                            theme::current(ui.ctx()).success
                        } else {
                            theme::current(ui.ctx()).warning
                        };
                        crate::ui::widgets::notice(ui, status, color);
                    }
                }
                if let Some(status) = &self.settings_status {
                    if self.current_page != Page::Settings && status.starts_with('⚠') {
                        crate::ui::widgets::notice(ui, status, theme::current(ui.ctx()).warning);
                    }
                }
                match self.current_page {
                    Page::Dashboard => dashboard::show(self, ui),
                    Page::Process => process_page::show(self, ui),
                    Page::Gpu => gpu_page::show(self, ui),
                    Page::SystemOpt => system_opt_page::show(self, ui),
                    Page::Settings => settings_page::show(self, ui),
                };
            });
        let page_ready = match self.current_page {
            Page::Process => !self.process_refresh_busy && !self.process_list.is_empty(),
            Page::Gpu => !self.game_scan_busy && self.gpu_cache.ready(),
            _ => true,
        };
        if page_ready && self.smoke_test.is_some() {
            let stats = self.stats.lock().clone();
            if let Some(test) = self.smoke_test.as_mut() {
                test.request_capture(ctx, &stats);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.monitor_control.stop();
        self.poll_config_writer(true);
        if self.is_boosting || self.is_restoring {
            // An unexpected shutdown can bypass CancelClose. The worker still
            // owns the session, so leave its recovery journal for next launch.
            return;
        }
        if let Some(event) = self.priority_watcher.finish_worker(Instant::now()) {
            priority_watch::apply_event(event, &mut self.boost_session, &mut self.boost_result);
        }
        let mut restore_errors = Vec::new();
        if let Some(session) = &mut self.boost_session {
            for error in session.restore() {
                eprintln!("Restore: {}", error);
                crate::error_log::log_error("on_exit", &error);
                restore_errors.push(error);
            }
        }
        if !restore_errors.is_empty() {
            self.finish_session_ledger(session_ledger::RESULT_ABNORMAL, restore_errors, true);
        } else if self.active_marker.is_some() {
            self.finish_session_ledger(session_ledger::RESULT_CLEAN, Vec::new(), false);
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.smoke_test.is_some() {
            // Keep the live visual style while preventing input from triggering actions.
            input
                .events
                .retain(|event| matches!(event, egui::Event::Screenshot { .. }));
        }
    }
    fn persist_egui_memory(&self) -> bool {
        self.smoke_test.is_none()
    }
}

fn navigation_row(
    ui: &mut egui::Ui,
    label: &str,
    icon: crate::ui::icons::Icon,
    selected: bool,
) -> egui::Response {
    let p = theme::current(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 44.0), egui::Sense::click());
    let selected_t =
        ui.ctx()
            .animate_bool_with_time(ui.id().with(("nav_selected", label)), selected, 0.18);
    let hover_t = ui.ctx().animate_bool_with_time(
        ui.id().with(("nav_hover", label)),
        response.hovered(),
        0.12,
    );
    let hover_fill = theme::lerp_color(
        egui::Color32::TRANSPARENT,
        theme::with_alpha(p.surface, 255),
        hover_t,
    );
    let background = theme::lerp_color(hover_fill, p.accent_bg, selected_t);
    ui.painter()
        .rect_filled(rect, egui::Rounding::same(8.0), background);
    if selected_t > 0.01 {
        theme::paint_glow_border(ui.painter(), rect, 8.0, p.glow, selected_t * 0.7, None);
    }
    let color = theme::lerp_color(
        if hover_t > 0.01 {
            theme::lerp_color(p.text_secondary, p.text_primary, hover_t)
        } else {
            p.text_secondary
        },
        p.accent_text,
        selected_t,
    );
    if selected_t > 0.01 {
        ui.painter().rect_filled(
            egui::Rect::from_center_size(
                egui::pos2(rect.left() + 2.0, rect.center().y),
                egui::vec2(3.0, 20.0 * selected_t),
            ),
            egui::Rounding::same(2.0),
            p.accent,
        );
    }
    crate::ui::icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(
            egui::pos2(rect.left() + 24.0, rect.center().y),
            egui::vec2(18.0, 18.0),
        ),
        icon,
        color,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 44.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.0),
        color,
    );
    response
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn test_data_paths() -> (std::path::PathBuf, std::path::PathBuf) {
        let directory = std::env::temp_dir().join(format!(
            "game-accelerator-app-ledger-{}-{}",
            std::process::id(),
            TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        (
            directory.join("session-ledger.toml"),
            directory.join("active-session.toml"),
        )
    }

    fn cleanup_ledger_dir(app: &GameAcceleratorApp) {
        if let Some(parent) = app.ledger_path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    /// No monitor thread, config I/O, elevation check, or system writes.
    fn idle_app() -> GameAcceleratorApp {
        let (ledger_path, marker_path) = test_data_paths();
        GameAcceleratorApp {
            current_page: Page::Dashboard,
            stats: Arc::new(Mutex::new(Arc::new(SystemStats::default()))),
            config: AppConfig {
                enable_game_mode: false,
                enable_high_perf_power: false,
                ..Default::default()
            },
            boost_result: None,
            last_boost_time: None,
            process_list: Vec::new(),
            process_filter: String::new(),
            process_sort: ProcessSort::MemoryDesc,
            process_status: None,
            process_view: ProcessView::Categories,
            process_expanded_groups: HashSet::new(),
            process_hide_small: true,
            process_close_request: None,
            process_refresh_busy: false,
            process_list_initialized: false,
            startup_items: Vec::new(),
            startup_cache: Default::default(),
            settings_cache: Default::default(),
            startup_filter: String::new(),
            startup_refresh_busy: false,
            startup_initialized: false,
            sysopt_startup_tab: false,
            gpu_status: None,
            sysopt_status: None,
            is_boosting: false,
            is_admin: false,
            settings_status: None,
            config_load_failed: false,
            config_writer: Default::default(),
            elevation: None,
            session_lock: None,
            config_lists_version: 0,
            process_list_version: 0,
            process_cache: crate::ui::process_page::ProcessCache::default(),
            is_restoring: false,
            action_busy: false,
            boost_session: None,
            boost_session_running: false,
            boost_started_at: None,
            session_history: Vec::new(),
            startup_marker: None,
            diagnostics_status: None,
            active_marker: None,
            ledger_path,
            marker_path,
            blacklist_input: String::new(),
            settings_blacklist_expanded: false,
            detected_games: Vec::new(),
            high_perf_gpu_paths: HashSet::new(),
            game_scan_busy: false,
            game_scan_initialized: false,
            game_scan_generation: 0,
            gpu_cache: Default::default(),
            boost_channel: Arc::new(Mutex::new(None)),
            priority_watcher: priority_watch::PriorityWatcher::new(),
            priority_watch_busy: false,
            action_channel: Arc::new(Mutex::new(None)),
            location_channel: Arc::new(Mutex::new(None)),
            location_busy: false,
            monitor_control: Arc::new(MonitorControl::default()),
            close_after_work: false,
            exit_ready: false,
            smoke_test: None,
            process_channel: Arc::new(Mutex::new(None)),
            game_scan_channel: Arc::new(Mutex::new(None)),
            startup_channel: Arc::new(Mutex::new(None)),
        }
    }

    #[test]
    fn save_config_refuses_malformed_overwrite_until_explicit_backup() {
        let mut app = idle_app();
        app.config_load_failed = true;
        app.config.selected_game = Some("crossfire.exe".to_string());
        app.save_config();
        assert!(app.config_load_failed);
        assert!(app
            .settings_status
            .as_deref()
            .is_some_and(|status| status.starts_with('⚠') && status.contains("已保留")));

        app.smoke_test = Some(crate::smoke_test::SmokeTest::new(std::env::temp_dir()));
        app.overwrite_config_with_backup();
        assert!(app.config_load_failed);
    }

    #[test]
    fn duplicate_location_request_is_ignored_while_busy() {
        let mut app = idle_app();
        app.current_page = Page::SystemOpt;
        app.location_busy = true;
        *app.location_channel.lock() = Some((LocationTarget::System, Err("in flight".to_string())));
        let missing = std::env::temp_dir().join(format!(
            "game-accelerator-missing-location-{}.exe",
            std::process::id()
        ));
        app.open_process_location(&missing);
        assert!(app.location_busy);
        assert!(
            matches!(app.location_channel.lock().as_ref(), Some((_, Err(message))) if message == "in flight")
        );

        app.poll_location();
        assert!(!app.location_busy);
        assert!(app.location_channel.lock().is_none());
        assert!(app
            .sysopt_status
            .as_deref()
            .is_some_and(|status| status.starts_with('⚠') && status.contains("in flight")));
        assert!(app.process_status.is_none());
    }

    #[test]
    fn open_process_location_tracks_pending_request_until_polled() {
        let mut app = idle_app();
        app.current_page = Page::Process;
        let missing = std::env::temp_dir().join(format!(
            "game-accelerator-missing-location-{}.exe",
            std::process::id()
        ));
        app.open_process_location(&missing);
        assert!(app.location_busy);
        for _ in 0..200 {
            app.poll_location();
            if !app.location_busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!app.location_busy);
        assert!(app
            .process_status
            .as_deref()
            .is_some_and(|status| status.starts_with('⚠')));
        assert!(app.sysopt_status.is_none());
    }

    #[test]
    fn sync_flags_bumps_lists_version_and_matches_normalized_paths() {
        let mut app = idle_app();
        let before = app.config_lists_version;
        app.config.whitelist = [r#" "C:\Browser\CHROME.EXE" "#.to_string()]
            .into_iter()
            .collect();
        app.config.blacklist = ["/apps/Chrome.exe".to_string()].into_iter().collect();
        app.process_list = vec![process("chrome.exe", 1), process("notepad.exe", 2)];
        app.sync_process_list_flags();
        assert_eq!(app.config_lists_version, before.wrapping_add(1));
        assert!(app.process_list[0].is_whitelisted);
        assert!(app.process_list[0].is_blacklisted);
        assert!(!app.process_list[1].is_whitelisted);
        assert!(!app.process_list[1].is_blacklisted);
    }

    #[test]
    fn process_poll_matches_full_path_user_lists() {
        let mut app = idle_app();
        app.config
            .whitelist
            .insert(r#" "C:\Browser\CHROME.EXE" "#.to_string());
        app.config.blacklist.insert("/apps/chrome.exe".to_string());
        *app.process_channel.lock() = Some((
            vec![crate::core::process_manager::ProcessInfo {
                name: "chrome.exe".to_string(),
                pid: 10,
                start_time: 1_234,
                cpu_usage: 0.0,
                memory_mb: 100,
                is_protected: false,
                parent_pid: None,
                exe_path: None,
                disk_read_kib_s: 0.0,
                disk_write_kib_s: 0.0,
            }],
            None,
        ));
        app.poll_processes();
        assert!(app.process_list[0].is_whitelisted);
        assert!(app.process_list[0].is_blacklisted);
        assert_eq!(app.process_list[0].start_time, 1_234);
    }

    #[test]
    fn successful_noop_session_stays_active_and_rejects_duplicate_start() {
        let mut app = idle_app();
        *app.boost_channel.lock() = Some(BoostUpdate::Started(
            BoostResult::default(),
            BoostSession::default(),
        ));
        app.poll_boost();
        assert!(
            app.session_active(),
            "a completed session need not own changed settings"
        );
        app.start_boost();
        assert!(
            !app.is_boosting,
            "a duplicate click must not rerun process closures"
        );
        assert!(app.boost_channel.lock().is_none());
    }

    #[test]
    fn boost_start_tracks_actual_priority_change_identities() {
        let mut app = idle_app();
        app.config.selected_game = Some("cs2.exe".to_string());
        let creation_time = 133_000_000_000_000_000;
        let change = crate::core::game_priority::PriorityChange {
            pid: 4242,
            exe_name: "cs2.exe".to_string(),
            original_class: 0x20,
            applied_class: crate::core::game_priority::GAME_PRIORITY_CLASS,
            creation_time,
        };
        let mut session = BoostSession::default();
        session.add_priority_changes(vec![change]);
        *app.boost_channel.lock() = Some(BoostUpdate::Started(BoostResult::default(), session));
        app.poll_boost();
        assert!(app.session_active());
        assert_eq!(
            app.priority_watcher.tracked_identities(),
            &[crate::core::game_priority::ProcessIdentity {
                pid: 4242,
                creation_time,
            }]
        );
    }

    #[test]
    fn successful_stop_releases_session() {
        let mut app = idle_app();
        app.boost_session = Some(BoostSession::default());
        app.is_restoring = true;
        *app.boost_channel.lock() =
            Some(BoostUpdate::Restored(BoostSession::default(), Vec::new()));
        app.poll_boost();
        assert!(app.boost_session.is_none());
        assert!(!app.session_active());
        assert!(!app.is_restoring);
        assert!(app.sysopt_status.as_deref().unwrap().starts_with('✓'));
    }

    #[test]
    fn new_session_clears_previous_stop_status() {
        let mut app = idle_app();
        app.sysopt_status = Some("✓ 加速会话已结束".to_string());
        *app.boost_channel.lock() = Some(BoostUpdate::Started(
            BoostResult::default(),
            BoostSession::default(),
        ));
        app.poll_boost();
        assert!(app.session_active());
        assert!(app.sysopt_status.is_none());
    }

    #[test]
    fn completely_failed_start_leaves_no_active_session() {
        let mut app = idle_app();
        *app.boost_channel.lock() = Some(BoostUpdate::Started(
            BoostResult {
                errors: vec!["power unavailable".to_string()],
                ..Default::default()
            },
            BoostSession::default(),
        ));
        app.poll_boost();
        assert!(app.boost_session.is_none());
        assert!(!app.session_active());
        assert!(!app.is_boosting);
        assert_eq!(
            app.boost_result.as_ref().unwrap().errors,
            ["power unavailable"]
        );
    }

    #[test]
    fn partial_process_success_keeps_session_active_without_reversible_changes() {
        let mut app = idle_app();
        *app.boost_channel.lock() = Some(BoostUpdate::Started(
            BoostResult {
                processes_killed: 1,
                errors: vec!["one process could not close".to_string()],
                ..Default::default()
            },
            BoostSession::default(),
        ));
        app.poll_boost();
        assert!(app.session_active());
        assert_eq!(app.boost_result.as_ref().unwrap().processes_killed, 1);
    }

    #[test]
    fn smoke_capture_keeps_pixels_but_blocks_interactive_events() {
        use eframe::App;
        let mut app = idle_app();
        app.smoke_test = Some(crate::smoke_test::SmokeTest::new(std::env::temp_dir()));
        let mut input = egui::RawInput::default();
        input
            .events
            .push(egui::Event::PointerMoved(egui::pos2(100.0, 100.0)));
        input.events.push(egui::Event::Text("typing".to_string()));
        input.events.push(egui::Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            image: Arc::new(egui::ColorImage::new([1, 1], egui::Color32::WHITE)),
        });
        app.raw_input_hook(&egui::Context::default(), &mut input);
        assert_eq!(input.events.len(), 1);
        assert!(matches!(input.events[0], egui::Event::Screenshot { .. }));
    }
    fn assert_modifying_tasks_stay_idle(app: &mut GameAcceleratorApp) {
        app.start_boost();
        app.start_action(ActionTarget::System, || Ok("test action".to_string()));
        app.close_processes(Vec::new());
        assert!(!app.is_boosting);
        assert!(!app.action_busy);
        assert!(!app.process_refresh_busy);
        assert!(app.boost_channel.lock().is_none());
    }

    fn process(name: &str, pid: u32) -> ProcessInfo {
        ProcessInfo {
            name: name.to_string(),
            pid,
            start_time: 0,
            cpu_usage: 0.0,
            memory_mb: 0,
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
    fn syncing_flags_is_case_insensitive_for_every_row() {
        let mut app = idle_app();
        app.config.whitelist = ["Chrome.exe".to_string()].into_iter().collect();
        app.config.blacklist = ["MSEDGEWEBVIEW2.exe".to_string()].into_iter().collect();
        app.process_list = vec![
            process("chrome.exe", 1),
            process("CHROME.EXE", 2),
            process("msedgewebview2.exe", 3),
            process("notepad.exe", 4),
        ];
        app.sync_process_list_flags();
        assert!(app.process_list[0].is_whitelisted);
        assert!(app.process_list[1].is_whitelisted);
        assert!(app.process_list[2].is_blacklisted);
        assert!(!app.process_list[2].is_whitelisted);
        assert!(!app.process_list[3].is_whitelisted);
        assert!(!app.process_list[3].is_blacklisted);
    }

    #[test]
    fn clean_session_end_clears_last_boost_result() {
        let mut app = idle_app();
        app.boost_session_running = true;
        app.boost_started_at = Some(Instant::now());
        app.boost_result = Some(BoostResult::default());
        app.restore_boost();
        assert!(app.boost_result.is_none());
        assert!(!app.boost_session_running);
        assert!(!app.session_active());
        assert!(app
            .sysopt_status
            .as_deref()
            .unwrap()
            .contains("加速会话已结束"));
    }

    #[test]
    fn restored_session_clears_last_boost_result() {
        let mut app = idle_app();
        app.is_restoring = true;
        app.boost_result = Some(BoostResult::default());
        *app.boost_channel.lock() =
            Some(BoostUpdate::Restored(BoostSession::default(), Vec::new()));
        app.poll_boost();
        assert!(app.boost_result.is_none());
        assert!(!app.is_restoring);
    }

    #[test]
    fn closing_does_not_start_new_work_after_restore_result_arrives() {
        let mut app = idle_app();
        app.close_after_work = true;
        app.is_restoring = true;
        *app.boost_channel.lock() =
            Some(BoostUpdate::Restored(BoostSession::default(), Vec::new()));
        app.poll_boost();
        assert!(!app.is_restoring);
        assert_modifying_tasks_stay_idle(&mut app);
    }

    #[test]
    fn final_close_frame_rejects_new_modifying_tasks() {
        let mut app = idle_app();
        app.exit_ready = true;
        assert_modifying_tasks_stay_idle(&mut app);
    }

    #[test]
    fn failed_restore_cancels_close_and_keeps_error_visible() {
        let mut app = idle_app();
        app.close_after_work = true;
        app.is_restoring = true;
        *app.boost_channel.lock() = Some(BoostUpdate::Restored(
            BoostSession::default(),
            vec!["test: access denied".to_string()],
        ));
        app.poll_boost();
        assert!(!app.close_after_work);
        assert!(!app.is_restoring);
        assert!(app.boost_session.is_some());
        assert!(app.session_active());
        assert!(app
            .sysopt_status
            .as_deref()
            .unwrap()
            .contains("access denied"));
    }

    #[test]
    fn session_without_restorable_changes_is_active_until_stopped() {
        let mut app = idle_app();
        *app.boost_channel.lock() = Some(BoostUpdate::Started(
            BoostResult::default(),
            BoostSession::default(),
        ));
        app.poll_boost();
        assert!(app.boost_session_running);
        assert!(app.boost_started_at.is_some());
        assert!(app.session_active());
        assert!(!app.has_restorable_changes());

        app.restore_boost();
        assert!(!app.boost_session_running);
        assert!(app.boost_started_at.is_none());
        assert!(app.boost_session.is_none());
        assert!(!app.session_active());
        assert!(app
            .sysopt_status
            .as_deref()
            .unwrap()
            .contains("加速会话已结束"));
        cleanup_ledger_dir(&app);
    }

    #[test]
    fn boost_start_result_writes_active_marker_with_applied_changes() {
        let mut app = idle_app();
        app.config.selected_game = Some("cs2.exe".to_string());
        app.config.enable_high_perf_power = true;
        app.config.enable_game_mode = true;
        app.active_marker = Some(session_ledger::ActiveMarker {
            recovery: None,
            started: "2026-01-01 10:00:00".to_string(),
            game: Some("cs2.exe".to_string()),
            options: session_ledger::SessionOptions::from_config(&app.config),
            applied: Vec::new(),
            errors: Vec::new(),
        });
        *app.boost_channel.lock() = Some(BoostUpdate::Started(
            BoostResult {
                power_plan_changed: true,
                ..Default::default()
            },
            BoostSession::default(),
        ));
        app.poll_boost();
        let marker = session_ledger::load_marker(&app.marker_path).expect("active marker");
        assert_eq!(marker.started, "2026-01-01 10:00:00");
        assert_eq!(marker.game.as_deref(), Some("cs2.exe"));
        assert_eq!(marker.options.summary(), "高性能电源、游戏模式");
        assert_eq!(marker.applied, ["已切换高性能电源计划"]);
        cleanup_ledger_dir(&app);
    }

    #[test]
    fn session_marker_records_effective_profile_options() {
        let mut app = idle_app();
        app.config.selected_game = Some("cs2.exe".to_string());
        app.config.enable_high_perf_power = true;
        app.config.enable_game_mode = true;
        app.config.set_high_priority = false;
        app.config.set_profile_override(
            "cs2.exe",
            crate::config::settings::ProfileField::HighPriority,
            Some(true),
        );
        app.config.set_profile_override(
            "cs2.exe",
            crate::config::settings::ProfileField::HighPerfPower,
            Some(false),
        );

        let marker = app.current_session_marker("2026-01-01 10:00:00".to_string());
        assert_eq!(marker.options.summary(), "游戏模式、游戏优先级");
        assert!(marker
            .applied
            .iter()
            .any(|change| change.contains("优先级")));
        assert!(!marker
            .applied
            .iter()
            .any(|change| change.contains("高性能电源计划")));
    }

    #[test]
    fn restore_failure_records_ledger_and_keeps_abnormal_marker() {
        let mut app = idle_app();
        app.config.selected_game = Some("cs2.exe".to_string());
        app.active_marker = Some(session_ledger::ActiveMarker {
            recovery: None,
            started: "2026-01-01 10:00:00".to_string(),
            game: Some("cs2.exe".to_string()),
            options: session_ledger::SessionOptions::from_config(&app.config),
            applied: vec!["已切换高性能电源计划".to_string()],
            errors: Vec::new(),
        });
        app.is_restoring = true;
        *app.boost_channel.lock() = Some(BoostUpdate::Restored(
            BoostSession::default(),
            vec!["test: access denied".to_string()],
        ));
        app.poll_boost();

        let marker = session_ledger::load_marker(&app.marker_path).expect("marker kept");
        assert_eq!(marker.game.as_deref(), Some("cs2.exe"));
        assert_eq!(marker.errors, ["test: access denied"]);
        let records = session_ledger::load_records(&app.ledger_path);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].result, session_ledger::RESULT_RESTORE_ERRORS);
        assert_eq!(records[0].errors, ["test: access denied"]);
        assert_eq!(app.session_history.len(), 1);
        cleanup_ledger_dir(&app);
    }

    #[test]
    fn clean_restore_records_session_and_clears_marker() {
        let mut app = idle_app();
        app.config.selected_game = Some("cs2.exe".to_string());
        app.active_marker = Some(session_ledger::ActiveMarker {
            recovery: None,
            started: "2026-01-01 10:00:00".to_string(),
            game: Some("cs2.exe".to_string()),
            options: session_ledger::SessionOptions::from_config(&app.config),
            applied: vec!["已切换高性能电源计划".to_string()],
            errors: Vec::new(),
        });
        session_ledger::write_marker(&app.marker_path, app.active_marker.as_ref().unwrap())
            .unwrap();
        app.boost_started_at = Some(Instant::now());
        app.is_restoring = true;
        *app.boost_channel.lock() =
            Some(BoostUpdate::Restored(BoostSession::default(), Vec::new()));
        app.poll_boost();

        assert!(session_ledger::load_marker(&app.marker_path).is_none());
        let records = session_ledger::load_records(&app.ledger_path);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].started, "2026-01-01 10:00:00");
        assert_eq!(records[0].result, session_ledger::RESULT_CLEAN);
        assert_eq!(records[0].game.as_deref(), Some("cs2.exe"));
        assert!(!records[0].finished.is_empty());
        assert!(app.active_marker.is_none());
        cleanup_ledger_dir(&app);
    }

    #[test]
    fn startup_marker_warning_is_acknowledged_without_touching_active_marker() {
        let mut app = idle_app();
        let marker = session_ledger::ActiveMarker {
            started: "2026-01-01 10:00:00".to_string(),
            game: Some("cs2.exe".to_string()),
            errors: vec!["restore denied".to_string()],
            ..Default::default()
        };
        session_ledger::write_marker(&app.marker_path, &marker).unwrap();
        app.startup_marker = session_ledger::load_marker(&app.marker_path);
        assert!(app.startup_marker.is_some());
        assert!(!app.session_active());

        app.active_marker = Some(session_ledger::ActiveMarker::default());
        app.dismiss_startup_marker();
        assert!(app.startup_marker.is_none());
        assert!(session_ledger::load_marker(&app.marker_path).is_some());

        app.active_marker = None;
        app.startup_marker = session_ledger::load_marker(&app.marker_path);
        app.dismiss_startup_marker();
        assert!(session_ledger::load_marker(&app.marker_path).is_none());
        cleanup_ledger_dir(&app);
    }
}

#[cfg(test)]
mod process_policy_tests {
    use super::*;

    fn row() -> ProcessInfo {
        ProcessInfo {
            name: "chrome.exe".to_string(),
            pid: 10,
            start_time: 0,
            cpu_usage: 0.0,
            memory_mb: 100,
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
    fn stale_dialog_and_badges_follow_current_config_without_process_refresh() {
        let mut config = AppConfig::default();
        config.whitelist.clear();
        let mut process = row();
        assert!(process.can_close(&config));
        config
            .whitelist
            .insert(r#" "C:\Browser\CHROME.EXE" "#.to_string());
        config.blacklist.insert("/apps/chrome.exe".to_string());
        assert!(!process.can_close(&config));
        process.refresh_membership(&config);
        assert!(process.is_whitelisted && process.is_blacklisted);
        config.whitelist.clear();
        process.refresh_membership(&config);
        assert!(!process.is_whitelisted);
        assert!(process.can_close(&config));
    }

    #[test]
    fn reset_defaults_protects_pending_rows_and_hard_protection_survives_edits() {
        let mut config = AppConfig::default();
        config.whitelist.clear();
        let mut process = row();
        process.name = "OneDrive.exe".to_string();
        assert!(process.can_close(&config));
        process.refresh_membership(&AppConfig::default());
        assert!(process.is_whitelisted);
        assert!(!process.can_close(&AppConfig::default()));
        process.name = "MsMpEng.exe".to_string();
        assert!(!process.can_close(&config));
        process.name = "chrome.exe".to_string();
        process.is_protected = true;
        assert!(!process.can_close(&config));
    }
}
