use crate::core::command;
use crate::core::gpu_preferences;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub struct GpuInfo {
    pub name: String,
    pub temperature: f32,
    pub usage_percent: f32,
    pub memory_used_mb: u64,
    pub memory_total_mb: u64,
    pub driver_version: String,
}

/// Current Windows graphics preference state for a game executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum GpuPreferenceState {
    HighPerformance,
    PowerSaving,
    WindowsDefault,
    Custom,
    UnsupportedType,
}

impl GpuPreferenceState {
    pub fn label(self) -> &'static str {
        match self {
            GpuPreferenceState::HighPerformance => "已设高性能",
            GpuPreferenceState::PowerSaving => "省电",
            GpuPreferenceState::WindowsDefault => "系统默认",
            GpuPreferenceState::Custom => "自定义",
            GpuPreferenceState::UnsupportedType => "暂不支持的值类型",
        }
    }
}

/// Description of the most recent batch GPU preference write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuBatchSummary {
    pub count: usize,
    pub paths: Vec<String>,
}

fn validate_gpu(gpu: GpuInfo) -> Option<GpuInfo> {
    if !gpu.usage_percent.is_finite() || gpu.memory_total_mb == 0 {
        return None;
    }
    Some(gpu)
}

/// Missing or unparsable temperatures are reported as 0.0 instead of
/// discarding the whole GPU reading.
fn parse_temperature(raw: &str) -> f32 {
    match raw.parse::<f32>() {
        Ok(value) if value.is_finite() => value,
        _ => 0.0,
    }
}

fn parse_gpu_info(line: &str) -> Option<GpuInfo> {
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() != 6 || parts[0].is_empty() || parts[5].is_empty() {
        return None;
    }
    validate_gpu(GpuInfo {
        name: parts[0].to_string(),
        temperature: parse_temperature(parts[1]),
        usage_percent: parts[2].parse().ok()?,
        memory_used_mb: parts[3].parse().ok()?,
        memory_total_mb: parts[4].parse().ok()?,
        driver_version: parts[5].to_string(),
    })
}

/// Parse dynamic readings only; static name and driver fields stay empty and
/// are filled from the monitor's cached static values.
fn parse_gpu_metrics(line: &str) -> Option<GpuInfo> {
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return None;
    }
    validate_gpu(GpuInfo {
        name: String::new(),
        temperature: parse_temperature(parts[0]),
        usage_percent: parts[1].parse().ok()?,
        memory_used_mb: parts[2].parse().ok()?,
        memory_total_mb: parts[3].parse().ok()?,
        driver_version: String::new(),
    })
}

/// Unsupported/missing measurements are omitted instead of being reported as 0.
/// Static adapter name and driver fields are queried only when requested.
pub fn get_gpu_info(include_static: bool) -> Vec<GpuInfo> {
    let query = if include_static {
        "--query-gpu=name,temperature.gpu,utilization.gpu,memory.used,memory.total,driver_version"
    } else {
        "--query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.total"
    };
    let output = command::run_hidden("nvidia-smi", &[query, "--format=csv,noheader,nounits"]);
    match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                if include_static {
                    parse_gpu_info(line)
                } else {
                    parse_gpu_metrics(line)
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Graphics preferences use the full executable path as the value name.
pub fn validate_game_exe_path(game_exe: &str) -> Result<PathBuf, String> {
    let trimmed = game_exe.trim();
    let trimmed = trimmed
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or(trimmed);
    let path = Path::new(trimmed);
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    {
        return Err("请选择现有游戏 .exe 文件的完整绝对路径".to_string());
    }
    if !path.is_file() {
        return Err("游戏 EXE 文件不存在，请确认安装路径".to_string());
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("无法确认游戏路径：{error}"))?;
    #[cfg(windows)]
    {
        // Windows Graphics Settings expects ordinary drive/UNC paths, whereas
        // canonicalize returns the extended path prefix.
        let text = canonical.to_string_lossy();
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{unc}")));
        }
        if let Some(drive) = text.strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(drive));
        }
    }
    Ok(canonical)
}

pub fn force_discrete_gpu_for_game(game_exe: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        let store_path = gpu_preferences::backup_path();
        let mut store = gpu_preferences::load_store(&store_path);
        let entry = apply_game_gpu_preference(game_exe, &mut store, &store_path, false)?;
        Ok(format!(
            "已设置「{}」优先使用高性能 GPU，需重新启动游戏生效",
            entry.source_path
        ))
    }
    #[cfg(not(windows))]
    {
        let _ = game_exe;
        Err("仅支持 Windows".to_string())
    }
}

/// Preserve unrelated preference tokens from an existing `REG_SZ` value while
/// forcing `GpuPreference=2` in place (or appending it when absent).
#[cfg(any(windows, test))]
pub(crate) fn merge_high_perf_preference(existing: Option<&str>) -> String {
    const PREFERENCE_TOKEN: &str = "GpuPreference=2";

    let mut tokens = Vec::new();
    let mut replaced = false;
    if let Some(existing) = existing {
        for segment in existing.split(';') {
            let token = segment.trim_matches(|c: char| c.is_whitespace() || c == '\0');
            if token.is_empty() {
                continue;
            }
            let is_gpu_preference = token
                .split_once('=')
                .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("gpupreference"));
            if is_gpu_preference {
                if !replaced {
                    tokens.push(PREFERENCE_TOKEN);
                    replaced = true;
                }
            } else {
                tokens.push(token);
            }
        }
    }
    if !replaced {
        tokens.push(PREFERENCE_TOKEN);
    }
    let mut merged = tokens.join(";");
    merged.push(';');
    merged
}

#[cfg(windows)]
const PREFS_SUBKEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

#[cfg(windows)]
fn wide_string(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Open the graphics preference key for reading and writing, creating it when
/// it does not exist yet.
#[cfg(windows)]
fn open_prefs_key_create() -> Result<RegKeyGuard, String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCreateKeyExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE,
    };

    const REG_OPTION_NON_VOLATILE: u32 = 0;

    let subkey = wide_string(PREFS_SUBKEY);
    let mut key: HKEY = std::ptr::null_mut();
    let mut disposition = 0u32;
    // SAFETY: `subkey` is NUL-terminated UTF-16 and outlives the call,
    // optional pointers are null, and `key` is a valid out-pointer that is
    // closed by `RegKeyGuard` on every exit path.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            std::ptr::null(),
            &mut key,
            &mut disposition,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "无法打开 GPU 首选项注册表项：{}",
            std::io::Error::from_raw_os_error(status as i32)
        ));
    }
    Ok(RegKeyGuard(key))
}

#[cfg(windows)]
fn open_prefs_key_read() -> Result<Option<RegKeyGuard>, String> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
    };

    let subkey = wide_string(PREFS_SUBKEY);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and outlives the call, and
    // `key` is a valid out-pointer. The guard closes the key on every exit.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(format!(
            "无法打开 GPU 首选项注册表项：{}",
            std::io::Error::from_raw_os_error(status as i32)
        ));
    }
    Ok(Some(RegKeyGuard(key)))
}

#[cfg(windows)]
enum RegValueRead {
    Absent,
    String(String),
    UnsupportedType(u32),
}

/// Read an arbitrary registry value for `name`, distinguishing absence from
/// unsupported types instead of overwriting them.
#[cfg(windows)]
fn read_reg_value(
    key: windows_sys::Win32::System::Registry::HKEY,
    name: &[u16],
) -> Result<RegValueRead, String> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{RegQueryValueExW, REG_SZ};

    let mut value_type = 0u32;
    let mut required_bytes = 0u32;
    // SAFETY: `key` is an open key with query access, `name` is NUL-terminated
    // UTF-16, and the null data pointer requests only type and byte length.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut required_bytes,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(RegValueRead::Absent);
    }
    if status != ERROR_SUCCESS {
        return Err(format!(
            "读取现有 GPU 首选项失败：{}",
            std::io::Error::from_raw_os_error(status as i32)
        ));
    }
    if value_type != REG_SZ {
        return Ok(RegValueRead::UnsupportedType(value_type));
    }
    if !required_bytes.is_multiple_of(2) {
        return Err(format!(
            "现有 GPU 首选项字符串长度无效（{} 字节），已停止覆盖",
            required_bytes
        ));
    }
    if required_bytes as usize > MAX_VALUE_DATA_BYTES {
        return Err("现有 GPU 首选项内容过长，已停止覆盖".to_string());
    }
    if required_bytes == 0 {
        return Ok(RegValueRead::String(String::new()));
    }
    let units = (required_bytes as usize).div_ceil(2);
    let mut data = vec![0u16; units];
    let mut written_bytes = required_bytes;
    let mut value_type = 0u32;
    // SAFETY: `data` is a writable buffer of `written_bytes` bytes, `key` is
    // an open key with query access, `name` is NUL-terminated UTF-16, and the
    // remaining out-pointers are valid.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            data.as_mut_ptr().cast::<u8>(),
            &mut written_bytes,
        )
    };
    if status == ERROR_MORE_DATA {
        return Err(format!(
            "读取现有 GPU 首选项失败：缓冲区不足（需要 {} 字节），已停止覆盖",
            written_bytes
        ));
    }
    if status != ERROR_SUCCESS {
        return Err(format!(
            "读取现有 GPU 首选项失败：{}",
            std::io::Error::from_raw_os_error(status as i32)
        ));
    }
    if value_type != REG_SZ {
        return Ok(RegValueRead::UnsupportedType(value_type));
    }
    if !written_bytes.is_multiple_of(2) {
        return Err(format!(
            "读取现有 GPU 首选项失败：返回了无效的字符串长度（{} 字节）",
            written_bytes
        ));
    }
    let written = (written_bytes as usize / 2).min(data.len());
    let len = data[..written]
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(written);
    Ok(RegValueRead::String(String::from_utf16_lossy(&data[..len])))
}

/// Read an existing `REG_SZ` value for `name`. Absent values return `Ok(None)`.
/// Other value types, oversized payloads, and unexpected errors are reported
/// instead of being overwritten silently.
#[cfg(windows)]
fn read_reg_string_value(
    key: windows_sys::Win32::System::Registry::HKEY,
    name: &[u16],
) -> Result<Option<String>, String> {
    match read_reg_value(key, name)? {
        RegValueRead::Absent => Ok(None),
        RegValueRead::String(value) => Ok(Some(value)),
        RegValueRead::UnsupportedType(value_type) => Err(format!(
            "现有 GPU 首选项不是字符串类型（类型 {}），已停止覆盖",
            value_type
        )),
    }
}

#[cfg(windows)]
fn write_reg_sz_value(
    key: windows_sys::Win32::System::Registry::HKEY,
    name: &[u16],
    value: &str,
) -> Result<(), String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegSetValueExW, REG_SZ};

    let data = wide_string(value);
    // SAFETY: `key` is an open key with set access, `name` is NUL-terminated
    // UTF-16, and `data` is a readable UTF-16 buffer passed with its exact
    // byte length as a REG_SZ payload.
    let status = unsafe {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr().cast::<u8>(),
            (data.len() * 2) as u32,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "设置游戏 GPU 首选项失败：{}",
            std::io::Error::from_raw_os_error(status as i32)
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn delete_reg_value(
    key: windows_sys::Win32::System::Registry::HKEY,
    name: &[u16],
) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::RegDeleteValueW;

    // SAFETY: `key` is an open key with set access and `name` is
    // NUL-terminated UTF-16.
    let status = unsafe { RegDeleteValueW(key, name.as_ptr()) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Err(format!(
        "删除游戏 GPU 首选项失败：{}",
        std::io::Error::from_raw_os_error(status as i32)
    ))
}

#[cfg(windows)]
fn read_reg_value_for_name(name: &str) -> Result<RegValueRead, String> {
    let wide_name = wide_string(name);
    let Some(key) = open_prefs_key_read()? else {
        return Ok(RegValueRead::Absent);
    };
    read_reg_value(key.0, &wide_name)
}

/// Normalize a Windows graphics preference value name (a full executable
/// path) for case-insensitive comparison against registry entries.
pub fn normalize_gpu_path(path: &str) -> String {
    let normalized = path
        .trim()
        .trim_matches('"')
        .trim()
        .replace('/', "\\")
        .to_lowercase();
    if let Some(rest) = normalized.strip_prefix(r"\\?\unc\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = normalized.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        normalized
    }
}

#[cfg(any(windows, test))]
fn parse_gpu_preference_values(value: &str) -> Option<Vec<&str>> {
    let mut values = Vec::new();
    for segment in value.split(';') {
        let token = segment.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        if token.is_empty() {
            continue;
        }
        let (key, raw_value) = token.split_once('=')?;
        if key.trim().eq_ignore_ascii_case("gpupreference") {
            values.push(raw_value.trim());
        }
    }
    Some(values)
}

/// Classify a `UserGpuPreferences` REG_SZ string. Absent values and values
/// without a `GpuPreference` token count as the Windows default.
#[cfg(any(windows, test))]
pub fn classify_gpu_preference(value: Option<&str>) -> GpuPreferenceState {
    let Some(value) = value else {
        return GpuPreferenceState::WindowsDefault;
    };
    let Some(values) = parse_gpu_preference_values(value) else {
        return GpuPreferenceState::Custom;
    };
    let Some(first) = values.first().copied() else {
        return GpuPreferenceState::WindowsDefault;
    };
    if values
        .iter()
        .any(|candidate| !candidate.eq_ignore_ascii_case(first))
    {
        return GpuPreferenceState::Custom;
    }
    match first {
        "2" if is_high_perf_preference(value) => GpuPreferenceState::HighPerformance,
        "1" => GpuPreferenceState::PowerSaving,
        "0" => GpuPreferenceState::WindowsDefault,
        _ => GpuPreferenceState::Custom,
    }
}

#[cfg(any(windows, test))]
pub(crate) fn is_high_perf_preference(value: &str) -> bool {
    value.split(';').any(|part| {
        part.trim_matches(|c: char| c.is_whitespace() || c == '\0')
            .eq_ignore_ascii_case("GpuPreference=2")
    })
}

#[cfg(windows)]
fn apply_game_gpu_preference(
    game_exe: &str,
    store: &mut gpu_preferences::GpuPreferenceBackupStore,
    store_path: &Path,
    record_batch: bool,
) -> Result<gpu_preferences::GpuPreferenceBackupEntry, String> {
    let executable_path = validate_game_exe_path(game_exe)?;
    let executable = executable_path
        .to_str()
        .ok_or_else(|| "游戏路径无法编码".to_string())?
        .to_string();
    let key_name = normalize_gpu_path(&executable);
    let wide_name = wide_string(&executable);
    let key = open_prefs_key_create()?;
    let existing = read_reg_string_value(key.0, &wide_name)?;
    let applied = merge_high_perf_preference(existing.as_deref());
    let previous = match store.entry(&key_name) {
        Some(entry) if existing.as_deref() == Some(entry.applied.as_str()) => {
            entry.previous.clone()
        }
        _ => existing,
    };
    let entry = gpu_preferences::GpuPreferenceBackupEntry {
        path: key_name.clone(),
        source_path: executable,
        previous,
        applied: applied.clone(),
    };
    let prior_entry = store.entry(&key_name).cloned();
    let prior_batch_len = store.batch_items.len();
    store.upsert_entry(entry.clone());
    if record_batch {
        store.batch_items.push(entry.clone());
    }
    if let Err(error) = gpu_preferences::save_store(store_path, store) {
        restore_store_entry(store, &key_name, prior_entry);
        if record_batch {
            store.batch_items.truncate(prior_batch_len);
        }
        return Err(format!("保存 GPU 偏好备份失败：{error}，已停止修改"));
    }
    if let Err(error) = write_reg_sz_value(key.0, &wide_name, &applied) {
        restore_store_entry(store, &key_name, prior_entry);
        if record_batch {
            store.batch_items.truncate(prior_batch_len);
        }
        let _ = gpu_preferences::save_store(store_path, store);
        return Err(error);
    }
    Ok(entry)
}

#[cfg(windows)]
fn restore_store_entry(
    store: &mut gpu_preferences::GpuPreferenceBackupStore,
    key_name: &str,
    prior_entry: Option<gpu_preferences::GpuPreferenceBackupEntry>,
) {
    if let Some(entry) = prior_entry {
        store.upsert_entry(entry);
    } else {
        store.remove_entry(key_name);
    }
}

#[cfg(windows)]
fn entry_registry_name(entry: &gpu_preferences::GpuPreferenceBackupEntry) -> &str {
    if entry.source_path.trim().is_empty() {
        &entry.path
    } else {
        &entry.source_path
    }
}

#[cfg(windows)]
fn restore_entry_registry(entry: &gpu_preferences::GpuPreferenceBackupEntry) -> Result<(), String> {
    let wide_name = wide_string(entry_registry_name(entry));
    let key = open_prefs_key_create()?;
    match gpu_preferences::restore_write(entry.previous.as_deref()) {
        gpu_preferences::RestoreWrite::SetValue(value) => {
            write_reg_sz_value(key.0, &wide_name, &value)?;
        }
        gpu_preferences::RestoreWrite::DeleteValue => {
            delete_reg_value(key.0, &wide_name)?;
        }
    }
    let current = read_reg_value(key.0, &wide_name)?;
    let matches_previous = match (&entry.previous, current) {
        (Some(expected), RegValueRead::String(actual)) => actual == *expected,
        (None, RegValueRead::Absent) => true,
        _ => false,
    };
    if !matches_previous {
        return Err("恢复后注册表值与备份的原值不一致".to_string());
    }
    Ok(())
}

#[cfg(windows)]
fn preference_error_label(entry: &gpu_preferences::GpuPreferenceBackupEntry) -> String {
    let path = entry_registry_name(entry);
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_string()
}

#[cfg(windows)]
const MAX_VALUE_NAME_UNITS: usize = 16_384;
#[cfg(windows)]
const MAX_VALUE_DATA_BYTES: usize = 64 * 1024;

/// Owns an open registry key handle and closes it on every exit path.
#[cfg(windows)]
struct RegKeyGuard(windows_sys::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        // SAFETY: the guard exclusively owns a live handle returned by
        // `RegOpenKeyExW` or `RegCreateKeyExW`, so it is closed exactly once here.
        unsafe {
            windows_sys::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

/// Read a REG_SZ value with capped buffer growth, retrying the same value
/// index when the registry reports the buffer was too small.
#[cfg(windows)]
fn read_reg_sz_value(
    key: windows_sys::Win32::System::Registry::HKEY,
    name: &[u16],
) -> Option<String> {
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{RegQueryValueExW, REG_SZ};

    const MAX_DATA_UNITS: usize = MAX_VALUE_DATA_BYTES / 2;

    let mut data_type = 0u32;
    let mut required = 0u32;
    // SAFETY: `key` is an open key, `name` is NUL-terminated, and the null
    // data pointer requests the required byte count.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut data_type,
            std::ptr::null_mut(),
            &mut required,
        )
    };
    if (status != ERROR_SUCCESS && status != ERROR_MORE_DATA)
        || data_type != REG_SZ
        || required == 0
        || required as usize > MAX_VALUE_DATA_BYTES
    {
        return None;
    }

    let mut units = ((required as usize).div_ceil(2) + 1).min(MAX_DATA_UNITS);
    loop {
        let mut data = vec![0u16; units];
        let mut written_bytes = (data.len() * 2) as u32;
        let mut data_type = 0u32;
        // SAFETY: `data` is a writable buffer of `written_bytes` bytes; the
        // API writes at most that many bytes and updates the count.
        let status = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null(),
                &mut data_type,
                data.as_mut_ptr().cast::<u8>(),
                &mut written_bytes,
            )
        };
        if status == ERROR_MORE_DATA {
            let required_bytes = written_bytes as usize;
            if required_bytes > MAX_VALUE_DATA_BYTES || units >= MAX_DATA_UNITS {
                return None;
            }
            let next_units = required_bytes
                .div_ceil(2)
                .saturating_add(1)
                .max(units.saturating_mul(2))
                .min(MAX_DATA_UNITS);
            if next_units <= units {
                return None;
            }
            units = next_units;
            continue;
        }
        if status != ERROR_SUCCESS || data_type != REG_SZ {
            return None;
        }
        let written = (written_bytes as usize / 2).min(data.len());
        let len = data[..written]
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(written);
        return Some(String::from_utf16_lossy(&data[..len]));
    }
}

/// Read `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` and return the
/// normalized executable paths configured to use the high-performance GPU.
#[cfg(windows)]
pub fn read_high_perf_gpu_paths() -> HashSet<String> {
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
    };

    const SUBKEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

    let mut paths = HashSet::new();
    let subkey: Vec<u16> = SUBKEY.encode_utf16().chain(std::iter::once(0)).collect();
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and outlives the call, and
    // `key` is a valid out-pointer. The guard closes the key on every exit.
    let opened =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) };
    if opened != ERROR_SUCCESS {
        return paths;
    }
    let key = RegKeyGuard(key);

    let mut name_units = 256usize;
    let mut index = 0u32;
    loop {
        let mut name = vec![0u16; name_units];
        let mut name_len = name.len() as u32;
        let mut value_type = 0u32;
        let mut data_size = 0u32;
        // SAFETY: `key.0` is an open key; `name` is writable with capacity
        // `name_units` UTF-16 units and every out-pointer is valid.
        let status = unsafe {
            RegEnumValueW(
                key.0,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                std::ptr::null(),
                &mut value_type,
                std::ptr::null_mut(),
                &mut data_size,
            )
        };
        if status == ERROR_MORE_DATA {
            let required = name_len as usize;
            if required > MAX_VALUE_NAME_UNITS || name_units >= MAX_VALUE_NAME_UNITS {
                index += 1;
                continue;
            }
            let next_units = required
                .max(name_units.saturating_mul(2))
                .min(MAX_VALUE_NAME_UNITS);
            if next_units <= name_units {
                index += 1;
                continue;
            }
            name_units = next_units;
            continue;
        }
        if status != ERROR_SUCCESS {
            break;
        }
        if value_type != REG_SZ || name_len as usize >= name.len() {
            index += 1;
            continue;
        }
        name[name_len as usize] = 0;
        if let Some(preference) = read_reg_sz_value(key.0, &name) {
            if is_high_perf_preference(&preference) {
                let value_name = String::from_utf16_lossy(&name[..name_len as usize]);
                paths.insert(normalize_gpu_path(&value_name));
            }
        }
        index += 1;
    }
    paths
}

#[cfg(not(windows))]
pub fn read_high_perf_gpu_paths() -> HashSet<String> {
    HashSet::new()
}

/// Read a complete page snapshot through one registry handle.
pub fn read_gpu_preferences(paths: &[String]) -> Vec<Result<GpuPreferenceState, String>> {
    #[cfg(windows)]
    {
        let key = open_prefs_key_read();
        paths
            .iter()
            .map(|path| {
                let name = normalize_gpu_path(path);
                if name.is_empty() {
                    return Err("游戏路径不能为空".into());
                }
                let Some(key) = key.as_ref().map_err(Clone::clone)? else {
                    return Ok(GpuPreferenceState::WindowsDefault);
                };
                match read_reg_value(key.0, &wide_string(&name))? {
                    RegValueRead::Absent => Ok(GpuPreferenceState::WindowsDefault),
                    RegValueRead::String(value) => Ok(classify_gpu_preference(Some(&value))),
                    RegValueRead::UnsupportedType(_) => Ok(GpuPreferenceState::UnsupportedType),
                }
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec![Err("仅支持 Windows".into()); paths.len()]
    }
}

/// Restore the exact previous registry value (or absence) recorded for one
/// game. The backup entry is kept when the registry cannot be restored.
pub fn restore_game_gpu_preference(path: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        let store_path = gpu_preferences::backup_path();
        let mut store = gpu_preferences::load_store(&store_path);
        let key_name = normalize_gpu_path(path);
        let Some(entry) = store.entry(&key_name).cloned() else {
            return Err("未找到该游戏的原始显卡设置备份，未修改当前设置".to_string());
        };
        let name = entry_registry_name(&entry).to_string();
        let current = read_reg_value_for_name(&name)?;
        let current_string = match &current {
            RegValueRead::String(value) => Some(value.as_str()),
            _ => None,
        };
        if gpu_preferences::decide_restore(current_string, &entry.applied)
            != gpu_preferences::RestoreDecision::Restore
        {
            return Err(
                "当前 GPU 偏好已被其他程序修改，未覆盖；如需恢复请重新设置后再撤销".to_string(),
            );
        }
        restore_entry_registry(&entry)?;
        store.remove_entry(&key_name);
        gpu_preferences::save_store(&store_path, &store)
            .map_err(|error| format!("已恢复原 GPU 设置，但更新备份记录失败：{error}"))?;
        if entry.previous.is_some() {
            Ok(format!(
                "已恢复「{name}」的 GPU 偏好为原设置，需重新启动游戏生效"
            ))
        } else {
            Ok(format!(
                "已移除「{name}」的 GPU 偏好设置，恢复为系统默认，需重新启动游戏生效"
            ))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("仅支持 Windows".to_string())
    }
}

/// Read both undo controls from the same on-disk generation.
pub fn gpu_undo_snapshot() -> (HashSet<String>, Option<GpuBatchSummary>) {
    let store = gpu_preferences::load_store(&gpu_preferences::backup_path());
    let paths = store.entries.into_iter().map(|entry| entry.path).collect();
    let batch = (!store.batch_items.is_empty()).then(|| GpuBatchSummary {
        count: store.batch_items.len(),
        paths: store
            .batch_items
            .into_iter()
            .map(|entry| {
                if entry.source_path.trim().is_empty() {
                    entry.path
                } else {
                    entry.source_path
                }
            })
            .collect(),
    });
    (paths, batch)
}

/// Restore every still-matching entry from the most recent batch write.
pub fn undo_last_gpu_batch() -> Result<String, String> {
    #[cfg(windows)]
    {
        let store_path = gpu_preferences::backup_path();
        let mut store = gpu_preferences::load_store(&store_path);
        if store.batch_items.is_empty() {
            return Err("没有可撤销的批量设置记录".to_string());
        }
        let items = store.batch_items.clone();
        let mut restored = 0usize;
        let mut skipped = 0usize;
        let mut errors = Vec::new();
        let mut remaining = Vec::new();
        for entry in items {
            let name = entry_registry_name(&entry).to_string();
            let current = match read_reg_value_for_name(&name) {
                Ok(value) => value,
                Err(error) => {
                    errors.push(format!("{}：{}", preference_error_label(&entry), error));
                    remaining.push(entry);
                    continue;
                }
            };
            let current_string = match &current {
                RegValueRead::String(value) => Some(value.as_str()),
                _ => None,
            };
            if gpu_preferences::decide_restore(current_string, &entry.applied)
                != gpu_preferences::RestoreDecision::Restore
            {
                skipped += 1;
                let matches_backup = store
                    .entry(&entry.path)
                    .is_some_and(|stored| stored.applied == entry.applied);
                if matches_backup {
                    store.remove_entry(&entry.path);
                }
                continue;
            }
            match restore_entry_registry(&entry) {
                Ok(()) => {
                    restored += 1;
                    let matches_backup = store
                        .entry(&entry.path)
                        .is_some_and(|stored| stored.applied == entry.applied);
                    if matches_backup {
                        store.remove_entry(&entry.path);
                    }
                }
                Err(error) => {
                    errors.push(format!("{}：{}", preference_error_label(&entry), error));
                    remaining.push(entry);
                }
            }
        }
        if remaining.is_empty() {
            store.clear_last_batch();
        } else {
            store.batch_items = remaining;
        }
        if let Err(error) = gpu_preferences::save_store(&store_path, &store) {
            return Err(format!(
                "已撤销 {restored} 个游戏，但更新备份记录失败：{error}"
            ));
        }
        if restored == 0 && !errors.is_empty() {
            return Err(format!("未能撤销批量设置：{}", errors.join("；")));
        }
        let mut message = if restored == 0 && skipped > 0 && errors.is_empty() {
            "上次批量设置中的游戏均已被其他程序修改，已跳过且未覆盖".to_string()
        } else {
            let mut message = format!("已撤销上次批量设置：恢复 {restored} 个游戏的原始 GPU 偏好");
            if skipped > 0 {
                message.push_str(&format!("，跳过 {skipped} 个（已被其他程序修改）"));
            }
            message.push_str("，需重新启动游戏生效");
            message
        };
        if !errors.is_empty() {
            message = format!(
                "⚠ {message}；{} 项失败：{}",
                errors.len(),
                errors.join("；")
            );
        }
        Ok(message)
    }
    #[cfg(not(windows))]
    {
        Err("仅支持 Windows".to_string())
    }
}

#[cfg(windows)]
fn batch_timestamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
        .to_string()
}

/// Set every unconfigured game in `paths` to the high-performance GPU in one
/// batch, recording a batch undo record and reporting per-path failures.
#[cfg(windows)]
pub fn force_discrete_gpu_for_games(paths: &[String]) -> Result<String, String> {
    let configured = read_high_perf_gpu_paths();
    let store_path = gpu_preferences::backup_path();
    let mut store = gpu_preferences::load_store(&store_path);
    let previous_batch = (
        store.last_batch_id.clone(),
        store.last_batch_time.clone(),
        store.batch_items.clone(),
    );
    let timestamp = batch_timestamp();
    let batch_id = format!("{timestamp}-{}", std::process::id());
    let mut batch_started = false;
    let mut applied = 0usize;
    let mut errors = Vec::new();
    let mut seen = HashSet::new();
    for path in paths {
        let key = normalize_gpu_path(path);
        if key.is_empty() || !seen.insert(key.clone()) || configured.contains(&key) {
            continue;
        }
        if !batch_started {
            store.set_last_batch(batch_id.clone(), timestamp.clone(), Vec::new());
            batch_started = true;
        }
        match apply_game_gpu_preference(path, &mut store, &store_path, true) {
            Ok(_) => applied += 1,
            Err(error) => {
                let label = Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(path.as_str());
                errors.push(format!("{label}：{error}"));
            }
        }
    }
    if batch_started && applied == 0 {
        store.last_batch_id = previous_batch.0;
        store.last_batch_time = previous_batch.1;
        store.batch_items = previous_batch.2;
        let _ = gpu_preferences::save_store(&store_path, &store);
    }
    format_gpu_batch_result(applied, errors)
}

#[cfg(not(windows))]
pub fn force_discrete_gpu_for_games(paths: &[String]) -> Result<String, String> {
    let configured = read_high_perf_gpu_paths();
    let mut applied = 0usize;
    let mut errors = Vec::new();
    let mut seen = HashSet::new();
    for path in paths {
        let key = normalize_gpu_path(path);
        if key.is_empty() || !seen.insert(key.clone()) || configured.contains(&key) {
            continue;
        }
        match force_discrete_gpu_for_game(path) {
            Ok(_) => applied += 1,
            Err(error) => {
                let label = Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(path.as_str());
                errors.push(format!("{label}：{error}"));
            }
        }
    }
    format_gpu_batch_result(applied, errors)
}

fn format_gpu_batch_result(applied: usize, errors: Vec<String>) -> Result<String, String> {
    if applied == 0 && !errors.is_empty() {
        return Err(format!("未能设置任何游戏：{}", errors.join("；")));
    }
    if errors.is_empty() {
        if applied == 0 {
            Ok("所选游戏均已设置为高性能显卡".to_string())
        } else {
            Ok(format!(
                "已为 {} 个游戏设置高性能显卡，需重新启动游戏生效",
                applied
            ))
        }
    } else {
        Ok(format!(
            "⚠ 已为 {} 个游戏设置高性能显卡，需重新启动游戏生效；{} 项失败：{}",
            applied,
            errors.len(),
            errors.join("；")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_csv_requires_available_measurements() {
        let gpu = parse_gpu_info("NVIDIA Test, 50, 0, 100, 8192, 600.1").unwrap();
        assert_eq!(gpu.usage_percent, 0.0);
        assert!(parse_gpu_info("NVIDIA Test, N/A, N/A, 100, 8192, 600.1").is_none());
        let missing_temp = parse_gpu_info("NVIDIA Test, N/A, 12, 100, 8192, 600.1").unwrap();
        assert_eq!(missing_temp.temperature, 0.0);
        assert_eq!(missing_temp.usage_percent, 12.0);
        assert_eq!(missing_temp.memory_used_mb, 100);
        assert_eq!(missing_temp.memory_total_mb, 8192);
        assert_eq!(
            parse_gpu_info("NVIDIA Test, NaN, 0, 100, 8192, 600.1")
                .unwrap()
                .temperature,
            0.0
        );
        assert_eq!(
            parse_gpu_info("NVIDIA Test, inf, 0, 100, 8192, 600.1")
                .unwrap()
                .temperature,
            0.0
        );
        assert!(parse_gpu_info("NVIDIA Test, 50, NaN, 100, 8192, 600.1").is_none());
        assert!(parse_gpu_info("NVIDIA Test, 50, 0, 100, 0, 600.1").is_none());
        assert!(parse_gpu_info("NVIDIA Test, 50, 0, 100, 8192, ").is_none());
        assert!(parse_gpu_info("error").is_none());
        let metrics = parse_gpu_metrics("50, 0, 100, 8192").unwrap();
        assert!(metrics.name.is_empty());
        assert!(metrics.driver_version.is_empty());
        assert_eq!(metrics.memory_used_mb, 100);
        let metrics = parse_gpu_metrics("N/A, 12, 100, 8192").unwrap();
        assert_eq!(metrics.temperature, 0.0);
        assert_eq!(metrics.usage_percent, 12.0);
        let metrics = parse_gpu_metrics("NaN, 12, 100, 8192").unwrap();
        assert_eq!(metrics.temperature, 0.0);
        assert!(parse_gpu_metrics("N/A, N/A, 100, 8192").is_none());
        assert!(parse_gpu_metrics("50, 0, 100").is_none());
    }

    #[test]
    fn gpu_preference_rejects_bare_names_and_missing_executables() {
        assert!(validate_game_exe_path("VALORANT-Win64-Shipping.exe").is_err());
        assert!(validate_game_exe_path("").is_err());
        let missing = std::env::temp_dir().join(format!(
            "missing-game-accelerator-{}.exe",
            std::process::id()
        ));
        assert!(validate_game_exe_path(&missing.to_string_lossy()).is_err());
    }

    #[test]
    fn gpu_preference_accepts_existing_absolute_exe_only() {
        let executable =
            std::env::temp_dir().join(format!("game-accelerator-test-{}.EXE", std::process::id()));
        std::fs::write(&executable, b"test marker").unwrap();
        let result = validate_game_exe_path(&executable.to_string_lossy());
        std::fs::remove_file(&executable).unwrap();
        assert!(result.is_ok());
        assert!(result.unwrap().is_absolute());
    }

    #[test]
    fn normalize_gpu_path_strips_prefixes_quotes_and_case() {
        assert_eq!(
            normalize_gpu_path(
                r#" "\\?\F:\WeGameApps\无畏契约(2001715)\VALORANT-Win64-Shipping.exe" "#
            ),
            r"f:\wegameapps\无畏契约(2001715)\valorant-win64-shipping.exe"
        );
        assert_eq!(
            normalize_gpu_path("D:/Games/Hero League/LEAGUE OF LEGENDS.EXE"),
            r"d:\games\hero league\league of legends.exe"
        );
        assert_eq!(
            normalize_gpu_path(r"\\?\UNC\server\share\Game.exe"),
            r"\\server\share\game.exe"
        );
        assert_eq!(
            normalize_gpu_path(r"\\?\unc\server\share\Game.exe"),
            r"\\server\share\game.exe"
        );
    }

    #[test]
    fn high_perf_preference_matches_registry_value_tokens() {
        assert!(is_high_perf_preference("GpuPreference=2;"));
        assert!(is_high_perf_preference("gpupreference=2"));
        assert!(is_high_perf_preference("AutoHDR=1; GpuPreference=2; "));
        assert!(is_high_perf_preference("GpuPreference=2\0"));
        assert!(is_high_perf_preference("AutoHDR=1;GpuPreference=2\0"));
        assert!(!is_high_perf_preference("GpuPreference=1;"));
        assert!(!is_high_perf_preference("GpuPreference=0;"));
        assert!(!is_high_perf_preference(""));
    }

    #[test]
    fn gpu_preference_classification_covers_tokens_and_invalid_values() {
        assert_eq!(
            classify_gpu_preference(None),
            GpuPreferenceState::WindowsDefault
        );
        assert_eq!(
            classify_gpu_preference(Some("")),
            GpuPreferenceState::WindowsDefault
        );
        assert_eq!(
            classify_gpu_preference(Some("AutoHDR=1;")),
            GpuPreferenceState::WindowsDefault
        );
        assert_eq!(
            classify_gpu_preference(Some("GpuPreference=0;")),
            GpuPreferenceState::WindowsDefault
        );
        assert_eq!(
            classify_gpu_preference(Some("GpuPreference=1;")),
            GpuPreferenceState::PowerSaving
        );
        assert_eq!(
            classify_gpu_preference(Some("GpuPreference=2;")),
            GpuPreferenceState::HighPerformance
        );
        assert_eq!(
            classify_gpu_preference(Some("AutoHDR=1; GpuPreference=2; ")),
            GpuPreferenceState::HighPerformance
        );
        assert_eq!(
            classify_gpu_preference(Some("GpuPreference=3;")),
            GpuPreferenceState::Custom
        );
        assert_eq!(
            classify_gpu_preference(Some("GpuPreference=1;GpuPreference=2;")),
            GpuPreferenceState::Custom
        );
        assert_eq!(
            classify_gpu_preference(Some("unexpected")),
            GpuPreferenceState::Custom
        );
        assert_eq!(
            GpuPreferenceState::UnsupportedType.label(),
            "暂不支持的值类型"
        );
        assert_eq!(GpuPreferenceState::HighPerformance.label(), "已设高性能");
    }

    #[test]
    fn merged_high_perf_preference_preserves_unrelated_tokens() {
        assert_eq!(merge_high_perf_preference(None), "GpuPreference=2;");
        assert_eq!(merge_high_perf_preference(Some("")), "GpuPreference=2;");
        assert_eq!(merge_high_perf_preference(Some("   ")), "GpuPreference=2;");
        assert_eq!(
            merge_high_perf_preference(Some("GpuPreference=1;")),
            "GpuPreference=2;"
        );
        assert_eq!(
            merge_high_perf_preference(Some(
                "AutoHDR=1; GpuPreference=0; SwapEffectUpgradeEnable=1;"
            )),
            "AutoHDR=1;GpuPreference=2;SwapEffectUpgradeEnable=1;"
        );
        assert_eq!(
            merge_high_perf_preference(Some("AutoHDR=1;")),
            "AutoHDR=1;GpuPreference=2;"
        );
        assert_eq!(
            merge_high_perf_preference(Some("GpuPreference=2;")),
            "GpuPreference=2;"
        );
        assert_eq!(
            merge_high_perf_preference(Some("GpuPreference=1;AutoHDR=1;gpupreference=0;")),
            "GpuPreference=2;AutoHDR=1;"
        );
        assert_eq!(
            merge_high_perf_preference(Some("GpuPreference=1\0")),
            "GpuPreference=2;"
        );
        assert_eq!(
            merge_high_perf_preference(Some("AutoHDR=1;\0")),
            "AutoHDR=1;GpuPreference=2;"
        );
    }
}
