use super::*;

const EPSILON: f32 = 1e-4;

fn assert_close(actual: Option<f32>, expected: f32) {
    let value = actual.expect("expected a sample value");
    assert!(
        (value - expected).abs() <= EPSILON,
        "expected {expected}, got {value}"
    );
}

fn sample(name: &str, value: f64) -> (String, f64) {
    (name.to_string(), value)
}

fn adapter_usage(samples: &[GpuAdapterUsage], luid_key: &str) -> Option<f32> {
    samples
        .iter()
        .find(|sample| sample.luid_key == luid_key)
        .map(|sample| sample.usage_percent)
}

const LUID_A: &str = "00000000-0000d1a5";
const LUID_B: &str = "00000000-0000d1a6";
const INSTANCE_A_ENG0: &str = "pid_100_luid_0x00000000_0x0000D1A5_phys_0_eng_0_engtype_3D";
const INSTANCE_A_ENG1: &str = "pid_200_luid_0x00000000_0x0000D1A5_phys_0_eng_1_engtype_Compute";
const INSTANCE_B_ENG0: &str = "pid_300_luid_0x00000000_0x0000D1A6_phys_0_eng_0_engtype_3D";
const INSTANCE_B_ENG1: &str = "pid_400_luid_0x00000000_0x0000D1A6_phys_0_eng_1_engtype_Copy";

#[test]
fn gpu_sums_pids_sharing_one_engine() {
    let samples = [
        (INSTANCE_A_ENG0, 30.0),
        (
            "pid_101_luid_0x00000000_0x0000D1A5_phys_0_eng_0_engtype_3D",
            20.0,
        ),
        (INSTANCE_A_ENG1, 40.0),
    ];
    let result = aggregate_gpu_utilization(samples);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].luid_key, LUID_A);
    assert_close(adapter_usage(&result, LUID_A), 50.0);
}

#[test]
fn gpu_takes_busiest_engine_per_adapter() {
    let samples = [(INSTANCE_A_ENG0, 25.0), (INSTANCE_A_ENG1, 60.0)];
    let result = aggregate_gpu_utilization(samples);
    assert_eq!(result.len(), 1);
    assert_close(adapter_usage(&result, LUID_A), 60.0);
}

#[test]
fn gpu_reports_one_entry_per_adapter_with_busiest_engine() {
    let samples = [
        (INSTANCE_A_ENG0, 30.0),
        (INSTANCE_B_ENG0, 70.0),
        (INSTANCE_B_ENG1, 90.0),
    ];
    let result = aggregate_gpu_utilization(samples);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].luid_key, LUID_A);
    assert_eq!(result[1].luid_key, LUID_B);
    assert_close(adapter_usage(&result, LUID_A), 30.0);
    assert_close(adapter_usage(&result, LUID_B), 90.0);
}

#[test]
fn gpu_clamps_engine_total_to_one_hundred() {
    let samples = [
        (INSTANCE_A_ENG0, 70.0),
        (
            "pid_101_luid_0x00000000_0x0000D1A5_phys_0_eng_0_engtype_3D",
            60.0,
        ),
    ];
    let result = aggregate_gpu_utilization(samples);
    assert_eq!(result.len(), 1);
    assert_close(adapter_usage(&result, LUID_A), 100.0);
}

#[test]
fn gpu_ignores_malformed_and_non_finite_instances() {
    let samples = [
        ("malformed_instance_name", 99.0),
        ("pid_1_luid_zzzz_0x1_phys_0_eng_0_engtype_3D", 88.0),
        ("pid_1_luid_0x1_0x2_phys_x_eng_0_engtype_3D", 77.0),
        (INSTANCE_A_ENG0, 10.0),
        (INSTANCE_A_ENG1, f64::NAN),
    ];
    let result = aggregate_gpu_utilization(samples);
    assert_eq!(result.len(), 1);
    assert_close(adapter_usage(&result, LUID_A), 10.0);
    assert!(aggregate_gpu_utilization([("garbage", 50.0)]).is_empty());
    assert!(aggregate_gpu_utilization(std::iter::empty::<(&str, f64)>()).is_empty());
}

#[test]
fn gpu_zero_value_is_valid() {
    let samples = [(INSTANCE_A_ENG0, 0.0)];
    let result = aggregate_gpu_utilization(samples);
    assert_eq!(result.len(), 1);
    assert_close(adapter_usage(&result, LUID_A), 0.0);
}

#[test]
fn gpu_normalizes_luid_case() {
    let samples = [
        (
            "pid_1_luid_0x00000000_0x0000D1A5_phys_0_eng_0_engtype_3D",
            40.0,
        ),
        (
            "pid_2_luid_0X00000000_0x0000d1a5_phys_0_eng_0_engtype_3D",
            40.0,
        ),
    ];
    let result = aggregate_gpu_utilization(samples);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].luid_key, LUID_A);
    assert_close(adapter_usage(&result, LUID_A), 80.0);
}

#[test]
fn gpu_memory_sums_dedupes_and_normalizes_luid_keys() {
    let samples = [
        ("luid_0x00000000_0x00010C83_phys_0", 100.0),
        ("luid_0X00000000_0x00010c83_phys_0", 50.4),
        ("luid_0x00000000_0x00010C83_phys_1", 49.6),
        ("luid_0x00000001_0x00000002_phys_0", 200.0),
    ];
    assert_eq!(
        aggregate_gpu_memory(samples),
        vec![
            GpuAdapterMemory {
                luid_key: "00000000-00010c83".to_string(),
                dedicated_bytes: 200,
            },
            GpuAdapterMemory {
                luid_key: "00000001-00000002".to_string(),
                dedicated_bytes: 200,
            },
        ]
    );
}

#[test]
fn gpu_memory_ignores_invalid_and_saturates() {
    let samples = [
        ("luid_0x00000000_0x0000D1A5_phys_0", -5.0),
        ("luid_0x00000000_0x0000D1A5_phys_0", f64::NAN),
        ("luid_0x00000000_0x0000D1A5_phys_0", f64::INFINITY),
        ("malformed", 100.0),
        ("luid_zzzz_0x1_phys_0", 100.0),
        ("luid_0x1", 100.0),
    ];
    assert!(aggregate_gpu_memory(samples).is_empty());
    assert!(aggregate_gpu_memory(std::iter::empty::<(&str, f64)>()).is_empty());

    let saturated = aggregate_gpu_memory([
        ("luid_0x0_0x1_phys_0", 1.0e20),
        ("luid_0x0_0x1_phys_0", 1.0),
    ]);
    assert_eq!(
        saturated,
        vec![GpuAdapterMemory {
            luid_key: "00000000-00000001".to_string(),
            dedicated_bytes: u64::MAX,
        }]
    );
}

#[test]
fn cpu_power_sums_package_readings() {
    let samples = [
        sample("rapl_package0_pkg", 25_000.0),
        sample("rapl_package1_pkg", 15_000.0),
    ];
    assert_close(cpu_power_watts(&samples), 40.0);
}

#[test]
fn cpu_power_falls_back_to_total() {
    let samples = [
        sample("_total", 33_702.6),
        sample("rapl_package0", 99_000.0),
    ];
    assert_close(cpu_power_watts(&samples), 33.7026);
}

#[test]
fn cpu_power_filters_zero_and_invalid_values() {
    let samples = [
        sample("rapl_package0_pkg", 0.0),
        sample("rapl_package1_pkg", -1_000.0),
        sample("rapl_package2_pkg", f64::NAN),
        sample("rapl_package3_pkg", f64::INFINITY),
        sample("rapl_package4_pkg", 40_000.0),
        sample("_total", 33_000.0),
    ];
    assert_close(cpu_power_watts(&samples), 40.0);

    let zero_packages = [sample("rapl_package0_pkg", 0.0), sample("_total", 20_000.0)];
    assert_close(cpu_power_watts(&zero_packages), 20.0);

    let invalid_total = [sample("_total", 0.0), sample("_total", -500.0)];
    assert!(cpu_power_watts(&invalid_total).is_none());
}

#[test]
fn cpu_power_rejects_out_of_range_or_missing_readings() {
    assert!(cpu_power_watts(&[sample("rapl_package0_pkg", 2_000_001.0)]).is_none());
    assert!(cpu_power_watts(&[sample("other_counter", 10_000.0)]).is_none());
    assert!(cpu_power_watts(&[]).is_none());
}

#[test]
fn thermal_zone_returns_hottest_valid_celsius_reading() {
    let samples = [
        sample("thermal_zone0", 301.0),
        sample("thermal_zone1", 320.0),
        sample("thermal_zone2", 500.0),
        sample("thermal_zone3", f64::NAN),
    ];
    assert_close(thermal_zone_celsius(&samples), 320.0 - 273.15);
    assert_close(thermal_zone_celsius(&[sample("warm", 300.0)]), 26.85);
}

#[test]
fn thermal_zone_filters_out_of_range_and_invalid_readings() {
    assert!(thermal_zone_celsius(&[sample("cold", 230.0)]).is_none());
    assert!(thermal_zone_celsius(&[sample("hot", 424.0)]).is_none());
    assert!(thermal_zone_celsius(&[
        sample("absolute_zero", 0.0),
        sample("nan", f64::NAN),
        sample("infinite", f64::INFINITY),
    ])
    .is_none());
    assert!(thermal_zone_celsius(&[]).is_none());
}

#[test]
fn cpu_power_recognizes_package_instance_names() {
    let samples = [
        sample("Package_0", 30_000.0),
        sample("rapl_package0_dram", 2_000.0),
    ];
    assert_close(cpu_power_watts(&samples), 30.0);
    let samples = [sample("package", 25_000.0)];
    assert_close(cpu_power_watts(&samples), 25.0);
    let samples = [sample("pkg", 20_000.0), sample("pkg_extra", 5_000.0)];
    assert_close(cpu_power_watts(&samples), 20.0);
}

#[cfg(windows)]
#[test]
fn wide_name_scan_validates_bounds_alignment_and_terminator() {
    use super::platform::read_wide_name;

    let buffer: Vec<u16> = "abc\0".encode_utf16().collect();
    let start = buffer.as_ptr() as usize;
    let end = start + buffer.len() * 2;
    assert_eq!(
        read_wide_name(buffer.as_ptr(), start, end).as_deref(),
        Some("abc")
    );

    let no_nul: Vec<u16> = "abc".encode_utf16().collect();
    let no_nul_start = no_nul.as_ptr() as usize;
    let no_nul_end = no_nul_start + no_nul.len() * 2;
    assert_eq!(
        read_wide_name(no_nul.as_ptr(), no_nul_start, no_nul_end),
        None
    );
    assert_eq!(
        read_wide_name(std::ptr::null(), no_nul_start, no_nul_end),
        None
    );
    assert_eq!(read_wide_name(buffer.as_ptr(), start + 2, end), None);
    assert_eq!(read_wide_name(buffer.as_ptr(), start, start), None);
    let misaligned = (no_nul_start + 1) as *const u16;
    assert_eq!(read_wide_name(misaligned, no_nul_start, no_nul_end), None);

    let trailing_nul = [b'x' as u16, 0u16];
    let trailing_start = trailing_nul.as_ptr() as usize;
    let trailing_end = trailing_start + trailing_nul.len() * 2;
    assert_eq!(
        read_wide_name(trailing_nul.as_ptr(), trailing_start, trailing_end).as_deref(),
        Some("x")
    );
}

#[test]
fn cpu_effective_frequency_uses_performance_ratio() {
    assert_close(effective_frequency_mhz(Some(3600.0), Some(100.0)), 3600.0);
    assert_close(effective_frequency_mhz(Some(3600.0), Some(125.0)), 4500.0);
    assert_close(effective_frequency_mhz(Some(2800.0), Some(50.0)), 1400.0);
}

#[test]
fn cpu_falls_back_to_base_frequency() {
    assert_close(effective_frequency_mhz(Some(3600.0), None), 3600.0);
    assert_close(
        effective_frequency_mhz(Some(3600.0), Some(f32::NAN)),
        3600.0,
    );
    assert_close(effective_frequency_mhz(Some(3600.0), Some(0.0)), 3600.0);
    assert_close(effective_frequency_mhz(Some(3600.0), Some(-10.0)), 3600.0);
    assert_close(
        effective_frequency_mhz(Some(3600.0), Some(f32::INFINITY)),
        3600.0,
    );
}

#[test]
fn cpu_rejects_invalid_frequencies() {
    assert!(effective_frequency_mhz(None, Some(100.0)).is_none());
    assert!(effective_frequency_mhz(Some(f32::NAN), Some(100.0)).is_none());
    assert!(effective_frequency_mhz(Some(0.0), Some(100.0)).is_none());
    assert!(effective_frequency_mhz(Some(-3600.0), Some(100.0)).is_none());
    assert!(effective_frequency_mhz(Some(100_001.0), Some(100.0)).is_none());
    assert_close(
        effective_frequency_mhz(Some(60_000.0), Some(200.0)),
        60_000.0,
    );
}
