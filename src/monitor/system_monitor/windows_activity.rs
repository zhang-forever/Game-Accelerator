use super::{
    counters::DiskSampler, retry_due, sample_with_tracking, FailureTracker, SamplerOutcome,
    SystemStats, INIT_RETRY_INTERVAL, INIT_RETRY_REDUCED_INTERVAL, MAX_SAMPLER_FAILURES,
};
use crate::core::process_manager::normalize_exe_name;
use std::collections::HashSet;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Instant;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

/// One temporary snapshot handle, without opening or retaining process handles.
pub(super) fn process_snapshot() -> Option<(usize, HashSet<String>)> {
    // SAFETY: TH32CS_SNAPPROCESS enumerates the whole system and ignores the PID.
    let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: this successful snapshot is owned here and closed with CloseHandle.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(handle) };
    // SAFETY: PROCESSENTRY32W contains only integer fields and a UTF-16 array.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: the snapshot remains open throughout enumeration, and the output
    // buffer is initialized with the correct size.
    if unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } == 0 {
        return None;
    }
    let mut count = 0;
    let mut names = HashSet::new();
    loop {
        count += 1;
        let units = entry
            .szExeFile
            .split(|unit| *unit == 0)
            .next()
            .unwrap_or_default();
        let name = normalize_exe_name(&String::from_utf16_lossy(units));
        if !name.is_empty() {
            names.insert(name);
        }
        // SAFETY: same valid handle and output buffer as Process32FirstW.
        if unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } == 0 {
            // SAFETY: read this thread's status immediately after enumeration.
            return (unsafe { GetLastError() } == ERROR_NO_MORE_FILES).then_some((count, names));
        }
    }
}

pub(super) struct ActivitySampler {
    disk: Option<DiskSampler>,
    failures: FailureTracker,
    last_failure: Option<Instant>,
}

impl ActivitySampler {
    pub(super) fn new() -> Self {
        Self {
            disk: None,
            failures: FailureTracker::new(MAX_SAMPLER_FAILURES),
            last_failure: None,
        }
    }

    pub(super) fn sample(&mut self, reduced: bool) -> SystemStats {
        let mut next = SystemStats::default();
        if let Some((count, names)) = process_snapshot() {
            next.process_count = count;
            next.running_process_names = names.into();
        }
        let retry_interval = if reduced {
            INIT_RETRY_REDUCED_INTERVAL
        } else {
            INIT_RETRY_INTERVAL
        };
        let now = Instant::now();
        if self.disk.is_none() && retry_due(self.last_failure, now, retry_interval) {
            self.disk = DiskSampler::new();
            if self.disk.is_none() {
                self.last_failure = Some(now);
            }
        }
        match sample_with_tracking(
            &mut self.disk,
            &mut self.failures,
            DiskSampler::sample,
            DiskSampler::is_primed,
        ) {
            SamplerOutcome::Value((read, write)) => {
                next.disk_available = true;
                next.disk_read_mb_s = read;
                next.disk_write_mb_s = write;
            }
            SamplerOutcome::Failed if self.disk.is_none() => self.last_failure = Some(now),
            _ => {}
        }
        next
    }
}
