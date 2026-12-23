use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const LEDGER_FILE_NAME: &str = "session-ledger.toml";
const MARKER_FILE_NAME: &str = "active-session.toml";

/// Maximum number of completed session records kept in the local ledger.
pub const MAX_RECORDS: usize = 20;

pub const RESULT_CLEAN: &str = "clean";
pub const RESULT_RESTORE_ERRORS: &str = "restore_errors";
pub const RESULT_ABNORMAL: &str = "abnormal";

/// Options requested for a boost session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionOptions {
    pub high_perf_power: bool,
    pub game_mode: bool,
    pub high_priority: bool,
    pub process_cleanup: bool,
    pub clean_memory: bool,
}

impl SessionOptions {
    pub fn from_config(config: &crate::config::AppConfig) -> Self {
        Self {
            high_perf_power: config.enable_high_perf_power,
            game_mode: config.enable_game_mode,
            high_priority: config.set_high_priority,
            process_cleanup: config.kill_background_processes,
            clean_memory: config.clean_memory,
        }
    }

    pub fn summary(&self) -> String {
        let mut labels = Vec::new();
        if self.high_perf_power {
            labels.push("高性能电源");
        }
        if self.game_mode {
            labels.push("游戏模式");
        }
        if self.high_priority {
            labels.push("游戏优先级");
        }
        if self.process_cleanup {
            labels.push("后台进程清理");
        }
        if self.clean_memory {
            labels.push("内存清理");
        }
        if labels.is_empty() {
            "未启用优化项".to_string()
        } else {
            labels.join("、")
        }
    }
}

/// Marker left on disk while a boost session owns system changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActiveMarker {
    pub recovery: Option<crate::core::Recovery>,
    pub started: String,
    pub game: Option<String>,
    pub applied: Vec<String>,
    pub errors: Vec<String>,
    pub options: SessionOptions,
}

/// One completed or failed boost session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionRecord {
    pub started: String,
    pub finished: String,
    pub game: Option<String>,
    pub applied: Vec<String>,
    pub result: String,
    pub errors: Vec<String>,
    pub duration_seconds: u64,
    pub options: SessionOptions,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct LedgerFile {
    sessions: Vec<SessionRecord>,
}

pub fn ledger_path() -> PathBuf {
    data_path(LEDGER_FILE_NAME)
}

pub fn marker_path() -> PathBuf {
    data_path(MARKER_FILE_NAME)
}

fn data_path(file_name: &str) -> PathBuf {
    crate::config::AppConfig::config_path().with_file_name(file_name)
}

/// Read bounded records; malformed or missing files yield an empty history.
pub fn load_records(path: &Path) -> Vec<SessionRecord> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(file) = toml::from_str::<LedgerFile>(&content) else {
        return Vec::new();
    };
    let mut records = file.sessions;
    if records.len() > MAX_RECORDS {
        let excess = records.len() - MAX_RECORDS;
        records.drain(..excess);
    }
    records
}

/// Append a record, keeping only the newest [`MAX_RECORDS`] entries.
pub fn append_record(path: &Path, record: SessionRecord) -> Result<Vec<SessionRecord>, String> {
    let mut records = load_records(path);
    records.push(record);
    if records.len() > MAX_RECORDS {
        let excess = records.len() - MAX_RECORDS;
        records.drain(..excess);
    }
    let content = toml::to_string_pretty(&LedgerFile {
        sessions: records.clone(),
    })
    .map_err(|error| format!("无法序列化会话记录：{error}"))?;
    write_atomic(path, &content)?;
    Ok(records)
}

pub fn write_marker(path: &Path, marker: &ActiveMarker) -> Result<(), String> {
    let content =
        toml::to_string_pretty(marker).map_err(|error| format!("无法序列化会话标记：{error}"))?;
    write_atomic(path, &content)
}

/// A present marker means a previous session did not complete its restore.
pub fn load_marker(path: &Path) -> Option<ActiveMarker> {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(_) if !path.exists() => return None,
        Err(error) => {
            return Some(ActiveMarker {
                errors: vec![format!("无法读取会话标记：{error}")],
                ..Default::default()
            });
        }
    };
    match toml::from_str::<ActiveMarker>(&content) {
        Ok(marker) => Some(marker),
        Err(error) => Some(ActiveMarker {
            errors: vec![format!("会话标记无法解析：{error}")],
            ..Default::default()
        }),
    }
}

/// Remove the marker after a clean restore or explicit acknowledgement.
pub fn clear_marker(path: &Path) {
    let _ = std::fs::remove_file(path);
}

pub fn local_timestamp() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        // SAFETY: `GetLocalTime` initializes every field of `SYSTEMTIME`.
        let time = unsafe {
            let mut time = std::mem::MaybeUninit::<SYSTEMTIME>::uninit();
            GetLocalTime(time.as_mut_ptr());
            time.assume_init()
        };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
        )
    }
    #[cfg(not(windows))]
    {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_secs());
        format!("unix {seconds}")
    }
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("无法创建数据目录 {}：{error}", parent.display()))?;
    }
    crate::config::settings::atomic_write(path, content.as_bytes())
        .map_err(|error| format!("无法更新 {}：{error}", path.display()))
}

/// The lock lives as long as the active boost, including its restore worker.
pub fn lock_session(marker: &Path) -> Result<std::fs::File, String> {
    let path = marker.with_extension("lock");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| format!("无法打开会话锁：{error}"))?;
    file.try_lock()
        .map_err(|error| format!("无法独占会话，请检查其他窗口：{error}"))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "game-accelerator-ledger-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_record(index: usize) -> SessionRecord {
        SessionRecord {
            started: format!("2026-01-01 10:00:{:02}", index % 60),
            finished: format!("2026-01-01 10:01:{:02}", index % 60),
            game: Some("cs2.exe".to_string()),
            options: SessionOptions {
                high_perf_power: true,
                game_mode: true,
                ..Default::default()
            },
            applied: vec!["已切换高性能电源计划".to_string()],
            result: RESULT_CLEAN.to_string(),
            errors: Vec::new(),
            duration_seconds: index as u64,
        }
    }

    #[test]
    fn append_keeps_only_newest_records_within_cap() {
        let dir = temp_dir("cap");
        let path = dir.join(LEDGER_FILE_NAME);
        for index in 0..(MAX_RECORDS + 5) {
            append_record(&path, sample_record(index)).unwrap();
        }
        let records = load_records(&path);
        assert_eq!(records.len(), MAX_RECORDS);
        assert_eq!(records[0].duration_seconds, 5);
        assert_eq!(
            records.last().unwrap().duration_seconds,
            (MAX_RECORDS + 4) as u64
        );
        let temporary = dir.join(format!("{LEDGER_FILE_NAME}.{}.tmp", std::process::id()));
        assert!(!temporary.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn concurrent_session_cannot_overwrite_or_restore_live_owner() {
        let dir = temp_dir("lock");
        let path = dir.join(MARKER_FILE_NAME);
        let owner = lock_session(&path).unwrap();
        assert!(lock_session(&path).is_err());
        drop(owner);
        drop(lock_session(&path).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn marker_roundtrips_and_clears() {
        let dir = temp_dir("marker");
        let path = dir.join(MARKER_FILE_NAME);
        assert!(load_marker(&path).is_none());
        let marker = ActiveMarker {
            recovery: None,
            started: "2026-01-01 10:00:00".to_string(),
            game: Some("cs2.exe".to_string()),
            options: SessionOptions {
                high_perf_power: true,
                game_mode: true,
                high_priority: true,
                process_cleanup: false,
                clean_memory: false,
            },
            applied: vec!["已切换高性能电源计划".to_string()],
            errors: Vec::new(),
        };
        write_marker(&path, &marker).unwrap();
        assert_eq!(load_marker(&path), Some(marker));
        clear_marker(&path);
        assert!(load_marker(&path).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn present_or_corrupt_marker_is_detected_for_warning() {
        let dir = temp_dir("abnormal");
        let path = dir.join(MARKER_FILE_NAME);
        std::fs::write(&path, "not = [valid toml").unwrap();
        let marker = load_marker(&path).expect("malformed marker still warns");
        assert!(marker.errors.iter().any(|error| error.contains("无法解析")));
        write_marker(
            &path,
            &ActiveMarker {
                started: "2026-01-01 10:00:00".to_string(),
                game: Some("cs2.exe".to_string()),
                errors: vec!["restore denied".to_string()],
                ..Default::default()
            },
        )
        .unwrap();
        let pending = load_marker(&path).expect("pending marker detected");
        assert_eq!(pending.game.as_deref(), Some("cs2.exe"));
        assert_eq!(pending.errors, ["restore denied"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_failures_return_error_instead_of_panicking() {
        let dir = temp_dir("failure");
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, b"not a directory").unwrap();
        assert!(append_record(&blocker.join(LEDGER_FILE_NAME), sample_record(0)).is_err());
        assert!(write_marker(&blocker.join(MARKER_FILE_NAME), &ActiveMarker::default()).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn options_summary_lists_enabled_items() {
        let options = SessionOptions {
            high_perf_power: true,
            game_mode: false,
            high_priority: true,
            process_cleanup: true,
            clean_memory: false,
        };
        assert_eq!(options.summary(), "高性能电源、游戏优先级、后台进程清理");
        assert_eq!(SessionOptions::default().summary(), "未启用优化项");
    }
}
