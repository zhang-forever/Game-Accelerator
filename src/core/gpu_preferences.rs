use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const BACKUP_FILE_NAME: &str = "gpu-preferences-backup.toml";

/// Persistent undo records for Windows graphics preferences written by the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuPreferenceBackupStore {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_batch_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_batch_time: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<GpuPreferenceBackupEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub batch_items: Vec<GpuPreferenceBackupEntry>,
}

/// Exact previous registry value for one normalized executable path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuPreferenceBackupEntry {
    pub path: String,
    #[serde(default)]
    pub source_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    pub applied: String,
}

#[cfg(any(windows, test))]
impl GpuPreferenceBackupStore {
    pub(crate) fn entry(&self, path_key: &str) -> Option<&GpuPreferenceBackupEntry> {
        self.entries.iter().find(|entry| entry.path == path_key)
    }

    pub(crate) fn upsert_entry(&mut self, entry: GpuPreferenceBackupEntry) {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|existing| existing.path == entry.path)
        {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }

    pub(crate) fn remove_entry(&mut self, path_key: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.path != path_key);
        self.entries.len() != before
    }

    pub(crate) fn batch_active(&self) -> bool {
        !self.batch_items.is_empty()
    }

    pub(crate) fn set_last_batch(
        &mut self,
        id: String,
        time: String,
        items: Vec<GpuPreferenceBackupEntry>,
    ) {
        self.last_batch_id = Some(id);
        self.last_batch_time = Some(time);
        self.batch_items = items;
    }

    pub(crate) fn clear_last_batch(&mut self) {
        self.last_batch_id = None;
        self.last_batch_time = None;
        self.batch_items.clear();
    }
}

pub(crate) fn backup_path() -> PathBuf {
    crate::config::AppConfig::config_path().with_file_name(BACKUP_FILE_NAME)
}

/// Missing or malformed backup files behave like an empty store so the UI and
/// restore paths never fail to load.
pub(crate) fn load_store(path: &Path) -> GpuPreferenceBackupStore {
    let Ok(content) = std::fs::read_to_string(path) else {
        return GpuPreferenceBackupStore::default();
    };
    toml::from_str(&content).unwrap_or_default()
}

#[cfg(any(windows, test))]
pub(crate) fn save_store(path: &Path, store: &GpuPreferenceBackupStore) -> Result<(), String> {
    if store.entries.is_empty() && !store.batch_active() {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "无法删除 GPU 偏好备份（{}）：{error}",
                path.display()
            )),
        };
    }
    let content =
        toml::to_string_pretty(store).map_err(|error| format!("无法生成 GPU 偏好备份：{error}"))?;
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("无法创建备份目录（{}）：{error}", parent.display()))?;
    }
    atomic_write(path, content.as_bytes())
        .map_err(|error| format!("无法保存 GPU 偏好备份（{}）：{error}", path.display()))
}

#[cfg(any(windows, test))]
fn atomic_write(path: &Path, content: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "备份文件名不能为空")
    })?;
    let (mut file, temporary) = (0..100)
        .find_map(|_| {
            let mut temporary_name = name.to_os_string();
            temporary_name.push(format!(
                ".{}.{}.tmp",
                std::process::id(),
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
            ));
            let temporary = path.with_file_name(temporary_name);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
            {
                Ok(file) => Some(Ok((file, temporary))),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(error)),
            }
        })
        .unwrap_or_else(|| {
            Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "备份临时文件名已用尽",
            ))
        })?;
    let result = file.write_all(content).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestoreDecision {
    Restore,
    SkipExternallyChanged,
}

#[cfg(any(windows, test))]
pub(crate) fn decide_restore(current: Option<&str>, applied: &str) -> RestoreDecision {
    if current == Some(applied) {
        RestoreDecision::Restore
    } else {
        RestoreDecision::SkipExternallyChanged
    }
}

#[cfg(any(windows, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RestoreWrite {
    DeleteValue,
    SetValue(String),
}

#[cfg(any(windows, test))]
pub(crate) fn restore_write(previous: Option<&str>) -> RestoreWrite {
    match previous {
        Some(value) => RestoreWrite::SetValue(value.to_string()),
        None => RestoreWrite::DeleteValue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_backup_path(label: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir()
            .join(format!(
                "game-accelerator-gpu-backup-{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ))
            .join("gpu-preferences-backup.toml")
    }

    fn entry(path: &str, previous: Option<&str>, applied: &str) -> GpuPreferenceBackupEntry {
        GpuPreferenceBackupEntry {
            path: path.to_string(),
            source_path: path.to_uppercase(),
            previous: previous.map(str::to_string),
            applied: applied.to_string(),
        }
    }

    #[test]
    fn backup_store_round_trips_exact_previous_values() {
        let path = temp_backup_path("roundtrip");
        let mut store = GpuPreferenceBackupStore::default();
        store.upsert_entry(entry(r"d:\games\a.exe", None, "GpuPreference=2;"));
        store.upsert_entry(entry(
            r"d:\games\b.exe",
            Some("AutoHDR=1;GpuPreference=1;"),
            "AutoHDR=1;GpuPreference=2;",
        ));
        let batch_item = store.entry(r"d:\games\b.exe").unwrap().clone();
        store.set_last_batch(
            "batch-1".to_string(),
            "2026-01-01".to_string(),
            vec![batch_item],
        );
        save_store(&path, &store).unwrap();

        let loaded = load_store(&path);
        assert_eq!(loaded, store);
        assert!(loaded.entry(r"d:\games\a.exe").unwrap().previous.is_none());
        assert_eq!(
            loaded.entry(r"d:\games\b.exe").unwrap().previous.as_deref(),
            Some("AutoHDR=1;GpuPreference=1;")
        );
        assert!(loaded.batch_active());
        assert_eq!(loaded.batch_items.len(), 1);

        store.clear_last_batch();
        save_store(&path, &store).unwrap();
        let entries_only = load_store(&path);
        assert_eq!(entries_only, store);
        assert!(!entries_only.batch_active());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn backup_store_replaces_and_removes_entries_by_normalized_key() {
        let mut store = GpuPreferenceBackupStore::default();
        store.upsert_entry(entry(r"d:\games\a.exe", None, "GpuPreference=2;"));
        store.upsert_entry(entry(
            r"d:\games\a.exe",
            Some("GpuPreference=1;"),
            "GpuPreference=2;",
        ));
        assert_eq!(store.entries.len(), 1);
        assert_eq!(
            store.entry(r"d:\games\a.exe").unwrap().previous.as_deref(),
            Some("GpuPreference=1;")
        );
        assert!(store.remove_entry(r"d:\games\a.exe"));
        assert!(!store.remove_entry(r"d:\games\a.exe"));
        assert!(store.entries.is_empty());

        store.set_last_batch(
            "batch-2".to_string(),
            "2026-01-02".to_string(),
            vec![entry(r"d:\games\b.exe", None, "GpuPreference=2;")],
        );
        assert!(store.batch_active());
        store.clear_last_batch();
        assert!(!store.batch_active());
        assert!(store.last_batch_id.is_none());
        assert!(store.last_batch_time.is_none());
    }

    #[test]
    fn corrupt_or_missing_backup_is_ignored_and_empty_store_removes_file() {
        let path = temp_backup_path("corrupt");
        assert_eq!(load_store(&path), GpuPreferenceBackupStore::default());

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not = [valid toml").unwrap();
        assert_eq!(load_store(&path), GpuPreferenceBackupStore::default());

        save_store(&path, &GpuPreferenceBackupStore::default()).unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn restore_decision_requires_exact_applied_value() {
        assert_eq!(
            decide_restore(Some("GpuPreference=2;"), "GpuPreference=2;"),
            RestoreDecision::Restore
        );
        assert_eq!(
            decide_restore(None, "GpuPreference=2;"),
            RestoreDecision::SkipExternallyChanged
        );
        assert_eq!(
            decide_restore(Some("GpuPreference=1;"), "GpuPreference=2;"),
            RestoreDecision::SkipExternallyChanged
        );
        assert_eq!(
            decide_restore(Some("GpuPreference=2; "), "GpuPreference=2;"),
            RestoreDecision::SkipExternallyChanged
        );
    }

    #[test]
    fn restore_write_plan_restores_value_or_deletes_absent_setting() {
        assert_eq!(
            restore_write(Some("GpuPreference=1;")),
            RestoreWrite::SetValue("GpuPreference=1;".to_string())
        );
        assert_eq!(restore_write(None), RestoreWrite::DeleteValue);
    }
}
