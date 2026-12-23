use super::{session_ledger, GameAcceleratorApp};

impl GameAcceleratorApp {
    pub(super) fn claim_session(&mut self, previous: bool) -> bool {
        if self.smoke_test.is_some()
            || self.session_lock.is_some()
            || self.exit_ready
            || self.close_after_work
        {
            return false;
        }
        let lock = match session_ledger::lock_session(&self.marker_path) {
            Ok(lock) => lock,
            Err(error) => {
                self.sysopt_status = Some(format!("⚠ {error}"));
                return false;
            }
        };
        let current = session_ledger::load_marker(&self.marker_path);
        if current != self.startup_marker {
            self.startup_marker = current;
            self.sysopt_status = Some("⚠ 会话记录已变化，请核对后重试".into());
            return false;
        }
        if !previous && current.is_some() {
            self.sysopt_status = Some("⚠ 请先处理上次未完成的会话".into());
            return false;
        }
        self.session_lock = Some(lock);
        true
    }

    pub(super) fn recover_previous_session(&mut self) {
        if self.is_boosting
            || self.is_restoring
            || self.action_busy
            || self.process_refresh_busy
            || self.session_active()
            || self.priority_watcher.is_busy()
        {
            return;
        }
        let Some(recovery) = self
            .startup_marker
            .as_ref()
            .and_then(|marker| marker.recovery.clone())
        else {
            return;
        };
        let session = match recovery.into_session() {
            Ok(session) => session,
            Err(error) => {
                self.sysopt_status = Some(format!("⚠ {error}"));
                return;
            }
        };
        if !self.claim_session(true) {
            return;
        }
        self.active_marker = self.startup_marker.take();
        self.boost_session = Some(session);
        self.boost_session_running = true;
        self.restore_boost();
    }
}
