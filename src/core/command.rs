use std::io::Read;
#[cfg(any(windows, test))]
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Resolve a bare tool name to a trusted absolute executable path.
///
/// Names with a path separator are kept as provided. Bare names resolve under
/// `system_root` (the Windows system directory) so the current directory and
/// PATH cannot inject an executable. `nvidia-smi` additionally falls back to
/// its trusted Program Files location when present.
#[cfg(any(windows, test))]
fn resolve_tool_path(name: &str, system_root: &Path, program_files: Option<&Path>) -> PathBuf {
    if name.contains(['\\', '/']) {
        return PathBuf::from(name);
    }
    let exe_name =
        if name.len() >= 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".exe") {
            name.to_string()
        } else {
            format!("{name}.exe")
        };
    let system_exe = system_root.join(&exe_name);
    let is_nvidia_smi =
        name.eq_ignore_ascii_case("nvidia-smi") || name.eq_ignore_ascii_case("nvidia-smi.exe");
    if !is_nvidia_smi {
        return system_exe;
    }
    if system_exe.is_file() {
        return system_exe;
    }
    if let Some(program_files) = program_files {
        let nvsmi = program_files
            .join("NVIDIA Corporation")
            .join("NVSMI")
            .join("nvidia-smi.exe");
        if nvsmi.is_file() {
            return nvsmi;
        }
    }
    system_exe
}

#[cfg(windows)]
fn windows_system_directory() -> PathBuf {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    const INITIAL_BUFFER_LEN: usize = 260;
    let mut buffer = vec![0u16; INITIAL_BUFFER_LEN];
    loop {
        // SAFETY: buffer is valid for buffer.len() UTF-16 code units and
        // GetSystemDirectoryW writes at most buffer.len() units including the
        // trailing NUL, returning the required length on truncation.
        let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if len == 0 {
            break;
        }
        if len < buffer.len() {
            return PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
        }
        buffer.resize(len + 1, 0);
    }
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map(|root| PathBuf::from(root).join("System32"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32"))
}

#[cfg(windows)]
fn windows_program_files() -> Option<PathBuf> {
    std::env::var_os("ProgramFiles").map(PathBuf::from)
}

/// Keep console utilities from opening a window over a running game.
pub fn hidden_command(name: &str) -> Command {
    #[cfg(not(windows))]
    {
        Command::new(name)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        let program = resolve_tool_path(
            name,
            &windows_system_directory(),
            windows_program_files().as_deref(),
        );
        let mut command = Command::new(program);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }
}

/// Drain both pipes while waiting, so a verbose child cannot block the timeout.
/// The command is terminated on timeout; command exit codes remain available to
/// callers and must still be checked before claiming success.
pub fn output_with_timeout(command: &mut Command, timeout: Duration) -> Result<Output, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动系统命令：{error}"))?;

    fn drain(
        mut pipe: impl Read + Send + 'static,
    ) -> std::sync::mpsc::Receiver<std::io::Result<Vec<u8>>> {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let result = pipe.read_to_end(&mut bytes).map(|_| bytes);
            let _ = sender.send(result);
        });
        receiver
    }

    let stdout = drain(child.stdout.take().expect("stdout is piped"));
    let stderr = drain(child.stderr.take().expect("stderr is piped"));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("系统命令超过 {} 秒，已停止等待", timeout.as_secs()));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("读取系统命令状态失败：{error}"));
            }
        }
    };

    // A descendant may inherit a pipe; do not let it make collection unbounded.
    let collect = |receiver: std::sync::mpsc::Receiver<std::io::Result<Vec<u8>>>| {
        receiver
            .recv_timeout(Duration::from_millis(500))
            .map_err(|_| "系统命令输出未关闭".to_string())?
            .map_err(|error| format!("读取系统命令输出失败：{error}"))
    };
    Ok(Output {
        status,
        stdout: collect(stdout)?,
        stderr: collect(stderr)?,
    })
}

pub fn run_hidden(name: &str, args: &[&str]) -> Result<Output, String> {
    output_with_timeout(hidden_command(name).args(args), Duration::from_secs(10))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "game-accelerator-command-{label}-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, b"").unwrap();
    }

    #[test]
    fn system_tools_resolve_under_system_directory() {
        let temp = temp_dir("system-tools");
        let system_root = temp.join("System32");
        let planted = temp_dir("planted-cwd").join("net.exe");
        std::fs::create_dir_all(&system_root).unwrap();
        touch(&planted);

        for name in ["powercfg", "net"] {
            let resolved = resolve_tool_path(name, &system_root, None);
            assert!(resolved.is_absolute());
            assert!(resolved.starts_with(&system_root));
            assert_eq!(resolved, system_root.join(format!("{name}.exe")));
            assert_ne!(resolved, planted);
        }
        std::fs::remove_dir_all(temp).unwrap();
        std::fs::remove_dir_all(planted.parent().unwrap()).unwrap();
    }

    #[test]
    fn nvidia_smi_resolves_only_from_trusted_locations() {
        let temp = temp_dir("nvidia-smi");
        let system_root = temp.join("System32");
        let program_files = temp.join("Program Files");
        let nvsmi = program_files
            .join("NVIDIA Corporation")
            .join("NVSMI")
            .join("nvidia-smi.exe");
        let system_exe = system_root.join("nvidia-smi.exe");

        assert_eq!(
            resolve_tool_path("nvidia-smi", &system_root, Some(&program_files)),
            system_exe
        );

        touch(&nvsmi);
        assert_eq!(
            resolve_tool_path("nvidia-smi", &system_root, Some(&program_files)),
            nvsmi
        );

        touch(&system_exe);
        assert_eq!(
            resolve_tool_path("nvidia-smi", &system_root, Some(&program_files)),
            system_exe
        );
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn tool_name_with_path_separator_is_preserved() {
        let system_root = Path::new(r"C:\Windows\System32");
        let explicit = r"C:\Tools\net.exe";
        assert_eq!(
            resolve_tool_path(explicit, system_root, None),
            PathBuf::from(explicit)
        );
    }

    #[cfg(windows)]
    #[test]
    fn hidden_command_uses_trusted_absolute_programs() {
        let temp = temp_dir("hidden-command");
        let planted = temp.join("net.exe");
        touch(&planted);
        let system_dir = windows_system_directory();
        assert!(system_dir.is_absolute());

        for name in ["powercfg", "net"] {
            let command = hidden_command(name);
            let program = Path::new(command.get_program());
            assert!(program.is_absolute(), "{name} resolved to {program:?}");
            assert!(program.starts_with(&system_dir));
            assert_eq!(program, system_dir.join(format!("{name}.exe")).as_path());
            assert_ne!(program, planted.as_path());
        }

        let nvidia = hidden_command("nvidia-smi");
        let program = Path::new(nvidia.get_program());
        assert!(program.is_absolute());
        assert!(
            program.starts_with(&system_dir)
                || windows_program_files().is_some_and(|root| {
                    program.starts_with(root.join("NVIDIA Corporation").join("NVSMI"))
                })
        );
        std::fs::remove_dir_all(temp).unwrap();
    }
}
