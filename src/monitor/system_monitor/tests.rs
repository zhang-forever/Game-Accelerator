use super::*;
use std::sync::mpsc;

struct StopOnDrop<'a>(&'a MonitorControl);
impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

#[test]
fn retry_due_enforces_interval() {
    let now = Instant::now();
    let interval = Duration::from_secs(30);
    assert!(retry_due(None, now, interval));
    assert!(!retry_due(Some(now), now, interval));
    assert!(!retry_due(
        Some(now - Duration::from_secs(29)),
        now,
        interval
    ));
    assert!(retry_due(
        Some(now - Duration::from_secs(30)),
        now,
        interval
    ));
    // A clock that moves backwards never reports the retry as due.
    assert!(!retry_due(
        Some(now + Duration::from_secs(10)),
        now,
        interval
    ));
}

#[test]
fn failure_tracker_triggers_after_consecutive_limit() {
    let mut tracker = FailureTracker::new(3);
    assert!(!tracker.record_failure());
    assert!(!tracker.record_failure());
    tracker.record_success();
    assert!(!tracker.record_failure());
    assert!(!tracker.record_failure());
    assert!(tracker.record_failure());
    // The streak restarts for a recreated sampler.
    assert!(!tracker.record_failure());
    assert!(!tracker.record_failure());
    assert!(tracker.record_failure());

    let mut single = FailureTracker::new(1);
    assert!(single.record_failure());
}

struct MockSampler {
    primes: bool,
    primed: bool,
    reading: Option<u8>,
    collect_fails: bool,
}

impl MockSampler {
    fn sample(&mut self) -> Option<u8> {
        if self.collect_fails {
            return None;
        }
        if self.primes && !self.primed {
            self.primed = true;
            return None;
        }
        self.reading
    }

    fn is_primed(&self) -> bool {
        !self.primes || self.primed
    }
}

#[test]
fn sample_with_tracking_distinguishes_priming_from_failure() {
    let mut slot = Some(MockSampler {
        primes: true,
        primed: false,
        reading: Some(7),
        collect_fails: false,
    });
    let mut tracker = FailureTracker::new(MAX_SAMPLER_FAILURES);

    assert!(matches!(
        sample_with_tracking(
            &mut slot,
            &mut tracker,
            MockSampler::sample,
            MockSampler::is_primed,
        ),
        SamplerOutcome::Primed
    ));
    assert!(slot.is_some());
    assert!(matches!(
        sample_with_tracking(
            &mut slot,
            &mut tracker,
            MockSampler::sample,
            MockSampler::is_primed,
        ),
        SamplerOutcome::Value(7)
    ));

    // A failed collect before priming stays unprimed and counts as a failure.
    let mut slot = Some(MockSampler {
        primes: true,
        primed: false,
        reading: Some(7),
        collect_fails: true,
    });
    let mut tracker = FailureTracker::new(1);
    assert!(matches!(
        sample_with_tracking(
            &mut slot,
            &mut tracker,
            MockSampler::sample,
            MockSampler::is_primed,
        ),
        SamplerOutcome::Failed
    ));
    assert!(slot.is_none());
}

#[test]
fn sample_with_tracking_drops_sampler_after_limit_and_reports_unavailable() {
    let mut slot = Some(MockSampler {
        primes: false,
        primed: false,
        reading: None,
        collect_fails: false,
    });
    let mut tracker = FailureTracker::new(MAX_SAMPLER_FAILURES);

    for _ in 1..MAX_SAMPLER_FAILURES {
        assert!(matches!(
            sample_with_tracking(
                &mut slot,
                &mut tracker,
                MockSampler::sample,
                MockSampler::is_primed,
            ),
            SamplerOutcome::Failed
        ));
        assert!(slot.is_some());
    }
    assert!(matches!(
        sample_with_tracking(
            &mut slot,
            &mut tracker,
            MockSampler::sample,
            MockSampler::is_primed,
        ),
        SamplerOutcome::Failed
    ));
    assert!(slot.is_none());
    assert!(matches!(
        sample_with_tracking(
            &mut slot,
            &mut tracker,
            MockSampler::sample,
            MockSampler::is_primed,
        ),
        SamplerOutcome::Unavailable
    ));
}

#[test]
fn gpu_detection_distinguishes_adapter_from_live_usage() {
    let adapter = gpu_adapters::GpuAdapterInfo {
        luid_key: "00000000-00000002".to_string(),
        name: "Detected Adapter".to_string(),
        dedicated_video_memory_bytes: 1024 * 1024 * 1024,
        vendor_id: NVIDIA_VENDOR_ID,
    };
    let nvidia = gpu_manager::GpuInfo {
        name: "NVIDIA Test".to_string(),
        temperature: 60.0,
        usage_percent: 12.0,
        memory_used_mb: 100,
        memory_total_mb: 1000,
        driver_version: "600.0".to_string(),
    };

    let mut stats = SystemStats::default();
    apply_gpu(&mut stats, None, None, None, None);
    assert!(!stats.gpu_detected);
    assert!(!stats.gpu_available);

    let mut stats = SystemStats::default();
    apply_gpu(&mut stats, Some(&adapter), None, None, None);
    assert!(stats.gpu_detected);
    assert!(!stats.gpu_available);
    assert_eq!(stats.gpu_name, "Detected Adapter");
    assert_eq!(stats.gpu_mem_total_mb, 1024);

    let mut stats = SystemStats::default();
    apply_gpu(&mut stats, None, None, None, Some(&nvidia));
    assert!(stats.gpu_detected);
    assert!(stats.gpu_available);
}

#[test]
fn publish_gpu_copies_detected_flag_without_usage() {
    let mut stats = SystemStats::default();
    publish_gpu(
        &mut stats,
        SystemStats {
            gpu_detected: true,
            gpu_name: "Detected Adapter".to_string(),
            ..Default::default()
        },
    );
    assert!(stats.gpu_detected);
    assert!(!stats.gpu_available);
    assert_eq!(stats.gpu_name, "Detected Adapter");
    assert!(stats.gpu_history.is_empty());

    publish_gpu(&mut stats, SystemStats::default());
    assert!(!stats.gpu_detected);
}

#[test]
fn publish_gpu_copies_hardware_gpu_list() {
    let gpus = vec![
        crate::core::hardware::HardwareGpu {
            name: "Intel UHD Graphics".to_string(),
            vendor_id: 0x8086,
            dedicated_vram_mb: 128,
            driver_version: "27.20.100.9316".to_string(),
            driver_date: "5-6-2021".to_string(),
            is_primary: false,
        },
        crate::core::hardware::HardwareGpu {
            name: "NVIDIA GeForce RTX 3060".to_string(),
            vendor_id: 0x10DE,
            dedicated_vram_mb: 8192,
            driver_version: "31.0.15.3699".to_string(),
            driver_date: "10-12-2023".to_string(),
            is_primary: true,
        },
    ];
    let mut stats = SystemStats::default();
    publish_gpu(
        &mut stats,
        SystemStats {
            gpu_detected: true,
            hardware_gpus: gpus.clone(),
            ..Default::default()
        },
    );
    assert_eq!(stats.hardware_gpus, gpus);
    publish_gpu(&mut stats, SystemStats::default());
    assert!(stats.hardware_gpus.is_empty());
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
#[cfg(windows)]
fn toolhelp_includes_the_current_executable_without_its_path() {
    let (count, names) = windows_activity::process_snapshot().expect("complete process snapshot");
    let executable = std::env::current_exe().unwrap();
    let basename = executable
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_lowercase();
    assert!(count >= names.len());
    assert!(names.contains(&basename));
}

#[test]
#[cfg(windows)]
#[ignore = "requires enabled Windows PhysicalDisk performance counters"]
fn physical_disk_rates_are_primed_and_finite() {
    let mut sampler = counters::DiskSampler::new().expect("PhysicalDisk read/write counters");
    assert_eq!(sampler.sample(), None);
    assert!(sampler.is_primed());
    std::thread::sleep(Duration::from_secs(1));
    let (read, write) = sampler.sample().expect("both disk counters valid");
    assert!(read.is_finite() && read >= 0.0);
    assert!(write.is_finite() && write >= 0.0);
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
    let stats = Arc::new(Mutex::new(Arc::new(SystemStats::default())));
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
                    Duration::from_secs(60),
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
    assert!(!stats.gpu_detected);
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
fn gpu_publication_binds_metrics_to_one_adapter() {
    let nvidia = gpu_manager::GpuInfo {
        name: "NVIDIA Test".to_string(),
        temperature: 65.0,
        usage_percent: 12.0,
        memory_used_mb: 100,
        memory_total_mb: 1000,
        driver_version: "600.0".to_string(),
    };
    let nvidia_adapter = gpu_adapters::GpuAdapterInfo {
        luid_key: "00000000-00000002".to_string(),
        name: "NVIDIA GeForce GTX 1650".to_string(),
        dedicated_video_memory_bytes: 4096 * 1024 * 1024,
        vendor_id: NVIDIA_VENDOR_ID,
    };
    let intel_adapter = gpu_adapters::GpuAdapterInfo {
        luid_key: "00000000-00000003".to_string(),
        name: "Intel UHD Graphics".to_string(),
        dedicated_video_memory_bytes: 128 * 1024 * 1024,
        vendor_id: 0x8086,
    };
    let usages = [
        counters::GpuAdapterUsage {
            luid_key: "00000000-00000003".to_string(),
            usage_percent: 40.0,
        },
        counters::GpuAdapterUsage {
            luid_key: "00000000-00000002".to_string(),
            usage_percent: 12.0,
        },
    ];
    let memories = [
        counters::GpuAdapterMemory {
            luid_key: "00000000-00000003".to_string(),
            dedicated_bytes: 64 * 1024 * 1024,
        },
        counters::GpuAdapterMemory {
            luid_key: "00000000-00000002".to_string(),
            dedicated_bytes: 512 * 1024 * 1024,
        },
    ];

    let mut stats = SystemStats::default();
    apply_gpu(
        &mut stats,
        Some(&nvidia_adapter),
        Some(&usages),
        Some(&memories),
        Some(&nvidia),
    );
    assert!(stats.gpu_available);
    assert_eq!(stats.gpu_usage, 12.0);
    assert_eq!(stats.gpu_name, "NVIDIA GeForce GTX 1650");
    assert_eq!(stats.gpu_mem_used_mb, 512);
    assert_eq!(stats.gpu_mem_total_mb, 4096);
    assert_eq!(stats.gpu_temp, 65.0);
    assert_eq!(stats.gpu_driver, "600.0");

    let mut stats = SystemStats::default();
    apply_gpu(
        &mut stats,
        Some(&intel_adapter),
        Some(&usages),
        Some(&memories),
        Some(&nvidia),
    );
    assert!(stats.gpu_available);
    assert_eq!(stats.gpu_usage, 40.0);
    assert_eq!(stats.gpu_name, "Intel UHD Graphics");
    assert_eq!(stats.gpu_mem_used_mb, 64);
    assert_eq!(stats.gpu_mem_total_mb, 128);
    assert_eq!(stats.gpu_temp, 0.0);
    assert!(stats.gpu_driver.is_empty());

    let mut stats = SystemStats::default();
    apply_gpu(
        &mut stats,
        None,
        Some(&usages),
        Some(&memories),
        Some(&nvidia),
    );
    assert!(stats.gpu_available);
    assert_eq!(stats.gpu_usage, 12.0);
    assert_eq!(stats.gpu_name, "NVIDIA Test");
    assert_eq!(stats.gpu_mem_used_mb, 100);
    assert_eq!(stats.gpu_mem_total_mb, 1000);

    let mut stats = SystemStats::default();
    apply_gpu(&mut stats, Some(&nvidia_adapter), None, None, Some(&nvidia));
    assert!(stats.gpu_available);
    assert_eq!(stats.gpu_usage, 12.0);
    assert_eq!(stats.gpu_mem_used_mb, 100);
    assert_eq!(stats.gpu_mem_total_mb, 4096);

    let mut stats = SystemStats::default();
    apply_gpu(&mut stats, Some(&nvidia_adapter), None, None, None);
    assert!(!stats.gpu_available);
    assert!(stats.gpu_detected);
    assert_eq!(stats.gpu_name, "NVIDIA GeForce GTX 1650");
    assert_eq!(stats.gpu_mem_total_mb, 4096);
}

#[test]
fn gpu_missing_adapter_entry_falls_back_to_nvidia() {
    let nvidia = gpu_manager::GpuInfo {
        name: "NVIDIA Test".to_string(),
        temperature: 60.0,
        usage_percent: 12.0,
        memory_used_mb: 100,
        memory_total_mb: 1000,
        driver_version: "600.0".to_string(),
    };
    let nvidia_adapter = gpu_adapters::GpuAdapterInfo {
        luid_key: "00000000-00000002".to_string(),
        name: "NVIDIA GeForce GTX 1650".to_string(),
        dedicated_video_memory_bytes: 4096 * 1024 * 1024,
        vendor_id: NVIDIA_VENDOR_ID,
    };
    let other_usage = [counters::GpuAdapterUsage {
        luid_key: "00000000-00000003".to_string(),
        usage_percent: 40.0,
    }];
    let other_memory = [counters::GpuAdapterMemory {
        luid_key: "00000000-00000003".to_string(),
        dedicated_bytes: 64 * 1024 * 1024,
    }];

    let mut stats = SystemStats::default();
    apply_gpu(
        &mut stats,
        Some(&nvidia_adapter),
        Some(&other_usage),
        Some(&other_memory),
        Some(&nvidia),
    );
    assert!(stats.gpu_available);
    assert_eq!(stats.gpu_usage, 12.0);
    assert_eq!(stats.gpu_mem_used_mb, 100);
    assert_eq!(stats.gpu_mem_total_mb, 4096);
    assert_eq!(stats.gpu_name, "NVIDIA GeForce GTX 1650");

    let mut stats = SystemStats::default();
    apply_gpu(
        &mut stats,
        Some(&nvidia_adapter),
        Some(&other_usage),
        Some(&other_memory),
        None,
    );
    assert!(!stats.gpu_available);
    assert!(stats.gpu_detected);
    assert_eq!(stats.gpu_mem_used_mb, 0);

    let mut stats = SystemStats::default();
    apply_gpu(
        &mut stats,
        None,
        Some(&other_usage),
        Some(&other_memory),
        None,
    );
    assert!(stats.gpu_available);
    assert_eq!(stats.gpu_usage, 40.0);
}

#[test]
fn telemetry_histories_record_disk_and_network_rates() {
    let mut stats = SystemStats::default();
    publish_process_activity(
        &mut stats,
        SystemStats {
            process_count: 7,
            disk_available: true,
            disk_read_mb_s: 2.5,
            disk_write_mb_s: 0.5,
            ..Default::default()
        },
    );
    assert_eq!(stats.process_count, 7);
    assert_eq!(stats.disk_read_mb_s, 2.5);
    assert_eq!(stats.disk_write_mb_s, 0.5);
    assert_eq!(stats.disk_history, VecDeque::from([3.0]));
    publish_process_activity(
        &mut stats,
        SystemStats {
            disk_available: true,
            disk_read_mb_s: 1.0,
            disk_write_mb_s: 0.0,
            ..Default::default()
        },
    );
    assert_eq!(stats.disk_history, VecDeque::from([3.0, 1.0]));
    publish_gpu(
        &mut stats,
        SystemStats {
            gpu_available: true,
            gpu_usage: 10.0,
            ..Default::default()
        },
    );
    assert_eq!(stats.gpu_usage, 10.0);
    assert_eq!(stats.gpu_history, VecDeque::from([10.0]));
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
    assert!(stats.disk_available);
    publish_process_activity(&mut stats, SystemStats::default());
    assert!(!stats.disk_available);
    assert!(stats.disk_history.is_empty());
    assert!(is_loopback_interface("Loopback Pseudo-Interface 1"));
    assert!(is_loopback_interface("lo"));
    assert!(!is_loopback_interface("Ethernet"));
}

#[test]
fn refresh_during_query_is_retained_without_overlapping_workers() {
    let stats = Mutex::new(Arc::new(SystemStats::default()));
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
                Duration::from_secs(60),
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

#[test]
fn only_restoring_the_window_bumps_the_wake_epoch() {
    let control = MonitorControl::default();
    assert!(!control.is_reduced());
    control.set_reduced(false);
    assert_eq!(control.schedule_epoch.load(Ordering::Relaxed), 0);
    control.set_reduced(true);
    assert!(control.is_reduced());
    assert_eq!(control.schedule_epoch.load(Ordering::Relaxed), 0);
    control.set_reduced(true);
    assert_eq!(control.schedule_epoch.load(Ordering::Relaxed), 0);
    control.set_reduced(false);
    assert!(!control.is_reduced());
    assert_eq!(control.schedule_epoch.load(Ordering::Relaxed), 1);
    control.set_reduced(false);
    assert_eq!(control.schedule_epoch.load(Ordering::Relaxed), 1);
}

#[test]
fn minimizing_defers_work_but_refresh_and_restore_still_wake_the_worker() {
    let stats = Mutex::new(Arc::new(SystemStats::default()));
    let control = MonitorControl::default();
    let (published_tx, published_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let _stop = StopOnDrop(&control);
        let stats = &stats;
        let control = &control;
        scope.spawn(move || {
            run_worker(
                stats,
                control,
                Duration::from_millis(50),
                Duration::from_secs(30),
                true,
                SystemStats::default,
                |stats, next| {
                    publish_flags(stats, next);
                    published_tx.send(()).unwrap();
                },
            );
        });
        // A minimize must postpone even the already scheduled 50 ms sample.
        published_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        control.set_reduced(true);
        assert!(published_rx
            .recv_timeout(Duration::from_millis(150))
            .is_err());

        control.request_refresh();
        published_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("explicit requests still work when minimized");
        control.set_reduced(false);
        published_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("normal mode must wake a sleeping worker");
        published_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("normal sampling interval should resume");
        control.stop();
    });
}

#[test]
fn stop_wakes_idle_worker_while_reduced() {
    let stats = Mutex::new(Arc::new(SystemStats::default()));
    let control = MonitorControl::default();
    let (published_tx, published_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    control.set_reduced(true);
    std::thread::scope(|scope| {
        let _stop = StopOnDrop(&control);
        let stats = &stats;
        let control = &control;
        scope.spawn(move || {
            run_worker(
                stats,
                control,
                Duration::from_secs(30),
                Duration::from_secs(60),
                false,
                SystemStats::default,
                |stats, next| {
                    publish_flags(stats, next);
                    published_tx.send(()).unwrap();
                },
            );
            done_tx.send(()).unwrap();
        });
        published_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(done_rx.try_recv().is_err());
        let stopped_at = Instant::now();
        control.stop();
        done_rx.recv_timeout(Duration::from_millis(500)).unwrap();
        assert!(stopped_at.elapsed() < Duration::from_millis(500));
    });
}

#[test]
fn running_process_names_share_storage_across_clones_and_publish() {
    let names: Arc<HashSet<String>> = ["game.exe".to_string()]
        .into_iter()
        .collect::<HashSet<String>>()
        .into();
    let source = SystemStats {
        running_process_names: Arc::clone(&names),
        ..Default::default()
    };
    let snapshot = source.clone();
    assert!(Arc::ptr_eq(
        &source.running_process_names,
        &snapshot.running_process_names
    ));

    let mut published = Arc::new(SystemStats::default());
    publish_process_activity(Arc::make_mut(&mut published), snapshot);
    assert!(Arc::ptr_eq(&names, &published.running_process_names));
    assert!(published.running_process_names.contains("game.exe"));
}

#[test]
fn nvidia_query_is_skipped_when_dxgi_adapters_exclude_nvidia() {
    let intel = gpu_adapters::GpuAdapterInfo {
        luid_key: "00000000-00000001".to_string(),
        name: "Intel UHD Graphics".to_string(),
        dedicated_video_memory_bytes: 128 * 1024 * 1024,
        vendor_id: 0x8086,
    };
    let nvidia = gpu_adapters::GpuAdapterInfo {
        luid_key: "00000000-00000002".to_string(),
        name: "NVIDIA Test".to_string(),
        dedicated_video_memory_bytes: 4096 * 1024 * 1024,
        vendor_id: NVIDIA_VENDOR_ID,
    };
    assert!(should_query_nvidia(&[]));
    assert!(!should_query_nvidia(std::slice::from_ref(&intel)));
    assert!(should_query_nvidia(&[intel, nvidia]));
}

#[test]
fn nvidia_query_backs_off_after_failures() {
    let now = Instant::now();
    assert!(nvidia_query_due(None, 0, now, false));
    assert!(nvidia_query_due(
        Some(now - Duration::from_secs(5)),
        0,
        now,
        false
    ));
    assert!(!nvidia_query_due(
        Some(now - Duration::from_secs(4)),
        0,
        now,
        false
    ));
    assert!(!nvidia_query_due(
        Some(now - Duration::from_secs(5)),
        0,
        now,
        true
    ));
    assert!(nvidia_query_due(
        Some(now - Duration::from_secs(10)),
        0,
        now,
        true
    ));
    assert!(!nvidia_query_due(
        Some(now - Duration::from_secs(59)),
        1,
        now,
        false
    ));
    assert!(nvidia_query_due(
        Some(now - Duration::from_secs(60)),
        1,
        now,
        false
    ));
    assert!(!nvidia_query_due(
        Some(now - Duration::from_secs(119)),
        1,
        now,
        true
    ));
    assert!(nvidia_query_due(
        Some(now - Duration::from_secs(120)),
        1,
        now,
        true
    ));
    assert!(!nvidia_query_due(
        Some(now + Duration::from_secs(1)),
        0,
        now,
        false
    ));
}
