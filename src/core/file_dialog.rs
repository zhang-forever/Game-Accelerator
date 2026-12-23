//! Native executable file picker for selecting a target game.

use std::path::PathBuf;

#[cfg(any(windows, test))]
use std::path::Path;

#[cfg(any(windows, test))]
const FILTER_SPEC: &str = "可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0";

/// Convert the filter specification into a double-NUL-terminated UTF-16 buffer.
#[cfg(any(windows, test))]
fn wide_filter() -> Vec<u16> {
    FILTER_SPEC
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// Accept only existing executable paths returned by the dialog.
#[cfg(any(windows, test))]
fn validate_selected_executable(path: &Path) -> Option<PathBuf> {
    if !path.is_file() {
        return None;
    }
    let extension = path.extension()?.to_str()?;
    if !extension.eq_ignore_ascii_case("exe") {
        return None;
    }
    Some(path.to_path_buf())
}

/// A different application may have taken focus while the worker started.
#[cfg(windows)]
fn dialog_owner() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    // SAFETY: The HWND is borrowed and the PID output is valid for the call.
    let mut process_id = 0;
    let foreground = unsafe { GetForegroundWindow() };
    if !foreground.is_null() {
        unsafe { GetWindowThreadProcessId(foreground, &mut process_id) };
        if process_id == std::process::id() {
            return foreground;
        }
    }
    std::ptr::null_mut()
}

/// Open a modal native file dialog on the picker worker. Ok(None) means cancel.
#[cfg(windows)]
pub fn pick_executable() -> Result<Option<PathBuf>, String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    const FILE_BUFFER_LEN: usize = 4096;
    const FILTER_INDEX: u32 = 1;

    let filter = wide_filter();
    let mut file_buffer = vec![0u16; FILE_BUFFER_LEN];
    let mut params = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: dialog_owner(),
        hInstance: std::ptr::null_mut(),
        lpstrFilter: filter.as_ptr(),
        lpstrCustomFilter: std::ptr::null_mut(),
        nMaxCustFilter: 0,
        nFilterIndex: FILTER_INDEX,
        lpstrFile: file_buffer.as_mut_ptr(),
        nMaxFile: FILE_BUFFER_LEN as u32,
        lpstrFileTitle: std::ptr::null_mut(),
        nMaxFileTitle: 0,
        lpstrInitialDir: std::ptr::null(),
        lpstrTitle: std::ptr::null(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: std::ptr::null(),
        lCustData: 0,
        lpfnHook: None,
        lpTemplateName: std::ptr::null(),
        pvReserved: std::ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: 0,
    };

    // SAFETY: `params` is fully initialized and lives for the duration of the
    // call. Its pointers reference live, NUL-terminated UTF-16 buffers; the
    // dialog writes at most `nMaxFile` UTF-16 units into `file_buffer`.
    let accepted = unsafe { GetOpenFileNameW(&mut params) };
    if accepted == 0 {
        // SAFETY: Read the common-dialog error on the same thread immediately after failure.
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(format!("文件选择窗口打开失败（0x{error:X}）"))
        };
    }

    let length = file_buffer
        .iter()
        .position(|&unit| unit == 0)
        .ok_or("文件路径过长")?;
    let path =
        PathBuf::from(String::from_utf16(&file_buffer[..length]).map_err(|_| "文件路径编码无效")?);
    validate_selected_executable(&path)
        .map(Some)
        .ok_or_else(|| "请选择存在的 EXE 文件".to_owned())
}

/// Non-Windows builds do not provide a native Windows file picker.
#[cfg(not(windows))]
pub fn pick_executable() -> Result<Option<PathBuf>, String> {
    Err("当前平台请手动输入游戏文件路径".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn filter_buffer_has_expected_pairs_and_double_nul_terminator() {
        let wide = wide_filter();
        let decoded = String::from_utf16_lossy(&wide);
        assert_eq!(
            decoded,
            "可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0"
        );
        assert!(wide.ends_with(&[0, 0]));
    }

    #[test]
    fn validation_accepts_only_existing_exe_files() {
        let directory = std::env::temp_dir().join(format!(
            "game-accelerator-file-dialog-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let exe = directory.join("Game.EXE");
        let text = directory.join("readme.txt");
        std::fs::write(&exe, b"stub").unwrap();
        std::fs::write(&text, b"text").unwrap();

        assert_eq!(validate_selected_executable(&exe), Some(exe.clone()));
        assert!(validate_selected_executable(&text).is_none());
        assert!(validate_selected_executable(&directory.join("missing.exe")).is_none());
        assert!(validate_selected_executable(&directory).is_none());

        std::fs::remove_dir_all(directory).unwrap();
    }
}
