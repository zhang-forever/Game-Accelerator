use crate::core::game_priority::{PriorityBoostReport, PriorityChange, ProcessIdentity};
use crate::core::process_manager::normalize_exe_name;
use crate::core::{BoostResult, BoostSession};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

type PriorityWorker = JoinHandle<Result<PriorityBoostReport, String>>;

const FAILURE_BACKOFF: Duration = Duration::from_secs(2);
const INSTANCE_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// Inputs that decide whether the watcher may start another priority attempt.
pub(super) struct WatchContext<'a> {
    pub enabled: bool,
    pub session_active: bool,
    pub blocked: bool,
    pub game: Option<&'a str>,
    pub game_running: &'a dyn Fn(&str) -> bool,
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
    worker: Option<PriorityWorker>,
    obsolete: bool,
    started: bool,
    retry_after: Option<Instant>,
    observed_game: Option<String>,
    observed_enabled: bool,
    boosted: Vec<ProcessIdentity>,
    last_instance_check: Option<Instant>,
}

impl PriorityWatcher {
    pub fn new() -> Self {
        Self {
            worker: None,
            obsolete: false,
            started: false,
            retry_after: None,
            observed_game: None,
            observed_enabled: false,
            boosted: Vec::new(),
            last_instance_check: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.worker.is_some()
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

    /// An obsolete worker may already have raised the priority. Keep owning
    /// it until its changes are handed off to the session for rollback.
    fn invalidate(&mut self) {
        self.obsolete = self.is_busy();
        self.started = false;
        self.retry_after = None;
        self.boosted.clear();
        self.last_instance_check = None;
    }

    pub fn should_attempt(
        &self,
        enabled: bool,
        session_active: bool,
        blocked: bool,
        now: Instant,
    ) -> bool {
        !self.is_busy()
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
        self.observed_game = normalized_target_game(game);
        self.observed_enabled = true;
        self.retry_after = None;
        self.boosted = changes.iter().map(ProcessIdentity::from).collect();
        self.started = !self.boosted.is_empty();
        self.last_instance_check = Some(now);
    }

    pub fn watch(&mut self, request: WatchContext<'_>) -> bool {
        self.watch_with(request, recorded_processes_alive, |game| {
            std::thread::spawn(move || crate::core::game_priority::boost_game_priority(&game))
        })
    }

    fn watch_with<A, S>(&mut self, request: WatchContext<'_>, instances_alive: A, spawn: S) -> bool
    where
        A: FnOnce(&[ProcessIdentity]) -> bool,
        S: FnOnce(String) -> PriorityWorker,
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
        // A live process only needs a PID check every two seconds. Avoid
        // taking the monitor lock on the intervening animation frames.
        if self.started
            && self.last_instance_check.is_some_and(|last| {
                request.now.saturating_duration_since(last) < INSTANCE_CHECK_INTERVAL
            })
        {
            return false;
        }
        if !(request.game_running)(game) {
            self.started = false;
            self.boosted.clear();
            self.last_instance_check = None;
            return false;
        }
        if self.started {
            self.last_instance_check = Some(request.now);
            if instances_alive(&self.boosted) {
                return false;
            }
            self.started = false;
            self.boosted.clear();
        }

        self.started = true;
        self.retry_after = None;
        self.boosted.clear();
        self.last_instance_check = None;
        self.worker = Some(spawn(game.to_string()));
        self.obsolete = false;
        true
    }

    pub fn poll(&mut self, now: Instant) -> Option<PriorityWatchEvent> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        self.finish_worker(now)
    }

    /// Only wait during shutdown. Normal frames poll for completion first.
    pub fn finish_worker(&mut self, now: Instant) -> Option<PriorityWatchEvent> {
        let result = self
            .worker
            .take()?
            .join()
            .unwrap_or_else(|_| Err("调整游戏优先级的后台任务异常终止".to_string()));
        if self.obsolete {
            self.obsolete = false;
            // Carry over writes only. Never re-arm the old target or back off
            // the new target on the strength of a stale result.
            return result
                .ok()
                .filter(|report| !report.changes.is_empty())
                .map(PriorityWatchEvent::Finished);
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
        match result {
            Ok(report) => {
                if report.changes.is_empty()
                    && (report.already_elevated.is_empty() || !report.failures.is_empty())
                {
                    self.rearm_after_failure(now);
                    return if report.matched == 0 && report.failures.is_empty() {
                        PriorityWatchEvent::Rearmed
                    } else {
                        PriorityWatchEvent::Finished(report)
                    };
                }
                self.boosted = report
                    .changes
                    .iter()
                    .map(ProcessIdentity::from)
                    .chain(report.already_elevated.iter().copied())
                    .collect();
                self.started = true;
                self.last_instance_check = Some(now);
                self.retry_after = (!report.failures.is_empty()).then_some(now + FAILURE_BACKOFF);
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
            if !report.changes.is_empty() {
                boost_session
                    .get_or_insert_with(BoostSession::default)
                    .add_priority_changes(report.changes);
            }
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

#[cfg(windows)]
fn recorded_processes_alive(identities: &[ProcessIdentity]) -> bool {
    identities.iter().any(|identity| !identity.has_ended())
}

#[cfg(not(windows))]
fn recorded_processes_alive(_: &[ProcessIdentity]) -> bool {
    false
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
            game_running: if game_running { &|_| true } else { &|_| false },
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

    fn fake_spawn(_: String) -> PriorityWorker {
        std::thread::spawn(|| Ok(PriorityBoostReport::default()))
    }

    fn finish_fake(
        watcher: &mut PriorityWatcher,
        result: Result<PriorityBoostReport, String>,
        now: Instant,
    ) -> PriorityWatchEvent {
        if let Some(worker) = watcher.worker.take() {
            worker.join().unwrap().unwrap();
        }
        watcher.complete_attempt(result, now)
    }

    fn no_spawn(_: String) -> PriorityWorker {
        panic!("an unexpected attempt was started");
    }

    #[test]
    fn start_attempt_busy_gating_and_backoff_rearm() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        assert!(watcher.is_busy());
        assert!(watcher.started);
        assert!(!watcher.should_attempt(true, true, false, now));
        assert!(!watcher.watch_with(
            context("cs2.exe", true, now),
            |_| true,
            |_| panic!("a busy watcher must not start another attempt")
        ));

        let event = finish_fake(
            &mut watcher,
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
            fake_spawn
        ));
        assert!(watcher.is_busy());
    }

    #[test]
    fn failed_attempt_without_changes_rearms_after_backoff() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        let event = finish_fake(
            &mut watcher,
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
            WatchContext {
                game_running: &|_| panic!("backoff must skip locking monitor stats"),
                ..context("cs2.exe", true, now + Duration::from_secs(1))
            },
            |_| true,
            no_spawn,
        ));
        assert!(watcher.watch_with(
            context("cs2.exe", true, now + FAILURE_BACKOFF),
            |_| true,
            fake_spawn,
        ));
        assert!(watcher.is_busy());
    }

    #[test]
    fn worker_error_rearms_after_backoff() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        let event = finish_fake(&mut watcher, Err("worker failed".to_string()), now);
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
            fake_spawn,
        ));
        assert!(watcher.is_busy());
    }

    #[test]
    fn partial_success_keeps_recorded_identities_and_retries_after_exit() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        let creation_time = 133_000_000_000_000_000;
        let report = PriorityBoostReport {
            matched: 2,
            changes: vec![change(42, creation_time)],
            failures: vec!["cs2.exe (PID 43)：denied".to_string()],
            ..Default::default()
        };
        let event = finish_fake(&mut watcher, Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        assert!(watcher.started);
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                creation_time,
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
            fake_spawn,
        ));
        assert!(watcher.is_busy());
    }

    #[test]
    fn partial_success_without_failures_does_not_schedule_retry() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        let event = finish_fake(&mut watcher, Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        assert!(watcher.started);
        assert_eq!(watcher.retry_after, None);
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                creation_time: 0,
            }]
        );
    }

    #[test]
    fn target_change_keeps_worker_until_rollback_is_owned_by_session() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        let (send, receive) = std::sync::mpsc::channel();
        assert!(watcher.watch_with(
            context("cs2.exe", true, now),
            |_| true,
            |_| { std::thread::spawn(move || receive.recv().unwrap()) }
        ));
        assert!(!watcher.watch_with(context("valorant.exe", true, now), |_| true, no_spawn));
        assert!(watcher.is_busy());
        assert!(watcher.poll(now).is_none());
        let old = change(7, 133_000_000_000_000_123);
        send.send(Ok(PriorityBoostReport {
            matched: 1,
            changes: vec![old.clone()],
            ..Default::default()
        }))
        .unwrap();

        let mut session = Some(BoostSession::default());
        let event = watcher.finish_worker(now).unwrap();
        apply_event(event, &mut session, &mut None);
        assert_eq!(session.unwrap().priority_changes(), &[old]);
        assert!(!watcher.is_busy());
        assert!(!watcher.started);
        assert!(watcher.boosted.is_empty());
        assert_eq!(watcher.retry_after, None);
        assert!(watcher.watch_with(context("valorant.exe", true, now), |_| true, fake_spawn));
    }

    #[test]
    fn disabling_after_worker_finishes_preserves_unpolled_change() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(
            context("cs2.exe", true, now),
            |_| true,
            |_| {
                std::thread::spawn(|| {
                    Ok(PriorityBoostReport {
                        matched: 1,
                        changes: vec![change(42, 123)],
                        ..Default::default()
                    })
                })
            }
        ));
        while !watcher.worker.as_ref().unwrap().is_finished() {
            std::thread::yield_now();
        }
        let mut disabled = context("cs2.exe", true, now);
        disabled.enabled = false;
        assert!(!watcher.watch_with(disabled, |_| panic!(), no_spawn));
        let mut fallback = None;
        apply_event(watcher.poll(now).unwrap(), &mut fallback, &mut None);
        assert_eq!(fallback.unwrap().priority_changes(), &[change(42, 123)]);
        assert!(!watcher.is_busy());
        assert!(watcher.poll(now).is_none());
    }

    #[test]
    fn already_elevated_report_tracks_exact_worker_identity() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        let identity = ProcessIdentity {
            pid: 7,
            creation_time: 133_000_000_000_000_001,
        };
        let report = PriorityBoostReport {
            matched: 1,
            already_elevated: vec![identity],
            ..Default::default()
        };
        let event = finish_fake(&mut watcher, Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        assert_eq!(watcher.boosted, [identity]);
        assert!(watcher.started);
        assert!(!watcher.is_busy());
    }

    #[test]
    fn option_toggle_resets_state_and_blocks_attempts_while_disabled() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        finish_fake(&mut watcher, Ok(report), now);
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

        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn,));
        assert!(watcher.is_busy());
    }

    #[test]
    fn session_reset_clears_inflight_and_attempt_state() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        let event = finish_fake(&mut watcher, Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                creation_time: 0
            }]
        );

        watcher.reset_for_session();
        assert!(!watcher.is_busy());
        assert!(!watcher.started);
        assert_eq!(watcher.retry_after, None);
        assert!(watcher.boosted.is_empty());
        assert_eq!(watcher.last_instance_check, None);
        assert!(watcher.worker.is_none());
    }

    #[test]
    fn quick_relaunch_liveness_check_rearms_after_cooldown() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        let creation_time = 133_000_000_000_000_000;
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, creation_time)],
            ..Default::default()
        };
        let event = finish_fake(&mut watcher, Ok(report), now);
        assert!(matches!(event, PriorityWatchEvent::Finished(_)));
        let expected_start = creation_time;
        assert_eq!(
            watcher.boosted,
            [ProcessIdentity {
                pid: 42,
                creation_time: expected_start
            }]
        );
        assert_eq!(watcher.last_instance_check, Some(now));

        let during_cooldown = watcher.watch_with(
            WatchContext {
                game_running: &|_| panic!("cooldown must skip locking monitor stats"),
                ..context("cs2.exe", true, now + Duration::from_secs(1))
            },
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
                        creation_time: expected_start
                    }]
                );
                false
            },
            fake_spawn,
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
        assert!(watcher.watch_with(context("cs2.exe", true, now), |_| true, fake_spawn));
        let report = PriorityBoostReport {
            matched: 1,
            changes: vec![change(42, 0)],
            ..Default::default()
        };
        finish_fake(&mut watcher, Ok(report), now);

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
        let event = finish_fake(&mut watcher, Ok(report), now);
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
        let event = finish_fake(
            &mut watcher,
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
        let event = finish_fake(&mut watcher, Err("worker failed".to_string()), now);
        apply_event(event, &mut session, &mut result);
        assert!(session.is_none());
        assert_eq!(result.unwrap().errors, ["游戏进程优先级：worker failed"]);
    }

    #[test]
    fn boost_mark_uses_priority_change_identities_and_resets_backoff() {
        let mut watcher = PriorityWatcher::new();
        let now = Instant::now();
        finish_fake(
            &mut watcher,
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
                creation_time,
            }]
        );
        assert!(!watcher.is_busy());
    }
}
