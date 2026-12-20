use std::collections::HashSet;
use std::path::{Path, PathBuf};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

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
    names
        .iter()
        .any(|candidate| normalize_exe_name(candidate) == name)
}

/// Manual requests are checked against the configuration at confirmation time,
/// rather than trusting protection badges copied when the dialog was opened.
pub fn close_selected_processes(
    processes: impl IntoIterator<Item = (u32, String)>,
    whitelist: &HashSet<String>,
) -> ProcessCloseReport {
    close_selected_processes_with(processes, whitelist, kill_process_by_pid)
}

fn close_selected_processes_with(
    processes: impl IntoIterator<Item = (u32, String)>,
    whitelist: &HashSet<String>,
    mut close: impl FnMut(u32, &str) -> Result<(), String>,
) -> ProcessCloseReport {
    let mut report = ProcessCloseReport::default();
    for (pid, name) in processes {
        let result = if pid == 0 || pid == std::process::id() || is_protected_process(&name) {
            Err("受保护进程，已保留".to_string())
        } else if matches_process_name(&name, whitelist) {
            Err("白名单进程，已保留".to_string())
        } else {
            close(pid, &name)
        };
        match result {
            Ok(()) => report.closed += 1,
            Err(error) => report.failures.push(format!("{name} (PID {pid})：{error}")),
        }
    }
    report
}

fn listed(name: &str, names: &[&str]) -> bool {
    let normalized = normalize_exe_name(name);
    names.iter().any(|candidate| {
        normalized == *candidate
            || (!normalized.contains('.')
                && candidate.strip_suffix(".exe") == Some(normalized.as_str()))
    })
}

/// Only OS/security processes, for category labels that still distinguish games
/// and voice tools from the Windows system category.
pub fn is_protected_system_process(name: &str) -> bool {
    listed(name, SYSTEM_PROCESSES)
}

pub fn is_competitive_game_process(name: &str) -> bool {
    listed(name, COMPETITIVE_GAME_PROCESSES)
}

pub fn is_protected_process(name: &str) -> bool {
    is_protected_system_process(name)
        || is_competitive_game_process(name)
        || listed(name, GAME_SUPPORT_PROCESSES)
        || listed(name, VOICE_PROCESSES)
        // Service suffixes differ among Tencent game/anti-cheat releases.
        || normalize_exe_name(name).starts_with("tensafe")
        || normalize_exe_name(name).starts_with("ace-")
        || normalize_exe_name(name).starts_with("sguard")
}

fn validate_process_identity(expected: &str, current: &str) -> Result<(), String> {
    if is_protected_process(expected) || is_protected_process(current) {
        return Err(format!(
            "{current} 属于受保护的系统、游戏、反作弊或语音进程，已阻止操作"
        ));
    }
    if normalize_exe_name(expected) != normalize_exe_name(current) {
        return Err("进程身份已改变，请刷新进程列表后重试".to_string());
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
        sys.processes()
            .iter()
            .map(|(pid, process)| (pid.as_u32(), process.name().to_string_lossy().into_owned())),
        blacklist,
        whitelist,
        kill_process_by_pid,
    )
}

/// Selection and reporting can be tested without opening or terminating a
/// process. Production still performs the existing identity checks at close.
fn close_matching_processes_with(
    processes: impl IntoIterator<Item = (u32, String)>,
    blacklist: &HashSet<String>,
    whitelist: &HashSet<String>,
    mut close: impl FnMut(u32, &str) -> Result<(), String>,
) -> ProcessCloseReport {
    let blacklist: HashSet<String> = blacklist.iter().map(|n| normalize_exe_name(n)).collect();
    let whitelist: HashSet<String> = whitelist.iter().map(|n| normalize_exe_name(n)).collect();
    let mut report = ProcessCloseReport::default();
    for (pid, process_name) in processes {
        let name = normalize_exe_name(&process_name);
        if !is_protected_process(&name) && blacklist.contains(&name) && !whitelist.contains(&name) {
            match close(pid, &name) {
                Ok(()) => report.closed += 1,
                Err(error) => report.failures.push(format!("{name} (PID {pid})：{error}")),
            }
        }
    }
    report
}

/// Resolve the PID again, then verify the image on the same native handle used
/// to terminate it. A stale UI row must never authorize killing a reused PID.
pub fn kill_process_by_pid(pid: u32, name: &str) -> Result<(), String> {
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
    validate_process_identity(name, &process.name().to_string_lossy())?;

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
                .and_then(|current| validate_process_identity(name, &current))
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
unsafe fn process_image_name(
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

/// Scale sysinfo's per-core sum into the 0-100% task-manager representation.
fn normalize_cpu_usage(raw_cpu: f32, logical_cores: usize) -> f32 {
    if !raw_cpu.is_finite() {
        return 0.0;
    }
    (raw_cpu / logical_cores.max(1) as f32).clamp(0.0, 100.0)
}

/// Convert cumulative byte deltas into KiB/s. A process absent from the first
/// sample reports lifetime counters, so its first sighting is zeroed.
fn disk_rates_for_process(
    is_known_pid: bool,
    read_bytes: u64,
    written_bytes: u64,
    elapsed_secs: f32,
) -> (f32, f32) {
    if !is_known_pid || !elapsed_secs.is_finite() || elapsed_secs <= 0.0 {
        return (0.0, 0.0);
    }
    (
        (read_bytes as f32 / 1024.0) / elapsed_secs,
        (written_bytes as f32 / 1024.0) / elapsed_secs,
    )
}

fn is_known_process(initial_processes: &HashSet<(Pid, u64)>, pid: Pid, start_time: u64) -> bool {
    initial_processes.contains(&(pid, start_time))
}

pub fn get_process_list() -> Vec<ProcessInfo> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        ProcessRefreshKind::new().with_cpu().with_disk_usage(),
    );
    let initial_pids: HashSet<(Pid, u64)> = sys
        .processes()
        .iter()
        .map(|(pid, process)| (*pid, process.start_time()))
        .collect();
    let logical_cores = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1);
    let started = std::time::Instant::now();
    // Process CPU and disk counters need two samples; the UI calls this on a
    // worker.
    std::thread::sleep(std::time::Duration::from_millis(200));
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        ProcessRefreshKind::new()
            .with_cpu()
            .with_memory()
            .with_disk_usage()
            .with_exe(UpdateKind::OnlyIfNotSet),
    );
    let elapsed = started.elapsed().as_secs_f32().max(0.05);
    let mut processes: Vec<ProcessInfo> = sys
        .processes()
        .iter()
        .map(|(pid, process)| {
            let name = process.name().to_string_lossy().into_owned();
            let usage = process.disk_usage();
            let (disk_read_kib_s, disk_write_kib_s) = disk_rates_for_process(
                is_known_process(&initial_pids, *pid, process.start_time()),
                usage.read_bytes,
                usage.written_bytes,
                elapsed,
            );
            ProcessInfo {
                is_protected: is_protected_process(&name) || pid.as_u32() == std::process::id(),
                name,
                pid: pid.as_u32(),
                cpu_usage: normalize_cpu_usage(process.cpu_usage(), logical_cores),
                memory_mb: process.memory() / 1024 / 1024,
                parent_pid: process.parent().map(Pid::as_u32),
                exe_path: process.exe().map(Path::to_path_buf),
                disk_read_kib_s,
                disk_write_kib_s,
            }
        })
        .collect();
    processes.sort_by_key(|process| std::cmp::Reverse(process.memory_mb));
    processes
}

#[derive(Clone, Debug)]
pub struct ProcessInfo {
    pub name: String,
    pub pid: u32,
    pub cpu_usage: f32,
    pub memory_mb: u64,
    pub is_protected: bool,
    pub parent_pid: Option<u32>,
    pub exe_path: Option<PathBuf>,
    pub disk_read_kib_s: f32,
    pub disk_write_kib_s: f32,
}

/// Convert a canonicalized Windows path into the ordinary drive or UNC form
/// that Explorer accepts on its command line.
fn strip_extended_path_prefix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let Some(rest) = text.strip_prefix(r"\\?\") else {
        return path.to_path_buf();
    };
    if rest
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("UNC\\"))
    {
        return PathBuf::from(format!(r"\\{}", &rest[4..]));
    }
    PathBuf::from(rest)
}

/// Format the Explorer command-line argument that selects a file. Explorer
/// requires the `/select,` switch to stay unquoted while the path is quoted.
fn format_explorer_select_arg(path: &Path) -> Result<String, String> {
    let display = path
        .to_str()
        .ok_or_else(|| "无法打开文件位置：程序路径包含无法识别的字符".to_string())?;
    if display.contains(['"', '\0', '\r', '\n']) {
        return Err("无法打开文件位置：程序路径包含无效字符".to_string());
    }
    Ok(format!("/select,\"{display}\""))
}

/// Open Explorer with the executable selected. Validation happens before
/// canonicalizing so missing or relative paths never reach the shell.
pub fn open_process_location(exe_path: &Path) -> Result<(), String> {
    if !exe_path.is_absolute() || !exe_path.is_file() {
        return Err("无法定位程序文件：路径不存在或不是可执行文件".to_string());
    }
    let canonical = exe_path
        .canonicalize()
        .map_err(|error| format!("无法确认程序位置：{error}"))?;
    if !canonical.is_file() {
        return Err("无法定位程序文件：目标不是文件".to_string());
    }
    let display_path = strip_extended_path_prefix(&canonical);
    let arg = format_explorer_select_arg(&display_path)?;
    let explorer = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("explorer.exe"))
        .unwrap_or_else(|| PathBuf::from("explorer.exe"));
    let mut command = std::process::Command::new(explorer);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.raw_arg(arg);
    }
    #[cfg(not(windows))]
    {
        command.arg(arg);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("无法打开文件位置：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(values: &[&str]) -> HashSet<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn manual_close_rechecks_changed_whitelist_and_preserves_partial_results() {
        let pending = [(10, "CHROME.EXE"), (11, "notepad.exe"), (12, "firefox.exe")]
            .map(|(pid, name)| (pid, name.to_string()));
        // The dialog was opened before the whitelist changed.
        let whitelist = names(&[r#" "C:\Browser\chrome.exe" "#]);
        let mut attempted = Vec::new();
        let report = close_selected_processes_with(pending, &whitelist, |pid, _| {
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
                (0, "unknown.exe"),
                (std::process::id(), "renamed.exe"),
                (10, "MsMpEng.exe"),
                (11, "Discord.exe"),
                (12, "VALORANT.exe"),
            ]
            .map(|(pid, name)| (pid, name.to_string())),
            &HashSet::new(),
            |_, _| panic!("protected requests must not reach the native close path"),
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
            [(10, "chrome.exe"), (11, "notepad.exe"), (12, "firefox.exe")]
                .map(|(pid, name)| (pid, name.to_string())),
            &names(&["chrome.exe", "notepad.exe", "firefox.exe"]),
            &HashSet::new(),
            |pid, _| {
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
                (10, "CHROME.EXE"),
                (11, "notepad.exe"),
                (12, "Discord.exe"),
                (13, "MsMpEng.exe"),
                (14, "VALORANT-Win64-Shipping.exe"),
                (15, "unlisted.exe"),
            ]
            .map(|(pid, name)| (pid, name.to_string())),
            &names(&[
                r"C:\Browser\chrome.exe",
                "NOTEPAD.EXE",
                "Discord.exe",
                "MsMpEng.exe",
                "VALORANT-Win64-Shipping.exe",
            ]),
            &names(&[r"C:\Windows\notepad.exe"]),
            |pid, name| {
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
            [(10, "chrome.exe".to_string())],
            &HashSet::new(),
            &HashSet::new(),
            |_, _| panic!("an empty blacklist cannot authorize a close"),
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
        assert!(validate_process_identity("chrome.exe", "msmpeng.exe").is_err());
        assert!(validate_process_identity("chrome.exe", "notepad.exe").is_err());
        assert!(validate_process_identity("VALORANT.exe", "valorant.exe").is_err());
        assert!(validate_process_identity("chrome.exe", r"C:\Browser\CHROME.EXE").is_ok());
    }

    #[test]
    fn open_process_location_rejects_relative_and_missing_paths() {
        assert!(open_process_location(Path::new("relative-app.exe")).is_err());
        let missing = std::env::temp_dir().join(format!(
            "missing-game-accelerator-location-{}.exe",
            std::process::id()
        ));
        assert!(open_process_location(&missing).is_err());
    }

    #[test]
    fn explorer_location_strips_extended_path_prefixes() {
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"\\?\C:\Apps\Game.exe")),
            PathBuf::from(r"C:\Apps\Game.exe")
        );
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"\\?\UNC\server\share\Game.exe")),
            PathBuf::from(r"\\server\share\Game.exe")
        );
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"\\?\unc\server\share\Game.exe")),
            PathBuf::from(r"\\server\share\Game.exe")
        );
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"C:\Apps\Game.exe")),
            PathBuf::from(r"C:\Apps\Game.exe")
        );
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"\\?\中文\app.exe")),
            PathBuf::from(r"中文\app.exe")
        );
    }

    #[test]
    fn cpu_usage_is_normalized_by_logical_core_count() {
        assert_eq!(normalize_cpu_usage(400.0, 8), 50.0);
        assert_eq!(normalize_cpu_usage(800.0, 8), 100.0);
        assert_eq!(normalize_cpu_usage(1600.0, 8), 100.0);
        assert_eq!(normalize_cpu_usage(12.0, 1), 12.0);
        assert_eq!(normalize_cpu_usage(12.0, 0), 12.0);
        assert_eq!(normalize_cpu_usage(150.0, 0), 100.0);
        assert_eq!(normalize_cpu_usage(-25.0, 4), 0.0);
        assert_eq!(normalize_cpu_usage(f32::NAN, 4), 0.0);
        assert_eq!(normalize_cpu_usage(f32::INFINITY, 4), 0.0);
        assert_eq!(normalize_cpu_usage(f32::NEG_INFINITY, 4), 0.0);
    }

    #[test]
    fn disk_rates_skip_new_pids_and_divide_known_pids() {
        assert_eq!(
            disk_rates_for_process(false, 10_240, 20_480, 0.5),
            (0.0, 0.0)
        );
        assert_eq!(
            disk_rates_for_process(true, 10_240, 20_480, 0.5),
            (20.0, 40.0)
        );
        assert_eq!(disk_rates_for_process(true, 1024, 2048, 1.0), (1.0, 2.0));
        assert_eq!(disk_rates_for_process(true, 1024, 2048, 0.0), (0.0, 0.0));
        assert_eq!(
            disk_rates_for_process(true, 1024, 2048, f32::NAN),
            (0.0, 0.0)
        );
    }

    #[test]
    fn pid_reuse_with_new_start_time_is_treated_as_unknown() {
        let pid = Pid::from_u32(42);
        let initial = HashSet::from([(pid, 1_000)]);
        assert!(is_known_process(&initial, pid, 1_000));
        assert!(!is_known_process(&initial, pid, 2_000));
    }

    #[test]
    fn process_list_includes_current_process_with_name_and_exe_path() {
        let processes = get_process_list();
        let current_pid = std::process::id();
        let current = processes
            .iter()
            .find(|process| process.pid == current_pid)
            .expect("current process must be present in the process list");
        assert!(!current.name.is_empty());
        assert!(current.exe_path.is_some());
        assert!(processes.iter().any(|process| process.memory_mb > 0));
    }

    #[test]
    fn sparse_refresh_populates_current_process_name() {
        let pid = Pid::from_u32(std::process::id());
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::new());
        let process = sys.process(pid).expect("current process must be present");
        assert!(!process.name().is_empty());
        assert!(process.start_time() > 0);
        let current_name = std::env::current_exe()
            .expect("current executable path")
            .file_name()
            .expect("current executable file name")
            .to_string_lossy()
            .to_lowercase();
        assert_eq!(
            process.name().to_string_lossy().to_lowercase(),
            current_name
        );
    }

    #[test]
    fn explorer_select_argument_keeps_switch_unquoted_and_path_quoted() {
        assert_eq!(
            format_explorer_select_arg(Path::new(r"C:\Program Files (x86)\App\app.exe")),
            Ok(r#"/select,"C:\Program Files (x86)\App\app.exe""#.to_string())
        );
        assert_eq!(
            format_explorer_select_arg(Path::new(r"C:\Apps, Tools\app.exe")),
            Ok(r#"/select,"C:\Apps, Tools\app.exe""#.to_string())
        );
        for invalid in [
            r#"C:\Apps\bad"name.exe"#,
            "C:\\Apps\\line\nbreak.exe",
            "C:\\Apps\\carriage\rreturn.exe",
            "C:\\Apps\\nul\0byte.exe",
        ] {
            assert!(
                format_explorer_select_arg(Path::new(invalid)).is_err(),
                "{invalid}"
            );
        }
    }
}
