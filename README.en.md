# Game Accelerator

A Windows 10/11 tool for managing local resources and game settings, built with Rust and egui. The current local source version is **1.7.0**; the four competitive presets (VALORANT, League of Legends, CrossFire, and NZM Future) are shortcuts, and any game EXE works through manual entry, the native Browse EXE picker, or the detected-games list.

[简体中文](README.md) · [GitHub Releases](https://github.com/zhang-forever/Game-Accelerator/releases) · [MIT](LICENSE)

Version 1.7.0 defaults to the Liquid Glass dark theme with translucent glass cards, flowing borders, and soft motion; the top bar switches live between Liquid Glass, Pure White, and Pure Black themes. Performance Overview brings game presets, session controls, and resource cards of equal width together: the CPU card shows live frequency, power, and ACPI thermal-zone temperature, the GPU card shows utilization and dedicated VRAM, and telemetry tabs cover live curves, Disk and Network, and thread load. Process Management offers three views: Categories, Process Tree, and Process List, including Disk I/O and opening a process's file location in Explorer. System Optimization includes system settings and a reversible Startup Apps manager. The Save and Restore Defaults buttons stay at the bottom of Preferences, which also offers an opt-in session-scoped target game priority boost, arbitrary game EXE selection, a native Browse EXE picker, and the full detected-games list. Sampling and UI repainting rates drop automatically while the window is minimized. The default window is 1280×800, with a minimum size of 880×560 and scrollable page content.

![Game Accelerator Performance Overview](docs/screenshot.png)

## Release notes

### v1.7.0

- Skip UI drawing while minimized, reduce process monitoring overhead, and correct traffic readings during network adapter refreshes.
- Recover power and Game Mode settings after a crash and keep priority rollback records when switching games.
- Improve process trees, startup lists, and narrow window layouts. Save settings and read graphics preferences in the background. Compress the full bundled font.

[Release notes and downloads](https://github.com/zhang-forever/Game-Accelerator/releases/tag/v1.7.0) · [Full changelog](https://github.com/zhang-forever/Game-Accelerator/compare/v1.6.0...v1.7.0)

### v1.6.0

This release refreshes the interface and interaction design, adds the Liquid Glass dark theme, reduces the theme list to three, and unifies typography and layout spacing.

#### Highlights

- **Liquid Glass theme**: the default dark theme uses translucent glass cards, a soft ambient gradient backdrop, white hairline borders, and a top edge highlight, with flowing hover borders and glow.
- **Interface motion**: click ripples and hover shimmer on primary buttons, a liquid-metal logo badge, jelly toggle switches, smoothed charts with gradient fills, an activity orb for active states, and animated navigation selection.
- **Three themes**: Liquid Glass, Pure White, and Pure Black, switchable live from the top bar.

#### Improvements

- Unified type scale for page titles, card headings, body text, captions, and metric values.
- Refined spacing across the sidebar, content margins, card gaps, and button heights; fixed the clipped save footer on Preferences.
- Smoothed chart curves with lighter fills and glow to reduce visual weight on glass surfaces.
- Throttled animation repaints so the idle UI no longer refreshes at high frequency.
- Legacy theme values in existing configs migrate automatically to Pure White or Pure Black.

#### Compatibility and safety

- Boost logic, config structure, and restore behavior are unchanged; the app still runs without elevation by default.
- Buttons now expose accessibility roles and labels.

#### Verification

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets --release -- -D warnings`
- `cargo test --locked --release` (236 passed)
- GUI smoke captures verified for all three themes
- GitHub Actions: Windows CI, macOS cross-check, and Release workflows

**Full changelog**: https://github.com/zhang-forever/Game-Accelerator/compare/v1.5.0...v1.6.0

Downloads and checksum files are available under [GitHub Releases](https://github.com/zhang-forever/Game-Accelerator/releases/tag/v1.6.0).

### v1.5.0

This release adds universal game support, automatic hardware detection, a session ledger with abnormal-exit warnings, recoverable GPU preference management, per-game profiles, a whitelist editor, and bulk process actions, and bundles HarmonyOS Sans with cleaner UI copy and faster startup behavior.

#### New features

- **Universal game support**: Built-in presets are shortcuts; any game EXE can be accelerated by typing its name/path, using the native Browse EXE picker, or choosing from the full detected-games list in Preferences. Discovery now covers Epic, GOG, EA, Ubisoft, Battle.net, Xbox, and HoYoPlay folders and reads Steam `libraryfolders.vdf` for custom libraries.
- **Automatic hardware detection**: On startup the app detects the CPU model and core/thread count, total memory, and every GPU's model, dedicated VRAM, driver version, and driver date (NVIDIA / AMD / Intel), filtering duplicate virtual display mirrors. Results appear under Preferences → Local hardware and on the GPU page, and are included in diagnostics.
- **Session ledger and abnormal-exit warning**: The app keeps the last 20 boost sessions plus an active-session marker; if the previous session did not restore cleanly, the next launch shows a warning. System Optimization now has a Diagnostics and Logs card to generate a diagnostic report, show the error-log path, and list recent sessions.
- **Recoverable GPU preferences**: Shows each game's current GPU preference (high performance / power saving / Windows default / custom / unsupported); records the exact previous value before writing and supports single-item restore plus Undo last batch; batch changes require confirmation and manual paths are validated while typing.
- **Per-game profiles**: Override high-performance power, Windows Game Mode, and target-game priority per game while inheriting global defaults for everything else; Start Boost uses the effective settings for the selected game.
- **Whitelist editor and bulk process actions**: Preferences gains a protection-list editor (default entries are read-only, user entries can be added/removed, and conflicts with the cleanup list are resolved automatically); the process list supports multi-select bulk termination and adding to cleanup/protection lists; the 200-row display limit is explicit and offers Show all.

#### Optimizations

- External tools resolve through trusted absolute system paths so elevated runs cannot be redirected by same-named executables in the current directory.
- Priority tracking retries with backoff after failures, resets when the target game or option changes mid-session, and re-applies after a game restarts.
- PDH samplers automatically rebuild after repeated failures; GPU usage/VRAM and CPU frequency/power/thermal sampling allocate less; `nvidia-smi` is queried only when an NVIDIA adapter exists and backs off after failures.
- The process list uses row virtualization and cached closeable/protected flags; close confirmation no longer clones the whole list; running-game checks stop allocating per process per frame.
- Game scanning enumerates logical drives, reducing useless disk probing and lowercase allocations during startup.
- Bundled HarmonyOS Sans SC with Microsoft YaHei fallback for consistent Chinese/English typography; developer-facing notes and redundant gray text were removed in favor of concise black descriptions; card spacing and equal-height layout were refined; the default window grew to 1280×800; light themes use deeper colors.

#### Compatibility and safety

- Continues to run with standard privileges; closing processes, changing system settings, and priority boost run only after explicit actions, and session end restores the original settings.
- Full-process memory trimming stays disabled and no background process is stopped by default; game, anti-cheat, and voice processes stay protected.
- Startup items now include the current-user 32-bit Run view; process operations verify start/creation time to reduce PID-reuse risk.
- Added a local `error.log` in the config directory.
- CI adds macOS cross-compilation and cross-target clippy checks (compile-only; functionality remains Windows-only); the release workflow now uses explicit `docs/release-notes/<tag>.md` notes.

#### Known limitations

- CPU package temperature and non-NVIDIA GPU temperature still require a kernel driver or vendor SDK; ACPI thermal-zone temperature is not a CPU core temperature.
- GPU temperature is shown only for NVIDIA with `nvidia-smi`; with multiple NVIDIA GPUs the first device is used.
- Per-game profiles cover only session-level toggles (power, Game Mode, target-game priority); bulk process actions are available in the process list view.
- Installers are not code-signed; SmartScreen may warn about an unknown publisher.

#### Verification

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets --release -- -D warnings`
- `cargo test --locked --release` (236 tests passed)
- Windows release build, read-only diagnostics, and 1280×800 / 880×560 GUI smoke tests passed
- GitHub Actions: Windows CI, macOS cross-checks, and Release workflow

**Full changelog**: https://github.com/zhang-forever/Game-Accelerator/compare/v1.4.0...v1.5.0

Downloads and checksum files are available under [GitHub Releases](https://github.com/zhang-forever/Game-Accelerator/releases/tag/v1.5.0).

### v1.4.0

This release adds CPU/GPU hardware telemetry, reduces monitoring and UI overhead, and introduces an optional session-scoped target game priority boost.

#### New features

- **Live CPU telemetry**: The CPU card in Performance Overview now shows live frequency (Windows performance counters), package power (Windows Energy Meter), and ACPI thermal-zone temperature; each item is hidden automatically when the system does not expose the corresponding counter.
- **Vendor-neutral GPU monitoring**: GPU utilization and dedicated VRAM usage now come from the Windows `GPU Engine` / `GPU Adapter Memory` performance counters (AMD / Intel / NVIDIA); adapter model and total VRAM come from DXGI, and metrics are matched to the same adapter by LUID (hybrid systems prefer the discrete GPU). NVIDIA GPUs still add temperature and driver details when `nvidia-smi` is available.
- **Target game priority boost (off by default)**: When enabled under Preferences → One-click boost options, starting a boost or detecting the selected game during a session raises only that game's process above normal priority; the original priority is restored on stop or normal exit. It also supports the game exiting and restarting within the session and verifies process creation time to avoid PID reuse.
- **Automatic slowdown when minimized**: While the window is minimized, monitoring sample rates and UI repaint rates are reduced (CPU/memory 2s, process/disk 5s, GPU 5s, UI 2s), returning to normal immediately when restored.

#### Optimizations

- The active power scheme is read through the Windows API instead of periodically spawning `powercfg`.
- `nvidia-smi` is queried only when an NVIDIA adapter exists, and retries back off after failures (60s / 120s minimized); transient GPU metric misses keep the last valid reading.
- Monitor snapshots use shared `Arc` storage and process-name sets are no longer deep-cloned on UI refresh; CPU power and thermal-zone readings are sampled every 2s (4s minimized).
- Process close, background cleanup, and priority restore now validate process start time / Win32 creation time to reduce misuse from PID reuse.
- GPU detection state is separated from live readings: when the system lacks GPU performance counters, the detected adapter model and VRAM are still shown, and missing metrics are displayed as "—".
- Dashboard game presets, GPU scan lists, and other UI views reduce per-frame allocations and whole-table clones.

#### Compatibility and safety

- Continues to run with standard privileges; closing processes, changing system settings, and priority boost run only after explicit actions.
- Session end or normal exit restores the power plan, Windows Game Mode, and target game process priority.
- Full-process memory trimming remains disabled and no background process is stopped by default; game, anti-cheat, and voice processes remain protected.
- Added macOS cross-compilation checks (`aarch64-apple-darwin`, `x86_64-apple-darwin`, `-D warnings`); non-Windows targets compile with zero warnings (functionality remains Windows-oriented).

#### Known limitations

- CPU package core temperature and non-NVIDIA GPU temperature require a kernel driver or vendor SDK and are not provided in this release; ACPI thermal-zone temperature comes from the system thermal zone and is not a CPU core temperature.
- GPU temperature and driver details are shown only for NVIDIA with `nvidia-smi` available; with multiple NVIDIA GPUs, temperature comes from the first device.
- Installers are not code-signed; SmartScreen may warn about an unknown publisher.

#### Verification

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets --release -- -W clippy::all`
- `cargo test --locked --release` (169 tests passed)
- Windows release build, read-only diagnostics, and GUI smoke test passed
- GitHub Actions: Windows CI, `macos-cross-check`, and Release workflows all passed

**Full changelog**: https://github.com/zhang-forever/Game-Accelerator/compare/v1.3.1...v1.4.0

Downloads and checksum files are available under [GitHub Releases](https://github.com/zhang-forever/Game-Accelerator/releases/tag/v1.4.0).

## Try it on your PC

If you have a portable package, extract all files into a directory you can write to, then double-click `GameAccelerator\Start.cmd`. Settings live in the adjacent `data` directory. The app starts with standard user privileges; use its administrator button when a specific operation needs UAC elevation.

You can also use the Windows installer (MSI): run it, choose any writable directory in the wizard (for example `D:\software\GameAccelerator`), and finish. Installation and removal need no administrator privileges, Start Menu and Desktop shortcuts are created automatically, and the app can be uninstalled from Windows Settings > Apps or Control Panel > Programs and Features.

To run from this repository:

1. Prepare Windows x64, the Rust MSVC toolchain, Visual Studio C++ Build Tools, and the Windows SDK.
2. Run `cargo run --release` from the repository root to launch the GUI. To create distribution files, run `scripts\build-local.ps1` to build the unpacked portable directory `dist\GameAccelerator` and the portable ZIP package under `dist\`, or `scripts\build-installer.ps1` for the MSI installer.

   ```powershell
   cargo run --release
   ```

3. Choose a game preset in “性能概览” (Performance Overview) or “偏好设置” (Preferences), or enter/browse any game EXE, and keep the default options for the first trial. Click “启动加速” (Start Boost) and keep the app running during your game.
4. Click “停止并恢复原设置” (Stop and Restore Original Settings) or close the app normally after playing to restore the power plan, Windows Game Mode, and (when enabled) target-game priority settings that were active before the session. Check the status messages for the result.

The local source can build both a 1.7.0 portable ZIP and a Windows MSI installer. For GitHub downloads, check the versions and attachments listed on Releases. The older v1.0.0 EXE does not include the session restoration and defaults described here.

## Defaults and restoration

Windows Game Mode and a high-performance power plan are enabled for a boost session by default. **Background process termination is disabled by default.** System-wide process memory trimming is disabled. Raising the target game's process priority is disabled by default and can be enabled in Preferences; it only affects the selected game and is restored when the session ends. Built-in presets are shortcuts for common competitive games; any game EXE can identify the target process through manual entry, Browse EXE, or the detected-games list.

| Operation | When it runs | After stopping or closing |
|-----------|--------------|---------------------------|
| Session power plan and Game Mode | After manually starting boost | Attempts to restore the previous settings; reports restoration failures |
| Background process termination | When enabled by the user, or manually on the process page | Closed applications are not restarted; unsaved work cannot be recovered |
| System-wide memory trimming | Disabled | Does not trim all system processes |
| Target game priority boost | When enabled by the user and the selected game is running at boost start or is detected (including a relaunch) during the session | Attempts to restore the original priority on stop or exit |
| Manual changes on System Optimization or GPU Settings | When the user clicks a control | Remain applied, sometimes requiring a restart; excluded from session restoration |

Normal stopping or closing runs session restoration. Before changing the power plan or Game Mode, the app saves the previous values. After a crash, reopen it with the same configuration directory and click “恢复电源与游戏模式”. Recovery skips values that no longer match what the boost applied. It cannot reopen closed programs, restore process priorities, or reconstruct values from older text-only markers. Check the results in Windows. A high-performance power plan may increase power use, fan noise, and temperature.

On Windows, the dashboard reports total physical disk traffic. Per-process I/O on the Processes page may add up to a different value. Minimizing the window skips UI drawing while monitoring, priority tracking, and shutdown restoration continue. The full HarmonyOS Sans SC font ships compressed. Startup no longer loads a second copy of a Chinese font from the system.

This tool manages local resources and Windows settings. FPS and online latency effects require measurements on the actual PC and game. The project has no game-vendor anti-cheat compatibility certification. Keep the defaults for the first trial of a game covered by a built-in competitive preset.

## Features and input requirements

- Performance Overview displays CPU (live frequency, power, ACPI thermal-zone temperature), memory, GPU, and process information; its telemetry card includes Live Curves, Disk and Network, and Thread Load tabs. CPU power comes from Windows Energy Meter; thermal-zone temperature is the system ACPI reading (hidden when unavailable and not a core temperature). GPU utilization and dedicated memory come from the Windows GPU Engine and GPU Adapter Memory performance counters (vendor-neutral when the system exposes them); adapter model comes from DXGI, while NVIDIA driver version and temperature are added from `nvidia-smi` when available. Monitoring sampling and UI refresh rates are reduced automatically while the window is minimized and restored immediately when it returns.
- Process Management offers three views: Categories, Process Tree, and Process List, covering an expanded set of process categories, showing Disk I/O, and offering Open File Location in Explorer, with search, sorting, and confirmation before termination. Save application work first; the protected list does not establish that every third-party application can be closed safely.
- System Optimization offers manual power, Game Mode, and other settings plus a reversible Startup Apps manager. Disabling a startup entry uses the Windows StartupApproved mechanism and can be undone at any time; the GUI reports unavailable features or insufficient permissions.
- Game process identification accepts an **EXE filename or full path**, such as `VALORANT-Win64-Shipping.exe`; any game works without matching a built-in preset. In Preferences you can also click Browse EXE to open the native file dialog or pick from the detected-games list.
- GPU Settings performs a read-only scan of common local game library directories (WeGame, Steam including custom libraries from `libraryfolders.vdf`, Riot, Epic, GOG, EA / Origin, Ubisoft, Battle.net, Xbox, HoYoPlay, and others) to discover installed games without modifying those directories; Preferences also lists all detected games and lets you select any as the target game. Detected games can be set to the Windows high-performance GPU preference in one click, individually or all at once; other games still accept a full EXE path entered manually.
- Preferences manages the background cleanup blacklist. Legacy or invalid entries (protected or on the allow list) are marked and can be removed with “清理无效项” (Clean Invalid Items) or “一键清空” (Clear All); long lists are collapsed by default and can be expanded.
- Windows per-application GPU preferences require the **absolute path of an existing EXE**, such as `E:\Games\Example\game.exe`. A filename alone cannot identify the application for this setting.
- Windows GPU preferences depend on the GPU, driver, and Windows support. Check the actual result in the GUI. CPU core parking changes, NVIDIA PowerMizer registry changes, and telemetry task disabling have been removed or disabled. The app does not launch games automatically.

## Local build, portable package, and MSI installer

```powershell
git clone https://github.com/zhang-forever/Game-Accelerator.git
cd Game-Accelerator
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-local.ps1
```

The script runs `cargo build --locked --release`, does not install tools or change system settings, and preserves environment configuration such as `CARGO_HOME`. To package an existing release build:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-local.ps1 -SkipBuild
```

It reads `target\release\game-accelerator.exe` by default, or the equivalent path under `CARGO_TARGET_DIR` when set. Use `-OutputDirectory <directory>` to change the output location; relative paths are resolved from the repository root. Default outputs:

```text
dist/
├── GameAccelerator/
│   ├── game-accelerator.exe
│   ├── Start.cmd
│   ├── Diagnostics.cmd
│   ├── 使用说明.txt
│   └── SHA256SUMS.txt
├── GameAccelerator-1.7.0-windows-x64.zip
└── GameAccelerator-1.7.0-windows-x64.zip.sha256
```

Packaging preserves existing directories. The ZIP includes only the distribution files above and excludes runtime `data`, configuration, and diagnostic reports. Use `Get-FileHash -Algorithm SHA256` to compare ZIP and EXE hashes with the supplied checksum files.

Double-clicking the EXE also works and uses the user's configuration directory by default. `Start.cmd` passes `--config-dir "%~dp0data"` to keep portable configuration separate. Automatic tray behavior and automatic boost on startup are not implemented.

### MSI installer

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-installer.ps1
```

Pass `-SkipBuild` to package an existing release build. The script reads the version from `Cargo.toml` and uses `target\release\game-accelerator.exe` (or the equivalent path under `CARGO_TARGET_DIR`), verifies that the EXE is Windows x64, builds with WiX v5, and accepts `-OutputDirectory`. Install the WiX v5 command-line tool first:

```powershell
dotnet tool install --global wix --version 5.0.2
wix extension add -g WixToolset.UI.wixext/5.0.2
```

Default outputs:

```text
dist/
├── GameAccelerator-1.7.0-windows-x64.msi
└── GameAccelerator-1.7.0-windows-x64.msi.sha256
```

The MSI installs per user: the wizard accepts any writable directory and defaults to `%LOCALAPPDATA%\Programs\Game Accelerator`. It creates Start Menu and Desktop shortcuts, requires no administrator privileges, and replaces older versions through a fixed UpgradeCode. The installer definition lives in `wix/main.wxs` and the license text in `wix/License.rtf`.

## Diagnostics and troubleshooting

Double-click `Diagnostics.cmd` in the portable directory and wait for completion. Success produces `data\diagnostics.toml`; failures display the exit code. Diagnostics read system state and write the report without starting boost or changing power, registry, service, or process settings. The CLI entry point is `game-accelerator.exe --diagnose <report-file>` and accepts `--config-dir <directory>`; normal GUI use requires no CLI options. The wrapper uses `start /wait` to wait for the GUI-subsystem EXE and read its actual exit code.

| Problem | Action |
|---------|--------|
| Cargo, linker, or SDK missing on the first run | Install the Rust MSVC toolchain and Visual Studio C++ Build Tools/Windows SDK, reopen the terminal, and retry; a prebuilt portable package needs no build tools |
| Cannot write configuration or the report | Move the entire portable directory to a writable location; extract the ZIP before use and avoid protected installation directories |
| An operation reports insufficient privileges | Check the specific failure, then use the app's administrator button if that operation requires elevation and review the UAC prompt |
| Game process not found | Launch the game and check its actual EXE; launchers and the running game may have different names |
| No GPU temperature | GPU utilization and memory usage come from Windows PDH counters (`GPU Engine` / `GPU Adapter Memory`); model and VRAM come from DXGI. When PDH counters are unavailable, utilization and memory usage can fall back to `nvidia-smi`; when DXGI is unavailable, model and VRAM can fall back to `nvidia-smi`. Temperature is shown only for NVIDIA GPUs when the driver and `nvidia-smi` are available. |
| A setting remains changed after stopping | Check restoration errors; manual page actions and closed applications are excluded from automatic restoration |

## Development and verification

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --release -- -W clippy::all
cargo test --locked --release
cargo build --locked --release
```

For a local GUI check, `game-accelerator.exe --smoke-test <directory>` uses the actual egui renderer to save six PNGs: the five pages plus the advanced process list view, along with `report.toml`. It filters interactive input while preserving the normal visual appearance. It does not start boost, save configuration, or change power, registry, service, or process settings. For example:

```powershell
.\target\release\game-accelerator.exe --smoke-test .\ui-smoke
.\target\release\game-accelerator.exe --window-size 880x560 --smoke-test .\ui-smoke-small
```

`--window-size <widthxheight>` sets the initial window dimensions. The second command checks the minimum window layout. Captures are named `dashboard.png`, `settings.png`, `gpu.png`, `system.png`, `processes.png`, and `process-list.png`.

CI runs these checks, read-only diagnostics, and portable and MSI packaging, then uploads the ZIP, MSI, and checksum files. The version-tag workflow builds and publishes the EXE, ZIP, MSI, and checksums. Editing the workflow alone does not publish a release.

Key paths: `src/app.rs` manages the GUI and sessions, `src/config` persists settings, `src/core` wraps system operations, `src/monitor` collects metrics, `src/ui` implements pages, `scripts/build-local.ps1` produces the portable ZIP, and `scripts/build-installer.ps1` produces the MSI installer.

When reporting a problem, include the app version, Windows version, failed action, and status message. A diagnostic report can help identify system and permission issues.

## License

[MIT](LICENSE) © 2026 mi
