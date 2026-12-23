#[cfg(windows)]
use crate::core::process_manager::{
    is_protected_system_process, normalize_exe_name, process_creation_time, process_image_name,
};
#[cfg(all(windows, test))]
use sysinfo::Pid;
#[cfg(windows)]
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

/// Both watcher and restore use the full 100 ns FILETIME on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub creation_time: u64,
}

impl From<&PriorityChange> for ProcessIdentity {
    fn from(change: &PriorityChange) -> Self {
        Self {
            pid: change.pid,
            creation_time: change.creation_time,
        }
    }
}

/// Priority change captured before modifying a game process so the session can
/// restore the original class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriorityChange {
    pub pid: u32,
    pub exe_name: String,
    pub original_class: u32,
    pub applied_class: u32,
    pub creation_time: u64,
}

/// Outcome of raising priority for the selected game's running processes.
#[derive(Debug, Default)]
pub struct PriorityBoostReport {
    pub matched: usize,
    pub already_elevated: Vec<ProcessIdentity>,
    pub changes: Vec<PriorityChange>,
    pub failures: Vec<String>,
}

/// Matches Windows `ABOVE_NORMAL_PRIORITY_CLASS`: raises the game above normal
/// background work without the starvation risk of High or Realtime for audio
/// and input threads.
#[cfg(any(windows, test))]
pub const GAME_PRIORITY_CLASS: u32 = 0x0000_8000;

/// Raise priority only for processes matching the selected game. Returns
/// captured original values for session rollback.
#[cfg(windows)]
pub fn boost_game_priority(game: &str) -> Result<PriorityBoostReport, String> {
    let normalized = normalize_exe_name(game);
    if normalized.is_empty() {
        return Err("未设置目标游戏".to_string());
    }
    let preset = crate::core::game_scanner::KNOWN_GAMES
        .iter()
        .find(|preset| preset.matches_exe(game));
    let is_target = |name: &str| match preset {
        Some(preset) => preset.matches_exe(name),
        None => normalize_exe_name(name) == normalized,
    };
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    let mut report = PriorityBoostReport::default();
    for (pid, process) in sys.processes() {
        let name = process.name().to_string_lossy();
        if !is_target(&name) {
            continue;
        }
        // Never raise OS-critical processes or this monitor itself, even when
        // the free-text game field happens to match their executable name.
        if pid.as_u32() == std::process::id() || is_protected_system_process(&name) {
            report.matched += 1;
            report
                .failures
                .push(format!("{name} 是受保护或系统进程，已跳过优先级调整"));
            continue;
        }
        report.matched += 1;
        raise_process_priority(pid.as_u32(), &normalize_exe_name(&name), &mut report);
    }
    Ok(report)
}

#[cfg(not(windows))]
pub fn boost_game_priority(_game: &str) -> Result<PriorityBoostReport, String> {
    Err("仅支持 Windows".to_string())
}

/// Require both the query and priority-write rights before touching a game
/// process. The injected PID is verified against the image on the same handle.
#[cfg(windows)]
fn raise_process_priority(pid: u32, expected_exe: &str, report: &mut PriorityBoostReport) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetPriorityClass, OpenProcess, SetPriorityClass, HIGH_PRIORITY_CLASS,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, REALTIME_PRIORITY_CLASS,
    };

    // SAFETY: The handle requests query and priority-write access only and is
    // closed on every path below.
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION,
            0,
            pid,
        )
    };
    if handle.is_null() {
        report.failures.push(format!(
            "{expected_exe} (PID {pid})：无法打开进程：{}",
            std::io::Error::last_os_error()
        ));
        return;
    }
    let outcome = (|| -> Result<(), String> {
        // SAFETY: `handle` is an open process handle with query access.
        let image = unsafe { process_image_name(handle) }?;
        if image != expected_exe {
            return Err("进程身份已变化，已跳过".to_string());
        }
        // SAFETY: `handle` is an open process handle with query access; it
        // stays valid until the single CloseHandle call below.
        let creation_time = unsafe { process_creation_time(handle) }?;
        // SAFETY: `handle` is an open handle with query access; it stays valid
        // until the single CloseHandle call below.
        let current = unsafe { GetPriorityClass(handle) };
        if current == 0 {
            return Err(format!(
                "无法读取当前优先级：{}",
                std::io::Error::last_os_error()
            ));
        }
        if current == GAME_PRIORITY_CLASS
            || current == HIGH_PRIORITY_CLASS
            || current == REALTIME_PRIORITY_CLASS
        {
            report
                .already_elevated
                .push(ProcessIdentity { pid, creation_time });
            return Ok(());
        }
        let change = PriorityChange {
            pid,
            exe_name: expected_exe.to_string(),
            original_class: current,
            applied_class: GAME_PRIORITY_CLASS,
            creation_time,
        };
        // SAFETY: The handle has PROCESS_SET_INFORMATION access to the process
        // whose image was verified above.
        if unsafe { SetPriorityClass(handle, GAME_PRIORITY_CLASS) } == 0 {
            return Err(format!(
                "设置优先级失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        // Record before verification so a partial write can still be restored
        // by the session, matching the power-plan rollback path.
        // SAFETY: `handle` has query access and remains open until closed below.
        let verified = unsafe { GetPriorityClass(handle) } == GAME_PRIORITY_CLASS;
        report.changes.push(change);
        if !verified {
            return Err("设置后优先级未匹配预期值".to_string());
        }
        Ok(())
    })();
    // SAFETY: The handle was opened successfully above and is closed once here.
    unsafe {
        CloseHandle(handle);
    }
    if let Err(error) = outcome {
        report
            .failures
            .push(format!("{expected_exe} (PID {pid})：{error}"));
    }
}

/// Restore a recorded priority class. Exited processes, reused PIDs, and
/// later user changes are released as already restored.
pub fn restore_process_priority(change: &PriorityChange) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER};
        use windows_sys::Win32::System::Threading::{
            GetPriorityClass, OpenProcess, SetPriorityClass, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SET_INFORMATION,
        };
        let process_gone =
            |error: &std::io::Error| error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32);
        // SAFETY: The handle requests query and priority-write access only and
        // is closed on every path below.
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION,
                0,
                change.pid,
            )
        };
        if handle.is_null() {
            let error = std::io::Error::last_os_error();
            return if process_gone(&error) || ProcessIdentity::from(change).has_ended() {
                Ok(())
            } else {
                Err(format!("无法打开游戏进程：{error}"))
            };
        }
        let outcome = (|| -> Result<(), String> {
            // SAFETY: `handle` is an open process handle with query access.
            let creation_time = unsafe { process_creation_time(handle) }?;
            if creation_time != change.creation_time {
                return Ok(());
            }
            // SAFETY: `handle` is an open process handle with query access.
            let image = unsafe { process_image_name(handle) }?;
            if !priority_identity_matches(change, creation_time, &image) {
                return Ok(());
            }
            // SAFETY: `handle` is an open handle with query access; it stays
            // valid until the single CloseHandle call below.
            let current = unsafe { GetPriorityClass(handle) };
            if current == 0 {
                let error = std::io::Error::last_os_error();
                return if process_gone(&error) {
                    Ok(())
                } else {
                    Err(format!("无法读取当前优先级：{error}"))
                };
            }
            if current != change.applied_class {
                return Ok(());
            }
            // SAFETY: The handle has PROCESS_SET_INFORMATION access to the same
            // verified image whose current class matches the applied class.
            if unsafe { SetPriorityClass(handle, change.original_class) } == 0 {
                let error = std::io::Error::last_os_error();
                return if process_gone(&error) {
                    Ok(())
                } else {
                    Err(format!("恢复优先级失败：{error}"))
                };
            }
            // SAFETY: `handle` has query access and remains open until closed.
            if unsafe { GetPriorityClass(handle) } != change.original_class {
                return Err("恢复后优先级与原值不一致".to_string());
            }
            Ok(())
        })();
        // Exit can race any query or write, including the final verification.
        // Only a confirmed exit on this same handle releases a failed restore.
        let exited = outcome.is_err() && unsafe { process_exited(handle) };
        // SAFETY: The handle was opened successfully above and is closed once here.
        unsafe {
            CloseHandle(handle);
        }
        if exited {
            Ok(())
        } else {
            outcome
        }
    }
    #[cfg(not(windows))]
    {
        let _ = change;
        Err("仅支持 Windows".to_string())
    }
}

/// A recorded priority change still belongs to the process instance when both
/// the Win32 creation time and executable name match.
#[cfg(any(windows, test))]
fn priority_identity_matches(change: &PriorityChange, creation_time: u64, image: &str) -> bool {
    creation_time == change.creation_time && image == change.exe_name
}

/// SAFETY: `handle` must be an open process handle with query access.
#[cfg(windows)]
unsafe fn process_exited(handle: windows_sys::Win32::Foundation::HANDLE) -> bool {
    use windows_sys::Win32::Foundation::STILL_ACTIVE;
    use windows_sys::Win32::System::Threading::GetExitCodeProcess;
    let mut code = 0;
    GetExitCodeProcess(handle, &mut code) != 0 && code != STILL_ACTIVE as u32
}

#[cfg(windows)]
impl ProcessIdentity {
    /// Access denial alone cannot prove that a recorded change can be dropped.
    pub(crate) fn has_ended(&self) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: Query a single PID without requesting permission to modify it.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, self.pid) };
        if handle.is_null() {
            return std::io::Error::last_os_error().raw_os_error()
                == Some(ERROR_INVALID_PARAMETER as i32);
        }
        // SAFETY: Both queries use the same open handle, closed exactly once.
        unsafe {
            let ended = process_exited(handle)
                || process_creation_time(handle).is_ok_and(|time| time != self.creation_time);
            CloseHandle(handle);
            ended
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_identity_requires_matching_creation_time_and_image() {
        let change = PriorityChange {
            pid: 42,
            exe_name: "cs2.exe".to_string(),
            original_class: 0x20,
            applied_class: GAME_PRIORITY_CLASS,
            creation_time: 133_000_000_000_000_000,
        };
        assert!(priority_identity_matches(
            &change,
            change.creation_time,
            "cs2.exe"
        ));
        assert!(!priority_identity_matches(
            &change,
            change.creation_time + 1,
            "cs2.exe"
        ));
        assert!(!priority_identity_matches(
            &change,
            change.creation_time,
            "other.exe"
        ));
    }

    #[cfg(windows)]
    #[test]
    fn boost_and_restore_adjust_real_child_process_priority() {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use std::time::Duration;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            GetPriorityClass, OpenProcess, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW,
            IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        struct ChildGuard {
            child: Option<std::process::Child>,
            path: std::path::PathBuf,
        }
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                if let Some(child) = self.child.as_mut() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                let _ = std::fs::remove_file(&self.path);
            }
        }

        fn priority_of(pid: u32) -> u32 {
            // SAFETY: A query-only handle to an existing child process; the
            // handle is closed after one GetPriorityClass call.
            unsafe {
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                assert!(
                    !handle.is_null(),
                    "OpenProcess failed: {}",
                    std::io::Error::last_os_error()
                );
                let priority = GetPriorityClass(handle);
                CloseHandle(handle);
                priority
            }
        }

        let system_root = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let source = std::path::PathBuf::from(system_root).join(r"System32\cmd.exe");
        let exe_name = format!("game-accelerator-priority-test-{}.exe", std::process::id());
        let path = std::env::temp_dir().join(&exe_name);
        std::fs::copy(&source, &path).expect("copy cmd.exe into temp directory");
        let mut guard = ChildGuard { child: None, path };
        let child = Command::new(&guard.path)
            .args(["/C", "ping", "-n", "20", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .expect("spawn copied cmd.exe");
        guard.child = Some(child);
        let pid = guard.child.as_ref().expect("child stored").id();

        let mut sys = System::new();
        let target_pid = Pid::from_u32(pid);
        let mut visible = false;
        for _ in 0..100 {
            sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[target_pid]),
                ProcessRefreshKind::new(),
            );
            if sys.process(target_pid).is_some() {
                visible = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(visible, "child process did not appear in sysinfo");

        let original_priority = priority_of(pid);
        if !matches!(
            original_priority,
            IDLE_PRIORITY_CLASS | BELOW_NORMAL_PRIORITY_CLASS | NORMAL_PRIORITY_CLASS
        ) {
            // The test host already runs this child at an elevated class.
            return;
        }

        let report = boost_game_priority(&exe_name).expect("boost succeeds");
        let change = report
            .changes
            .iter()
            .find(|change| change.pid == pid)
            .cloned()
            .expect("child boost change recorded");
        assert_eq!(change.original_class, original_priority);
        assert_eq!(change.applied_class, GAME_PRIORITY_CLASS);
        assert_eq!(priority_of(pid), GAME_PRIORITY_CLASS);

        let second_report = boost_game_priority(&exe_name).expect("second boost check");
        let identity = ProcessIdentity::from(&change);
        assert!(second_report.already_elevated.contains(&identity));
        assert!(!identity.has_ended());
        assert!(ProcessIdentity {
            creation_time: identity.creation_time + 1,
            ..identity
        }
        .has_ended());
        assert_eq!(
            second_report
                .changes
                .iter()
                .find(|change| change.pid == pid),
            None,
            "already boosted process should not record a second change"
        );

        restore_process_priority(&change).expect("restore succeeds");
        assert_eq!(priority_of(pid), original_priority);

        let report = boost_game_priority(&exe_name).expect("boost again succeeds");
        let second_change = report
            .changes
            .iter()
            .find(|change| change.pid == pid)
            .cloned()
            .expect("second boost change recorded");
        let mut wrong_creation = second_change.clone();
        wrong_creation.creation_time ^= 1;
        restore_process_priority(&wrong_creation).expect("mismatched creation is released");
        assert_eq!(
            priority_of(pid),
            GAME_PRIORITY_CLASS,
            "reused-creation-time restore must not modify the process"
        );
        restore_process_priority(&second_change).expect("real restore succeeds");
        assert_eq!(priority_of(pid), original_priority);

        let child = guard.child.as_mut().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(identity.has_ended());
        restore_process_priority(&second_change).expect("exited child needs no restore");
    }
}
