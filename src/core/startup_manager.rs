use std::path::PathBuf;

/// Upper bounds for registry value enumeration so malformed entries cannot
/// cause unbounded allocations.
#[cfg(windows)]
const MAX_VALUE_NAME_UNITS: usize = 16_384;
#[cfg(windows)]
const MAX_VALUE_DATA_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupScope {
    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    CurrentUser,
    LocalMachine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub exe_path: Option<PathBuf>,
    pub scope: StartupScope,
    /// True when the command was read from the 32-bit WOW6432Node Run key.
    pub registry_view_wow64: bool,
    pub enabled: bool,
}

#[cfg(any(windows, test))]
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(any(windows, test))]
const RUN_SUBKEY_WOW64: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
#[cfg(any(windows, test))]
const APPROVED_RUN_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
#[cfg(any(windows, test))]
const APPROVED_RUN32_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";

#[cfg(any(windows, test))]
fn run_subkey(registry_view_wow64: bool) -> &'static str {
    if registry_view_wow64 {
        RUN_SUBKEY_WOW64
    } else {
        RUN_SUBKEY
    }
}

#[cfg(any(windows, test))]
fn approval_subkey(registry_view_wow64: bool) -> &'static str {
    if registry_view_wow64 {
        APPROVED_RUN32_SUBKEY
    } else {
        APPROVED_RUN_SUBKEY
    }
}

/// Registry sources enumerated by `list_startup_items`: both user and machine
/// scopes, each in the native view and the 32-bit WOW6432Node view. The view
/// flag selects the matching StartupApproved map.
#[cfg(any(windows, test))]
const STARTUP_SOURCES: [(StartupScope, bool); 4] = [
    (StartupScope::CurrentUser, false),
    (StartupScope::CurrentUser, true),
    (StartupScope::LocalMachine, false),
    (StartupScope::LocalMachine, true),
];

#[cfg(any(windows, test))]
fn scope_rank(scope: StartupScope) -> u8 {
    match scope {
        StartupScope::CurrentUser => 0,
        StartupScope::LocalMachine => 1,
    }
}

/// Windows stores the enabled state in StartupApproved values: the low bit of
/// the first byte is clear for enabled entries and set for disabled entries.
/// A missing or empty value means the startup entry is allowed to run.
#[cfg(any(windows, test))]
pub fn is_approved_enabled(bytes: Option<&[u8]>) -> bool {
    match bytes {
        None => true,
        Some([]) => true,
        Some(data) => (data[0] & 1) == 0,
    }
}

/// Replace `%NAME%` tokens using `lookup`, leaving unknown tokens intact.
#[cfg(any(windows, test))]
fn expand_env_vars_with(input: &str, mut lookup: impl FnMut(&str) -> Option<String>) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        output.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            output.push_str(&rest[start..]);
            return output;
        };
        let name = &after[..end];
        if name.is_empty() {
            output.push_str("%%");
        } else if let Some(value) = lookup(name) {
            output.push_str(&value);
        } else {
            output.push('%');
            output.push_str(name);
            output.push('%');
        }
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    output
}

#[cfg(any(windows, test))]
fn expand_env_vars(input: &str) -> String {
    expand_env_vars_with(input, |name| std::env::var(name).ok())
}

/// Extract an executable path from a Run command line. Quoted commands end at
/// the closing quote; unquoted commands end after an `.exe` token when present.
#[cfg(any(windows, test))]
pub fn extract_command_exe(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }
    let resolve = |candidate: &str| {
        let path = PathBuf::from(expand_env_vars(candidate));
        (path.is_absolute() && path.is_file()).then_some(path)
    };
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        return resolve(rest[..end].trim());
    }
    let lower = trimmed.to_ascii_lowercase();
    let mut saw_exe_boundary = false;
    for (index, _) in lower.match_indices(".exe") {
        let after = index + 4;
        let boundary = lower[after..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace);
        if !boundary {
            continue;
        }
        saw_exe_boundary = true;
        // Folder names may contain ".exe " before the real executable, so
        // every boundary is tried instead of stopping at the first match.
        if let Some(path) = resolve(trimmed[..after].trim()) {
            return Some(path);
        }
    }
    if saw_exe_boundary {
        return None;
    }
    resolve(trimmed.split_whitespace().next()?)
}

/// Build the standard 12-byte StartupApproved REG_BINARY payload. Disabled
/// entries carry the current FILETIME in the trailing eight bytes.
#[cfg(any(windows, test))]
fn startup_approved_blob(enable: bool) -> [u8; 12] {
    let mut blob = [0u8; 12];
    if enable {
        blob[0] = 0x02;
    } else {
        blob[0] = 0x03;
        blob[4..12].copy_from_slice(&current_filetime().to_le_bytes());
    }
    blob
}

#[cfg(windows)]
fn current_filetime() -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    // SAFETY: `GetSystemTimeAsFileTime` initializes the whole FILETIME value
    // before returning, and the pointer refers to a properly aligned local.
    let time = unsafe {
        let mut time = std::mem::MaybeUninit::<FILETIME>::uninit();
        GetSystemTimeAsFileTime(time.as_mut_ptr());
        time.assume_init()
    };
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}

#[cfg(all(not(windows), test))]
fn current_filetime() -> u64 {
    0
}

#[cfg(windows)]
fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn decode_utf16_nul(bytes: &[u8]) -> String {
    let even = bytes.len() / 2 * 2;
    let units: Vec<u16> = bytes[..even]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

#[cfg(windows)]
type RegistryKey = windows_sys::Win32::System::Registry::HKEY;

/// Owns an open registry key handle and closes it on every exit path.
#[cfg(windows)]
struct RegKeyGuard(RegistryKey);

#[cfg(windows)]
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        // SAFETY: the guard exclusively owns a handle returned by
        // `RegOpenKeyExW` or `RegCreateKeyExW`, so it is closed exactly once.
        unsafe {
            windows_sys::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

/// Open a registry key and wrap it in an owning guard. Machine-wide views are
/// read from the 64-bit registry so WOW64 redirection never hides entries.
#[cfg(windows)]
fn open_key(root: RegistryKey, subkey: &str, access: u32) -> Option<RegKeyGuard> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegOpenKeyExW, HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY,
    };

    let access = if root == HKEY_LOCAL_MACHINE {
        access | KEY_WOW64_64KEY
    } else {
        access
    };
    let subkey = wide_null(subkey);
    let mut key: RegistryKey = std::ptr::null_mut();
    // SAFETY: `subkey` is a NUL-terminated UTF-16 string that outlives the
    // call, and `key` is a valid out-pointer written only on success.
    let status = unsafe { RegOpenKeyExW(root, subkey.as_ptr(), 0, access, &mut key) };
    (status == ERROR_SUCCESS).then_some(RegKeyGuard(key))
}

/// Enumerate string and binary values from an open key with capped buffer
/// growth. The value index is retried unchanged when the registry reports
/// that a buffer was too small.
#[cfg(windows)]
fn enumerate_reg_values(key: RegistryKey) -> Vec<(String, Vec<u8>, u32)> {
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::RegEnumValueW;

    let mut values = Vec::new();
    let mut name_units = 256usize;
    let mut data_bytes = 2048usize;
    let mut index = 0u32;
    loop {
        let mut name = vec![0u16; name_units];
        let mut data = vec![0u8; data_bytes];
        let mut name_len = name.len() as u32;
        let mut data_size = data.len() as u32;
        let mut value_type = 0u32;
        // SAFETY: `key` is an open registry key; both buffers are writable,
        // their capacities are passed through `name_len` and `data_size`, and
        // every remaining pointer is either valid or null as required.
        let status = unsafe {
            RegEnumValueW(
                key,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                std::ptr::null(),
                &mut value_type,
                data.as_mut_ptr(),
                &mut data_size,
            )
        };
        if status == ERROR_MORE_DATA {
            let required_name = (name_len as usize).saturating_add(1);
            let required_data = data_size as usize;
            if required_name > MAX_VALUE_NAME_UNITS || required_data > MAX_VALUE_DATA_BYTES {
                let Some(next_index) = index.checked_add(1) else {
                    break;
                };
                index = next_index;
                continue;
            }
            let next_name = name_units
                .max(required_name)
                .max(name_units.saturating_mul(2))
                .min(MAX_VALUE_NAME_UNITS);
            let next_data = data_bytes
                .max(required_data)
                .max(data_bytes.saturating_mul(2))
                .min(MAX_VALUE_DATA_BYTES);
            if next_name == name_units && next_data == data_bytes {
                let Some(next_index) = index.checked_add(1) else {
                    break;
                };
                index = next_index;
                continue;
            }
            name_units = next_name;
            data_bytes = next_data;
            continue;
        }
        if status != ERROR_SUCCESS {
            break;
        }
        let name_chars = (name_len as usize).min(name.len());
        let name_chars = name[..name_chars]
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(name_chars);
        let value_name = String::from_utf16_lossy(&name[..name_chars]);
        let used_bytes = (data_size as usize).min(data.len());
        data.truncate(used_bytes);
        values.push((value_name, data, value_type));
        let Some(next_index) = index.checked_add(1) else {
            break;
        };
        index = next_index;
    }
    values
}

#[cfg(windows)]
fn read_approval_map(
    root: RegistryKey,
    subkey: &str,
) -> std::collections::HashMap<String, Vec<u8>> {
    use windows_sys::Win32::System::Registry::{KEY_READ, REG_BINARY};

    let Some(key) = open_key(root, subkey, KEY_READ) else {
        return std::collections::HashMap::new();
    };
    let mut approvals = std::collections::HashMap::new();
    for (name, data, value_type) in enumerate_reg_values(key.0) {
        if value_type == REG_BINARY && !name.is_empty() {
            approvals.insert(name.to_lowercase(), data);
        }
    }
    approvals
}

#[cfg(any(windows, test))]
fn build_startup_item(
    name: String,
    command: String,
    approval: Option<&[u8]>,
    scope: StartupScope,
    registry_view_wow64: bool,
) -> StartupItem {
    let exe_path = extract_command_exe(&command);
    StartupItem {
        name,
        command,
        exe_path,
        scope,
        registry_view_wow64,
        enabled: is_approved_enabled(approval),
    }
}

#[cfg(any(windows, test))]
fn sort_startup_items(items: &mut [StartupItem]) {
    items.sort_by(|a, b| {
        scope_rank(a.scope)
            .cmp(&scope_rank(b.scope))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.registry_view_wow64.cmp(&b.registry_view_wow64))
    });
}

#[cfg(windows)]
fn collect_startup_items(
    root: RegistryKey,
    run_subkey: &str,
    approved_subkey: &str,
    scope: StartupScope,
    registry_view_wow64: bool,
    out: &mut Vec<StartupItem>,
) {
    use windows_sys::Win32::System::Registry::{KEY_READ, REG_EXPAND_SZ, REG_SZ};

    let Some(run_key) = open_key(root, run_subkey, KEY_READ) else {
        return;
    };
    let approvals = read_approval_map(root, approved_subkey);
    for (name, data, value_type) in enumerate_reg_values(run_key.0) {
        if (value_type != REG_SZ && value_type != REG_EXPAND_SZ) || name.is_empty() {
            continue;
        }
        let command = decode_utf16_nul(&data);
        let approval = approvals.get(&name.to_lowercase()).map(Vec::as_slice);
        out.push(build_startup_item(
            name,
            command,
            approval,
            scope,
            registry_view_wow64,
        ));
    }
}

/// Enumerate per-user and machine-wide Run keys with their StartupApproved
/// state. The registry is only read here.
pub fn list_startup_items() -> Result<Vec<StartupItem>, String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

        let mut items = Vec::new();
        for &(scope, registry_view_wow64) in &STARTUP_SOURCES {
            let root = match scope {
                StartupScope::CurrentUser => HKEY_CURRENT_USER,
                StartupScope::LocalMachine => HKEY_LOCAL_MACHINE,
            };
            collect_startup_items(
                root,
                run_subkey(registry_view_wow64),
                approval_subkey(registry_view_wow64),
                scope,
                registry_view_wow64,
                &mut items,
            );
        }
        sort_startup_items(&mut items);
        Ok(items)
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

#[cfg(windows)]
fn startup_write_error(name: &str, scope: StartupScope, status: u32) -> String {
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;

    if status == ERROR_ACCESS_DENIED {
        match scope {
            StartupScope::LocalMachine => format!(
                "无法修改开机启动项「{name}」：系统级启动项需要管理员权限，请先在右上角提权重启"
            ),
            StartupScope::CurrentUser => format!(
                "无法修改开机启动项「{name}」：当前用户注册表没有写入权限，请检查账户权限或安全软件设置"
            ),
        }
    } else {
        format!(
            "无法修改开机启动项「{name}」：{}",
            std::io::Error::from_raw_os_error(status as i32)
        )
    }
}

/// Toggle an entry through the StartupApproved key. The original Run command
/// value is never removed or rewritten.
pub fn set_startup_enabled(item: &StartupItem, enable: bool) -> Result<String, String> {
    if item.name.is_empty() || item.name.contains('\0') {
        return Err("无法修改开机启动项：名称无效".to_string());
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            RegCreateKeyExW, RegSetValueExW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
            KEY_WOW64_64KEY, KEY_WRITE, REG_BINARY,
        };

        const REG_OPTION_NON_VOLATILE: u32 = 0;

        let root: RegistryKey = match item.scope {
            StartupScope::CurrentUser => HKEY_CURRENT_USER,
            StartupScope::LocalMachine => HKEY_LOCAL_MACHINE,
        };
        let access = if root == HKEY_LOCAL_MACHINE {
            KEY_WRITE | KEY_WOW64_64KEY
        } else {
            KEY_WRITE
        };
        let subkey = approval_subkey(item.registry_view_wow64);
        let subkey = wide_null(subkey);
        let mut key: RegistryKey = std::ptr::null_mut();
        let mut disposition = 0u32;
        // SAFETY: `subkey` is a NUL-terminated UTF-16 string that outlives the
        // call, optional pointers are null, and `key` is a valid out-pointer
        // closed by the guard on every exit path.
        let status = unsafe {
            RegCreateKeyExW(
                root,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                access,
                std::ptr::null(),
                &mut key,
                &mut disposition,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(startup_write_error(&item.name, item.scope, status));
        }
        let key = RegKeyGuard(key);
        let name = wide_null(&item.name);
        let blob = startup_approved_blob(enable);
        // SAFETY: `key.0` is an open key with write access, `name` is
        // NUL-terminated UTF-16, and `blob` is a readable 12-byte buffer passed
        // with its exact byte length as a REG_BINARY payload.
        let status = unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_BINARY,
                blob.as_ptr(),
                blob.len() as u32,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(startup_write_error(&item.name, item.scope, status));
        }
        Ok(if enable {
            format!("✓ 已启用开机启动项「{}」", item.name)
        } else {
            format!("✓ 已禁用开机启动项「{}」", item.name)
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (item, enable);
        Err("仅支持 Windows".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_exe(label: &str) -> (PathBuf, PathBuf) {
        let directory = std::env::temp_dir().join(format!(
            "game-accelerator startup test {}-{}",
            std::process::id(),
            label
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("Sample App.exe");
        std::fs::write(&path, b"marker").unwrap();
        (directory, path)
    }

    #[test]
    fn approved_bytes_follow_low_bit_semantics() {
        assert!(is_approved_enabled(None));
        assert!(is_approved_enabled(Some(&[])));
        assert!(is_approved_enabled(Some(&[0x02, 0, 0, 0])));
        assert!(is_approved_enabled(Some(&[0x06, 0, 0, 0])));
        assert!(!is_approved_enabled(Some(&[0x03, 0, 0, 0])));
        assert!(!is_approved_enabled(Some(&[0x07, 1, 2, 3])));
    }

    #[test]
    fn extract_command_exe_accepts_quoted_unquoted_and_spaced_paths() {
        let (directory, exe) = temp_exe("extract");
        let quoted = format!("\"{}\" --minimized", exe.display());
        assert_eq!(extract_command_exe(&quoted), Some(exe.clone()));
        let unquoted = format!("{} /silent", exe.display());
        assert_eq!(extract_command_exe(&unquoted), Some(exe.clone()));
        let spaced = format!("{} --background", exe.display());
        assert_eq!(extract_command_exe(&spaced), Some(exe.clone()));
        assert_eq!(extract_command_exe("\"\" --arg"), None);
        assert_eq!(extract_command_exe(""), None);
        assert_eq!(extract_command_exe(r"relative\app.exe"), None);
        let missing = format!("\"{}\" --arg", directory.join("Missing.exe").display());
        assert_eq!(extract_command_exe(&missing), None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn env_expansion_replaces_known_tokens_and_keeps_unknown_ones() {
        let lookup = |name: &str| match name {
            "ProgramFiles" => Some(r"C:\Program Files".to_string()),
            "EMPTY" => Some(String::new()),
            _ => None,
        };
        assert_eq!(
            expand_env_vars_with(r"%ProgramFiles%\App\app.exe", lookup),
            r"C:\Program Files\App\app.exe"
        );
        assert_eq!(
            expand_env_vars_with(r"pre-%ProgramFiles%-post.exe", lookup),
            r"pre-C:\Program Files-post.exe"
        );
        assert_eq!(
            expand_env_vars_with(r"%Unknown%\app.exe", lookup),
            r"%Unknown%\app.exe"
        );
        assert_eq!(expand_env_vars_with("%EMPTY%x", lookup), "x");
        assert_eq!(expand_env_vars_with("100% done", lookup), "100% done");
        assert_eq!(expand_env_vars_with("%%", lookup), "%%");
    }

    #[test]
    fn extract_command_exe_expands_environment_variables() {
        let (directory, exe) = temp_exe("env");
        let var_name = format!("GAME_ACCELERATOR_STARTUP_TEST_{}", std::process::id());
        std::env::set_var(&var_name, &directory);
        let separator = std::path::MAIN_SEPARATOR;
        let quoted = format!("\"%{var_name}%{separator}Sample App.exe\" --minimized");
        assert_eq!(extract_command_exe(&quoted), Some(exe.clone()));
        let unquoted = format!("%{var_name}%{separator}Sample App.exe /silent");
        assert_eq!(extract_command_exe(&unquoted), Some(exe.clone()));
        std::env::remove_var(&var_name);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn extract_command_exe_skips_dot_exe_folder_names() {
        let parent = std::env::temp_dir().join(format!(
            "game-accelerator startup test {}-dotexe",
            std::process::id()
        ));
        let folder = parent.join("Tools.exe Backup");
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("app.exe");
        std::fs::write(&exe, b"marker").unwrap();
        let command = format!("{} /bg", exe.display());
        assert_eq!(extract_command_exe(&command), Some(exe.clone()));
        let quoted = format!("\"{}\" /bg", exe.display());
        assert_eq!(extract_command_exe(&quoted), Some(exe));
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn startup_approved_blob_matches_windows_enable_disable_format() {
        let enabled = startup_approved_blob(true);
        assert_eq!(enabled, [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(is_approved_enabled(Some(&enabled)));

        let disabled = startup_approved_blob(false);
        assert_eq!(disabled[0], 0x03);
        assert_eq!(&disabled[1..4], &[0, 0, 0]);
        assert!(!is_approved_enabled(Some(&disabled)));
    }

    #[test]
    fn startup_sources_include_user_and_machine_32bit_views() {
        assert_eq!(
            STARTUP_SOURCES,
            [
                (StartupScope::CurrentUser, false),
                (StartupScope::CurrentUser, true),
                (StartupScope::LocalMachine, false),
                (StartupScope::LocalMachine, true),
            ]
        );
        assert_eq!(
            run_subkey(false),
            r"Software\Microsoft\Windows\CurrentVersion\Run"
        );
        assert_eq!(
            run_subkey(true),
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"
        );
        assert_eq!(
            approval_subkey(false),
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
        );
        assert_eq!(
            approval_subkey(true),
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"
        );
    }

    #[test]
    fn startup_item_uses_approval_and_preserves_scope_and_view() {
        let disabled = build_startup_item(
            "Legacy User App".to_string(),
            r"C:\Legacy\app.exe /min".to_string(),
            Some(&[0x03, 0, 0, 0]),
            StartupScope::CurrentUser,
            true,
        );
        assert!(!disabled.enabled);
        assert_eq!(disabled.scope, StartupScope::CurrentUser);
        assert!(disabled.registry_view_wow64);

        let enabled = build_startup_item(
            "Legacy Machine App".to_string(),
            r"C:\Legacy\machine.exe /min".to_string(),
            None,
            StartupScope::LocalMachine,
            true,
        );
        assert!(enabled.enabled);
        assert_eq!(enabled.scope, StartupScope::LocalMachine);
        assert!(enabled.registry_view_wow64);
    }

    #[test]
    fn sorting_orders_scope_name_and_view_without_merging_views() {
        let mut items = vec![
            build_startup_item(
                "beta".to_string(),
                String::new(),
                None,
                StartupScope::LocalMachine,
                true,
            ),
            build_startup_item(
                "Alpha".to_string(),
                String::new(),
                None,
                StartupScope::LocalMachine,
                false,
            ),
            build_startup_item(
                "beta".to_string(),
                String::new(),
                None,
                StartupScope::LocalMachine,
                false,
            ),
            build_startup_item(
                "Alpha".to_string(),
                String::new(),
                None,
                StartupScope::CurrentUser,
                true,
            ),
            build_startup_item(
                "alpha".to_string(),
                String::new(),
                None,
                StartupScope::CurrentUser,
                false,
            ),
        ];
        sort_startup_items(&mut items);
        let order: Vec<(StartupScope, bool, &str)> = items
            .iter()
            .map(|item| (item.scope, item.registry_view_wow64, item.name.as_str()))
            .collect();
        assert_eq!(
            order,
            [
                (StartupScope::CurrentUser, false, "alpha"),
                (StartupScope::CurrentUser, true, "Alpha"),
                (StartupScope::LocalMachine, false, "Alpha"),
                (StartupScope::LocalMachine, false, "beta"),
                (StartupScope::LocalMachine, true, "beta"),
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn utf16_decoding_stops_at_nul_terminator() {
        let mut bytes = Vec::new();
        for unit in "App --arg".encode_utf16().chain([0, b'x' as u16]) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_utf16_nul(&bytes), "App --arg");
        assert_eq!(decode_utf16_nul(&[]), "");
    }
}
