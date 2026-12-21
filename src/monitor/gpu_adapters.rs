/// Hardware GPU adapter description shared with PDH instance keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuAdapterInfo {
    /// Canonical adapter key shared with PDH instances: "{high:08x}-{low:08x}" lowercase.
    pub luid_key: String,
    pub name: String,
    pub dedicated_video_memory_bytes: u64,
    pub vendor_id: u32,
}

/// Decode a fixed-size UTF-16 adapter description up to its NUL terminator.
#[cfg(any(windows, test))]
fn utf16_name(units: &[u16]) -> String {
    let len = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..len])
}

/// Enumerate hardware DXGI adapters (skip DXGI_ADAPTER_FLAG_SOFTWARE). Empty if DXGI fails.
#[cfg(windows)]
pub fn enumerate_gpu_adapters() -> Vec<GpuAdapterInfo> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };

    let mut adapters = Vec::new();
    // SAFETY: `CreateDXGIFactory1` takes no pointers and returns an owned COM interface on success.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return adapters;
    };

    const MAX_DXGI_ADAPTERS: u32 = 64;
    for index in 0..MAX_DXGI_ADAPTERS {
        // SAFETY: `factory` is a live interface; `EnumAdapters1` returns an error at the end of
        // the adapter list and does not dereference any caller pointer.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };

        let mut desc = DXGI_ADAPTER_DESC1::default();
        // SAFETY: `adapter` is a live interface and `desc` is a valid out-pointer for one
        // `DXGI_ADAPTER_DESC1` value.
        if unsafe { adapter.GetDesc1(&mut desc) }.is_err() {
            continue;
        }
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let luid_key = format!(
            "{:08x}-{:08x}",
            desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
        );
        adapters.push(GpuAdapterInfo {
            luid_key,
            name: utf16_name(&desc.Description),
            dedicated_video_memory_bytes: desc.DedicatedVideoMemory as u64,
            vendor_id: desc.VendorId,
        });
    }
    adapters
}

/// Unsupported outside Windows; always returns an empty list.
#[cfg(not(windows))]
pub fn enumerate_gpu_adapters() -> Vec<GpuAdapterInfo> {
    Vec::new()
}

/// Prefer the hardware adapter with the largest dedicated VRAM (the discrete GPU on hybrid
/// laptops); fall back to the first adapter.
pub fn select_primary_adapter(adapters: &[GpuAdapterInfo]) -> Option<&GpuAdapterInfo> {
    let mut best: Option<&GpuAdapterInfo> = None;
    for adapter in adapters {
        match best {
            Some(current)
                if adapter.dedicated_video_memory_bytes <= current.dedicated_video_memory_bytes => {
            }
            _ => best = Some(adapter),
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(luid_key: &str, memory: u64) -> GpuAdapterInfo {
        GpuAdapterInfo {
            luid_key: luid_key.to_string(),
            name: format!("adapter {luid_key}"),
            dedicated_video_memory_bytes: memory,
            vendor_id: 0x10DE,
        }
    }

    #[test]
    fn selects_adapter_with_largest_dedicated_memory() {
        let adapters = [
            adapter("00000000-00000001", 512),
            adapter("00000000-00000002", 8192),
            adapter("00000000-00000003", 1024),
        ];
        assert_eq!(
            select_primary_adapter(&adapters).map(|item| item.luid_key.as_str()),
            Some("00000000-00000002")
        );
    }

    #[test]
    fn falls_back_to_first_adapter_when_all_memories_are_zero() {
        let adapters = [
            adapter("00000000-00000001", 0),
            adapter("00000000-00000002", 0),
        ];
        assert_eq!(
            select_primary_adapter(&adapters).map(|item| item.luid_key.as_str()),
            Some("00000000-00000001")
        );
    }

    #[test]
    fn empty_adapter_list_selects_none() {
        assert!(select_primary_adapter(&[]).is_none());
    }

    #[test]
    fn utf16_name_stops_at_nul_terminator() {
        let mut units = [0u16; 128];
        for (index, unit) in "NVIDIA Test".encode_utf16().enumerate() {
            units[index] = unit;
        }
        assert_eq!(utf16_name(&units), "NVIDIA Test");
        assert_eq!(utf16_name(&[]), "");
        assert_eq!(utf16_name(&[0x41, 0, 0x42]), "A");
    }

    #[test]
    fn utf16_name_replaces_unpaired_surrogates() {
        let units = [0x0061, 0xD800, 0];
        assert_eq!(utf16_name(&units), "a\u{FFFD}");
    }
}
