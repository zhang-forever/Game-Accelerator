use crate::core::hardware::{self, HardwareGpu};
use crate::core::{disk_optimizer, game_mode, gpu_manager, power_manager};
use crate::monitor::{counters, gpu_adapters};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
#[cfg(any(not(windows), test))]
use sysinfo::ProcessRefreshKind;
use sysinfo::System;

#[cfg(windows)]
mod windows_activity;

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
    /// Live CPU frequency in MHz from Windows performance counters.
    pub cpu_frequency_mhz: Option<f32>,
    /// CPU package power in watts from Windows Energy Meter.
    pub cpu_power_w: Option<f32>,
    /// Hottest valid ACPI thermal-zone temperature in Celsius.
    pub cpu_temperature_c: Option<f32>,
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
    /// Whether a GPU adapter was identified even without live usage readings.
    pub gpu_detected: bool,
    /// Detected hardware GPU adapters with registry driver metadata.
    #[serde(default)]
    pub hardware_gpus: Vec<HardwareGpu>,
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
    pub disk_available: bool,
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
    /// Lowercased executable names sampled with disk activity.
    #[serde(skip)]
    pub running_process_names: Arc<HashSet<String>>,
}

#[derive(Default)]
pub struct MonitorControl {
    stopped: AtomicBool,
    refresh: AtomicBool,
    reduced: AtomicBool,
    schedule_epoch: AtomicU64,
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
    pub fn set_reduced(&self, reduced: bool) {
        if self.reduced.load(Ordering::Relaxed) == reduced {
            return;
        }
        let _guard = self.wake_lock.lock();
        if self.reduced.load(Ordering::Relaxed) == reduced {
            return;
        }
        self.reduced.store(reduced, Ordering::Relaxed);
        // Sleeping workers check the slower deadline when their normal timer
        // expires. Only restoring a window should trigger an early sample.
        if !reduced {
            self.schedule_epoch.fetch_add(1, Ordering::Relaxed);
            self.wake.notify_all();
        }
    }
    pub fn is_reduced(&self) -> bool {
        self.reduced.load(Ordering::Relaxed)
    }

    /// Only the settings worker consumes refresh requests. Holding wake_lock
    /// around the predicate and notification avoids a lost wake during sleep.
    fn wait_until_epoch(
        &self,
        deadline: Instant,
        reduced_deadline: Instant,
        refresh_on_request: bool,
        observed_epoch: &mut u64,
    ) -> bool {
        let mut guard = self.wake_lock.lock();
        loop {
            if self.stopped.load(Ordering::Relaxed) {
                return false;
            }
            let epoch = self.schedule_epoch.load(Ordering::Relaxed);
            let reduced = self.is_reduced();
            let restored = epoch != *observed_epoch && !reduced;
            *observed_epoch = epoch;
            let deadline = if reduced { reduced_deadline } else { deadline };
            let refresh = refresh_on_request && self.refresh.swap(false, Ordering::Relaxed);
            let now = Instant::now();
            if restored || refresh || now >= deadline {
                return true;
            }
            self.wake.wait_for(&mut guard, deadline - now);
        }
    }

    pub fn wait_until(&self, deadline: Instant, refresh_on_request: bool) -> bool {
        let mut observed_epoch = self.schedule_epoch.load(Ordering::Relaxed);
        self.wait_until_epoch(deadline, deadline, refresh_on_request, &mut observed_epoch)
    }
}

const FAST_INTERVAL: Duration = Duration::from_millis(500);
const FAST_REDUCED_INTERVAL: Duration = Duration::from_secs(2);
const ADAPTER_REFRESH_INTERVAL: Duration = Duration::from_secs(15);
const PROCESS_INTERVAL: Duration = Duration::from_secs(2);
const PROCESS_REDUCED_INTERVAL: Duration = Duration::from_secs(5);
const GPU_SAMPLE_INTERVAL: Duration = Duration::from_secs(2);
const GPU_SAMPLE_REDUCED_INTERVAL: Duration = Duration::from_secs(5);
const NATIVE_GAUGE_INTERVAL: Duration = Duration::from_secs(2);
const NATIVE_GAUGE_REDUCED_INTERVAL: Duration = Duration::from_secs(4);
const NVIDIA_QUERY_INTERVAL: Duration = Duration::from_secs(5);
const NVIDIA_REDUCED_QUERY_INTERVAL: Duration = Duration::from_secs(10);
const NVIDIA_FAILURE_QUERY_INTERVAL: Duration = Duration::from_secs(60);
const NVIDIA_FAILURE_REDUCED_QUERY_INTERVAL: Duration = Duration::from_secs(120);
/// Keep the last successful NVIDIA reading across this many consecutive
/// failed queries before reporting it as unavailable.
const MAX_NVIDIA_QUERY_FAILURES: u8 = 2;
/// Keep the last successful vendor GPU usage across this many transient
/// counter misses before reporting the reading as unavailable.
const MAX_GPU_USAGE_MISSES: u8 = 2;
/// Consecutive genuine runtime failures before a PDH sampler is dropped and
/// recreated through the normal initialization retry path.
const MAX_SAMPLER_FAILURES: u8 = 2;
const NVIDIA_VENDOR_ID: u32 = 0x10DE;
const FLAGS_INTERVAL: Duration = Duration::from_secs(15);
const FLAGS_REDUCED_INTERVAL: Duration = Duration::from_secs(60);
/// Retry transient counter or adapter initialization failures periodically.
const INIT_RETRY_INTERVAL: Duration = Duration::from_secs(30);
const INIT_RETRY_REDUCED_INTERVAL: Duration = Duration::from_secs(60);

/// Whether a failed initialization may be attempted again at `now`.
fn retry_due(last: Option<Instant>, now: Instant, interval: Duration) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= interval)
}

/// Counts consecutive genuine sampling failures for one PDH sampler.
struct FailureTracker {
    consecutive: u8,
    consecutive_limit: u8,
}

impl FailureTracker {
    const fn new(consecutive_limit: u8) -> Self {
        Self {
            consecutive: 0,
            consecutive_limit,
        }
    }

    /// Clear the failure streak after a successful sample or priming call.
    fn record_success(&mut self) {
        self.consecutive = 0;
    }

    /// Record a genuine failure; returns true once the streak reaches the limit
    /// and the sampler should be recreated. The streak restarts for the next
    /// sampler instance.
    fn record_failure(&mut self) -> bool {
        self.consecutive = self.consecutive.saturating_add(1);
        if self.consecutive >= self.consecutive_limit {
            self.consecutive = 0;
            true
        } else {
            false
        }
    }
}

/// Outcome of one sampler call, with priming kept distinct from failure.
enum SamplerOutcome<T> {
    Value(T),
    Primed,
    Failed,
    Unavailable,
}

/// Run one sampler call, counting only genuine collection/read failures and
/// dropping the sampler slot once the failure streak reaches the limit.
fn sample_with_tracking<S, T>(
    slot: &mut Option<S>,
    tracker: &mut FailureTracker,
    sample: impl FnOnce(&mut S) -> Option<T>,
    is_primed: impl Fn(&S) -> bool,
) -> SamplerOutcome<T> {
    let Some(sampler) = slot.as_mut() else {
        return SamplerOutcome::Unavailable;
    };
    let was_primed = is_primed(sampler);
    if let Some(value) = sample(sampler) {
        tracker.record_success();
        return SamplerOutcome::Value(value);
    }
    if !was_primed && is_primed(sampler) {
        tracker.record_success();
        return SamplerOutcome::Primed;
    }
    if tracker.record_failure() {
        *slot = None;
    }
    SamplerOutcome::Failed
}

/// DXGI enumeration skips nvidia-smi when known hardware adapters exclude
/// NVIDIA; an empty list means DXGI failed, so keep the nvidia-smi fallback.
fn should_query_nvidia(adapters: &[gpu_adapters::GpuAdapterInfo]) -> bool {
    adapters.is_empty()
        || adapters
            .iter()
            .any(|adapter| adapter.vendor_id == NVIDIA_VENDOR_ID)
}

/// Successful queries follow the normal interval; failed queries back off so
/// a broken nvidia-smi installation is not relaunched every few seconds.
fn nvidia_query_due(last: Option<Instant>, failures: u8, now: Instant, reduced: bool) -> bool {
    let interval = match (failures > 0, reduced) {
        (false, false) => NVIDIA_QUERY_INTERVAL,
        (false, true) => NVIDIA_REDUCED_QUERY_INTERVAL,
        (true, false) => NVIDIA_FAILURE_QUERY_INTERVAL,
        (true, true) => NVIDIA_FAILURE_REDUCED_QUERY_INTERVAL,
    };
    retry_due(last, now, interval)
}

/// Sum disk usage only for processes present in the previous refresh. A newly
/// seen process reports lifetime counters on its first refresh, so its first
/// sample primes the baseline instead of being counted as an interval spike.
#[cfg(any(not(windows), test))]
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
    stats: &Mutex<Arc<SystemStats>>,
    control: &MonitorControl,
    interval: Duration,
    reduced_interval: Duration,
    refresh_on_request: bool,
    mut sample: impl FnMut() -> SystemStats,
    publish: impl Fn(&mut SystemStats, SystemStats),
) {
    let mut observed_epoch = control.schedule_epoch.load(Ordering::Relaxed);
    let mut deadline = Instant::now();
    let mut reduced_deadline = deadline;
    while control.wait_until_epoch(
        deadline,
        reduced_deadline,
        refresh_on_request,
        &mut observed_epoch,
    ) {
        let started = Instant::now();
        let next = sample();
        if control.stopped.load(Ordering::Relaxed) {
            return;
        }
        publish(Arc::make_mut(&mut stats.lock()), next);
        // Skip missed periods instead of running a burst of catch-up queries.
        let finished = Instant::now();
        let next_deadline = |period: Duration| {
            let due = started + period;
            if due <= finished {
                finished + period
            } else {
                due
            }
        };
        deadline = next_deadline(interval);
        reduced_deadline = next_deadline(reduced_interval);
    }
}

/// Native metrics refresh twice per second independently of GPU/process and
/// settings queries. Shutdown wakes sleeping workers; an active external query
/// remains bounded by command::run_hidden's timeout.
pub fn run_monitor(stats: Arc<Mutex<Arc<SystemStats>>>, control: Arc<MonitorControl>) {
    std::thread::scope(|scope| {
        #[cfg(windows)]
        scope.spawn(|| {
            let mut activity = windows_activity::ActivitySampler::new();
            run_worker(
                &stats,
                &control,
                PROCESS_INTERVAL,
                PROCESS_REDUCED_INTERVAL,
                false,
                || activity.sample(control.is_reduced()),
                publish_process_activity,
            );
        });
        #[cfg(not(windows))]
        scope.spawn(|| {
            let mut sys = System::new();
            let mut last_disk = Instant::now();
            let mut disk_primed = false;
            let mut previous_pids = HashSet::new();
            run_worker(
                &stats,
                &control,
                PROCESS_INTERVAL,
                PROCESS_REDUCED_INTERVAL,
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
                    let disk_available = disk_primed;
                    disk_primed = true;
                    SystemStats {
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
                            .collect::<HashSet<String>>()
                            .into(),
                        disk_available,
                        disk_read_mb_s,
                        disk_write_mb_s,
                        ..Default::default()
                    }
                },
                publish_process_activity,
            );
        });
        scope.spawn(|| {
            // PDH GPU counters sample every two seconds; querying nvidia-smi
            // spawns a process, so it is throttled to a slower cadence. Static
            // name and driver fields are reloaded only after a failed query or
            // on the first success.
            let mut adapters = gpu_adapters::enumerate_gpu_adapters();
            let mut primary_adapter = gpu_adapters::select_primary_adapter(&adapters).cloned();
            let mut hardware_gpus = hardware::enumerate_hardware_gpus();
            let mut static_loaded = false;
            let mut static_fields: Option<(String, String)> = None;
            let mut nvidia_cached: Option<gpu_manager::GpuInfo> = None;
            let mut nvidia_failures = 0u8;
            let mut last_nvidia_query: Option<Instant> = None;
            let mut gpu_usage_sampler = counters::GpuUsageSampler::new();
            let mut gpu_memory_sampler = counters::GpuMemorySampler::new();
            let mut usage_failures = FailureTracker::new(MAX_SAMPLER_FAILURES);
            let mut memory_failures = FailureTracker::new(MAX_SAMPLER_FAILURES);
            let mut last_gpu_init_retry = if primary_adapter.is_none()
                || gpu_usage_sampler.is_none()
                || gpu_memory_sampler.is_none()
            {
                Some(Instant::now())
            } else {
                None
            };
            let mut last_vendor_usages: Option<Vec<counters::GpuAdapterUsage>> = None;
            let mut usage_misses = 0u8;
            let mut last_vendor_memory: Option<Vec<counters::GpuAdapterMemory>> = None;
            let mut memory_misses = 0u8;
            run_worker(
                &stats,
                &control,
                GPU_SAMPLE_INTERVAL,
                GPU_SAMPLE_REDUCED_INTERVAL,
                false,
                || {
                    let now = Instant::now();
                    let reduced = control.is_reduced();
                    let retry_interval = if reduced {
                        INIT_RETRY_REDUCED_INTERVAL
                    } else {
                        INIT_RETRY_INTERVAL
                    };
                    let needs_init_retry = primary_adapter.is_none()
                        || gpu_usage_sampler.is_none()
                        || gpu_memory_sampler.is_none();
                    if needs_init_retry && retry_due(last_gpu_init_retry, now, retry_interval) {
                        last_gpu_init_retry = Some(now);
                        if primary_adapter.is_none() {
                            adapters = gpu_adapters::enumerate_gpu_adapters();
                            hardware_gpus = hardware::enumerate_hardware_gpus();
                            primary_adapter =
                                gpu_adapters::select_primary_adapter(&adapters).cloned();
                            nvidia_failures = 0;
                            last_nvidia_query = None;
                        }
                        if gpu_usage_sampler.is_none() {
                            gpu_usage_sampler = counters::GpuUsageSampler::new();
                        }
                        if gpu_memory_sampler.is_none() {
                            gpu_memory_sampler = counters::GpuMemorySampler::new();
                        }
                    }
                    let vendor_usages = match sample_with_tracking(
                        &mut gpu_usage_sampler,
                        &mut usage_failures,
                        counters::GpuUsageSampler::sample,
                        counters::GpuUsageSampler::is_primed,
                    ) {
                        SamplerOutcome::Value(readings) => {
                            usage_misses = 0;
                            last_vendor_usages = Some(readings.clone());
                            Some(readings)
                        }
                        // Priming after recreation is not a miss and keeps the cached reading.
                        SamplerOutcome::Primed => last_vendor_usages.clone(),
                        SamplerOutcome::Failed => {
                            if gpu_usage_sampler.is_none() {
                                last_gpu_init_retry = Some(now);
                            }
                            usage_misses = usage_misses.saturating_add(1);
                            if usage_misses <= MAX_GPU_USAGE_MISSES {
                                last_vendor_usages.clone()
                            } else {
                                last_vendor_usages = None;
                                None
                            }
                        }
                        SamplerOutcome::Unavailable => None,
                    };
                    let vendor_memory = match sample_with_tracking(
                        &mut gpu_memory_sampler,
                        &mut memory_failures,
                        counters::GpuMemorySampler::sample,
                        counters::GpuMemorySampler::is_primed,
                    ) {
                        SamplerOutcome::Value(readings) => {
                            memory_misses = 0;
                            last_vendor_memory = Some(readings.clone());
                            Some(readings)
                        }
                        SamplerOutcome::Primed => last_vendor_memory.clone(),
                        SamplerOutcome::Failed => {
                            if gpu_memory_sampler.is_none() {
                                last_gpu_init_retry = Some(now);
                            }
                            memory_misses = memory_misses.saturating_add(1);
                            if memory_misses <= MAX_GPU_USAGE_MISSES {
                                last_vendor_memory.clone()
                            } else {
                                last_vendor_memory = None;
                                None
                            }
                        }
                        SamplerOutcome::Unavailable => None,
                    };
                    if should_query_nvidia(&adapters)
                        && nvidia_query_due(last_nvidia_query, nvidia_failures, now, reduced)
                    {
                        let include_static = !static_loaded;
                        match gpu_manager::get_gpu_info(include_static).into_iter().next() {
                            Some(mut gpu) => {
                                if include_static {
                                    static_fields =
                                        Some((gpu.name.clone(), gpu.driver_version.clone()));
                                    static_loaded = true;
                                } else if let Some((name, driver)) = &static_fields {
                                    gpu.name = name.clone();
                                    gpu.driver_version = driver.clone();
                                }
                                nvidia_failures = 0;
                                nvidia_cached = Some(gpu);
                            }
                            None => {
                                static_loaded = false;
                                static_fields = None;
                                nvidia_failures = nvidia_failures.saturating_add(1);
                                if nvidia_failures > MAX_NVIDIA_QUERY_FAILURES {
                                    nvidia_cached = None;
                                }
                            }
                        }
                        last_nvidia_query = Some(now);
                    }
                    let mut next = SystemStats::default();
                    apply_gpu(
                        &mut next,
                        primary_adapter.as_ref(),
                        vendor_usages.as_deref(),
                        vendor_memory.as_deref(),
                        nvidia_cached.as_ref(),
                    );
                    next.hardware_gpus = hardware_gpus.clone();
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
                FLAGS_REDUCED_INTERVAL,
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
        let mut native = SystemStats::default();
        let mut cpu_frequency_sampler = counters::CpuFrequencySampler::new();
        let mut cpu_power_sampler = counters::CpuPowerSampler::new();
        let mut thermal_sampler = counters::ThermalZoneSampler::new();
        let mut frequency_failures = FailureTracker::new(MAX_SAMPLER_FAILURES);
        let mut power_failures = FailureTracker::new(MAX_SAMPLER_FAILURES);
        let mut thermal_failures = FailureTracker::new(MAX_SAMPLER_FAILURES);
        let mut last_power_sample: Option<Instant> = None;
        let mut last_thermal_sample: Option<Instant> = None;
        let mut last_counter_retry = if cpu_frequency_sampler.is_none()
            || cpu_power_sampler.is_none()
            || thermal_sampler.is_none()
        {
            Some(Instant::now())
        } else {
            None
        };
        run_worker(
            &stats,
            &control,
            FAST_INTERVAL,
            FAST_REDUCED_INTERVAL,
            false,
            || {
                sys.refresh_memory();
                sys.refresh_cpu_all();
                // refresh_list also advances the counters. Refreshing twice
                // would overwrite the interval delta with a near-zero reading.
                if last_adapter_refresh.elapsed() >= ADAPTER_REFRESH_INTERVAL {
                    networks.refresh_list();
                    last_adapter_refresh = Instant::now();
                } else {
                    networks.refresh();
                }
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
                let reduced = control.is_reduced();
                let retry_interval = if reduced {
                    INIT_RETRY_REDUCED_INTERVAL
                } else {
                    INIT_RETRY_INTERVAL
                };
                let needs_counter_retry = cpu_frequency_sampler.is_none()
                    || cpu_power_sampler.is_none()
                    || thermal_sampler.is_none();
                if needs_counter_retry && retry_due(last_counter_retry, now, retry_interval) {
                    last_counter_retry = Some(now);
                    if cpu_frequency_sampler.is_none() {
                        cpu_frequency_sampler = counters::CpuFrequencySampler::new();
                    }
                    if cpu_power_sampler.is_none() {
                        cpu_power_sampler = counters::CpuPowerSampler::new();
                    }
                    if thermal_sampler.is_none() {
                        thermal_sampler = counters::ThermalZoneSampler::new();
                    }
                }
                match sample_with_tracking(
                    &mut cpu_frequency_sampler,
                    &mut frequency_failures,
                    counters::CpuFrequencySampler::sample,
                    counters::CpuFrequencySampler::is_primed,
                ) {
                    SamplerOutcome::Value(value) => native.cpu_frequency_mhz = Some(value),
                    SamplerOutcome::Primed => native.cpu_frequency_mhz = None,
                    SamplerOutcome::Failed => {
                        native.cpu_frequency_mhz = None;
                        if cpu_frequency_sampler.is_none() {
                            last_counter_retry = Some(now);
                        }
                    }
                    SamplerOutcome::Unavailable => native.cpu_frequency_mhz = None,
                }
                let gauge_interval = if reduced {
                    NATIVE_GAUGE_REDUCED_INTERVAL
                } else {
                    NATIVE_GAUGE_INTERVAL
                };
                if retry_due(last_power_sample, now, gauge_interval) {
                    match sample_with_tracking(
                        &mut cpu_power_sampler,
                        &mut power_failures,
                        counters::CpuPowerSampler::sample,
                        counters::CpuPowerSampler::is_primed,
                    ) {
                        SamplerOutcome::Value(value) => {
                            native.cpu_power_w = Some(value);
                            last_power_sample = Some(now);
                        }
                        SamplerOutcome::Primed => {
                            native.cpu_power_w = None;
                            last_power_sample = Some(now);
                        }
                        SamplerOutcome::Failed => {
                            native.cpu_power_w = None;
                            last_power_sample = Some(now);
                            if cpu_power_sampler.is_none() {
                                last_counter_retry = Some(now);
                            }
                        }
                        SamplerOutcome::Unavailable => {}
                    }
                }
                if retry_due(last_thermal_sample, now, gauge_interval) {
                    match sample_with_tracking(
                        &mut thermal_sampler,
                        &mut thermal_failures,
                        counters::ThermalZoneSampler::sample,
                        counters::ThermalZoneSampler::is_primed,
                    ) {
                        SamplerOutcome::Value(value) => {
                            native.cpu_temperature_c = Some(value);
                            last_thermal_sample = Some(now);
                        }
                        SamplerOutcome::Primed => {
                            native.cpu_temperature_c = None;
                            last_thermal_sample = Some(now);
                        }
                        SamplerOutcome::Failed => {
                            native.cpu_temperature_c = None;
                            last_thermal_sample = Some(now);
                            if thermal_sampler.is_none() {
                                last_counter_retry = Some(now);
                            }
                        }
                        SamplerOutcome::Unavailable => {}
                    }
                }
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
    stats.cpu_frequency_mhz = next.cpu_frequency_mhz;
    stats.cpu_power_w = next.cpu_power_w;
    stats.cpu_temperature_c = next.cpu_temperature_c;
    stats.ram_used_gb = next.ram_used_gb;
    stats.ram_total_gb = next.ram_total_gb;
    stats.ram_usage_percent = next.ram_usage_percent;
    stats.net_rx_kb_s = next.net_rx_kb_s;
    stats.net_tx_kb_s = next.net_tx_kb_s;
    push_history(&mut stats.cpu_history, next.cpu_usage_total);
    push_history(&mut stats.ram_history, next.ram_usage_percent);
    push_history(&mut stats.net_history, next.net_rx_kb_s + next.net_tx_kb_s);
}

fn publish_process_activity(stats: &mut SystemStats, next: SystemStats) {
    stats.process_count = next.process_count;
    stats.running_process_names = next.running_process_names;
    stats.disk_available = next.disk_available;
    stats.disk_read_mb_s = next.disk_read_mb_s;
    stats.disk_write_mb_s = next.disk_write_mb_s;
    if next.disk_available {
        push_history(
            &mut stats.disk_history,
            next.disk_read_mb_s + next.disk_write_mb_s,
        );
    } else {
        stats.disk_history.clear();
    }
}

fn publish_gpu(stats: &mut SystemStats, next: SystemStats) {
    stats.gpu_detected = next.gpu_detected;
    stats.gpu_available = next.gpu_available;
    stats.gpu_name = next.gpu_name;
    stats.gpu_driver = next.gpu_driver;
    stats.gpu_usage = next.gpu_usage;
    stats.gpu_temp = next.gpu_temp;
    stats.gpu_mem_used_mb = next.gpu_mem_used_mb;
    stats.gpu_mem_total_mb = next.gpu_mem_total_mb;
    stats.hardware_gpus = next.hardware_gpus;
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

fn apply_gpu(
    stats: &mut SystemStats,
    adapter: Option<&gpu_adapters::GpuAdapterInfo>,
    vendor_usages: Option<&[counters::GpuAdapterUsage]>,
    vendor_memory: Option<&[counters::GpuAdapterMemory]>,
    nvidia: Option<&gpu_manager::GpuInfo>,
) {
    let adapter_usage = match adapter {
        Some(adapter) => vendor_usages.and_then(|readings| {
            readings
                .iter()
                .find(|reading| reading.luid_key == adapter.luid_key)
                .map(|reading| reading.usage_percent)
        }),
        None => vendor_usages.and_then(|readings| {
            readings
                .iter()
                .map(|reading| reading.usage_percent)
                .filter(|value| value.is_finite())
                .fold(None, |best: Option<f32>, value| {
                    Some(best.map_or(value, |current| current.max(value)))
                })
        }),
    };
    let nvidia =
        nvidia.filter(|_| adapter.is_none_or(|adapter| adapter.vendor_id == NVIDIA_VENDOR_ID));
    let vendor_usage = adapter_usage.filter(|value| value.is_finite());
    let usage = if adapter.is_some() {
        vendor_usage.or_else(|| nvidia.map(|gpu| gpu.usage_percent))
    } else {
        nvidia.map(|gpu| gpu.usage_percent).or(vendor_usage)
    };
    stats.gpu_detected = adapter.is_some() || nvidia.is_some() || usage.is_some();
    stats.gpu_available = usage.is_some();
    if let Some(usage) = usage {
        stats.gpu_usage = usage.clamp(0.0, 100.0);
    }
    if let Some(adapter) = adapter {
        stats.gpu_name = adapter.name.clone();
        stats.gpu_mem_total_mb = adapter.dedicated_video_memory_bytes / (1024 * 1024);
        if let Some(readings) = vendor_memory {
            if let Some(reading) = readings
                .iter()
                .find(|reading| reading.luid_key == adapter.luid_key)
            {
                stats.gpu_mem_used_mb = reading.dedicated_bytes / (1024 * 1024);
            }
        }
    }
    if let Some(gpu) = nvidia {
        if adapter.is_none() {
            stats.gpu_name = gpu.name.clone();
            stats.gpu_mem_used_mb = gpu.memory_used_mb;
            stats.gpu_mem_total_mb = gpu.memory_total_mb;
        } else {
            if stats.gpu_mem_used_mb == 0 {
                stats.gpu_mem_used_mb = gpu.memory_used_mb;
            }
            if stats.gpu_mem_total_mb == 0 {
                stats.gpu_mem_total_mb = gpu.memory_total_mb;
            }
        }
        stats.gpu_driver = gpu.driver_version.clone();
        stats.gpu_temp = gpu.temperature;
    }
}

fn update_gpu(
    stats: &mut SystemStats,
    adapter: Option<&gpu_adapters::GpuAdapterInfo>,
    vendor_usages: Option<&[counters::GpuAdapterUsage]>,
    vendor_memory: Option<&[counters::GpuAdapterMemory]>,
) {
    let gpu = gpu_manager::get_gpu_info(true).into_iter().next();
    apply_gpu(stats, adapter, vendor_usages, vendor_memory, gpu.as_ref());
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
    #[cfg(not(windows))]
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, ProcessRefreshKind::new());
    // Prime the PDH rate counters before the CPU baseline sleep so the single
    // diagnostic sample has a measurable interval.
    let mut cpu_frequency_sampler = counters::CpuFrequencySampler::new();
    let mut gpu_usage_sampler = counters::GpuUsageSampler::new();
    let mut gpu_memory_sampler = counters::GpuMemorySampler::new();
    let mut cpu_power_sampler = counters::CpuPowerSampler::new();
    let mut thermal_sampler = counters::ThermalZoneSampler::new();
    if let Some(sampler) = cpu_frequency_sampler.as_mut() {
        let _ = sampler.sample();
    }
    if let Some(sampler) = gpu_usage_sampler.as_mut() {
        let _ = sampler.sample();
    }
    if let Some(sampler) = cpu_power_sampler.as_mut() {
        let _ = sampler.sample();
    }
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(250)));
    sys.refresh_cpu_all();
    let mut stats = SystemStats::default();
    update_native_stats(&mut stats, &sys);
    stats.cpu_frequency_mhz = cpu_frequency_sampler
        .as_mut()
        .and_then(counters::CpuFrequencySampler::sample);
    stats.cpu_power_w = cpu_power_sampler
        .as_mut()
        .and_then(counters::CpuPowerSampler::sample);
    stats.cpu_temperature_c = thermal_sampler
        .as_mut()
        .and_then(counters::ThermalZoneSampler::sample);
    #[cfg(windows)]
    let process_count = windows_activity::process_snapshot().map_or(0, |(count, _)| count);
    #[cfg(not(windows))]
    let process_count = sys.processes().len();
    stats.process_count = process_count;
    let adapters = gpu_adapters::enumerate_gpu_adapters();
    stats.hardware_gpus = hardware::enumerate_hardware_gpus();
    let primary_adapter = gpu_adapters::select_primary_adapter(&adapters);
    let vendor_usages = gpu_usage_sampler
        .as_mut()
        .and_then(counters::GpuUsageSampler::sample);
    let vendor_memory = gpu_memory_sampler
        .as_mut()
        .and_then(counters::GpuMemorySampler::sample);
    update_gpu(
        &mut stats,
        primary_adapter,
        vendor_usages.as_deref(),
        vendor_memory.as_deref(),
    );
    update_flags(&mut stats);
    stats
}

#[cfg(test)]
mod tests;
