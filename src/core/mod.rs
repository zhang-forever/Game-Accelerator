pub mod command;
pub mod disk_optimizer;
pub mod elevation;
pub mod file_dialog;
pub mod game_mode;
pub mod game_priority;
pub mod game_scanner;
pub mod gpu_manager;
pub mod gpu_preferences;
pub mod hardware;
pub mod power_manager;
pub mod process_category;
pub mod process_location;
pub mod process_manager;
pub mod process_snapshot;
pub mod startup_manager;
pub mod win_encoding;

use game_mode::RegistryValue;
use game_priority::{PriorityBoostReport, PriorityChange};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BoostResult {
    pub processes_killed: u32,
    pub memory_freed_mb: u64,
    pub power_plan_changed: bool,
    pub game_mode_enabled: bool,
    pub priority_boosted: bool,
    pub messages: Vec<String>,
    pub errors: Vec<String>,
}

impl BoostResult {
    fn record_process_closures(&mut self, report: process_manager::ProcessCloseReport) {
        self.processes_killed = report.closed;
        self.messages.push(format!(
            "已关闭 {} 个允许关闭的后台进程；受保护进程保持运行",
            report.closed
        ));
        self.errors.extend(
            report
                .failures
                .into_iter()
                .map(|error| format!("关闭后台进程：{error}")),
        );
    }

    pub fn record_priority_report(&mut self, report: &PriorityBoostReport) {
        if report.matched == 0 {
            self.messages
                .push("未检测到目标游戏进程，将在会话期间等待游戏启动后调整优先级".to_string());
            return;
        }
        if !report.changes.is_empty() {
            self.priority_boosted = true;
            self.messages.push(format!(
                "已提升 {} 个目标游戏进程优先级，结束会话时恢复",
                report.changes.len()
            ));
        } else if report.failures.is_empty() {
            self.messages
                .push("目标游戏进程优先级已高于正常，无需修改".to_string());
        }
        for failure in &report.failures {
            self.errors.push(format!("提升游戏优先级：{failure}"));
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct PowerChange {
    original: String,
    applied: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct GameModeChange {
    name: String,
    original: Option<RegistryValue>,
    applied: RegistryValue,
}

/// Persist only durable preferences. Never take a PID or registry path from disk.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Recovery {
    power_plan: Option<PowerChange>,
    game_mode: Vec<GameModeChange>,
}

impl Recovery {
    pub fn into_session(self) -> Result<BoostSession, String> {
        if let Some(power) = &self.power_plan {
            if power.original.len() != 36
                || power_manager::parse_power_guids(power.original.as_bytes()).is_empty()
                || ![power_manager::HIGH_PERF_GUID, power_manager::ULTIMATE_GUID]
                    .iter()
                    .any(|guid| guid.eq_ignore_ascii_case(&power.applied))
            {
                return Err("上次会话的电源方案记录无效".into());
            }
        }
        for (i, change) in self.game_mode.iter().enumerate() {
            if !game_mode::GAME_MODE_VALUES.contains(&change.name.as_str())
                || self.game_mode[..i]
                    .iter()
                    .any(|other| other.name == change.name)
                || change.applied != RegistryValue::dword(1)
                || change
                    .original
                    .as_ref()
                    .is_some_and(|value| value.bytes.len() > 1024 * 1024)
            {
                return Err("上次会话的游戏模式记录无效".into());
            }
        }
        Ok(BoostSession {
            power_plan: self.power_plan,
            game_mode: self.game_mode,
            priorities: Vec::new(),
        })
    }
}

/// Only settings owned by this session are restored. No system operations run
/// on Drop; the UI explicitly handles restore and retry before closing.
#[derive(Debug, Default)]
pub struct BoostSession {
    power_plan: Option<PowerChange>,
    game_mode: Vec<GameModeChange>,
    priorities: Vec<PriorityChange>,
}

trait SessionBackend {
    fn checkpoint(&mut self, recovery: Recovery) -> Result<(), String>;
    fn active_power(&mut self) -> Result<String, String>;
    fn performance_power(&mut self) -> Result<String, String>;
    fn set_power(&mut self, guid: &str) -> Result<(), String>;
    fn read_game_mode(&mut self, name: &str) -> Result<Option<RegistryValue>, String>;
    fn write_game_mode(&mut self, name: &str, value: Option<&RegistryValue>) -> Result<(), String>;
    fn boost_game_priority(&mut self, game: &str) -> Result<PriorityBoostReport, String>;
    fn restore_priority(&mut self, change: &PriorityChange) -> Result<(), String>;
}

struct WindowsBackend<F>(F);

impl<F: FnMut(Recovery) -> Result<(), String>> SessionBackend for WindowsBackend<F> {
    fn checkpoint(&mut self, recovery: Recovery) -> Result<(), String> {
        (self.0)(recovery)
    }
    fn active_power(&mut self) -> Result<String, String> {
        power_manager::get_active_power_plan_guid()
    }
    fn performance_power(&mut self) -> Result<String, String> {
        power_manager::performance_plan_guid()
    }
    fn set_power(&mut self, guid: &str) -> Result<(), String> {
        power_manager::set_active_power_plan(guid)
    }
    fn read_game_mode(&mut self, name: &str) -> Result<Option<RegistryValue>, String> {
        game_mode::read_game_mode_value(name)
    }
    fn write_game_mode(&mut self, name: &str, value: Option<&RegistryValue>) -> Result<(), String> {
        game_mode::write_game_mode_value(name, value)
    }
    fn boost_game_priority(&mut self, game: &str) -> Result<PriorityBoostReport, String> {
        game_priority::boost_game_priority(game)
    }
    fn restore_priority(&mut self, change: &PriorityChange) -> Result<(), String> {
        game_priority::restore_process_priority(change)
    }
}

impl BoostSession {
    pub fn recovery(&self) -> Option<Recovery> {
        (self.power_plan.is_some() || !self.game_mode.is_empty()).then(|| Recovery {
            power_plan: self.power_plan.clone(),
            game_mode: self.game_mode.clone(),
        })
    }

    pub fn has_changes(&self) -> bool {
        self.power_plan.is_some() || !self.game_mode.is_empty() || !self.priorities.is_empty()
    }

    pub fn has_priority_changes(&self) -> bool {
        !self.priorities.is_empty()
    }

    /// Priority changes applied during this session, used by the watcher to
    /// track the boosted process instances.
    pub fn priority_changes(&self) -> &[PriorityChange] {
        &self.priorities
    }

    pub fn add_priority_changes(&mut self, changes: Vec<PriorityChange>) {
        self.priorities.extend(changes);
    }

    /// Return only actual errors. Successfully restored settings, settings
    /// already back at their original value, and subsequent user changes are
    /// released from the session. Failed settings remain available for retry.
    pub fn restore(&mut self) -> Vec<String> {
        self.restore_with(&mut WindowsBackend(|_| Ok(())))
    }

    fn restore_with(&mut self, backend: &mut impl SessionBackend) -> Vec<String> {
        let mut errors = Vec::new();
        if let Some(change) = &self.power_plan {
            let restore = (|| {
                let current = backend.active_power()?;
                // A different active scheme is now owned by the user.
                if !current.eq_ignore_ascii_case(&change.applied) {
                    return Ok(());
                }
                backend.set_power(&change.original)?;
                if !backend
                    .active_power()?
                    .eq_ignore_ascii_case(&change.original)
                {
                    return Err("恢复后电源方案与原方案不一致".to_string());
                }
                Ok(())
            })();
            match restore {
                Ok(()) => self.power_plan = None,
                Err(error) => errors.push(format!("恢复电源方案：{error}")),
            }
        }
        self.game_mode.retain(|change| {
            let restore = (|| {
                let current = backend.read_game_mode(&change.name)?;
                if current.as_ref() != Some(&change.applied) {
                    return Ok(());
                }
                backend.write_game_mode(&change.name, change.original.as_ref())?;
                if backend.read_game_mode(&change.name)? != change.original {
                    return Err("恢复后注册表设置与原值不一致".to_string());
                }
                Ok(())
            })();
            match restore {
                Ok(()) => false,
                Err(error) => {
                    errors.push(format!("恢复游戏模式 {}：{error}", change.name));
                    true
                }
            }
        });
        self.priorities
            .retain(|change| match backend.restore_priority(change) {
                Ok(()) => false,
                Err(error) => {
                    errors.push(format!(
                        "恢复游戏进程优先级（{}）：{error}",
                        change.exe_name
                    ));
                    true
                }
            });
        errors
    }

    fn enable_power(&mut self, backend: &mut impl SessionBackend, result: &mut BoostResult) {
        let operation = (|| {
            let original = backend.active_power()?;
            if original.eq_ignore_ascii_case(power_manager::HIGH_PERF_GUID)
                || original.eq_ignore_ascii_case(power_manager::ULTIMATE_GUID)
            {
                result
                    .messages
                    .push("当前已使用高性能电源方案，无需切换".to_string());
                return Ok(());
            }
            let applied = backend.performance_power()?;
            if original.eq_ignore_ascii_case(&applied) {
                return Ok(());
            }
            // Record before writing: even a failed post-write verification may
            // leave a changed scheme that the user must be able to restore.
            self.power_plan = Some(PowerChange {
                original,
                applied: applied.clone(),
            });
            if let Err(error) = backend.checkpoint(self.recovery().unwrap()) {
                self.power_plan = None;
                return Err(format!("无法保存恢复记录，已跳过：{error}"));
            }
            let written = backend.set_power(&applied);
            let current = backend.active_power();
            if current
                .as_ref()
                .is_ok_and(|guid| !guid.eq_ignore_ascii_case(&applied))
            {
                self.power_plan = None;
            }
            written?;
            if !current?.eq_ignore_ascii_case(&applied) {
                return Err("电源方案未匹配预期值".to_string());
            }
            result.power_plan_changed = true;
            result
                .messages
                .push("已切换高性能电源方案，可在结束会话时恢复".to_string());
            Ok(())
        })();
        if let Err(error) = operation {
            result.errors.push(format!("电源方案：{error}"));
        }
    }

    fn enable_game_mode(&mut self, backend: &mut impl SessionBackend, result: &mut BoostResult) {
        // Capture every original value before the first write. Access failures
        // must never be interpreted as absent values or guessed defaults.
        let originals: Result<Vec<_>, _> = game_mode::GAME_MODE_VALUES
            .iter()
            .map(|name| {
                backend
                    .read_game_mode(name)
                    .map(|value| ((*name).to_string(), value))
            })
            .collect();
        let originals = match originals {
            Ok(values) => values,
            Err(error) => {
                result.errors.push(format!("读取原游戏模式设置：{error}"));
                return;
            }
        };
        let applied = RegistryValue::dword(1);
        let mut changed = false;
        let mut failed = false;
        for (name, original) in originals {
            if original.as_ref() == Some(&applied) {
                continue;
            }
            self.game_mode.push(GameModeChange {
                name: name.clone(),
                original,
                applied: applied.clone(),
            });
            if let Err(error) = backend.checkpoint(self.recovery().unwrap()) {
                self.game_mode.pop();
                failed = true;
                result
                    .errors
                    .push(format!("无法保存 {name} 的恢复记录，已跳过：{error}"));
                continue;
            }
            let written = backend.write_game_mode(&name, Some(&applied));
            let current = backend.read_game_mode(&name);
            if current
                .as_ref()
                .is_ok_and(|value| value.as_ref() != Some(&applied))
            {
                self.game_mode.pop();
            }
            let operation = written.and_then(|_| {
                if current?.as_ref() == Some(&applied) {
                    Ok(())
                } else {
                    Err("写入后游戏模式值不匹配".to_string())
                }
            });
            match operation {
                Ok(()) => changed = true,
                Err(error) => {
                    failed = true;
                    result.errors.push(format!("开启游戏模式 {name}：{error}"));
                }
            }
        }
        result.game_mode_enabled = changed && !failed;
        if !failed {
            result.messages.push(if changed {
                "已开启 Windows 游戏模式，可在结束会话时恢复".to_string()
            } else {
                "Windows 游戏模式已经开启，无需修改".to_string()
            });
        }
    }
}

/// Apply the configured trial options and return the rollback session to the UI.
/// Legacy memory switches remain readable but cannot affect games.
pub fn run_boost(
    config: &crate::config::AppConfig,
    game_process: Option<&str>,
    checkpoint: impl FnMut(Recovery) -> Result<(), String>,
) -> (BoostResult, BoostSession) {
    run_boost_with(config, game_process, &mut WindowsBackend(checkpoint))
}

fn run_boost_with(
    config: &crate::config::AppConfig,
    game_process: Option<&str>,
    backend: &mut impl SessionBackend,
) -> (BoostResult, BoostSession) {
    let mut result = BoostResult::default();
    let mut session = BoostSession::default();
    if config.kill_background_processes {
        let mut whitelist = config.whitelist.clone();
        if let Some(game) = game_process {
            whitelist.insert(process_manager::normalize_exe_name(game));
        }
        result.record_process_closures(process_manager::kill_background_processes(
            &config.blacklist,
            &whitelist,
        ));
    }
    if config.clean_memory {
        result
            .messages
            .push("已跳过全进程内存清理，避免裁剪游戏和反作弊工作集".to_string());
    }
    if config.enable_high_perf_power {
        session.enable_power(backend, &mut result);
    }
    if config.enable_game_mode {
        session.enable_game_mode(backend, &mut result);
    }
    if config.set_high_priority {
        match game_process.filter(|game| !game.trim().is_empty()) {
            Some(game) => match backend.boost_game_priority(game) {
                Ok(report) => {
                    session.add_priority_changes(report.changes.clone());
                    result.record_priority_report(&report);
                }
                Err(error) => result.errors.push(format!("游戏进程优先级：{error}")),
            },
            None => result
                .messages
                .push("未设置目标游戏，已跳过游戏进程优先级提升".to_string()),
        }
    }
    (result, session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const ORIGINAL_GUID: &str = "01234567-89ab-cdef-0123-456789abcdef";
    const USER_GUID: &str = "11234567-89ab-cdef-0123-456789abcdef";

    struct MockBackend {
        power: String,
        values: HashMap<String, RegistryValue>,
        read_failure: Option<String>,
        write_failure: Option<String>,
        power_failure: bool,
        writes: Vec<String>,
        boosted_games: Vec<String>,
        priority_report: PriorityBoostReport,
        priority_boost_failure: Option<String>,
        priority_restore_failure: Option<u32>,
        restored_priorities: Vec<PriorityChange>,
    }

    impl Default for MockBackend {
        fn default() -> Self {
            Self {
                power: ORIGINAL_GUID.to_string(),
                values: HashMap::new(),
                read_failure: None,
                write_failure: None,
                power_failure: false,
                writes: Vec::new(),
                boosted_games: Vec::new(),
                priority_report: PriorityBoostReport::default(),
                priority_boost_failure: None,
                priority_restore_failure: None,
                restored_priorities: Vec::new(),
            }
        }
    }

    impl SessionBackend for MockBackend {
        fn checkpoint(&mut self, recovery: Recovery) -> Result<(), String> {
            if self.read_failure.as_deref() == Some("ledger") {
                return Err("ledger unavailable".into());
            }
            recovery.into_session().map(|_| ())
        }
        fn active_power(&mut self) -> Result<String, String> {
            if self.power_failure {
                Err("power unavailable".to_string())
            } else {
                Ok(self.power.clone())
            }
        }
        fn performance_power(&mut self) -> Result<String, String> {
            Ok(power_manager::HIGH_PERF_GUID.to_string())
        }
        fn set_power(&mut self, guid: &str) -> Result<(), String> {
            if self.power_failure {
                return Err("power write denied".to_string());
            }
            self.writes.push(format!("power:{guid}"));
            self.power = guid.to_string();
            Ok(())
        }
        fn read_game_mode(&mut self, name: &str) -> Result<Option<RegistryValue>, String> {
            if self.read_failure.as_deref() == Some(name) {
                Err("read denied".to_string())
            } else {
                Ok(self.values.get(name).cloned())
            }
        }
        fn write_game_mode(
            &mut self,
            name: &str,
            value: Option<&RegistryValue>,
        ) -> Result<(), String> {
            if self.write_failure.as_deref() == Some(name) {
                return Err("write denied".to_string());
            }
            self.writes.push(name.to_string());
            if let Some(value) = value {
                self.values.insert(name.to_string(), value.clone());
            } else {
                self.values.remove(name);
            }
            Ok(())
        }
        fn boost_game_priority(&mut self, game: &str) -> Result<PriorityBoostReport, String> {
            self.boosted_games.push(game.to_string());
            if let Some(error) = &self.priority_boost_failure {
                return Err(error.clone());
            }
            Ok(std::mem::take(&mut self.priority_report))
        }
        fn restore_priority(&mut self, change: &PriorityChange) -> Result<(), String> {
            if self.priority_restore_failure == Some(change.pid) {
                return Err("priority restore denied".to_string());
            }
            self.restored_priorities.push(change.clone());
            Ok(())
        }
    }

    #[test]
    fn partial_process_report_preserves_count_and_failure_details() {
        let mut result = BoostResult::default();
        result.record_process_closures(process_manager::ProcessCloseReport {
            closed: 2,
            failures: vec!["browser.exe (PID 12)：access denied".to_string()],
        });
        assert_eq!(result.processes_killed, 2);
        assert_eq!(result.messages.len(), 1);
        assert!(result.messages[0].contains("已关闭 2 个"));
        assert_eq!(
            result.errors,
            ["关闭后台进程：browser.exe (PID 12)：access denied"]
        );
    }

    #[test]
    fn restores_original_custom_plan_and_missing_registry_values() {
        let mut backend = MockBackend::default();
        let original_value = RegistryValue {
            kind: 1,
            bytes: vec![b'0', 0, 0, 0],
        };
        backend
            .values
            .insert("AllowAutoGameMode".to_string(), original_value.clone());
        let mut session = BoostSession::default();
        let mut result = BoostResult::default();
        session.enable_power(&mut backend, &mut result);
        session.enable_game_mode(&mut backend, &mut result);
        assert!(session.has_changes());
        assert!(result.power_plan_changed && result.game_mode_enabled);
        assert!(session.restore_with(&mut backend).is_empty());
        assert!(!session.has_changes());
        assert_eq!(backend.power, ORIGINAL_GUID);
        assert_eq!(
            backend.values.get("AllowAutoGameMode"),
            Some(&original_value)
        );
        assert!(!backend.values.contains_key("AutoGameModeEnabled"));
    }

    #[test]
    fn unreadable_snapshot_does_not_write_guessed_defaults() {
        let mut backend = MockBackend {
            power_failure: true,
            read_failure: Some("AutoGameModeEnabled".to_string()),
            ..Default::default()
        };
        let mut session = BoostSession::default();
        let mut result = BoostResult::default();
        session.enable_power(&mut backend, &mut result);
        session.enable_game_mode(&mut backend, &mut result);
        assert!(!session.has_changes());
        assert!(backend.writes.is_empty());
        assert_eq!(result.errors.len(), 2);
    }

    #[test]
    fn later_user_changes_are_preserved_and_released() {
        let mut backend = MockBackend::default();
        let mut session = BoostSession::default();
        let mut result = BoostResult::default();
        session.enable_power(&mut backend, &mut result);
        session.enable_game_mode(&mut backend, &mut result);
        backend.power = USER_GUID.to_string();
        backend
            .values
            .insert("AllowAutoGameMode".to_string(), RegistryValue::dword(0));
        assert!(session.restore_with(&mut backend).is_empty());
        assert!(!session.has_changes());
        assert_eq!(backend.power, USER_GUID);
        assert_eq!(
            backend.values.get("AllowAutoGameMode"),
            Some(&RegistryValue::dword(0))
        );
        assert!(!backend.values.contains_key("AutoGameModeEnabled"));
    }

    #[test]
    fn failed_restore_is_retained_for_retry() {
        let mut backend = MockBackend::default();
        let mut session = BoostSession::default();
        session.enable_power(&mut backend, &mut BoostResult::default());
        session.enable_game_mode(&mut backend, &mut BoostResult::default());
        backend.write_failure = Some("AllowAutoGameMode".to_string());
        let errors = session.restore_with(&mut backend);
        assert_eq!(errors.len(), 1);
        assert!(session.has_changes());
        assert_eq!(backend.power, ORIGINAL_GUID);
        assert_eq!(session.game_mode.len(), 1);
        backend.write_failure = None;
        assert!(session.restore_with(&mut backend).is_empty());
        assert!(!session.has_changes());
    }

    #[test]
    fn already_enabled_values_need_no_session() {
        let mut backend = MockBackend {
            power: power_manager::HIGH_PERF_GUID.to_ascii_uppercase(),
            ..Default::default()
        };
        for name in game_mode::GAME_MODE_VALUES {
            backend
                .values
                .insert(name.to_string(), RegistryValue::dword(1));
        }
        let mut session = BoostSession::default();
        let mut result = BoostResult::default();
        session.enable_power(&mut backend, &mut result);
        session.enable_game_mode(&mut backend, &mut result);
        assert!(!session.has_changes());
        assert!(backend.writes.is_empty());
        assert!(!result.power_plan_changed && !result.game_mode_enabled);
        assert_eq!(result.messages.len(), 2);
    }

    #[test]
    fn failed_journal_prevents_persistent_changes() {
        let mut backend = MockBackend {
            read_failure: Some("ledger".into()),
            ..Default::default()
        };
        let mut session = BoostSession::default();
        let mut result = BoostResult::default();
        session.enable_power(&mut backend, &mut result);
        session.enable_game_mode(&mut backend, &mut result);
        assert!(!session.has_changes());
        assert!(backend.writes.is_empty());
        assert_eq!(result.errors.len(), 3);
    }

    #[test]
    fn unsuccessful_write_without_change_leaves_no_rollback() {
        let mut backend = MockBackend {
            write_failure: Some("AutoGameModeEnabled".into()),
            ..Default::default()
        };
        backend
            .values
            .insert("AllowAutoGameMode".into(), RegistryValue::dword(1));
        let mut session = BoostSession::default();
        let mut result = BoostResult::default();
        session.enable_game_mode(&mut backend, &mut result);
        assert!(!session.has_changes());
        assert_eq!(result.errors.len(), 1);
    }

    #[test]
    fn disk_recovery_is_scoped_and_preserves_later_changes() {
        let mut backend = MockBackend::default();
        let mut session = BoostSession::default();
        session.enable_power(&mut backend, &mut BoostResult::default());
        session.enable_game_mode(&mut backend, &mut BoostResult::default());
        let marker = crate::session_ledger::ActiveMarker {
            recovery: session.recovery(),
            ..Default::default()
        };
        let saved = toml::to_string(&marker).unwrap();
        let loaded: crate::session_ledger::ActiveMarker = toml::from_str(&saved).unwrap();
        let mut snapshot = loaded.recovery.unwrap();
        let mut recovered = snapshot.clone().into_session().unwrap();
        backend
            .values
            .insert("AllowAutoGameMode".into(), RegistryValue::dword(0));
        assert!(recovered.restore_with(&mut backend).is_empty());
        assert_eq!(backend.power, ORIGINAL_GUID);
        assert_eq!(backend.values["AllowAutoGameMode"], RegistryValue::dword(0));
        assert!(!backend.values.contains_key("AutoGameModeEnabled"));
        snapshot.game_mode[0].name = "Other".into();
        assert!(snapshot.into_session().is_err());
    }

    #[test]
    fn partial_apply_can_restore_successful_changes() {
        let mut backend = MockBackend {
            write_failure: Some("AutoGameModeEnabled".to_string()),
            ..Default::default()
        };
        let mut session = BoostSession::default();
        let mut result = BoostResult::default();
        session.enable_game_mode(&mut backend, &mut result);
        assert!(!result.game_mode_enabled);
        assert_eq!(result.errors.len(), 1);
        assert!(session.has_changes());
        assert!(session.restore_with(&mut backend).is_empty());
        assert!(!session.has_changes());
        assert!(backend.values.is_empty());
    }

    #[test]
    fn legacy_memory_option_is_skipped_while_priority_needs_opt_in() {
        let config = crate::config::AppConfig {
            kill_background_processes: false,
            enable_high_perf_power: false,
            enable_game_mode: false,
            clean_memory: true,
            set_high_priority: false,
            ..Default::default()
        };
        let mut backend = MockBackend::default();
        for game in [
            "VALORANT-Win64-Shipping.exe",
            "League of Legends.exe",
            "crossfire.exe",
        ] {
            let (result, session) = run_boost_with(&config, Some(game), &mut backend);
            assert!(result.errors.is_empty());
            assert!(!session.has_changes());
            assert!(!result.priority_boosted);
            assert_eq!(result.memory_freed_mb, 0);
            assert_eq!(result.messages.len(), 1);
            assert!(result.messages[0].contains("内存"));
        }
        assert!(backend.boosted_games.is_empty());
    }

    #[test]
    fn priority_changes_accessor_exposes_session_records() {
        let mut session = BoostSession::default();
        assert!(session.priority_changes().is_empty());
        let change = PriorityChange {
            pid: 4242,
            exe_name: "cs2.exe".to_string(),
            original_class: 0x20,
            applied_class: game_priority::GAME_PRIORITY_CLASS,
            creation_time: 133_000_000_000_000_000,
        };
        session.add_priority_changes(vec![change.clone()]);
        assert_eq!(session.priority_changes(), &[change]);
    }

    #[test]
    fn priority_changes_are_recorded_and_restored_in_session() {
        let change = PriorityChange {
            pid: 4242,
            exe_name: "crossfire.exe".to_string(),
            original_class: 0x20,
            applied_class: game_priority::GAME_PRIORITY_CLASS,
            creation_time: 0,
        };
        let config = crate::config::AppConfig {
            enable_high_perf_power: false,
            enable_game_mode: false,
            set_high_priority: true,
            ..Default::default()
        };
        let mut backend = MockBackend {
            priority_report: PriorityBoostReport {
                matched: 1,
                already_elevated: Vec::new(),
                changes: vec![change.clone()],
                failures: Vec::new(),
            },
            ..Default::default()
        };
        let (result, mut session) = run_boost_with(&config, Some("crossfire.exe"), &mut backend);
        assert!(result.priority_boosted);
        assert!(result.errors.is_empty());
        assert!(session.has_changes());
        assert!(session.has_priority_changes());
        assert_eq!(backend.boosted_games, ["crossfire.exe".to_string()]);
        assert!(session.restore_with(&mut backend).is_empty());
        assert!(!session.has_changes());
        assert_eq!(backend.restored_priorities, [change]);
    }

    #[test]
    fn priority_restore_failure_is_retained_for_retry() {
        let change = PriorityChange {
            pid: 77,
            exe_name: "cs2.exe".to_string(),
            original_class: 0x20,
            applied_class: game_priority::GAME_PRIORITY_CLASS,
            creation_time: 0,
        };
        let config = crate::config::AppConfig {
            enable_high_perf_power: false,
            enable_game_mode: false,
            set_high_priority: true,
            ..Default::default()
        };
        let mut backend = MockBackend {
            priority_report: PriorityBoostReport {
                matched: 1,
                already_elevated: Vec::new(),
                changes: vec![change.clone()],
                failures: Vec::new(),
            },
            priority_restore_failure: Some(77),
            ..Default::default()
        };
        let (_, mut session) = run_boost_with(&config, Some("cs2.exe"), &mut backend);
        assert_eq!(session.restore_with(&mut backend).len(), 1);
        assert!(session.has_priority_changes());
        backend.priority_restore_failure = None;
        assert!(session.restore_with(&mut backend).is_empty());
        assert!(!session.has_changes());
        assert_eq!(backend.restored_priorities, [change]);
    }

    #[test]
    fn priority_report_without_running_game_is_informational() {
        let config = crate::config::AppConfig {
            enable_high_perf_power: false,
            enable_game_mode: false,
            set_high_priority: true,
            ..Default::default()
        };
        let mut backend = MockBackend::default();
        let (result, session) = run_boost_with(&config, Some("cs2.exe"), &mut backend);
        assert!(result.errors.is_empty());
        assert!(!result.priority_boosted);
        assert!(!session.has_changes());
        assert!(result
            .messages
            .iter()
            .any(|message| message.contains("未检测到目标游戏进程")));

        let (result, session) = run_boost_with(&config, None, &mut backend);
        assert!(result.errors.is_empty());
        assert!(!session.has_changes());
        assert!(result
            .messages
            .iter()
            .any(|message| message.contains("未设置目标游戏")));
        assert_eq!(backend.boosted_games.len(), 1);
    }

    #[test]
    fn power_restore_read_failure_keeps_original_for_retry() {
        let mut backend = MockBackend::default();
        let mut session = BoostSession::default();
        session.enable_power(&mut backend, &mut BoostResult::default());
        backend.power_failure = true;
        assert_eq!(session.restore_with(&mut backend).len(), 1);
        assert!(session.has_changes());
        backend.power_failure = false;
        assert!(session.restore_with(&mut backend).is_empty());
        assert!(!session.has_changes());
        assert_eq!(backend.power, ORIGINAL_GUID);
    }
}
