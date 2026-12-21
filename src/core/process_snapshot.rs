use crate::core::process_manager::is_protected_process;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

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
                start_time: process.start_time(),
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
    pub start_time: u64,
    pub cpu_usage: f32,
    pub memory_mb: u64,
    pub is_protected: bool,
    pub parent_pid: Option<u32>,
    pub exe_path: Option<PathBuf>,
    pub disk_read_kib_s: f32,
    pub disk_write_kib_s: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(current.start_time > 0);
        if let Some(exe_path) = &current.exe_path {
            assert!(exe_path.is_absolute());
        }
        #[cfg(windows)]
        assert!(current.exe_path.is_some());
        assert!(processes.iter().any(|process| process.memory_mb > 0));
    }

    #[test]
    fn sparse_refresh_populates_current_process_name() {
        let pid = Pid::from_u32(std::process::id());
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::new());
        let process = sys.process(pid).expect("current process must be present");
        let process_name = process.name().to_string_lossy().to_lowercase();
        assert!(!process_name.is_empty());
        assert!(process.start_time() > 0);
        let current_name = std::env::current_exe()
            .expect("current executable path")
            .file_name()
            .expect("current executable file name")
            .to_string_lossy()
            .to_lowercase();
        // Unix process names may be truncated to the platform's comm length.
        let stem = current_name.strip_suffix(".exe").unwrap_or(&current_name);
        assert!(
            current_name.starts_with(&process_name) || stem.starts_with(&process_name),
            "process name {process_name:?} should match executable {current_name:?}"
        );
        #[cfg(windows)]
        assert_eq!(process_name, current_name);
    }
}
