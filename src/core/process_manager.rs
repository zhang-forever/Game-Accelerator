use crate::core::game_scanner::{KnownGamePreset, KNOWN_GAMES};
use std::collections::HashSet;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub use crate::core::process_snapshot::{get_process_list, ProcessInfo};

/// Hard protection takes precedence over every user blacklist and UI action.
const SYSTEM_PROCESSES: &[&str] = &[
    "system",
    "system idle process",
    "registry",
    "memory compression",
    "secure system",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "lsm.exe",
    "svchost.exe",
    "fontdrvhost.exe",
    "wudfhost.exe",
    "dwm.exe",
    "explorer.exe",
    "ctfmon.exe",
    "sihost.exe",
    "taskhostw.exe",
    "runtimebroker.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "applicationframehost.exe",
    "textinputhost.exe",
    "dllhost.exe",
    "conhost.exe",
    "audiodg.exe",
    "spoolsv.exe",
    "game-accelerator.exe",
    "msmpeng.exe",
    "mssense.exe",
    "nissrv.exe",
    "msmpengcp.exe",
    "mpcmdrun.exe",
    "securityhealthservice.exe",
    "securityhealthsystray.exe",
    "sgrmbroker.exe",
    "lsaiso.exe",
    "dashost.exe",
    "nvdisplay.container.exe",
    "wmiprvse.exe",
];

const COMPETITIVE_GAME_PROCESSES: &[&str] = &[
    "valorant.exe",
    "valorant-win64-shipping.exe",
    "league of legends.exe",
    "leagueclient.exe",
    "leagueclientux.exe",
    "leagueclientuxrender.exe",
    "lol.exe",
    "lolclient.exe",
    "crossfire.exe",
    "crossfire_x64.exe",
    "cf.exe",
    "nzmclient.exe",
    "cf64.exe",
    "client.exe",
    "client64.exe",
    "tcls.exe",
    "tclsclient.exe",
];

const GAME_SUPPORT_PROCESSES: &[&str] = &[
    "riotclientservices.exe",
    "riotclientux.exe",
    "riotclientuxrender.exe",
    "riotclientcrashhandler.exe",
    "riotcrashhandler.exe",
    "vgc.exe",
    "vgtray.exe",
    "vanguard.exe",
    "wegame.exe",
    "wegamehelper.exe",
    "wegameservice.exe",
    "tgp.exe",
    "tgp_daemon.exe",
    "tencentgames.exe",
    "qqlogin.exe",
    "tensafe.exe",
    "tensafe_1.exe",
    "tensafe_2.exe",
    "tensafe64.exe",
    "tensafe_64.exe",
    "tenprotect.exe",
    "tphelper.exe",
    "tesvc.exe",
    "ace-service.exe",
    "aceservice.exe",
    "ace-guard.exe",
    "aceguard.exe",
    "ace-tray.exe",
    "anticheatexpert.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "beservice.exe",
    "beservice_x64.exe",
    "eac_launcher.exe",
    "gamemon.exe",
    "gamemon64.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "steamservice.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "battle.net.exe",
    "agent.exe",
    "eadesktop.exe",
    "origin.exe",
    "ubisoftconnect.exe",
    "uplay.exe",
    "sguard64.exe",
    "sguard32.exe",
    "sguardsvc64.exe",
];

const VOICE_PROCESSES: &[&str] = &[
    "discord.exe",
    "qq.exe",
    "qqex.exe",
    "qqnt.exe",
    "tim.exe",
    "wechat.exe",
    "weixin.exe",
    "wechatapp.exe",
    "wechatappex.exe",
    "yy.exe",
    "yyclient.exe",
    "yylauncher.exe",
    "yysv.exe",
    "kook.exe",
    "kaiheila.exe",
    "teamspeak.exe",
    "ts3client_win64.exe",
    "ts3client_win32.exe",
    "mumble.exe",
    "overwolf.exe",
    "overwolfbrowser.exe",
];

/// Accept a process basename or an executable path, preserving embedded spaces.
pub fn normalize_exe_name(name: &str) -> String {
    name.trim()
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

/// User lists accept the same basename/path spelling as automatic boost.
pub fn matches_process_name(name: &str, names: &HashSet<String>) -> bool {
    let name = normalize_exe_name(name);
    names.contains(&name)
        || names
            .iter()
            .any(|candidate| normalize_exe_name(candidate) == name)
}

/// Whether an already-normalized executable basename belongs to a preset.
pub(crate) fn preset_matches_normalized(preset: &KnownGamePreset, normalized: &str) -> bool {
    normalized.eq_ignore_ascii_case(preset.exe_name)
        || (preset.id == "crossfire" && normalized.eq_ignore_ascii_case("crossfire_x64.exe"))
}

/// Whether the normalized selected game, or a preset alias for it, is in the
/// sampled set of already-normalized running process names.
pub(crate) fn normalized_game_is_running(
    normalized: &str,
    running_names: &HashSet<String>,
) -> bool {
    if running_names.contains(normalized) {
        return true;
    }
    KNOWN_GAMES
        .iter()
        .find(|preset| preset_matches_normalized(preset, normalized))
        .is_some_and(|preset| {
            running_names.contains(&preset.exe_name.to_ascii_lowercase())
                || (preset.id == "crossfire" && running_names.contains("crossfire_x64.exe"))
        })
}

/// Whether the selected game, or a preset alias for it, is in the sampled set
/// of running process names.
pub fn selected_game_is_running(selected_game: &str, running_names: &HashSet<String>) -> bool {
    normalized_game_is_running(&normalize_exe_name(selected_game), running_names)
}

/// Manual requests are checked against the configuration at confirmation time,
/// rather than trusting protection badges copied when the dialog was opened.
pub fn close_selected_processes(
    processes: impl IntoIterator<Item = (u32, String, u64)>,
    whitelist: &HashSet<String>,
) -> ProcessCloseReport {
    close_selected_processes_with(processes, whitelist, kill_process_by_pid)
}

fn close_selected_processes_with(
    processes: impl IntoIterator<Item = (u32, String, u64)>,
    whitelist: &HashSet<String>,
    mut close: impl FnMut(u32, &str, u64) -> Result<(), String>,
) -> ProcessCloseReport {
    let mut report = ProcessCloseReport::default();
    let whitelist: HashSet<_> = whitelist
        .iter()
        .map(|entry| normalize_exe_name(entry))
        .collect();
    for (pid, name, start_time) in processes {
        let result = if pid == 0 || pid == std::process::id() || is_protected_process(&name) {
            Err("受保护进程，已保留".to_string())
        } else if whitelist.contains(&normalize_exe_name(&name)) {
            Err("白名单进程，已保留".to_string())
        } else {
            close(pid, &name, start_time)
        };
        match result {
            Ok(()) => report.closed += 1,
            Err(error) => report.failures.push(format!("{name} (PID {pid})：{error}")),
        }
    }
    report
}

fn listed(normalized: &str, names: &[&str]) -> bool {
    names.iter().any(|candidate| {
        normalized == *candidate
            || (!normalized.contains('.') && candidate.strip_suffix(".exe") == Some(normalized))
    })
}

/// Only OS/security processes, for category labels that still distinguish games
/// and voice tools from the Windows system category.
pub fn is_protected_system_process(name: &str) -> bool {
    listed(&normalize_exe_name(name), SYSTEM_PROCESSES)
}

pub fn is_competitive_game_process(name: &str) -> bool {
    listed(&normalize_exe_name(name), COMPETITIVE_GAME_PROCESSES)
}

pub fn is_protected_process(name: &str) -> bool {
    let name = normalize_exe_name(name);
    listed(&name, SYSTEM_PROCESSES)
        || listed(&name, COMPETITIVE_GAME_PROCESSES)
        || listed(&name, GAME_SUPPORT_PROCESSES)
        || listed(&name, VOICE_PROCESSES)
        // Service suffixes differ among Tencent game/anti-cheat releases.
        || name.starts_with("tensafe")
        || name.starts_with("ace-")
        || name.starts_with("sguard")
}

fn validate_process_identity(
    expected: &str,
    current: &str,
    expected_start_time: u64,
    current_start_time: u64,
) -> Result<(), String> {
    if is_protected_process(expected) || is_protected_process(current) {
        return Err(format!(
            "{current} 属于受保护的系统、游戏、反作弊或语音进程，已阻止操作"
        ));
    }
    if normalize_exe_name(expected) != normalize_exe_name(current) {
        return Err("进程身份已改变，请刷新进程列表后重试".to_string());
    }
    if expected_start_time != current_start_time {
        return Err("进程启动时间已变化（PID 可能被复用），请刷新进程列表后重试".to_string());
    }
    Ok(())
}

/// Batch outcomes preserve successful closures alongside individual failures.
/// A partial failure must not turn the count of completed work back into zero.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ProcessCloseReport {
    pub closed: u32,
    pub failures: Vec<String>,
}

/// All batch actions use the same PID/name-checked close path as a single close.
pub fn kill_background_processes(
    blacklist: &HashSet<String>,
    whitelist: &HashSet<String>,
) -> ProcessCloseReport {
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    close_matching_processes_with(
        sys.processes().iter().map(|(pid, process)| {
            (
                pid.as_u32(),
                process.name().to_string_lossy().into_owned(),
                process.start_time(),
            )
        }),
        blacklist,
        whitelist,
        kill_process_by_pid,
    )
}

/// Selection and reporting can be tested without opening or terminating a
/// process. Production still performs the existing identity checks at close.
fn close_matching_processes_with(
    processes: impl IntoIterator<Item = (u32, String, u64)>,
    blacklist: &HashSet<String>,
    whitelist: &HashSet<String>,
    mut close: impl FnMut(u32, &str, u64) -> Result<(), String>,
) -> ProcessCloseReport {
    let blacklist: HashSet<String> = blacklist.iter().map(|n| normalize_exe_name(n)).collect();
    let whitelist: HashSet<String> = whitelist.iter().map(|n| normalize_exe_name(n)).collect();
    let mut report = ProcessCloseReport::default();
    for (pid, process_name, start_time) in processes {
        let name = normalize_exe_name(&process_name);
        if !is_protected_process(&name) && blacklist.contains(&name) && !whitelist.contains(&name) {
            match close(pid, &name, start_time) {
                Ok(()) => report.closed += 1,
                Err(error) => report.failures.push(format!("{name} (PID {pid})：{error}")),
            }
        }
    }
    report
}

/// Resolve the PID again, then verify the image on the same native handle used
/// to terminate it. A stale UI row must never authorize killing a reused PID.
pub fn kill_process_by_pid(pid: u32, name: &str, start_time: u64) -> Result<(), String> {
    if pid == 0 || pid == std::process::id() || is_protected_process(name) {
        return Err(format!("{name} 是受保护进程，已阻止关闭"));
    }
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[Pid::from_u32(pid)]),
        ProcessRefreshKind::new(),
    );
    let process = sys
        .process(Pid::from_u32(pid))
        .ok_or_else(|| format!("进程 {name} (PID {pid}) 已不存在"))?;
    let current_start_time = process.start_time();
    validate_process_identity(
        name,
        &process.name().to_string_lossy(),
        start_time,
        current_start_time,
    )?;

    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        };
        // SAFETY: Query and terminate refer to the same handle; every opened
        // handle is closed, including when the image identity check fails.
        unsafe {
            let handle = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
                0,
                pid,
            );
            if handle.is_null() {
                return Err(format!(
                    "无法打开进程 {name}：{}",
                    std::io::Error::last_os_error()
                ));
            }
            let result = process_image_name(handle)
                .and_then(|current| {
                    let creation = process_creation_time(handle)?;
                    validate_process_identity(
                        name,
                        &current,
                        start_time,
                        filetime_to_unix_seconds(creation),
                    )
                })
                .and_then(|_| {
                    if TerminateProcess(handle, 1) != 0 {
                        Ok(())
                    } else {
                        Err(format!(
                            "无法关闭 {name}：{}",
                            std::io::Error::last_os_error()
                        ))
                    }
                });
            CloseHandle(handle);
            result
        }
    }
    #[cfg(not(windows))]
    {
        Err("仅支持 Windows".to_string())
    }
}

#[cfg(windows)]
pub(crate) unsafe fn process_image_name(
    handle: windows_sys::Win32::Foundation::HANDLE,
) -> Result<String, String> {
    use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    if QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length) == 0 {
        return Err(format!(
            "无法核实进程身份：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(normalize_exe_name(&String::from_utf16_lossy(
        &buffer[..length as usize],
    )))
}

/// Convert a Win32 FILETIME (100 ns ticks since 1601-01-01) into the Unix
/// second timestamp used by `sysinfo::Process::start_time`.
#[cfg(any(windows, test))]
pub(crate) fn filetime_to_unix_seconds(filetime: u64) -> u64 {
    const TICKS_PER_SECOND: u64 = 10_000_000;
    const SECONDS_TO_UNIX_EPOCH: u64 = 11_644_473_600;
    (filetime / TICKS_PER_SECOND).saturating_sub(SECONDS_TO_UNIX_EPOCH)
}

/// Read the process creation time as a Win32 FILETIME packed into `u64`.
///
/// SAFETY: `handle` must be a valid process handle opened with query access.
#[cfg(windows)]
pub(crate) unsafe fn process_creation_time(
    handle: windows_sys::Win32::Foundation::HANDLE,
) -> Result<u64, String> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    let mut creation = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut exit = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut kernel = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut user = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    // SAFETY: `handle` is an open process handle with query access and all
    // out-parameters reference initialized local FILETIME values.
    if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) == 0 {
        return Err(format!(
            "无法读取进程创建时间：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(u64::from(creation.dwLowDateTime) | (u64::from(creation.dwHighDateTime) << 32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(values: &[&str]) -> HashSet<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn normalized_names(values: &[&str]) -> HashSet<String> {
        values
            .iter()
            .map(|value| normalize_exe_name(value))
            .collect()
    }

    #[test]
    fn manual_close_rechecks_changed_whitelist_and_preserves_partial_results() {
        let pending = [
            (10, "CHROME.EXE", 1_000),
            (11, "notepad.exe", 2_000),
            (12, "firefox.exe", 3_000),
        ]
        .map(|(pid, name, start_time)| (pid, name.to_string(), start_time));
        // The dialog was opened before the whitelist changed.
        let whitelist = names(&[r#" "C:\Browser\chrome.exe" "#]);
        let mut attempted = Vec::new();
        let report = close_selected_processes_with(pending, &whitelist, |pid, _, _| {
            attempted.push(pid);
            if pid == 12 {
                Err("access denied".to_string())
            } else {
                Ok(())
            }
        });
        assert_eq!(attempted, [11, 12]);
        assert_eq!(report.closed, 1);
        assert_eq!(report.failures.len(), 2);
        assert!(report.failures[0].contains("白名单"));
        assert!(report.failures[1].contains("access denied"));
    }

    #[test]
    fn manual_close_never_calls_native_path_for_protected_processes() {
        let report = close_selected_processes_with(
            [
                (0, "unknown.exe", 1),
                (std::process::id(), "renamed.exe", 2),
                (10, "MsMpEng.exe", 3),
                (11, "Discord.exe", 4),
                (12, "VALORANT.exe", 5),
            ]
            .map(|(pid, name, start_time)| (pid, name.to_string(), start_time)),
            &HashSet::new(),
            |_, _, _| panic!("protected requests must not reach the native close path"),
        );
        assert_eq!(report.closed, 0);
        assert_eq!(report.failures.len(), 5);
    }

    #[test]
    fn user_list_matching_uses_basename_semantics_without_prefix_matches() {
        let list = names(&[r#" "C:\Program Files\My App.EXE" "#, "/apps/Other.exe"]);
        assert!(matches_process_name("my app.exe", &list));
        assert!(matches_process_name("OTHER.EXE", &list));
        assert!(!matches_process_name("my app.exe.bak", &list));
        assert!(!matches_process_name("app.exe", &list));
    }

    #[test]
    fn partial_batch_retains_closed_count_and_each_failure_with_pid() {
        let mut attempted = Vec::new();
        let report = close_matching_processes_with(
            [
                (10, "chrome.exe", 1_000),
                (11, "notepad.exe", 2_000),
                (12, "firefox.exe", 3_000),
            ]
            .map(|(pid, name, start_time)| (pid, name.to_string(), start_time)),
            &names(&["chrome.exe", "notepad.exe", "firefox.exe"]),
            &HashSet::new(),
            |pid, _, _| {
                attempted.push(pid);
                match pid {
                    10 => Err("access denied".to_string()),
                    12 => Err("process exited".to_string()),
                    _ => Ok(()),
                }
            },
        );
        assert_eq!(attempted, [10, 11, 12]);
        assert_eq!(report.closed, 1);
        assert_eq!(
            report.failures,
            [
                "chrome.exe (PID 10)：access denied",
                "firefox.exe (PID 12)：process exited",
            ]
        );
    }

    #[test]
    fn batch_selection_preserves_hard_protection_whitelist_and_normalization() {
        let mut attempted = Vec::new();
        let report = close_matching_processes_with(
            [
                (10, "CHROME.EXE", 1_000),
                (11, "notepad.exe", 2_000),
                (12, "Discord.exe", 3_000),
                (13, "MsMpEng.exe", 4_000),
                (14, "VALORANT-Win64-Shipping.exe", 5_000),
                (15, "unlisted.exe", 6_000),
            ]
            .map(|(pid, name, start_time)| (pid, name.to_string(), start_time)),
            &names(&[
                r"C:\Browser\chrome.exe",
                "NOTEPAD.EXE",
                "Discord.exe",
                "MsMpEng.exe",
                "VALORANT-Win64-Shipping.exe",
            ]),
            &names(&[r"C:\Windows\notepad.exe"]),
            |pid, name, _| {
                attempted.push((pid, name.to_string()));
                Ok(())
            },
        );
        assert_eq!(attempted, [(10, "chrome.exe".to_string())]);
        assert_eq!(report.closed, 1);
        assert!(report.failures.is_empty());
    }

    #[test]
    fn empty_blacklist_never_attempts_to_close_processes() {
        let report = close_matching_processes_with(
            [(10, "chrome.exe".to_string(), 1_000)],
            &HashSet::new(),
            &HashSet::new(),
            |_, _, _| panic!("an empty blacklist cannot authorize a close"),
        );
        assert_eq!(report, ProcessCloseReport::default());
    }

    #[test]
    fn names_accept_paths_case_and_spaces() {
        assert_eq!(
            normalize_exe_name(r#" "C:\Games\League of Legends.exe" "#),
            "league of legends.exe"
        );
        assert!(is_competitive_game_process("VALORANT-Win64-Shipping.EXE"));
        assert!(is_protected_system_process("MsMpEng"));
    }

    #[test]
    fn game_security_and_voice_are_hard_protected() {
        for name in [
            "system",
            "MsMpEng.exe",
            "LeagueClientUxRender.exe",
            "CrossFire.exe",
            "vgc.exe",
            "TenSafe_2.exe",
            "ACE-Service64.exe",
            "Discord.exe",
            "QQ.exe",
            "YY.exe",
            "WeGame.exe",
        ] {
            assert!(is_protected_process(name), "{name}");
        }
        assert!(!is_protected_process("chrome.exe"));
    }

    #[test]
    fn sguard_and_critical_os_daemons_are_hard_protected() {
        for name in [
            "sguard64.exe",
            "sguard32.exe",
            "sguardsvc64.exe",
            "lsaiso.exe",
            "dashost.exe",
            "nvdisplay.container.exe",
            "wmiprvse.exe",
        ] {
            assert!(is_protected_process(name), "{name}");
        }
    }

    #[test]
    fn stale_row_cannot_authorize_different_or_protected_image() {
        assert!(validate_process_identity("chrome.exe", "msmpeng.exe", 10, 10).is_err());
        assert!(validate_process_identity("chrome.exe", "notepad.exe", 10, 10).is_err());
        assert!(validate_process_identity("VALORANT.exe", "valorant.exe", 10, 10).is_err());
        assert!(validate_process_identity("chrome.exe", r"C:\Browser\CHROME.EXE", 10, 10).is_ok());
    }

    #[test]
    fn stale_row_reused_pid_with_changed_start_time_is_refused() {
        let error = validate_process_identity("chrome.exe", "chrome.exe", 1_000, 2_000)
            .expect_err("a reused PID with a new start time must be refused");
        assert!(error.contains("启动时间"));
        assert!(validate_process_identity("chrome.exe", "chrome.exe", 2_000, 2_000).is_ok());
    }

    #[test]
    fn close_paths_forward_start_time_for_identity_checks() {
        let mut selected = Vec::new();
        let report = close_selected_processes_with(
            [
                (10, "chrome.exe".to_string(), 1_000),
                (11, "notepad.exe".to_string(), 2_000),
            ],
            &HashSet::new(),
            |pid, _, start_time| {
                selected.push((pid, start_time));
                Ok(())
            },
        );
        assert_eq!(selected, [(10, 1_000), (11, 2_000)]);
        assert_eq!(report.closed, 2);

        let mut matched = Vec::new();
        let report = close_matching_processes_with(
            [
                (10, "chrome.exe".to_string(), 1_000),
                (11, "notepad.exe".to_string(), 2_000),
            ],
            &names(&["chrome.exe", "notepad.exe"]),
            &HashSet::new(),
            |pid, _, start_time| {
                matched.push((pid, start_time));
                Ok(())
            },
        );
        assert_eq!(matched, [(10, 1_000), (11, 2_000)]);
        assert_eq!(report.closed, 2);
    }

    #[test]
    fn selected_game_running_matches_names_paths_and_aliases() {
        let running = normalized_names(&["crossfire_x64.exe", "League of Legends.exe"]);
        assert!(selected_game_is_running("crossfire.exe", &running));
        assert!(selected_game_is_running(
            r"D:\Games\CF\crossfire.exe",
            &running
        ));
        assert!(selected_game_is_running("CROSSFIRE.EXE", &running));
        assert!(selected_game_is_running("crossfire_x64.exe", &running));
        assert!(selected_game_is_running(
            r#" "E:\CF\CrossFire_x64.EXE" "#,
            &normalized_names(&["crossfire.exe"])
        ));
        assert!(selected_game_is_running("League of Legends.exe", &running));
        assert!(selected_game_is_running(
            r"C:\Riot Games\LEAGUE OF LEGENDS.EXE",
            &normalized_names(&["league of legends.exe"])
        ));
        assert!(!selected_game_is_running(
            "league of legends.exe",
            &normalized_names(&["notepad.exe"])
        ));
        assert!(!selected_game_is_running("cs2.exe", &running));
        assert!(!selected_game_is_running("", &running));
        assert!(!selected_game_is_running("crossfire", &running));
        assert!(!selected_game_is_running(
            "valorant-win64-shipping.exe",
            &normalized_names(&["notepad.exe"])
        ));
        assert!(!selected_game_is_running(
            "custom_game.exe",
            &names(&["other.exe"])
        ));
    }

    #[test]
    fn filetime_conversion_matches_sysinfo_unix_seconds() {
        const UNIX_EPOCH_FILETIME: u64 = 11_644_473_600 * 10_000_000;
        assert_eq!(filetime_to_unix_seconds(UNIX_EPOCH_FILETIME), 0);
        assert_eq!(
            filetime_to_unix_seconds(UNIX_EPOCH_FILETIME + 1_700_000_000 * 10_000_000 + 9_999_999),
            1_700_000_000
        );
        assert_eq!(filetime_to_unix_seconds(0), 0);
    }
}
