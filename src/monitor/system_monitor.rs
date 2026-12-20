use crate::core::{disk_optimizer, game_mode, gpu_manager, power_manager};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, System};

/// Number of samples retained for the dashboard sparklines.
const HISTORY_LEN: usize = 60;

/// CPU and RAM are refreshed separately from expensive external queries.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SystemStats {
    pub cpu_usage_total: f32,
    pub cpu_usage_per_core: Vec<f32>,
    pub cpu_name: String,
    pub cpu_cores: usize,
    pub cpu_threads: usize,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_usage_percent: f32,
    pub gpu_name: String,
    pub gpu_driver: String,
    pub gpu_usage: f32,
    pub gpu_temp: f32,
    pub gpu_mem_used_mb: u64,
    pub gpu_mem_total_mb: u64,
    pub gpu_available: bool,
    pub process_count: usize,
    pub flags_ready: bool,
    pub power_high_perf: Option<bool>,
    pub game_mode_on: Option<bool>,
    pub hw_gpu_sched_on: Option<bool>,
    pub game_bar_on: Option<bool>,
    pub search_indexer_running: Option<bool>,
    pub settings_query_errors: Vec<String>,
    /// Rolling telemetry kept out of diagnostics reports.
    #[serde(skip)]
    pub cpu_history: VecDeque<f32>,
    #[serde(skip)]
    pub ram_history: VecDeque<f32>,
    #[serde(skip)]
    pub gpu_history: VecDeque<f32>,
    /// Rolling disk and network telemetry kept out of diagnostics reports.
    #[serde(skip)]
    pub disk_read_mb_s: f32,
    #[serde(skip)]
    pub disk_write_mb_s: f32,
    #[serde(skip)]
    pub net_rx_kb_s: f32,
    #[serde(skip)]
    pub net_tx_kb_s: f32,
    #[serde(skip)]
    pub disk_history: VecDeque<f32>,
    #[serde(skip)]
    pub net_history: VecDeque<f32>,
    /// Lowercased executable names sampled with the slower GPU refresh.
    #[serde(skip)]
    pub running_process_names: HashSet<String>,
}

#[derive(Default)]
pub struct MonitorControl {
    stopped: AtomicBool,
    refresh: AtomicBool,
    wake_lock: Mutex<()>,
    wake: Condvar,
}

impl MonitorControl {
    pub fn stop(&self) {
        let _guard = self.wake_lock.lock();
        self.stopped.store(true, Ordering::Relaxed);
        self.wake.notify_all();
    }
    pub fn request_refresh(&self) {
        let _guard = self.wake_lock.lock();
        self.refresh.store(true, Ordering::Relaxed);
        self.wake.notify_all();
    }

    /// Only the settings worker consumes refresh requests. Holding wake_lock
    /// around the predicate and notification avoids a lost wake during sleep.
    fn wait_until(&self, deadline: Instant, refresh_on_request: bool) -> bool {
        let mut guard = self.wake_lock.lock();
        loop {
            if self.stopped.load(Ordering::Relaxed) {
                return false;
            }
            let refresh = refresh_on_request && self.refresh.swap(false, Ordering::Relaxed);
            let now = Instant::now();
            if refresh || now >= deadline {
                return true;
            }
            self.wake.wait_for(&mut guard, deadline - now);
        }
    }
}

const FAST_INTERVAL: Duration = Duration::from_millis(500);
const GPU_INTERVAL: Duration = Duration::from_secs(2);
const FLAGS_INTERVAL: Duration = Duration::from_secs(15);

/// Sum disk usage only for processes present in the previous refresh. A newly
/// seen process reports lifetime counters on its first refresh, so its first
/// sample primes the baseline instead of being counted as an interval spike.
fn sum_known_disk_deltas(
    samples: impl IntoIterator<Item = (sysinfo::Pid, u64, u64, u64)>,
    previous_pids: &mut HashSet<(sysinfo::Pid, u64)>,
    primed: bool,
) -> (u64, u64) {
    let mut next_pids = HashSet::new();
    let mut read_bytes = 0u64;
    let mut written_bytes = 0u64;
    for (pid, start_time, read, written) in samples {
        let process = (pid, start_time);
        if primed && previous_pids.contains(&process) {
            read_bytes = read_bytes.saturating_add(read);
            written_bytes = written_bytes.saturating_add(written);
        }
        next_pids.insert(process);
    }
    *previous_pids = next_pids;
    (read_bytes, written_bytes)
}

/// One long-lived worker per source bounds in-flight queries. Slow samples are
/// collected without the shared lock, then publish only their owned fields.
fn run_worker(
    stats: &Mutex<SystemStats>,
    control: &MonitorControl,
    interval: Duration,
    refresh_on_request: bool,
    mut sample: impl FnMut() -> SystemStats,
    publish: impl Fn(&mut SystemStats, SystemStats),
) {
    let mut deadline = Instant::now();
    while control.wait_until(deadline, refresh_on_request) {
        let started = Instant::now();
        let next = sample();
        if control.stopped.load(Ordering::Relaxed) {
            return;
        }
        publish(&mut stats.lock(), next);
        deadline = started + interval;
        // Skip missed periods instead of running a burst of catch-up queries.
        if deadline <= Instant::now() {
            deadline = Instant::now() + interval;
        }
    }
}

/// Native metrics refresh twice per second independently of GPU/process and
/// settings queries. Shutdown wakes sleeping workers; an active external query
/// remains bounded by command::run_hidden's timeout.
pub fn run_monitor(stats: Arc<Mutex<SystemStats>>, control: Arc<MonitorControl>) {
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut sys = System::new();
            let mut last_disk = Instant::now();
            let mut disk_primed = false;
            let mut previous_pids = HashSet::new();
            run_worker(
                &stats,
                &control,
                GPU_INTERVAL,
                false,
                || {
                    sys.refresh_processes_specifics(
                        sysinfo::ProcessesToUpdate::All,
                        ProcessRefreshKind::new().with_disk_usage(),
                    );
                    let now = Instant::now();
                    let (read_bytes, written_bytes) = sum_known_disk_deltas(
                        sys.processes().iter().map(|(pid, process)| {
                            let usage = process.disk_usage();
                            (
                                *pid,
                                process.start_time(),
                                usage.read_bytes,
                                usage.written_bytes,
                            )
                        }),
                        &mut previous_pids,
                        disk_primed,
                    );
                    // The first refresh reports lifetime counters; skip that
                    // baseline so startup activity is not shown as a spike.
                    let (disk_read_mb_s, disk_write_mb_s) = if disk_primed {
                        let elapsed = now.duration_since(last_disk).as_secs_f32().max(0.05);
                        (
                            read_bytes as f32 / (1024.0 * 1024.0) / elapsed,
                            written_bytes as f32 / (1024.0 * 1024.0) / elapsed,
                        )
                    } else {
                        (0.0, 0.0)
                    };
                    last_disk = now;
                    disk_primed = true;
                    let mut next = SystemStats {
                        process_count: sys.processes().len(),
                        running_process_names: sys
                            .processes()
                            .values()
                            .map(|process| {
                                crate::core::process_manager::normalize_exe_name(
                                    &process.name().to_string_lossy(),
                                )
                            })
                            .filter(|name| !name.is_empty())
                            .collect(),
                        disk_read_mb_s,
                        disk_write_mb_s,
                        ..Default::default()
                    };
                    update_gpu(&mut next);
                    next
                },
                publish_gpu,
            );
        });
        scope.spawn(|| {
            run_worker(
                &stats,
                &control,
                FLAGS_INTERVAL,
                true,
                || {
                    let mut next = SystemStats::default();
                    update_flags(&mut next);
                    next
                },
                publish_flags,
            );
        });

        let mut sys = System::new();
        // CPU usage is a delta; the first counter read is not a valid sample.
        sys.refresh_cpu_all();
        if !control.wait_until(Instant::now() + sysinfo::MINIMUM_CPU_UPDATE_INTERVAL, false) {
            return;
        }
        let mut networks = sysinfo::Networks::new_with_refreshed_list();
        let mut last_net = Instant::now();
        let mut last_adapter_refresh = Instant::now();
        const ADAPTER_REFRESH_INTERVAL: Duration = Duration::from_secs(5);
        let mut native = SystemStats::default();
        run_worker(
            &stats,
            &control,
            FAST_INTERVAL,
            false,
            || {
                sys.refresh_memory();
                sys.refresh_cpu_all();
                // Adapters can appear after startup (VPN, USB tethering, Wi-Fi),
                // so rescan the interface list periodically between counter reads.
                if last_adapter_refresh.elapsed() >= ADAPTER_REFRESH_INTERVAL {
                    networks.refresh_list();
                    last_adapter_refresh = Instant::now();
                }
                networks.refresh();
                let now = Instant::now();
                let elapsed = now.duration_since(last_net).as_secs_f32().max(0.1);
                last_net = now;
                let mut rx_bytes = 0u64;
                let mut tx_bytes = 0u64;
                for (name, data) in &networks {
                    if is_loopback_interface(name) {
                        continue;
                    }
                    rx_bytes = rx_bytes.saturating_add(data.received());
                    tx_bytes = tx_bytes.saturating_add(data.transmitted());
                }
                native.net_rx_kb_s = rx_bytes as f32 / 1024.0 / elapsed;
                native.net_tx_kb_s = tx_bytes as f32 / 1024.0 / elapsed;
                update_native_stats(&mut native, &sys);
                native.clone()
            },
            publish_native,
        );
    });
}

fn is_loopback_interface(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "lo" || lower.contains("loopback")
}

fn publish_native(stats: &mut SystemStats, next: SystemStats) {
    stats.cpu_usage_total = next.cpu_usage_total;
    stats.cpu_usage_per_core = next.cpu_usage_per_core;
    stats.cpu_name = next.cpu_name;
    stats.cpu_cores = next.cpu_cores;
    stats.cpu_threads = next.cpu_threads;
    stats.ram_used_gb = next.ram_used_gb;
    stats.ram_total_gb = next.ram_total_gb;
    stats.ram_usage_percent = next.ram_usage_percent;
    stats.net_rx_kb_s = next.net_rx_kb_s;
    stats.net_tx_kb_s = next.net_tx_kb_s;
    push_history(&mut stats.cpu_history, next.cpu_usage_total);
    push_history(&mut stats.ram_history, next.ram_usage_percent);
    push_history(&mut stats.net_history, next.net_rx_kb_s + next.net_tx_kb_s);
}

fn publish_gpu(stats: &mut SystemStats, next: SystemStats) {
    stats.process_count = next.process_count;
    stats.running_process_names = next.running_process_names;
    stats.disk_read_mb_s = next.disk_read_mb_s;
    stats.disk_write_mb_s = next.disk_write_mb_s;
    push_history(
        &mut stats.disk_history,
        next.disk_read_mb_s + next.disk_write_mb_s,
    );
    stats.gpu_available = next.gpu_available;
    stats.gpu_name = next.gpu_name;
    stats.gpu_driver = next.gpu_driver;
    stats.gpu_usage = next.gpu_usage;
    stats.gpu_temp = next.gpu_temp;
    stats.gpu_mem_used_mb = next.gpu_mem_used_mb;
    stats.gpu_mem_total_mb = next.gpu_mem_total_mb;
    if next.gpu_available {
        push_history(&mut stats.gpu_history, next.gpu_usage);
    } else {
        stats.gpu_history.clear();
    }
}

fn publish_flags(stats: &mut SystemStats, next: SystemStats) {
    stats.power_high_perf = next.power_high_perf;
    stats.game_mode_on = next.game_mode_on;
    stats.hw_gpu_sched_on = next.hw_gpu_sched_on;
    stats.game_bar_on = next.game_bar_on;
    stats.search_indexer_running = next.search_indexer_running;
    stats.settings_query_errors = next.settings_query_errors;
    stats.flags_ready = next.flags_ready;
}

fn push_history(history: &mut VecDeque<f32>, sample: f32) {
    if !sample.is_finite() {
        return;
    }
    history.push_back(sample);
    while history.len() > HISTORY_LEN {
        history.pop_front();
    }
}

fn update_native_stats(stats: &mut SystemStats, sys: &System) {
    stats.cpu_usage_total = sys.global_cpu_usage();
    stats.cpu_usage_per_core = sys.cpus().iter().map(|cpu| cpu.cpu_usage()).collect();
    if stats.cpu_name.is_empty() {
        stats.cpu_name = sys
            .cpus()
            .first()
            .map(|cpu| cpu.brand().to_string())
            .unwrap_or_default();
        stats.cpu_cores = sys.physical_core_count().unwrap_or(0);
        stats.cpu_threads = sys.cpus().len();
    }
    stats.ram_total_gb = sys.total_memory() as f64 / 1024.0 / 1024.0 / 1024.0;
    stats.ram_used_gb = sys.used_memory() as f64 / 1024.0 / 1024.0 / 1024.0;
    stats.ram_usage_percent = if sys.total_memory() > 0 {
        (sys.used_memory() as f64 / sys.total_memory() as f64 * 100.0) as f32
    } else {
        0.0
    };
}

fn update_gpu(stats: &mut SystemStats) {
    let gpu = gpu_manager::get_gpu_info().into_iter().next();
    stats.gpu_available = gpu.is_some();
    if let Some(gpu) = gpu {
        stats.gpu_name = gpu.name;
        stats.gpu_driver = gpu.driver_version;
        stats.gpu_usage = gpu.usage_percent;
        stats.gpu_temp = gpu.temperature;
        stats.gpu_mem_used_mb = gpu.memory_used_mb;
        stats.gpu_mem_total_mb = gpu.memory_total_mb;
    }
}

fn update_flags(stats: &mut SystemStats) {
    let mut errors = Vec::new();
    let mut query = |name: &str, result: Result<Option<bool>, String>| match result {
        Ok(value) => value,
        Err(error) => {
            errors.push(format!("{}：{}", name, error));
            None
        }
    };
    stats.power_high_perf = query(
        "电源方案",
        power_manager::get_active_power_plan_guid().map(|guid| {
            Some(guid == power_manager::HIGH_PERF_GUID || guid == power_manager::ULTIMATE_GUID)
        }),
    );
    stats.game_mode_on = query("游戏模式", game_mode::game_mode_state());
    stats.hw_gpu_sched_on = query("GPU 调度", game_mode::hardware_gpu_scheduling_state());
    stats.game_bar_on = query("Game Bar", game_mode::game_bar_state());
    stats.search_indexer_running = query("Windows Search", disk_optimizer::search_service_state());
    stats.settings_query_errors = errors;
    stats.flags_ready = true;
}

/// A single read-only sample for diagnostics; no configuration writes or boost.
pub fn collect_diagnostics() -> SystemStats {
    let mut sys = System::new();
    sys.refresh_cpu_all();
    sys.refresh_memory();
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, ProcessRefreshKind::new());
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_cpu_all();
    let mut stats = SystemStats::default();
    update_native_stats(&mut stats, &sys);
    stats.process_count = sys.processes().len();
    update_gpu(&mut stats);
    update_flags(&mut stats);
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    struct StopOnDrop<'a>(&'a MonitorControl);
    impl Drop for StopOnDrop<'_> {
        fn drop(&mut self) {
            self.0.stop();
        }
    }

    #[test]
    fn disk_deltas_skip_first_sighting_of_new_processes() {
        let mut previous = HashSet::new();
        let existing = sysinfo::Pid::from_u32(10);
        let spawned = sysinfo::Pid::from_u32(20);
        let existing_start = 1_000;

        // The unprimed tick only records the baseline.
        assert_eq!(
            sum_known_disk_deltas(
                [(existing, existing_start, 5_000, 1_000)],
                &mut previous,
                false
            ),
            (0, 0)
        );
        assert_eq!(previous, HashSet::from([(existing, existing_start)]));

        // Steady processes are summed; a newly spawned PID is skipped once.
        assert_eq!(
            sum_known_disk_deltas(
                [
                    (existing, existing_start, 300, 100),
                    (spawned, 2_000, 9_000_000, 4_000_000),
                ],
                &mut previous,
                true,
            ),
            (300, 100)
        );
        assert_eq!(
            previous,
            HashSet::from([(existing, existing_start), (spawned, 2_000)])
        );

        // The new PID contributes on its next tick.
        assert_eq!(
            sum_known_disk_deltas(
                [
                    (existing, existing_start, 50, 25),
                    (spawned, 2_000, 200, 150),
                ],
                &mut previous,
                true
            ),
            (250, 175)
        );

        // A recycled PID with a different start time is treated as a new process.
        assert_eq!(
            sum_known_disk_deltas(
                [
                    (existing, existing_start, 10, 10),
                    (spawned, 3_000, 8_000_000, 7_000_000),
                ],
                &mut previous,
                true
            ),
            (10, 10)
        );
        assert_eq!(
            previous,
            HashSet::from([(existing, existing_start), (spawned, 3_000)])
        );
        assert_eq!(
            sum_known_disk_deltas([(spawned, 3_000, 200, 150)], &mut previous, true),
            (200, 150)
        );

        // An exited PID leaves the baseline and is treated as new if reused.
        assert_eq!(
            sum_known_disk_deltas([(spawned, 3_000, 200, 150)], &mut previous, true),
            (200, 150)
        );
        assert_eq!(previous, HashSet::from([(spawned, 3_000)]));
        assert_eq!(
            sum_known_disk_deltas(
                [(existing, existing_start, 9_000, 9_000)],
                &mut previous,
                true
            ),
            (0, 0)
        );
        assert_eq!(
            sum_known_disk_deltas(
                [
                    (existing, existing_start, u64::MAX, 1),
                    (existing, existing_start, 1, 1),
                ],
                &mut previous,
                true
            ),
            (u64::MAX, 2)
        );
        assert_eq!(
            sum_known_disk_deltas(Vec::new(), &mut previous, true),
            (0, 0)
        );
        assert!(previous.is_empty());
    }

    #[test]
    fn minimal_disk_refresh_keeps_process_names() {
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::All,
            ProcessRefreshKind::new().with_disk_usage(),
        );
        assert!(!sys.processes().is_empty());
        let pid = sysinfo::Pid::from_u32(std::process::id());
        let current = sys
            .process(pid)
            .expect("current process must be present in the process list");
        assert!(!current.name().is_empty());
        assert!(current.start_time() > 0);
        let current_name = std::env::current_exe()
            .expect("current executable path")
            .file_name()
            .expect("current executable file name")
            .to_string_lossy()
            .to_lowercase();
        assert_eq!(
            current.name().to_string_lossy().to_lowercase(),
            current_name
        );
    }

    #[test]
    fn slow_gpu_and_settings_do_not_block_native_publication() {
        let stats = Arc::new(Mutex::new(SystemStats::default()));
        let control = Arc::new(MonitorControl::default());
        let (started_tx, started_rx) = mpsc::channel();
        let (gpu_release_tx, gpu_release_rx) = mpsc::channel();
        let (flags_release_tx, flags_release_rx) = mpsc::channel();
        let (native_tx, native_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let _stop = StopOnDrop(&control);
            for (release, refresh, publish) in [
                (
                    gpu_release_rx,
                    false,
                    publish_gpu as fn(&mut SystemStats, SystemStats),
                ),
                (
                    flags_release_rx,
                    true,
                    publish_flags as fn(&mut SystemStats, SystemStats),
                ),
            ] {
                let started = started_tx.clone();
                let stats = &stats;
                let control = &control;
                scope.spawn(move || {
                    run_worker(
                        stats,
                        control,
                        Duration::from_secs(30),
                        refresh,
                        || {
                            started.send(()).unwrap();
                            release.recv_timeout(Duration::from_secs(5)).unwrap();
                            SystemStats {
                                gpu_available: true,
                                flags_ready: true,
                                ..Default::default()
                            }
                        },
                        publish,
                    );
                });
            }
            started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            scope.spawn(|| {
                let mut count = 0;
                run_worker(
                    &stats,
                    &control,
                    Duration::from_millis(5),
                    false,
                    || {
                        count += 1;
                        SystemStats {
                            cpu_usage_total: count as f32,
                            ..Default::default()
                        }
                    },
                    |stats, next| {
                        publish_native(stats, next);
                        native_tx.send(()).unwrap();
                    },
                );
            });
            for _ in 0..3 {
                native_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            }
            assert!(stats.lock().cpu_usage_total >= 3.0);
            control.stop();
            gpu_release_tx.send(()).unwrap();
            flags_release_tx.send(()).unwrap();
        });
        // Results completed after stop are discarded, including slow sources.
        let stats = stats.lock();
        assert!(stats.cpu_usage_total >= 3.0);
        assert!(!stats.gpu_available);
        assert!(!stats.flags_ready);
    }

    #[test]
    fn source_publication_preserves_other_fields_and_clears_missing_gpu() {
        let mut stats = SystemStats {
            cpu_usage_total: 21.0,
            gpu_available: true,
            gpu_name: "old adapter".to_string(),
            gpu_temp: 75.0,
            game_mode_on: Some(true),
            cpu_history: VecDeque::from([5.0]),
            ram_history: VecDeque::from([10.0]),
            gpu_history: VecDeque::from([50.0]),
            ..Default::default()
        };
        publish_gpu(&mut stats, SystemStats::default());
        assert!(!stats.gpu_available);
        assert!(stats.gpu_name.is_empty());
        assert_eq!(stats.gpu_temp, 0.0);
        assert_eq!(stats.cpu_usage_total, 21.0);
        assert_eq!(stats.game_mode_on, Some(true));
        assert!(stats.gpu_history.is_empty());
        assert_eq!(stats.cpu_history, VecDeque::from([5.0]));
        assert_eq!(stats.ram_history, VecDeque::from([10.0]));
        publish_gpu(
            &mut stats,
            SystemStats {
                gpu_available: true,
                gpu_usage: 33.0,
                ..Default::default()
            },
        );
        assert_eq!(stats.gpu_history, VecDeque::from([33.0]));
        publish_flags(
            &mut stats,
            SystemStats {
                flags_ready: true,
                settings_query_errors: vec!["query failed".to_string()],
                ..Default::default()
            },
        );
        assert_eq!(stats.cpu_usage_total, 21.0);
        assert_eq!(stats.game_mode_on, None);
        assert_eq!(stats.settings_query_errors, ["query failed"]);
        publish_native(
            &mut stats,
            SystemStats {
                cpu_usage_total: 42.0,
                ..Default::default()
            },
        );
        assert!(stats.flags_ready);
        assert_eq!(stats.settings_query_errors, ["query failed"]);
        assert_eq!(stats.cpu_usage_total, 42.0);
        assert_eq!(stats.cpu_history, VecDeque::from([5.0, 42.0]));
        assert_eq!(stats.ram_history, VecDeque::from([10.0, 0.0]));
    }

    #[test]
    fn telemetry_histories_record_disk_and_network_rates() {
        let mut stats = SystemStats::default();
        publish_gpu(
            &mut stats,
            SystemStats {
                gpu_available: true,
                gpu_usage: 10.0,
                disk_read_mb_s: 2.5,
                disk_write_mb_s: 0.5,
                ..Default::default()
            },
        );
        assert_eq!(stats.disk_read_mb_s, 2.5);
        assert_eq!(stats.disk_write_mb_s, 0.5);
        assert_eq!(stats.disk_history, VecDeque::from([3.0]));
        publish_gpu(
            &mut stats,
            SystemStats {
                disk_read_mb_s: 1.0,
                disk_write_mb_s: 0.0,
                ..Default::default()
            },
        );
        assert_eq!(stats.disk_history, VecDeque::from([3.0, 1.0]));
        publish_native(
            &mut stats,
            SystemStats {
                net_rx_kb_s: 40.0,
                net_tx_kb_s: 24.0,
                ..Default::default()
            },
        );
        assert_eq!(stats.net_rx_kb_s, 40.0);
        assert_eq!(stats.net_tx_kb_s, 24.0);
        assert_eq!(stats.net_history, VecDeque::from([64.0]));
        assert_eq!(stats.disk_history, VecDeque::from([3.0, 1.0]));
        assert!(is_loopback_interface("Loopback Pseudo-Interface 1"));
        assert!(is_loopback_interface("lo"));
        assert!(!is_loopback_interface("Ethernet"));
    }

    #[test]
    fn refresh_during_query_is_retained_without_overlapping_workers() {
        let stats = Mutex::new(SystemStats::default());
        let control = MonitorControl::default();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (published_tx, published_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let _stop = StopOnDrop(&control);
            let stats = &stats;
            let control = &control;
            scope.spawn(move || {
                run_worker(
                    stats,
                    control,
                    Duration::from_secs(30),
                    true,
                    || {
                        started_tx.send(()).unwrap();
                        release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                        SystemStats::default()
                    },
                    |stats, next| {
                        publish_flags(stats, next);
                        published_tx.send(()).unwrap();
                    },
                );
            });
            started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            control.request_refresh();
            control.request_refresh();
            assert!(matches!(
                started_rx.try_recv(),
                Err(mpsc::TryRecvError::Empty)
            ));
            release_tx.send(()).unwrap();
            published_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            release_tx.send(()).unwrap();
            published_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            control.stop();
        });
        assert!(started_rx.try_recv().is_err());
    }

    #[test]
    fn stop_wakes_idle_worker_and_refresh_is_consumed_once() {
        let control = MonitorControl::default();
        control.request_refresh();
        assert!(control.wait_until(Instant::now(), true));
        assert!(!control.refresh.load(Ordering::Relaxed));
        std::thread::scope(|scope| {
            let _stop = StopOnDrop(&control);
            let (tx, rx) = mpsc::channel();
            let control = &control;
            scope.spawn(move || {
                tx.send(control.wait_until(Instant::now() + Duration::from_secs(30), false))
                    .unwrap();
            });
            control.stop();
            assert!(!rx.recv_timeout(Duration::from_secs(2)).unwrap());
        });
    }
}
