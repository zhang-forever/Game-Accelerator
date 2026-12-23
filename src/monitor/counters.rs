#[cfg(any(windows, test))]
use std::collections::HashMap;

#[cfg(windows)]
const MAX_COUNTER_BUFFER_BYTES: usize = 16 * 1024 * 1024;
#[cfg(windows)]
const MAX_INSTANCE_NAME_CODE_UNITS: usize = 4096;
#[cfg(any(windows, test))]
const MAX_CPU_FREQUENCY_MHZ: f32 = 100_000.0;
#[cfg(any(windows, test))]
const GPU_MAX_UTILIZATION: f64 = 100.0;
#[cfg(any(windows, test))]
const MILLIWATTS_PER_WATT: f64 = 1000.0;
#[cfg(any(windows, test))]
const MIN_CPU_POWER_WATTS: f64 = 0.0;
#[cfg(any(windows, test))]
const MAX_CPU_POWER_WATTS: f64 = 2000.0;
#[cfg(any(windows, test))]
const KELVIN_OFFSET: f64 = 273.15;
#[cfg(any(windows, test))]
const MIN_THERMAL_ZONE_CELSIUS: f64 = -40.0;
#[cfg(any(windows, test))]
const MAX_THERMAL_ZONE_CELSIUS: f64 = 150.0;
#[cfg(windows)]
const GPU_ENGINE_COUNTER_PATH: &str = "\\GPU Engine(*)\\Utilization Percentage";
#[cfg(windows)]
const GPU_ADAPTER_MEMORY_COUNTER_PATH: &str = "\\GPU Adapter Memory(*)\\Dedicated Usage";
#[cfg(windows)]
const CPU_FREQUENCY_COUNTER_PATH: &str = "\\Processor Information(_Total)\\Processor Frequency";
#[cfg(windows)]
const CPU_PERFORMANCE_COUNTER_PATH: &str =
    "\\Processor Information(_Total)\\% Processor Performance";
#[cfg(windows)]
const CPU_POWER_COUNTER_PATH: &str = "\\Energy Meter(*)\\Power";
#[cfg(windows)]
const THERMAL_ZONE_COUNTER_PATH: &str = "\\Thermal Zone Information(*)\\Temperature";

/// Utilization of one GPU adapter, keyed by the canonical LUID key.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuAdapterUsage {
    pub luid_key: String,
    pub usage_percent: f32,
}

/// Dedicated memory usage of one GPU adapter, keyed by the canonical LUID key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuAdapterMemory {
    pub luid_key: String,
    pub dedicated_bytes: u64,
}

#[cfg(any(windows, test))]
type LuidKey = (u32, u32);

#[cfg(any(windows, test))]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct GpuInstanceKey {
    luid: LuidKey,
    phys: u32,
    eng: u32,
}

#[cfg(any(windows, test))]
fn parse_hex_u32(token: &str) -> Option<u32> {
    let digits = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
        .unwrap_or(token);
    if digits.is_empty() {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

#[cfg(any(windows, test))]
fn format_luid_key(luid: LuidKey) -> String {
    let (first, second) = luid;
    format!("{first:08x}-{second:08x}")
}

#[cfg(any(windows, test))]
fn parse_luid_key_from_name(name: &str) -> Option<LuidKey> {
    let mut tokens = name.split('_');
    while let Some(token) = tokens.next() {
        if token == "luid" {
            let first = parse_hex_u32(tokens.next()?)?;
            let second = parse_hex_u32(tokens.next()?)?;
            return Some((first, second));
        }
    }
    None
}

#[cfg(any(windows, test))]
fn parse_gpu_instance_name(name: &str) -> Option<GpuInstanceKey> {
    let mut tokens = name.split('_');
    let mut luid = None;
    let mut phys = None;
    let mut eng = None;

    while let Some(token) = tokens.next() {
        match token {
            "luid" => {
                let Some(first) = tokens.next() else {
                    continue;
                };
                let Some(second) = tokens.next() else {
                    continue;
                };
                luid = Some((parse_hex_u32(first)?, parse_hex_u32(second)?));
            }
            "phys" => {
                let Some(value) = tokens.next() else {
                    continue;
                };
                phys = Some(value.parse::<u32>().ok()?);
            }
            "eng" => {
                let Some(value) = tokens.next() else {
                    continue;
                };
                eng = Some(value.parse::<u32>().ok()?);
            }
            _ => {}
        }
    }

    Some(GpuInstanceKey {
        luid: luid?,
        phys: phys?,
        eng: eng?,
    })
}

#[cfg(any(windows, test))]
fn aggregate_gpu_utilization<'a, I>(samples: I) -> Vec<GpuAdapterUsage>
where
    I: IntoIterator<Item = (&'a str, f64)>,
{
    let mut engine_totals: HashMap<GpuInstanceKey, f64> = HashMap::new();

    for (name, value) in samples {
        if !value.is_finite() {
            continue;
        }
        let Some(key) = parse_gpu_instance_name(name) else {
            continue;
        };
        let contribution = value.max(0.0);
        *engine_totals.entry(key).or_insert(0.0) += contribution;
    }

    let mut adapter_maxima: HashMap<LuidKey, f64> = HashMap::new();
    for (key, total) in engine_totals {
        let clamped = total.clamp(0.0, GPU_MAX_UTILIZATION);
        let entry = adapter_maxima.entry(key.luid).or_insert(0.0);
        if clamped > *entry {
            *entry = clamped;
        }
    }

    let mut usages: Vec<(LuidKey, f32)> = adapter_maxima
        .into_iter()
        .map(|(luid, value)| (luid, value.clamp(0.0, GPU_MAX_UTILIZATION) as f32))
        .collect();
    // Fixed-width lowercase hex formatting preserves numeric LUID order.
    usages.sort_unstable_by_key(|(luid, _)| *luid);
    usages
        .into_iter()
        .map(|(luid, usage_percent)| GpuAdapterUsage {
            luid_key: format_luid_key(luid),
            usage_percent,
        })
        .collect()
}

#[cfg(any(windows, test))]
fn aggregate_gpu_memory<'a, I>(samples: I) -> Vec<GpuAdapterMemory>
where
    I: IntoIterator<Item = (&'a str, f64)>,
{
    let mut totals: HashMap<LuidKey, u64> = HashMap::new();
    for (name, value) in samples {
        if !value.is_finite() || value < 0.0 {
            continue;
        }
        let Some(luid) = parse_luid_key_from_name(name) else {
            continue;
        };
        let bytes = value.round() as u64;
        let total = totals.entry(luid).or_insert(0);
        *total = total.saturating_add(bytes);
    }

    let mut memories: Vec<(LuidKey, u64)> = totals.into_iter().collect();
    // Fixed-width lowercase hex formatting preserves numeric LUID order.
    memories.sort_unstable_by_key(|(luid, _)| *luid);
    memories
        .into_iter()
        .map(|(luid, dedicated_bytes)| GpuAdapterMemory {
            luid_key: format_luid_key(luid),
            dedicated_bytes,
        })
        .collect()
}

#[cfg(any(windows, test))]
fn cpu_power_watts(samples: &[(String, f64)]) -> Option<f32> {
    let mut package_mw = 0.0f64;
    let mut has_package = false;
    let mut total_mw: Option<f64> = None;

    for (name, value) in samples {
        if !value.is_finite() || *value <= 0.0 {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let mut parts = lower.split('_');
        let package_instance = lower == "pkg"
            || lower.ends_with("_pkg")
            || match (parts.next(), parts.next(), parts.next()) {
                (Some(first), None, _) if first.starts_with("package") => true,
                (Some(first), Some(second), None) if first.starts_with("package") => {
                    second.chars().all(|character| character.is_ascii_digit())
                }
                _ => false,
            };
        if package_instance {
            package_mw += *value;
            has_package = true;
        } else if lower == "_total" && total_mw.is_none() {
            total_mw = Some(*value);
        }
    }

    let milliwatts = if has_package { package_mw } else { total_mw? };
    let watts = milliwatts / MILLIWATTS_PER_WATT;
    if watts.is_finite() && (MIN_CPU_POWER_WATTS..=MAX_CPU_POWER_WATTS).contains(&watts) {
        Some(watts as f32)
    } else {
        None
    }
}

#[cfg(any(windows, test))]
fn thermal_zone_celsius(samples: &[(String, f64)]) -> Option<f32> {
    let mut hottest: Option<f32> = None;
    for (_, kelvin) in samples {
        if !kelvin.is_finite() {
            continue;
        }
        let celsius = *kelvin - KELVIN_OFFSET;
        if !celsius.is_finite()
            || !(MIN_THERMAL_ZONE_CELSIUS..=MAX_THERMAL_ZONE_CELSIUS).contains(&celsius)
        {
            continue;
        }
        let celsius = celsius as f32;
        if hottest.is_none_or(|current| celsius > current) {
            hottest = Some(celsius);
        }
    }
    hottest
}

#[cfg(any(windows, test))]
fn valid_frequency_mhz(value: f32) -> bool {
    value.is_finite() && value > 0.0 && value <= MAX_CPU_FREQUENCY_MHZ
}

#[cfg(any(windows, test))]
fn effective_frequency_mhz(base_mhz: Option<f32>, performance_percent: Option<f32>) -> Option<f32> {
    let base = base_mhz.filter(|value| valid_frequency_mhz(*value))?;
    let percent = match performance_percent {
        Some(value) if value.is_finite() && value > 0.0 => value,
        _ => return Some(base),
    };
    let effective = base * percent / 100.0;
    if valid_frequency_mhz(effective) {
        Some(effective)
    } else {
        Some(base)
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::mem::{align_of, size_of};
    use windows_sys::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT_COUNTERVALUE,
        PDH_FMT_COUNTERVALUE_ITEM_W,
    };

    const PDH_SUCCESS: u32 = 0;
    const PDH_MORE_DATA: u32 = 0x8000_07D2;
    const PDH_CSTATUS_VALID_DATA: u32 = 0;
    const PDH_CSTATUS_NEW_DATA: u32 = 1;
    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
    const PDH_FMT_NOCAP100: u32 = 0x0000_8000;
    const PDH_FMT_FLAGS: u32 = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100;

    fn wide_path(path: &str) -> Vec<u16> {
        path.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_query(path: &str) -> Option<(isize, isize)> {
        let mut query: isize = 0;
        // SAFETY: `query` is a valid out-pointer; a null data source selects the live machine.
        let status = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) };
        if status != PDH_SUCCESS || query == 0 {
            return None;
        }

        let path_wide = wide_path(path);
        let mut counter: isize = 0;
        // SAFETY: `query` is a live PDH query handle; `path_wide` is a NUL-terminated
        // UTF-16 counter path kept alive for the call; `counter` is a valid out-pointer.
        let status = unsafe { PdhAddEnglishCounterW(query, path_wide.as_ptr(), 0, &mut counter) };
        if status != PDH_SUCCESS || counter == 0 {
            // SAFETY: `query` was opened above and is owned by this function.
            unsafe { PdhCloseQuery(query) };
            return None;
        }
        Some((query, counter))
    }

    fn add_counter(query: isize, path: &str) -> Option<isize> {
        let path_wide = wide_path(path);
        let mut counter: isize = 0;
        // SAFETY: `query` is a live PDH query handle; `path_wide` is a NUL-terminated
        // UTF-16 counter path kept alive for the call; `counter` is a valid out-pointer.
        let status = unsafe { PdhAddEnglishCounterW(query, path_wide.as_ptr(), 0, &mut counter) };
        if status != PDH_SUCCESS || counter == 0 {
            return None;
        }
        Some(counter)
    }

    fn read_counter_value(counter: isize) -> Option<f32> {
        let mut value: PDH_FMT_COUNTERVALUE = unsafe {
            // SAFETY: `PDH_FMT_COUNTERVALUE` is a plain C struct of integers and a union
            // whose all-zero bit pattern is valid.
            std::mem::zeroed()
        };
        let mut counter_type: u32 = 0;
        // SAFETY: `counter` is a live counter handle belonging to an open query; `value`
        // and `counter_type` are valid out-pointers; PDH writes the requested double format.
        let status = unsafe {
            PdhGetFormattedCounterValue(counter, PDH_FMT_FLAGS, &mut counter_type, &mut value)
        };
        if status != PDH_SUCCESS {
            return None;
        }
        if value.CStatus != PDH_CSTATUS_VALID_DATA && value.CStatus != PDH_CSTATUS_NEW_DATA {
            return None;
        }
        // SAFETY: the counter was formatted with `PDH_FMT_DOUBLE`, so `doubleValue` is active.
        let result = unsafe { value.Anonymous.doubleValue };
        if !result.is_finite() {
            return None;
        }
        let result = result as f32;
        result.is_finite().then_some(result)
    }

    pub(super) fn read_wide_name(
        ptr: *const u16,
        buffer_start: usize,
        buffer_end: usize,
    ) -> Option<String> {
        let address = ptr as usize;
        if ptr.is_null()
            || address < buffer_start
            || address >= buffer_end
            || !address.is_multiple_of(std::mem::align_of::<u16>())
        {
            return None;
        }
        let max_units = ((buffer_end - address) / 2).min(MAX_INSTANCE_NAME_CODE_UNITS);
        let mut len = 0usize;
        // SAFETY: The pointer lies inside the PDH item buffer, so at most
        // `max_units` UTF-16 units stay inside the same allocation; scanning
        // stops at the NUL terminator.
        while len < max_units {
            if unsafe { *ptr.add(len) } == 0 {
                break;
            }
            len += 1;
        }
        if len == max_units {
            return None;
        }
        // SAFETY: The loop verified `len` readable, initialized UTF-16 units
        // before the terminator within the same buffer allocation.
        let units = unsafe { std::slice::from_raw_parts(ptr, len) };
        Some(String::from_utf16_lossy(units))
    }

    fn read_counter_instances(counter: isize, buffer: &mut Vec<u64>) -> Option<Vec<(String, f64)>> {
        const MAX_QUERY_ATTEMPTS: u8 = 3;
        let item_size = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if item_size == 0 || align_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() > align_of::<u64>() {
            return None;
        }

        for _ in 0..MAX_QUERY_ATTEMPTS {
            let mut byte_size: u32 = 0;
            let mut item_count: u32 = 0;
            // SAFETY: `counter` is a live counter handle; size/count are valid out-pointers;
            // a null item buffer requests the required buffer size.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_FLAGS,
                    &mut byte_size,
                    &mut item_count,
                    std::ptr::null_mut(),
                )
            };
            if status == PDH_SUCCESS && (byte_size == 0 || item_count == 0) {
                return Some(Vec::new());
            }
            if status != PDH_MORE_DATA || byte_size == 0 || item_count == 0 {
                return None;
            }

            let required_bytes = byte_size as usize;
            if required_bytes > MAX_COUNTER_BUFFER_BYTES {
                return None;
            }

            let u64_size = size_of::<u64>();
            let element_count = required_bytes.div_ceil(u64_size);
            let capacity_bytes = element_count.checked_mul(u64_size)?;
            if capacity_bytes > MAX_COUNTER_BUFFER_BYTES {
                return None;
            }
            let capacity_items = capacity_bytes / item_size;
            if capacity_items == 0 || item_count as usize > capacity_items {
                return None;
            }

            if buffer.len() < element_count {
                buffer.resize(element_count, 0);
            }
            let mut returned_bytes = byte_size;
            let mut returned_items = item_count;
            // SAFETY: `buffer` is 8-byte aligned, at least `align_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()`,
            // and holds at least `capacity_bytes` writable bytes; PDH writes at most
            // `capacity_items` formatted items into the buffer.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_FLAGS,
                    &mut returned_bytes,
                    &mut returned_items,
                    buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W,
                )
            };
            if status == PDH_MORE_DATA {
                // The instance set changed between the size and data queries; retry.
                continue;
            }
            if status != PDH_SUCCESS {
                return None;
            }
            if returned_bytes as usize > capacity_bytes {
                return None;
            }
            let count = (returned_items as usize)
                .min(capacity_items)
                .min(returned_bytes as usize / item_size);
            if count == 0 {
                return Some(Vec::new());
            }

            // SAFETY: `buffer` holds at least `capacity_items` slots of
            // `PDH_FMT_COUNTERVALUE_ITEM_W` written by PDH, and `count` is bounded by
            // `capacity_items` and the reported buffer size.
            let items = unsafe {
                std::slice::from_raw_parts(
                    buffer.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,
                    count,
                )
            };
            let buffer_start = buffer.as_ptr() as usize;
            let buffer_end = buffer_start + returned_bytes as usize;

            let mut samples = Vec::with_capacity(count);
            for item in items {
                if item.FmtValue.CStatus != PDH_CSTATUS_VALID_DATA
                    && item.FmtValue.CStatus != PDH_CSTATUS_NEW_DATA
                {
                    continue;
                }
                // SAFETY: the array was requested with `PDH_FMT_DOUBLE`, so `doubleValue` is active.
                let value = unsafe { item.FmtValue.Anonymous.doubleValue };
                if !value.is_finite() {
                    continue;
                }
                let Some(name) = read_wide_name(item.szName, buffer_start, buffer_end) else {
                    continue;
                };
                samples.push((name, value));
            }
            return Some(samples);
        }
        None
    }

    /// Both rates share a query so they describe the same physical I/O interval.
    pub struct DiskSampler {
        query: isize,
        read: isize,
        write: isize,
        primed: bool,
    }

    impl DiskSampler {
        pub fn new() -> Option<Self> {
            let (query, read) = open_query(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec")?;
            // Take ownership before adding the second counter so Drop also
            // releases the first counter on partial initialization failure.
            let mut sampler = Self {
                query,
                read,
                write: 0,
                primed: false,
            };
            sampler.write = add_counter(query, r"\PhysicalDisk(_Total)\Disk Write Bytes/sec")?;
            Some(sampler)
        }

        pub fn is_primed(&self) -> bool {
            self.primed
        }

        pub fn sample(&mut self) -> Option<(f32, f32)> {
            // SAFETY: the sampler owns the query and both counters until Drop.
            if unsafe { PdhCollectQueryData(self.query) } != PDH_SUCCESS {
                return None;
            }
            if !self.primed {
                self.primed = true;
                return None;
            }
            let read = read_counter_value(self.read)?;
            let write = read_counter_value(self.write)?;
            const MIB: f32 = 1024.0 * 1024.0;
            (read >= 0.0 && write >= 0.0).then_some((read / MIB, write / MIB))
        }
    }

    impl Drop for DiskSampler {
        fn drop(&mut self) {
            // SAFETY: each successful open_query gives us one owned query.
            unsafe { PdhCloseQuery(self.query) };
        }
    }

    pub struct GpuUsageSampler {
        query: isize,
        counter: isize,
        primed: bool,
        buffer: Vec<u64>,
    }

    impl GpuUsageSampler {
        /// Open a PDH query for `\GPU Engine(*)\Utilization Percentage`.
        /// Returns None when PDH or the GPU Engine counter set is unavailable.
        pub fn new() -> Option<Self> {
            let (query, counter) = open_query(GPU_ENGINE_COUNTER_PATH)?;
            Some(Self {
                query,
                counter,
                primed: false,
                buffer: Vec::new(),
            })
        }

        /// Whether a successful collect has primed the rate counter.
        pub fn is_primed(&self) -> bool {
            self.primed
        }

        /// Collect one PDH sample. The first call primes the rate counter and
        /// returns None; later calls return one entry per adapter (sum across
        /// PID instances per engine, clamp each engine sum to 100, adapter value
        /// is the busiest engine). Returns `Some(vec![])` when no instances parse.
        pub fn sample(&mut self) -> Option<Vec<GpuAdapterUsage>> {
            // SAFETY: `self.query` is a live query handle owned by this sampler.
            let status = unsafe { PdhCollectQueryData(self.query) };
            if status != PDH_SUCCESS {
                return None;
            }
            if !self.primed {
                self.primed = true;
                return None;
            }
            let samples = read_counter_instances(self.counter, &mut self.buffer)?;
            Some(aggregate_gpu_utilization(
                samples.iter().map(|(name, value)| (name.as_str(), *value)),
            ))
        }
    }

    impl Drop for GpuUsageSampler {
        fn drop(&mut self) {
            if self.query != 0 {
                // SAFETY: `self.query` is a live query handle closed exactly once here.
                unsafe { PdhCloseQuery(self.query) };
            }
        }
    }

    pub struct GpuMemorySampler {
        query: isize,
        counter: isize,
        buffer: Vec<u64>,
    }

    impl GpuMemorySampler {
        /// Open a PDH query for `\GPU Adapter Memory(*)\Dedicated Usage`.
        /// Returns None when PDH or the counter is unavailable.
        pub fn new() -> Option<Self> {
            let (query, counter) = open_query(GPU_ADAPTER_MEMORY_COUNTER_PATH)?;
            Some(Self {
                query,
                counter,
                buffer: Vec::new(),
            })
        }

        /// Gauge counters are readable on the first sample and never prime.
        pub fn is_primed(&self) -> bool {
            true
        }

        /// Collect one gauge sample; sums dedicated bytes per adapter LUID
        /// (saturating) and returns `Some(vec![])` when no instances parse.
        pub fn sample(&mut self) -> Option<Vec<GpuAdapterMemory>> {
            // SAFETY: `self.query` is a live query handle owned by this sampler.
            let status = unsafe { PdhCollectQueryData(self.query) };
            if status != PDH_SUCCESS {
                return None;
            }
            let samples = read_counter_instances(self.counter, &mut self.buffer)?;
            Some(aggregate_gpu_memory(
                samples.iter().map(|(name, value)| (name.as_str(), *value)),
            ))
        }
    }

    impl Drop for GpuMemorySampler {
        fn drop(&mut self) {
            if self.query != 0 {
                // SAFETY: `self.query` is a live query handle closed exactly once here.
                unsafe { PdhCloseQuery(self.query) };
            }
        }
    }

    pub struct CpuPowerSampler {
        query: isize,
        counter: isize,
        buffer: Vec<u64>,
    }

    impl CpuPowerSampler {
        /// Open a PDH query for `\Energy Meter(*)\Power` (milliwatts).
        /// Returns None when PDH or the counter is unavailable.
        pub fn new() -> Option<Self> {
            let (query, counter) = open_query(CPU_POWER_COUNTER_PATH)?;
            Some(Self {
                query,
                counter,
                buffer: Vec::new(),
            })
        }

        /// Gauge counters are readable on the first sample and never prime.
        pub fn is_primed(&self) -> bool {
            true
        }

        /// Collect one gauge sample and return summed package power in watts.
        pub fn sample(&mut self) -> Option<f32> {
            // SAFETY: `self.query` is a live query handle owned by this sampler.
            let status = unsafe { PdhCollectQueryData(self.query) };
            if status != PDH_SUCCESS {
                return None;
            }
            let samples = read_counter_instances(self.counter, &mut self.buffer)?;
            cpu_power_watts(&samples)
        }
    }

    impl Drop for CpuPowerSampler {
        fn drop(&mut self) {
            if self.query != 0 {
                // SAFETY: `self.query` is a live query handle closed exactly once here.
                unsafe { PdhCloseQuery(self.query) };
            }
        }
    }

    pub struct ThermalZoneSampler {
        query: isize,
        counter: isize,
        buffer: Vec<u64>,
    }

    impl ThermalZoneSampler {
        /// Open a PDH query for `\Thermal Zone Information(*)\Temperature` (Kelvin).
        /// Returns None when PDH or the counter is unavailable.
        pub fn new() -> Option<Self> {
            let (query, counter) = open_query(THERMAL_ZONE_COUNTER_PATH)?;
            Some(Self {
                query,
                counter,
                buffer: Vec::new(),
            })
        }

        /// Gauge counters are readable on the first sample and never prime.
        pub fn is_primed(&self) -> bool {
            true
        }

        /// Collect one gauge sample and return the hottest valid zone in Celsius.
        pub fn sample(&mut self) -> Option<f32> {
            // SAFETY: `self.query` is a live query handle owned by this sampler.
            let status = unsafe { PdhCollectQueryData(self.query) };
            if status != PDH_SUCCESS {
                return None;
            }
            let samples = read_counter_instances(self.counter, &mut self.buffer)?;
            thermal_zone_celsius(&samples)
        }
    }

    impl Drop for ThermalZoneSampler {
        fn drop(&mut self) {
            if self.query != 0 {
                // SAFETY: `self.query` is a live query handle closed exactly once here.
                unsafe { PdhCloseQuery(self.query) };
            }
        }
    }

    pub struct CpuFrequencySampler {
        query: isize,
        frequency_counter: isize,
        performance_counter: isize,
        primed: bool,
    }

    impl CpuFrequencySampler {
        /// Open a PDH query for `\Processor Information(_Total)\Processor Frequency`
        /// and `\Processor Information(_Total)\% Processor Performance`.
        /// Returns None when PDH or the base frequency counter is unavailable.
        pub fn new() -> Option<Self> {
            let (query, frequency_counter) = open_query(CPU_FREQUENCY_COUNTER_PATH)?;
            let performance_counter = add_counter(query, CPU_PERFORMANCE_COUNTER_PATH).unwrap_or(0);
            Some(Self {
                query,
                frequency_counter,
                performance_counter,
                primed: false,
            })
        }

        /// Whether a successful collect has primed the rate counters.
        pub fn is_primed(&self) -> bool {
            self.primed
        }

        /// Collect one sample. The first call primes the rate counters and returns
        /// None; later calls return effective current frequency in MHz, falling
        /// back to the base frequency when the performance counter is invalid.
        pub fn sample(&mut self) -> Option<f32> {
            // SAFETY: `self.query` is a live query handle owned by this sampler.
            let status = unsafe { PdhCollectQueryData(self.query) };
            if status != PDH_SUCCESS {
                return None;
            }
            if !self.primed {
                self.primed = true;
                return None;
            }

            let base = read_counter_value(self.frequency_counter);
            let performance = if self.performance_counter != 0 {
                read_counter_value(self.performance_counter)
            } else {
                None
            };
            effective_frequency_mhz(base, performance)
        }
    }

    impl Drop for CpuFrequencySampler {
        fn drop(&mut self) {
            if self.query != 0 {
                // SAFETY: `self.query` is a live query handle closed exactly once here.
                unsafe { PdhCloseQuery(self.query) };
            }
        }
    }
}

#[cfg(windows)]
pub use platform::{
    CpuFrequencySampler, CpuPowerSampler, DiskSampler, GpuMemorySampler, GpuUsageSampler,
    ThermalZoneSampler,
};

#[cfg(not(windows))]
pub struct GpuUsageSampler;

#[cfg(not(windows))]
impl GpuUsageSampler {
    /// Unsupported outside Windows; always returns None.
    pub fn new() -> Option<Self> {
        None
    }

    /// Unsupported outside Windows; no sampler is ever constructed.
    pub fn is_primed(&self) -> bool {
        false
    }

    /// Unsupported outside Windows; always returns None.
    pub fn sample(&mut self) -> Option<Vec<GpuAdapterUsage>> {
        None
    }
}

#[cfg(not(windows))]
pub struct GpuMemorySampler;

#[cfg(not(windows))]
impl GpuMemorySampler {
    /// Unsupported outside Windows; always returns None.
    pub fn new() -> Option<Self> {
        None
    }

    /// Unsupported outside Windows; no sampler is ever constructed.
    pub fn is_primed(&self) -> bool {
        false
    }

    /// Unsupported outside Windows; always returns None.
    pub fn sample(&mut self) -> Option<Vec<GpuAdapterMemory>> {
        None
    }
}

#[cfg(not(windows))]
pub struct CpuPowerSampler;

#[cfg(not(windows))]
impl CpuPowerSampler {
    /// Unsupported outside Windows; always returns None.
    pub fn new() -> Option<Self> {
        None
    }

    /// Unsupported outside Windows; no sampler is ever constructed.
    pub fn is_primed(&self) -> bool {
        false
    }

    /// Unsupported outside Windows; always returns None.
    pub fn sample(&mut self) -> Option<f32> {
        None
    }
}

#[cfg(not(windows))]
pub struct ThermalZoneSampler;

#[cfg(not(windows))]
impl ThermalZoneSampler {
    /// Unsupported outside Windows; always returns None.
    pub fn new() -> Option<Self> {
        None
    }

    /// Unsupported outside Windows; no sampler is ever constructed.
    pub fn is_primed(&self) -> bool {
        false
    }

    /// Unsupported outside Windows; always returns None.
    pub fn sample(&mut self) -> Option<f32> {
        None
    }
}

#[cfg(not(windows))]
pub struct CpuFrequencySampler;

#[cfg(not(windows))]
impl CpuFrequencySampler {
    /// Unsupported outside Windows; always returns None.
    pub fn new() -> Option<Self> {
        None
    }

    /// Unsupported outside Windows; no sampler is ever constructed.
    pub fn is_primed(&self) -> bool {
        false
    }

    /// Unsupported outside Windows; always returns None.
    pub fn sample(&mut self) -> Option<f32> {
        None
    }
}

#[cfg(test)]
mod tests;
