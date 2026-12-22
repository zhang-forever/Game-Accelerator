use crate::core::game_priority::{PriorityBoostReport, PriorityChange};
use crate::core::process_manager::{
    filetime_to_unix_seconds, is_protected_system_process, normalize_exe_name,
};
use crate::core::{BoostResult, BoostSession};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

type PriorityChannel = Arc<Mutex<Option<(u64, Result<PriorityBoostReport, String>)>>>;
type GenerationCounter = Arc<AtomicU64>;

const FAILURE_BACKOFF: Duration = Duration::from_secs(2);
const INSTANCE_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// Identity of a boosted game process as reported by `sysinfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProcessIdentity {
    pub(super) pid: u32,
    pub(super) start_time: u64,
}

impl ProcessIdentity {
    fn from_change(change: &PriorityChange) -> Self {
        Self {
            pid: change.pid,
            start_time: filetime_to_unix_seconds(change.creation_time),
        }
    }
}

/// Inputs that decide whether the watcher may start another priority attempt.
pub(super) struct WatchContext<'a> {
    pub enabled: bool,
    pub session_active: bool,
    pub blocked: bool,
    pub game: Option<&'a str>,
    pub game_running: bool,
    pub now: Instant,
}

/// Result of one completed priority attempt.
#[derive(Debug)]
pub(super) enum PriorityWatchEvent {
    Rearmed,
    Finished(PriorityBoostReport),
    Failed(String),
}

/// Tracks the in-flight priority worker and re-arms when the game disappears
/// or is replaced by a new process instance during the same session.
pub(super) struct PriorityWatcher {
    channel: PriorityChannel,
    generation: u64,
    shared_generation: GenerationCounter,
    busy: bool,
    started: bool,
    retry_after: Option<Instant>,
    active_game: Option<String>,
    observed_game: Option<String>,
    observed_enabled: bool,
    boosted: Vec<ProcessIdentity>,
    last_instance_check: Option<Instant>,
}

impl PriorityWatcher {
    pub fn new() -> Self {
        Self {
            channel: Arc::new(Mutex::new(None)),
            generation: 0,
            shared_generation: Arc::new(AtomicU64::new(0)),
            busy: false,
            started: false,
            retry_after: None,
            active_game: None,
            observed_game: None,
            observed_enabled: false,
            boosted: Vec::new(),
            last_instance_check: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    #[cfg(test)]
    pub(super) fn tracked_identities(&self) -> &[ProcessIdentity] {
        &self.boosted
    }

    pub fn reset_for_session(&mut self) {
        self.invalidate();
        self.observed_game = None;
        self.observed_enabled = false;
    }

    /// Reset watcher bookkeeping and discard any result from an older attempt.
    fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.shared_generation
            .store(self.generation, Ordering::SeqCst);
        self.busy = false;
        self.started = false;
        self.retry_after = None;
        self.active_game = None;
        self.boosted.clear();
        self.last_instance_check = None;
        *self.channel.lock() = None;
    }

    pub fn should_attempt(
        &self,
        enabled: bool,
        session_active: bool,
        blocked: bool,
        now: Instant,
    ) -> bool {
        !self.busy
            && enabled
            && session_active
            && !blocked
            && self.retry_after.is_none_or(|retry| now >= retry)
    }

    /// Mark the running game as already handled by the boost start itself and
    /// capture the boosted process identities for later relaunch detection.
    pub fn mark_started_from_boost(
        &mut self,
        game: Option<&str>,
        changes: &[PriorityChange],
        now: Instant,
    ) {
        let active_game = game
            .filter(|game| !game.trim().is_empty())
            .map(str::to_string);
        self.observed_game = normalized_target_game(active_game.as_deref());
        self.observed_enabled = true;
        self.active_game = active_game;
        self.retry_after = None;
        self.boosted = if changes.is_empty() {
            self.active_game
                .as_deref()
                .map(snapshot_game_processes)
                .unwrap_or_default()
        } else {
            changes.iter().map(ProcessIdentity::from_change).collect()
        };
        self.started = !self.boosted.is_empty();
        self.last_instance_check = Some(now);
    }

    pub fn watch(&mut self, request: WatchContext<'_>) -> bool {
        self.watch_with(
            request,
            recorded_processes_alive,
            |channel, game, generation, current_generation| {
                std::thread::spawn(move || {
                    let result = crate::core::game_priority::boost_game_priority(&game);
                    let mut slot = channel.lock();
                    if current_generation.load(Ordering::SeqCst) == generation {
                        *slot = Some((generation, result));
                    }
                });
            },
        )
    }

    fn watch_with<A, S>(&mut self, request: WatchContext<'_>, instances_alive: A, spawn: S) -> bool
    where
        A: FnOnce(&[ProcessIdentity]) -> bool,
        S: FnOnce(PriorityChannel, String, u64, GenerationCounter),
    {
        let normalized_game = normalized_target_game(request.game);
        if self.observed_game != normalized_game || self.observed_enabled != request.enabled {
            self.invalidate();
            self.observed_game = normalized_game;
            self.observed_enabled = request.enabled;
        }
        if !self.should_attempt(
            request.enabled,
            request.session_active,
            request.blocked,
            request.now,
        ) {
            return false;
        }
        let Some(game) = request.game.filter(|game| !game.trim().is_empty()) else {
            return false;
        };
        if !request.game_running {
            self.started = false;
            self.boosted.clear();
            self.last_instance_check = None;
            return false;
        }
        if self.started && self.boosted.is_empty() {
            self.started = false;
        }
        if self.started {
            let check_due = self.last_instance_check.is_none_or(|last| {
                request.now.saturating_duration_since(last) >= INSTANCE_CHECK_INTERVAL
            });
            if !check_due {
                return false;
            }
            self.last_instance_check = Some(request.now);
            if instances_alive(&self.boosted) {
                return false;
            }
            self.started = false;
            self.boosted.clear();
        }

        self.started = true;
        self.busy = true;
        self.retry_after = None;
        self.active_game = Some(game.to_string());
        self.boosted.clear();
        self.last_instance_check = None;
        spawn(
            self.channel.clone(),
            game.to_string(),
            self.generation,
            self.shared_generation.clone(),
        );
        true
    }

    pub fn poll(&mut self, now: Instant) -> Option<PriorityWatchEvent> {
        let (generation, result) = self.channel.lock().take()?;
        if generation != self.generation {
            return None;
        }
        Some(self.complete_attempt(result, now))
    }

    fn rearm_after_failure(&mut self, now: Instant) {
        self.started = false;
        self.retry_after = Some(now + FAILURE_BACKOFF);
        self.boosted.clear();
        self.last_instance_check = None;
    }

    fn complete_attempt(
        &mut self,
        result: Result<PriorityBoostReport, String>,
        now: Instant,
    ) -> PriorityWatchEvent {
        self.busy = false;
        match result {
            Ok(report) if report.changes.is_empty() => {
                if report.matched == 0 && report.failures.is_empty() {
                    self.rearm_after_failure(now);
                    return PriorityWatchEvent::Rearmed;
                }
                if report.failures.is_empty() && report.matched > 0 {
                    let identities = self
                        .active_game
                        .as_deref()
                        .map(snapshot_game_processes)
                        .unwrap_or_default();
                    if !identities.is_empty() {
                        self.started = true;
                        self.retry_after = None;
                        self.boosted = identities;
                        self.last_instance_check = Some(now);
                        return PriorityWatchEvent::Finished(report);
                    }
                }
                self.rearm_after_failure(now);
                PriorityWatchEvent::Finished(report)
            }
            Ok(report) => {
                self.boosted = report
                    .changes
                    .iter()
                    .map(ProcessIdentity::from_change)
                    .collect();
                self.started = true;
                self.last_instance_check = Some(now);
                self.retry_after = if report.failures.is_empty() {
                    None
                } else {
                    Some(now + FAILURE_BACKOFF)
                };
                PriorityWatchEvent::Finished(report)
            }
            Err(error) => {
                self.rearm_after_failure(now);
                PriorityWatchEvent::Failed(error)
            }
        }
    }
}

pub(super) fn apply_event(
    event: PriorityWatchEvent,
    boost_session: &mut Option<BoostSession>,
    boost_result: &mut Option<BoostResult>,
) {
    match event {
        PriorityWatchEvent::Rearmed => {}
        PriorityWatchEvent::Finished(report) => {
            let outcome = boost_result.get_or_insert_with(BoostResult::default);
            if !report.changes.is_empty() || !report.failures.is_empty() {
                outcome.record_priority_report(&report);
            }
            let mut restore_failures = Vec::new();
            if !report.changes.is_empty() {
                if let Some(session) = boost_session.as_mut() {
                    session.add_priority_changes(report.changes);
                } else {
                    for change in &report.changes {
                        if let Err(error) =
                            crate::core::game_priority::restore_process_priority(change)
                        {
                            restore_failures.push(format!(
                                "恢复游戏进程优先级（{}）：{error}",
                                change.exe_name
                            ));
                        }
                    }
                }
            }
            outcome.errors.extend(restore_failures);
        }
        PriorityWatchEvent::Failed(error) => {
            boost_result
                .get_or_insert_with(BoostResult::default)
                .errors
                .push(format!("游戏进程优先级：{error}"));
        }
    }
}

fn normalized_target_game(game: Option<&str>) -> Option<String> {
    game.map(normalize_exe_name).filter(|game| !game.is_empty())
}

fn target_game_matches(game: &str, process_name: &str) -> bool {
    let normalized = normalize_exe_name(game);
    if normalized.is_empty() {
        return false;
    }
    match crate::core::game_scanner::KNOWN_GAMES
        .iter()
        .find(|preset| preset.matches_exe(game))
    {
        Some(preset) => preset.matches_exe(process_name),
        None => normalize_exe_name(process_name) == normalized,
    }
}

fn snapshot_game_processes(game: &str) -> Vec<ProcessIdentity> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    let current_pid = std::process::id();
    sys.processes()
        .iter()
        .filter_map(|(pid, process)| {
            let name = process.name().to_string_lossy();
            (pid.as_u32() != current_pid
                && !is_protected_system_process(&name)
                && target_game_matches(game, &name))
            .then(|| ProcessIdentity {
                pid: pid.as_u32(),
                start_time: process.start_time(),
            })
        })
        .collect()
}

fn recorded_processes_alive(identities: &[ProcessIdentity]) -> bool {
    if identities.is_empty() {
        return true;
    }
    let pids: Vec<Pid> = identities
        .iter()
        .map(|identity| Pid::from_u32(identity.pid))
        .collect();
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&pids), ProcessRefreshKind::new());
    identities.iter().any(|identity| {
        sys.process(Pid::from_u32(identity.pid))
            .is_some_and(|process| process.start_time() == identity.start_time)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::game_priority::GAME_PRIORITY_CLASS;

    fn context(game: &str, game_running: bool, now: Instant) -> WatchContext<'_> {
        WatchContext {
            enabled: true,
            session_active: true,
            blocked: false,
            game: Some(game),
            game_running,
            now,
        }
    }

    fn change(pid: u32, creation_time: u64) -> PriorityChange {
        PriorityChange {
            pid,
            exe_name: "cs2.exe".to_string(),
            original_class: 0x20,
            applied_class: GAME_PRIORITY_CLASS,
            creation_time,
        }
    }

    fn no_spawn(_: PriorityChannel, _: String, _: u64, _: GenerationCounter) {
        panic!("an unexpected attempt was started");
    }

    #[test]
    fn start_attempt_busy_gating_and_backoff_rearm() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        assert!(watcher.is_busy());
        assert!(watcher.started);
        assert!(!watcher.should_attempt(true, true, false, now));
        assert!(!watcher.watch_with(
            context("cs2.exe", true, now),
            |_| true,
            |_, _, _, _| panic!("a busy watcher must not start another attempt")
        ));

        let event = watcher.complete_attempt(
            Ok(PriorityBoostReport {
                matched: 0,
                ..Default::default()
            }),
            now,
        );
        assert!(matches!(event, PriorityWatchEvent::Rearmed));
        assert!(!watcher.is_busy());
        assert!(!watcher.started);
        assert_eq!(watcher.retry_after, Some(now + FAILURE_BACKOFF));
        assert!(!watcher.should_attempt(true, true, false, now + Duration::from_secs(1)));
        assert!(watcher.should_attempt(true, true, false, now + FAILURE_BACKOFF));
        assert!(watcher.watch_with(
            context("cs2.exe", true, now + FAILURE_BACKOFF),
            |_| true,
            |_, _, _, _| {}
        ));
        assert!(watcher.is_busy());
    }

    #[test]
    fn failed_attempt_without_changes_rearms_after_backoff() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let event = watcher.complete_attempt(
            Ok(PriorityBoostReport {
                matched: 1,
                failures: vec!["denied".to_string()],
                ..Default::default()
            }),
            now,
        );
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        assert!(!watcher.is_busy());
        assert!(!watcher.started);
        assert!(watcher.boosted.is_empty());
        assert_eq!(watcher.retry_after, Some(now + FAILURE_BACKOFF));
        assert_eq!(watcher.last_instance_check, None);
        assert!(!watcher.watch_with(
            context("cs2.exe", true, now + Duration::from_secs(1)),
            |_| true,
            no_spawn,
        ));
        assert!(watcher.watch_with(
            context("cs2.exe", true, now + FAILURE_BACKOFF),
            |_| true,
            |_, _, _, _| {},
        ));
        assert!(watcher.is_busy());
    }

    #[test]
    fn worker_error_rearms_after_backoff() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let event = watcher.complete_attempt(Err("worker failed".to_string()), now);
        assert!(matches!(event, PriorityWatchEvent::Failed(_)));
        assert!(!watcher.is_busy());
        assert!(!watcher.started);
        assert!(watcher.boosted.is_empty());
        assert_eq!(watcher.retry_after, Some(now + FAILURE_BACKOFF));
        assert_eq!(watcher.last_instance_check, None);
        assert!(!watcher.watch_with(context("cs2.exe", true, now), |_| true, no_spawn,));
        assert!(watcher.watch_with(
            context("cs2.exe", true, now + FAILURE_BACKOFF),
            |_| true,
            |_, _, _, _| {},
        ));
        assert!(watcher.is_busy());
    }

    #[test]
    fn partial_success_keeps_recorded_identities_and_retries_after_exit() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let creation_time = 133_000_000_000_000_000;
        let report = PriorityBoostReport {
            matched: 2,
            changes: vec![change(42, creation_time)],
            failures: vec!["cs2.exe (PID 43)：denied".to_string()],
            ..Default::default()
        };
        let event = watcher.complete_attempt(Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        assert!(watcher.started);
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                start_time: filetime_to_unix_seconds(creation_time),
            }]
        );
        assert_eq!(watcher.retry_after, Some(now + FAILURE_BACKOFF));

        assert!(!watcher.watch_with(
            context("cs2.exe", true, now + FAILURE_BACKOFF),
            |_| true,
            no_spawn,
        ));
        assert!(watcher.started);

        assert!(watcher.watch_with(
            context(
                "cs2.exe",
                true,
                now + FAILURE_BACKOFF + INSTANCE_CHECK_INTERVAL,
            ),
            |identities| {
                assert_eq!(identities.len(), 1);
                false
            },
            |_, _, _, _| {},
        ));
        assert!(watcher.is_busy());
    }

    #[test]
    fn partial_success_without_failures_does_not_schedule_retry() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        let event = watcher.complete_attempt(Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        assert!(watcher.started);
        assert_eq!(watcher.retry_after, None);
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                start_time: 0,
            }]
        );
    }

    #[test]
    fn target_or_option_change_resets_state_and_ignores_stale_result() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let old_generation = watcher.generation;
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        watcher.complete_attempt(Ok(report), now);
        watcher.retry_after = Some(now + FAILURE_BACKOFF);
        assert!(watcher.started);
        assert!(!watcher.boosted.is_empty());

        assert!(!watcher.watch_with(context("valorant.exe", false, now), |_| true, no_spawn,));
        assert!(!watcher.is_busy());
        assert!(!watcher.started);
        assert!(watcher.boosted.is_empty());
        assert_eq!(watcher.retry_after, None);
        assert_eq!(watcher.last_instance_check, None);
        assert_eq!(watcher.active_game, None);
        assert_ne!(watcher.generation, old_generation);

        assert!(watcher.watch_with(
            context("valorant.exe", true, now),
            |_| true,
            |_, _, _, _| {},
        ));
        assert!(watcher.is_busy());
        *watcher.channel.lock() = Some((
            old_generation,
            Ok(PriorityBoostReport {
                matched: 1,
                changes: vec![change(7, 0)],
                ..Default::default()
            }),
        ));
        assert!(watcher.poll(now).is_none());
        assert!(watcher.is_busy());
        assert!(watcher.boosted.is_empty());
    }

    #[test]
    fn option_toggle_resets_state_and_blocks_attempts_while_disabled() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        watcher.complete_attempt(Ok(report), now);
        assert!(watcher.started);
        assert!(!watcher.boosted.is_empty());

        let mut disabled = context("cs2.exe", true, now);
        disabled.enabled = false;
        assert!(!watcher.watch_with(disabled, |_| panic!(), no_spawn));
        assert!(!watcher.started);
        assert!(watcher.boosted.is_empty());
        assert_eq!(watcher.retry_after, None);
        assert_eq!(watcher.last_instance_check, None);
        assert!(!watcher.is_busy());

        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {},));
        assert!(watcher.is_busy());
    }

    #[test]
    fn session_reset_clears_inflight_and_attempt_state() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        let event = watcher.complete_attempt(Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                start_time: 0
            }]
        );

        watcher.reset_for_session();
        assert!(!watcher.is_busy());
        assert!(!watcher.started);
        assert_eq!(watcher.retry_after, None);
        assert!(watcher.boosted.is_empty());
        assert_eq!(watcher.active_game, None);
        assert_eq!(watcher.last_instance_check, None);
        assert!(watcher.channel.lock().is_none());
    }

    #[test]
    fn quick_relaunch_liveness_check_rearms_after_cooldown() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let creation_time = 133_000_000_000_000_000;
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, creation_time)],
            ..Default::default()
        };
        let event = watcher.complete_attempt(Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        let expected_start = filetime_to_unix_seconds(creation_time);
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                start_time: expected_start
            }]
        );
        assert_eq!(watcher.last_instance_check, Some(now));

        let during_cooldown = watcher.watch_with(
            context("cs2.exe", true, now + Duration::from_secs(1)),
            |_| panic!("cooldown must skip the liveness scan"),
            no_spawn,
        );
        assert!(!during_cooldown);

        let after_cooldown = watcher.watch_with(
            context("cs2.exe", true, now + INSTANCE_CHECK_INTERVAL),
            |identities| {
                assert_eq!(
                    identities,
                    &[ProcessIdentity {
                        pid: 42,
                        start_time: expected_start
                    }]
                );
                false
            },
            |_, _, _, _| {},
        );
        assert!(after_cooldown);
        assert!(watcher.is_busy());
        assert!(watcher.started);
        assert!(watcher.boosted.is_empty());
    }

    #[test]
    fn liveness_check_keeps_running_instance_started() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, |_, _, _, _| {}));
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        watcher.complete_attempt(Ok(report), now);

        let spawned = watcher.watch_with(
            context("cs2.exe", true, now + INSTANCE_CHECK_INTERVAL),
            |_| true,
            no_spawn,
        );
        assert!(!spawned);
        assert!(!watcher.is_busy());
        assert!(watcher.started);
        assert_eq!(
            watcher.last_instance_check,
            Some(now + INSTANCE_CHECK_INTERVAL)
        );
    }

    #[test]
    fn absent_game_and_blocked_sessions_do_not_start_attempts() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(!watcher.should_attempt(false, true, false, now));
        assert!(!watcher.should_attempt(true, false, false, now));
        assert!(!watcher.should_attempt(true, true, true, now));
        assert!(!watcher.watch_with(
            WatchContext {
                game: None,
                ..context("cs2.exe", true, now)
            },
            |_| true,
            no_spawn,
        ));
        assert!(!watcher.watch_with(context("cs2.exe", false, now), |_| true, no_spawn));
    }

    #[test]
    fn finished_report_updates_session_and_boost_result() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        let mut session = Some(BoostSession::default());
        let mut result = None;
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(7, 0)],
            ..Default::default()
        };
        let event = watcher.complete_attempt(Ok(report), now);
        apply_event(event, &mut session, &mut result);
        assert!(session.as_ref().unwrap().has_priority_changes());
        let result = result.expect("boost result created");
        assert!(result.priority_boosted);
        assert!(result.errors.is_empty());
        assert!(result
            .messages
            .iter()
            .any(|message| message.contains("已提升 1 个")));

        let mut session = Some(BoostSession::default());
        let mut result = Some(BoostResult::default());
        let event = watcher.complete_attempt(
            Ok(PriorityBoostReport {
                matched: 1,
                failures: vec!["denied".to_string()],
                ..Default::default()
            }),
            now,
        );
        apply_event(event, &mut session, &mut result);
        assert!(!session.as_ref().unwrap().has_priority_changes());
        let result = result.unwrap();
        assert_eq!(result.errors, ["提升游戏优先级：denied"]);

        let mut session = None;
        let mut result = None;
        let event = watcher.complete_attempt(Err("worker failed".to_string()), now);
        apply_event(event, &mut session, &mut result);
        assert!(session.is_none());
        assert_eq!(result.unwrap().errors, ["游戏进程优先级：worker failed"]);
    }

    #[test]
    fn boost_mark_uses_priority_change_identities_and_resets_backoff() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        watcher.complete_attempt(
            Ok(PriorityBoostReport {
                matched: 0,
                ..Default::default()
            }),
            now,
        );
        assert_eq!(watcher.retry_after, Some(now + FAILURE_BACKOFF));
        let creation_time = 133_000_000_000_000_000;
        watcher.mark_started_from_boost(Some("cs2.exe"), &[change(42, creation_time)], now);
        assert!(watcher.started);
        assert_eq!(watcher.retry_after, None);
        assert_eq!(watcher.last_instance_check, Some(now));
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                start_time: filetime_to_unix_seconds(creation_time),
            }]
        );
        assert!(!watcher.is_busy());
    }
}
