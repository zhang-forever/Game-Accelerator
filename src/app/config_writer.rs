use super::{AppConfig, GameAcceleratorApp, SAVING_SETTINGS};
use std::{path::PathBuf, thread::JoinHandle};

type SaveResult = Result<Option<PathBuf>, String>;

/// At most one disk writer. While it is busy, only the newest snapshot is needed.
#[derive(Default)]
pub(super) struct ConfigWriter {
    worker: Option<JoinHandle<SaveResult>>,
    pending: Option<AppConfig>,
}

impl ConfigWriter {
    pub(super) fn busy(&self) -> bool {
        self.worker.is_some()
    }

    fn enqueue(&mut self, config: AppConfig, backup: bool) {
        if self.busy() {
            self.pending = Some(config);
            return;
        }
        self.worker = Some(std::thread::spawn(move || {
            if backup {
                config.save_with_backup()
            } else {
                config.save().map(|_| None)
            }
        }));
    }

    fn finish(&mut self, wait: bool) -> Option<SaveResult> {
        if !wait && !self.worker.as_ref()?.is_finished() {
            return None;
        }
        let result = self
            .worker
            .take()?
            .join()
            .unwrap_or_else(|_| Err("保存设置的后台任务已中断".into()));
        Some(result)
    }
}

impl GameAcceleratorApp {
    pub(super) fn queue_config(&mut self, backup: bool) {
        self.config_writer.enqueue(self.config.clone(), backup);
        self.settings_status = Some(SAVING_SETTINGS.into());
    }

    pub(super) fn poll_config_writer(&mut self, wait: bool) {
        while let Some(result) = self.config_writer.finish(wait) {
            match result {
                Ok(backup) => {
                    self.config_load_failed = false;
                    if let Some(path) = backup {
                        self.settings_status =
                            Some(format!("✓ 设置已保存，原配置已备份至 {}", path.display()));
                    } else if self.settings_status.as_deref() == Some(SAVING_SETTINGS) {
                        self.settings_status = Some("✓ 设置已保存".into());
                    }
                }
                Err(error) => {
                    crate::error_log::log_error("config", &error);
                    if self.config_writer.pending.is_none() {
                        self.close_after_work = false;
                    }
                    self.settings_status = Some(format!("⚠ {error}"));
                }
            }
            if let Some(next) = self.config_writer.pending.take() {
                self.config_writer.enqueue(next, self.config_load_failed);
                self.settings_status = Some(SAVING_SETTINGS.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_save_keeps_only_latest_snapshot() {
        let mut writer = ConfigWriter {
            worker: Some(std::thread::spawn(|| Ok(None))),
            ..Default::default()
        };
        writer.enqueue(AppConfig::default(), false);
        let last = AppConfig {
            selected_game: Some("latest.exe".into()),
            ..Default::default()
        };
        writer.enqueue(last.clone(), false);
        assert!(writer.finish(true).unwrap().is_ok());
        assert_eq!(writer.pending, Some(last));
    }
}
