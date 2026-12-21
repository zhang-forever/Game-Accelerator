use std::path::{Path, PathBuf};

/// Convert a canonicalized Windows path into the ordinary drive or UNC form
/// that Explorer accepts on its command line.
fn strip_extended_path_prefix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let Some(rest) = text.strip_prefix(r"\\?\") else {
        return path.to_path_buf();
    };
    if rest
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("UNC\\"))
    {
        return PathBuf::from(format!(r"\\{}", &rest[4..]));
    }
    PathBuf::from(rest)
}

/// Format the Explorer command-line argument that selects a file. Explorer
/// requires the `/select,` switch to stay unquoted while the path is quoted.
fn format_explorer_select_arg(path: &Path) -> Result<String, String> {
    let display = path
        .to_str()
        .ok_or_else(|| "无法打开文件位置：程序路径包含无法识别的字符".to_string())?;
    if display.contains(['"', '\0', '\r', '\n']) {
        return Err("无法打开文件位置：程序路径包含无效字符".to_string());
    }
    Ok(format!("/select,\"{display}\""))
}

/// Open Explorer with the executable selected. Validation happens before
/// canonicalizing so missing or relative paths never reach the shell.
pub fn open_process_location(exe_path: &Path) -> Result<(), String> {
    if !exe_path.is_absolute() || !exe_path.is_file() {
        return Err("无法定位程序文件：路径不存在或不是可执行文件".to_string());
    }
    let canonical = exe_path
        .canonicalize()
        .map_err(|error| format!("无法确认程序位置：{error}"))?;
    if !canonical.is_file() {
        return Err("无法定位程序文件：目标不是文件".to_string());
    }
    let display_path = strip_extended_path_prefix(&canonical);
    let arg = format_explorer_select_arg(&display_path)?;
    let explorer = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("explorer.exe"))
        .unwrap_or_else(|| PathBuf::from("explorer.exe"));
    let mut command = std::process::Command::new(explorer);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.raw_arg(arg);
    }
    #[cfg(not(windows))]
    {
        command.arg(arg);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("无法打开文件位置：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_process_location_rejects_relative_and_missing_paths() {
        assert!(open_process_location(Path::new("relative-app.exe")).is_err());
        let missing = std::env::temp_dir().join(format!(
            "missing-game-accelerator-location-{}.exe",
            std::process::id()
        ));
        assert!(open_process_location(&missing).is_err());
    }

    #[test]
    fn explorer_location_strips_extended_path_prefixes() {
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"\\?\C:\Apps\Game.exe")),
            PathBuf::from(r"C:\Apps\Game.exe")
        );
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"\\?\UNC\server\share\Game.exe")),
            PathBuf::from(r"\\server\share\Game.exe")
        );
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"\\?\unc\server\share\Game.exe")),
            PathBuf::from(r"\\server\share\Game.exe")
        );
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"C:\Apps\Game.exe")),
            PathBuf::from(r"C:\Apps\Game.exe")
        );
        assert_eq!(
            strip_extended_path_prefix(Path::new(r"\\?\中文\app.exe")),
            PathBuf::from(r"中文\app.exe")
        );
    }

    #[test]
    fn explorer_select_argument_keeps_switch_unquoted_and_path_quoted() {
        assert_eq!(
            format_explorer_select_arg(Path::new(r"C:\Program Files (x86)\App\app.exe")),
            Ok(r#"/select,"C:\Program Files (x86)\App\app.exe""#.to_string())
        );
        assert_eq!(
            format_explorer_select_arg(Path::new(r"C:\Apps, Tools\app.exe")),
            Ok(r#"/select,"C:\Apps, Tools\app.exe""#.to_string())
        );
        for invalid in [
            r#"C:\Apps\bad"name.exe"#,
            "C:\\Apps\\line\nbreak.exe",
            "C:\\Apps\\carriage\rreturn.exe",
            "C:\\Apps\\nul\0byte.exe",
        ] {
            assert!(
                format_explorer_select_arg(Path::new(invalid)).is_err(),
                "{invalid}"
            );
        }
    }
}
