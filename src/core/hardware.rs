use crate::monitor::gpu_adapters;
use serde::Serialize;

#[cfg(windows)]
const DISPLAY_CLASS_KEY: &str =
    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
#[cfg(windows)]
const MAX_REGISTRY_SUBKEYS: u32 = 4096;
#[cfg(windows)]
const MAX_REGISTRY_VALUE_BYTES: usize = 64 * 1024;

/// Detected hardware GPU summary shown in the UI and diagnostics reports.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct HardwareGpu {
    pub name: String,
    pub vendor_id: u32,
    pub dedicated_vram_mb: u64,
    pub driver_version: String,
    pub driver_date: String,
    pub is_primary: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct DisplayDriverRecord {
    description: String,
    version: String,
    date: String,
}

/// Enumerate all hardware GPU adapters and enrich them with display-driver
/// registry metadata when available.
pub fn enumerate_hardware_gpus() -> Vec<HardwareGpu> {
    let adapters = gpu_adapters::enumerate_gpu_adapters();
    build_hardware_gpus(&adapters, &read_display_driver_records())
}

fn build_hardware_gpus(
    adapters: &[gpu_adapters::GpuAdapterInfo],
    records: &[DisplayDriverRecord],
) -> Vec<HardwareGpu> {
    let primary_key =
        gpu_adapters::select_primary_adapter(adapters).map(|adapter| adapter.luid_key.as_str());
    let mut gpus: Vec<HardwareGpu> = Vec::new();
    for adapter in adapters {
        let (driver_version, driver_date) = records
            .iter()
            .find(|record| names_match(&record.description, &adapter.name))
            .map(|record| (record.version.clone(), record.date.clone()))
            .unwrap_or_default();
        let gpu = HardwareGpu {
            name: adapter.name.clone(),
            vendor_id: adapter.vendor_id,
            dedicated_vram_mb: adapter.dedicated_video_memory_bytes / (1024 * 1024),
            driver_version,
            driver_date,
            is_primary: primary_key == Some(adapter.luid_key.as_str()),
        };
        // Virtual display mirror drivers can expose the same hardware adapter
        // multiple times; keep one summary entry while preserving the primary mark.
        let duplicate = gpus.iter().position(|existing| {
            existing.name.eq_ignore_ascii_case(&gpu.name)
                && existing.vendor_id == gpu.vendor_id
                && existing.dedicated_vram_mb == gpu.dedicated_vram_mb
        });
        match duplicate {
            Some(index) if gpu.is_primary && !gpus[index].is_primary => gpus[index] = gpu,
            Some(_) => {}
            None => gpus.push(gpu),
        }
    }
    gpus
}

/// Registry display names and DXGI descriptions differ only in case on
/// systems where they match.
fn names_match(left: &str, right: &str) -> bool {
    let left = left.trim();
    !left.is_empty() && left.to_lowercase() == right.trim().to_lowercase()
}

#[cfg(any(windows, test))]
fn decode_reg_sz_bytes(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(not(windows))]
fn read_display_driver_records() -> Vec<DisplayDriverRecord> {
    Vec::new()
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Owns an open registry key handle and closes it on every exit path.
#[cfg(windows)]
struct RegKeyGuard(windows_sys::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        // SAFETY: the guard exclusively owns a live handle returned by
        // `RegOpenKeyExW`, so it is closed exactly once here.
        unsafe {
            windows_sys::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

/// Read a display-driver class subkey's `DriverDesc`, `DriverVersion`, and
/// `DriverDate` values. Missing or unreadable values fall back to empty strings.
#[cfg(windows)]
fn read_display_driver_records() -> Vec<DisplayDriverRecord> {
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_READ,
    };

    const MAX_SUBKEY_NAME_UNITS: usize = 256;

    let class_path = wide(DISPLAY_CLASS_KEY);
    let mut root: HKEY = std::ptr::null_mut();
    // SAFETY: `class_path` is NUL-terminated UTF-16 and outlives the call;
    // `root` is a valid out-pointer and the key is closed by `RegKeyGuard`.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            class_path.as_ptr(),
            0,
            KEY_READ,
            &mut root,
        )
    };
    if opened != ERROR_SUCCESS {
        return Vec::new();
    }
    let root = RegKeyGuard(root);

    let mut records = Vec::new();
    let mut index = 0u32;
    while index < MAX_REGISTRY_SUBKEYS {
        let mut name = vec![0u16; MAX_SUBKEY_NAME_UNITS];
        let mut name_len = name.len() as u32;
        // SAFETY: `root` is an open key with read access; `name` is writable
        // with capacity `name_len`, and all optional out-pointers are null.
        let status = unsafe {
            RegEnumKeyExW(
                root.0,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        index += 1;
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status != ERROR_SUCCESS {
            continue;
        }

        let name_len = (name_len as usize).min(name.len());
        let subkey_path = wide(&String::from_utf16_lossy(&name[..name_len]));
        let mut child: HKEY = std::ptr::null_mut();
        // SAFETY: `root.0` is an open key and `subkey_path` is NUL-terminated
        // UTF-16 that outlives the call; `child` is a valid out-pointer and is
        // closed by its guard.
        let status =
            unsafe { RegOpenKeyExW(root.0, subkey_path.as_ptr(), 0, KEY_QUERY_VALUE, &mut child) };
        if status != ERROR_SUCCESS {
            continue;
        }
        let child = RegKeyGuard(child);

        let description = read_reg_sz_value(child.0, &wide("DriverDesc"));
        if description.is_empty() {
            continue;
        }
        records.push(DisplayDriverRecord {
            version: read_reg_sz_value(child.0, &wide("DriverVersion")),
            date: read_reg_sz_value(child.0, &wide("DriverDate")),
            description,
        });
    }
    records
}

/// Read a REG_SZ value, returning an empty string for missing, non-string, or
/// unreadable values.
#[cfg(windows)]
fn read_reg_sz_value(key: windows_sys::Win32::System::Registry::HKEY, name: &[u16]) -> String {
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{RegQueryValueExW, REG_SZ};

    let mut value_type = 0u32;
    let mut required = 0u32;
    // SAFETY: `key` is an open key, `name` is NUL-terminated UTF-16, and a null
    // data pointer requests only the value type and required byte length.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut required,
        )
    };
    if (status != ERROR_SUCCESS && status != ERROR_MORE_DATA)
        || value_type != REG_SZ
        || required == 0
        || required as usize > MAX_REGISTRY_VALUE_BYTES
    {
        return String::new();
    }

    let mut buffer = vec![0u8; required as usize + 2];
    let mut written = buffer.len() as u32;
    let mut value_type = 0u32;
    // SAFETY: `buffer` is writable for `written` bytes and `key`/`name` remain
    // valid for the duration of the call; the API writes at most that many bytes.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            buffer.as_mut_ptr(),
            &mut written,
        )
    };
    if status != ERROR_SUCCESS || value_type != REG_SZ {
        return String::new();
    }
    let written = (written as usize).min(buffer.len());
    decode_reg_sz_bytes(&buffer[..written])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::gpu_adapters::GpuAdapterInfo;

    fn adapter(luid_key: &str, name: &str, megabytes: u64, vendor_id: u32) -> GpuAdapterInfo {
        GpuAdapterInfo {
            luid_key: luid_key.to_string(),
            name: name.to_string(),
            dedicated_video_memory_bytes: megabytes * 1024 * 1024,
            vendor_id,
        }
    }

    fn record(description: &str, version: &str, date: &str) -> DisplayDriverRecord {
        DisplayDriverRecord {
            description: description.to_string(),
            version: version.to_string(),
            date: date.to_string(),
        }
    }

    fn reg_sz_bytes(value: &str, trailing_garbage: &[u8]) -> Vec<u8> {
        let mut bytes: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(trailing_garbage);
        bytes
    }

    #[test]
    fn decodes_reg_sz_utf16_le_up_to_nul_terminator() {
        assert_eq!(
            decode_reg_sz_bytes(&reg_sz_bytes("NVIDIA GeForce RTX 3060", &[0x41, 0x00])),
            "NVIDIA GeForce RTX 3060"
        );
        assert_eq!(decode_reg_sz_bytes(&reg_sz_bytes("", &[])), "");
        assert_eq!(decode_reg_sz_bytes(&[]), "");
        // Odd trailing bytes are ignored.
        assert_eq!(decode_reg_sz_bytes(&[0x41, 0x00, 0xFF]), "A");
        assert_eq!(decode_reg_sz_bytes(&reg_sz_bytes("显卡", &[])), "显卡");
    }

    #[test]
    fn names_match_ignores_case_and_surrounding_whitespace() {
        assert!(names_match(
            "NVIDIA GeForce RTX 3060",
            "  nvidia geforce rtx 3060 "
        ));
        assert!(names_match(
            "Intel(R) UHD Graphics",
            "intel(r) uhd graphics"
        ));
        assert!(!names_match(
            "NVIDIA GeForce RTX 3060",
            "NVIDIA GeForce RTX 3070"
        ));
        assert!(!names_match("", ""));
        assert!(!names_match("   ", "   "));
    }

    #[test]
    fn build_hardware_gpus_marks_primary_and_fills_registry_driver() {
        let adapters = [
            adapter("00000000-00000001", "Intel(R) UHD Graphics", 128, 0x8086),
            adapter("00000000-00000002", "NVIDIA GeForce RTX 3060", 8192, 0x10DE),
            adapter("00000000-00000003", "AMD Radeon(TM) Graphics", 512, 0x1002),
        ];
        let records = [
            record("intel(r) uhd graphics", "27.20.100.9316", "5-6-2021"),
            record("NVIDIA GeForce RTX 3060", "31.0.15.3699", "10-12-2023"),
        ];

        let gpus = build_hardware_gpus(&adapters, &records);
        assert_eq!(gpus.len(), 3);
        assert_eq!(gpus[0].name, "Intel(R) UHD Graphics");
        assert_eq!(gpus[0].dedicated_vram_mb, 128);
        assert_eq!(gpus[0].driver_version, "27.20.100.9316");
        assert_eq!(gpus[0].driver_date, "5-6-2021");
        assert!(!gpus[0].is_primary);

        assert_eq!(gpus[1].vendor_id, 0x10DE);
        assert_eq!(gpus[1].dedicated_vram_mb, 8192);
        assert_eq!(gpus[1].driver_version, "31.0.15.3699");
        assert_eq!(gpus[1].driver_date, "10-12-2023");
        assert!(gpus[1].is_primary);

        // Unmatched adapters keep empty driver metadata.
        assert!(gpus[2].driver_version.is_empty());
        assert!(gpus[2].driver_date.is_empty());
        assert!(!gpus[2].is_primary);
    }

    #[test]
    fn build_hardware_gpus_deduplicates_mirror_adapters_and_keeps_primary() {
        let adapters = [
            adapter("00000000-00000001", "Intel(R) UHD Graphics", 128, 0x8086),
            adapter("00000000-00000002", "NVIDIA GeForce RTX 3060", 8192, 0x10DE),
            adapter("00000000-00000003", "Intel(R) UHD Graphics", 128, 0x8086),
            adapter("00000000-00000004", "Intel(R) UHD Graphics", 128, 0x8086),
        ];
        let gpus = build_hardware_gpus(&adapters, &[]);
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].name, "Intel(R) UHD Graphics");
        assert!(!gpus[0].is_primary);
        assert_eq!(gpus[1].name, "NVIDIA GeForce RTX 3060");
        assert!(gpus[1].is_primary);
    }

    #[test]
    fn build_hardware_gpus_handles_empty_and_zero_memory_adapters() {
        assert!(build_hardware_gpus(&[], &[]).is_empty());

        let adapters = [
            adapter("00000000-00000001", "Adapter A", 0, 0x8086),
            adapter("00000000-00000002", "Adapter B", 0, 0x8086),
        ];
        let gpus = build_hardware_gpus(&adapters, &[]);
        assert_eq!(gpus.len(), 2);
        // Primary selection falls back to the first adapter when VRAM ties at zero.
        assert!(gpus[0].is_primary);
        assert!(!gpus[1].is_primary);
        assert_eq!(gpus[0].dedicated_vram_mb, 0);
        assert!(gpus[0].driver_version.is_empty());
    }
}
