use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_LOG_BYTES: u64 = 128 * 1024;
const KEEP_LOG_LINES: usize = 100;
const MAX_FIELD_BYTES: usize = 512;

/// Append a critical error to the log beside the active configuration file.
/// Logging is best effort and never interrupts the caller.
pub fn log_error(context: &str, message: &str) {
    let _ = write_error(&log_path(), context, message);
}

pub fn log_path() -> PathBuf {
    crate::config::AppConfig::config_path().with_file_name("error.log")
}

fn write_error(path: &Path, context: &str, message: &str) -> std::io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let line = format!("[{}] {}: {}\n", timestamp(), clip(context), clip(message));
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(line.as_bytes())?;
    drop(file);
    trim_log(path)
}

fn trim_log(path: &Path) -> std::io::Result<()> {
    if std::fs::metadata(path)?.len() <= MAX_LOG_BYTES {
        return Ok(());
    }
    let content = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(KEEP_LOG_LINES);
    let mut kept = lines[start..].join("\n");
    kept.push('\n');

    let name = path.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "log path has no file name",
        )
    })?;
    let mut temporary_name = name.to_os_string();
    temporary_name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(temporary_name);

    if let Err(error) = std::fs::write(&temporary, kept.as_bytes()) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    match std::fs::rename(&temporary, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
}

fn clip(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|character| match character {
            '\r' | '\n' => ' ',
            other => other,
        })
        .collect();
    if cleaned.len() <= MAX_FIELD_BYTES {
        return cleaned;
    }
    let mut end = MAX_FIELD_BYTES;
    while end > 0 && !cleaned.is_char_boundary(end) {
        end -= 1;
    }
    let mut clipped = cleaned[..end].to_owned();
    clipped.push_str("...");
    clipped
}

#[cfg(windows)]
fn timestamp() -> String {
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
fn timestamp() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    format!("unix {}", seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_log_path(label: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir()
            .join(format!(
                "game-accelerator-error-log-{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ))
            .join("error.log")
    }

    #[test]
    fn creates_parent_directories_and_appends_timestamped_lines() {
        let path = temp_log_path("append");
        write_error(&path, "diagnostics", "write failed").unwrap();
        write_error(&path, "gui", "line one\nline two").unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with('['));
        assert!(lines[0].contains("diagnostics: write failed"));
        assert!(lines[1].contains("gui: line one line two"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn oversized_log_is_trimmed_to_recent_lines_without_leftover_temp_file() {
        let path = temp_log_path("trim");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let filler: String = (0..250)
            .map(|index| format!("old line {index} {}\n", "x".repeat(600)))
            .collect();
        std::fs::write(&path, filler).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > MAX_LOG_BYTES);

        write_error(&path, "latest", "kept").unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert!(lines.len() <= KEEP_LOG_LINES);
        assert!(lines.last().unwrap().contains("latest: kept"));
        assert!(!content.contains("old line 0 "));
        let temporary = path.with_file_name(format!("error.log.{}.tmp", std::process::id()));
        assert!(!temporary.exists());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn write_failure_returns_error_instead_of_panicking() {
        let path = temp_log_path("failure");
        std::fs::write(path.parent().unwrap(), b"blocks directory creation").unwrap();
        assert!(write_error(&path, "context", "message").is_err());
        std::fs::remove_file(path.parent().unwrap()).unwrap();
    }
}
