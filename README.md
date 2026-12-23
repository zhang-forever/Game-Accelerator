# Game Accelerator · 游戏加速器

Windows 10/11 本机资源与游戏设置管理工具，使用 Rust 和 egui。当前本地源码版本为 **1.7.0**，内置无畏契约、英雄联盟、穿越火线、逆战：未来四款竞技游戏预设作为快捷入口，并支持任意游戏 EXE（手动填写、原生「浏览 EXE…」或从已检测到的游戏中选择）。

[English](README.en.md) · [GitHub Releases](https://github.com/zhang-forever/Game-Accelerator/releases) · [MIT](LICENSE)

1.7.0 默认使用液态玻璃深色主题，采用半透明玻璃卡片、流光边框与柔和动效，顶部栏可实时切换液态玻璃、纯白、纯黑三套主题。「性能概览」首页集中显示游戏预设、会话入口和等宽资源卡，CPU 卡片提供实时频率、功耗与 ACPI 热区温度，显卡卡片显示 GPU 占用率与专用显存，遥测区域提供实时曲线、磁盘与网络、线程负载页签；「进程管理」提供分类概览、进程树与进程列表三种视图，显示磁盘 I/O 并可在资源管理器中定位程序文件；「系统优化」提供系统设置与可随时恢复的开机启动项管理；「偏好设置」的保存与恢复默认按钮固定在底部，并可开启会话级目标游戏优先级提升，支持选择任意游戏 EXE、浏览本机 EXE 与查看全部已检测到的游戏。窗口最小化时自动降低采样与界面重绘频率。默认窗口为 1280×800，最小支持 880×560，页面内容可滚动查看。

![Game Accelerator 性能概览](docs/screenshot.png)

## 版本发布说明

### v1.7.0

- 最小化时暂停界面绘制，降低后台进程统计开销，修复网卡刷新时的流量读数。
- 增加异常退出后的电源与游戏模式恢复入口，修复切换目标游戏时可能丢失优先级恢复记录的问题。
- 优化进程树、启动项列表和窄窗口布局。配置保存与显卡偏好读取在后台执行，内置字体压缩分发。

[发布说明与下载](https://github.com/zhang-forever/Game-Accelerator/releases/tag/v1.7.0) · [完整变更](https://github.com/zhang-forever/Game-Accelerator/compare/v1.6.0...v1.7.0)

### v1.6.0

本次版本重做界面视觉与交互，新增液态玻璃深色主题，精简主题数量，并统一字体层级与布局排版。

#### 新增功能

- **液态玻璃主题**：默认主题改为深色液态玻璃，使用半透明玻璃卡片、柔和环境渐变背景、白色细描边与顶部高光边；hover 时显示流光边框与光晕。
- **界面动效**：主按钮点击水波纹与 hover 扫光、液态金属 Logo、果冻回弹开关、平滑折线图与渐变面积填充、活动状态光球、导航选中过渡。
- **主题精简**：仅保留液态玻璃、纯白、纯黑三套主题，顶部栏实时切换。

#### 优化

- 统一字体层级：页面标题、卡片标题、正文、说明文字与指标数值使用一致的字号体系，中文显示更清晰。
- 优化布局留白：加宽侧边栏、调整内容区边距与卡片间距、统一按钮高度，修正偏好设置页底部保存区被裁切的问题。
- 折线图改为平滑曲线，减淡面积填充与光晕，降低玻璃主题下的视觉重量。
- 限制动画重绘频率，避免空闲时持续高频刷新。
- 旧配置中的历史主题值自动映射到纯白或纯黑主题。

#### 兼容性与安全

- 不改变加速逻辑、配置结构与恢复行为，继续以普通权限运行。
- 新增按钮无障碍角色与文本信息。

#### 验证

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets --release -- -D warnings`
- `cargo test --locked --release`（236 项通过）
- 三套主题 GUI smoke test 截图核对通过
- GitHub Actions：Windows CI、macOS 交叉检查与 Release 工作流

**完整变更**：https://github.com/zhang-forever/Game-Accelerator/compare/v1.5.0...v1.6.0

下载附件与校验文件见 [GitHub Releases](https://github.com/zhang-forever/Game-Accelerator/releases/tag/v1.6.0)。

### v1.5.0

本次版本新增任意游戏支持、本机硬件自动识别、会话记录与异常退出提醒、GPU 首选项可恢复管理、按游戏配置档案、白名单编辑与批量进程操作，并内置 HarmonyOS Sans 字体、精简界面文案与优化启动体验。

#### 新增功能

- **任意游戏支持**：内置预设仅作为快捷入口，所有游戏 EXE 都可作为加速目标：可手动填写、通过原生「浏览 EXE…」选择，或从「偏好设置」的全部已检测游戏列表中选择。游戏扫描新增 Epic、GOG、EA、Ubisoft、Battle.net、Xbox、HoYoPlay 等常见平台目录，并读取 Steam `libraryfolders.vdf` 发现自定义库。
- **本机硬件自动识别**：启动时自动检测 CPU 型号与核心/线程数、内存总量、全部显卡的型号、专用显存、驱动版本与日期（支持 NVIDIA / AMD / Intel），并过滤虚拟显示镜像造成的重复项；显示在「偏好设置 → 本机硬件」与「显卡设置」页，诊断报告同步记录。
- **会话记录与异常退出提醒**：本地保存最近 20 次加速会话及进行中标记；上次会话未正常恢复时，下次启动会显示提醒。「系统优化」新增「诊断与日志」卡片，可一键生成诊断报告、查看错误日志路径和最近会话记录。
- **GPU 首选项可恢复管理**：显示每个游戏当前的高性能/省电/系统默认/自定义显卡偏好状态；写入前精确记录原值，支持单个游戏恢复原设置和「撤销上次批量」；批量设置前弹窗确认，手动路径输入时即时校验。
- **按游戏配置档案**：可为不同游戏分别覆盖高性能电源、Windows 游戏模式和目标游戏优先级，其余设置继承全局默认；启动加速使用当前游戏的有效配置。
- **保护名单与进程批量操作**：偏好设置新增保护名单编辑器（默认项只读、用户项可增删，并自动处理与清理名单的冲突）；进程列表支持多选批量结束、加入清理名单或保护名单；200 项显示上限会明确提示并支持「显示全部」。

#### 优化

- 外部命令改用受信任的系统绝对路径，避免高权限运行时被当前目录同名程序影响。
- 优先级追踪在失败后自动退避重试；会话中切换目标游戏或开关选项会重置状态；游戏退出后重新启动会重新应用优先级。
- PDH 采样连续失败后自动重建；GPU 占用、显存与 CPU 频率/功耗/热区采集减少临时内存分配；`nvidia-smi` 仅在存在 NVIDIA 显卡时查询，失败后退避重试。
- 进程列表改用虚拟化渲染并缓存可关闭/保护状态，关闭确认不再复制整份列表；进程运行检测不再每帧为所有进程分配字符串。
- 游戏扫描使用逻辑驱动器枚举，减少启动时的无效磁盘访问与小写分配。
- 内置 HarmonyOS Sans SC 字体并保留微软雅黑后备，统一中英文显示；移除技术实现说明和冗余灰色文字，改为简洁黑色功能说明；调整卡片间距与等高布局；默认窗口放大到 1280×800；浅色主题配色加深。

#### 兼容性与安全

- 继续以普通权限运行；关闭进程、修改系统设置与优先级提升仅在显式操作后执行，会话结束恢复原设置。
- 全进程内存裁剪保持禁用，默认不结束后台进程；游戏、反作弊与语音进程继续受保护。
- 开机启动项补全当前用户 32 位 Run 视图；修改进程前校验启动时间 / Win32 创建时间，降低 PID 复用风险。
- 新增本地 `error.log` 错误日志（保存在配置目录）。
- CI 新增 macOS 交叉编译与交叉 clippy 检查（仅编译验证，软件功能仍面向 Windows）；发布工作流改为使用 `docs/release-notes/<tag>.md` 显式发布说明。

#### 已知限制

- CPU 封装核心温度与非 NVIDIA 显卡温度仍需要内核驱动或厂商 SDK；ACPI 热区温度不等同于 CPU 核心温度。
- GPU 温度仅在 NVIDIA 且 `nvidia-smi` 可用时显示；多 NVIDIA 显卡时温度取首个设备。
- 按游戏配置仅覆盖会话级开关（电源、游戏模式、目标游戏优先级）；批量进程操作在进程列表视图提供。
- 安装包未做代码签名，SmartScreen 可能提示未知发布者。

#### 验证

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets --release -- -D warnings`
- `cargo test --locked --release`（236 项通过）
- Windows release 构建、只读诊断、1280×800 与 880×560 GUI smoke test 通过
- GitHub Actions：Windows CI、macOS 交叉检查与 Release 工作流

**完整变更**：https://github.com/zhang-forever/Game-Accelerator/compare/v1.4.0...v1.5.0
下载附件与校验文件见 [GitHub Releases](https://github.com/zhang-forever/Game-Accelerator/releases/tag/v1.5.0)。

### v1.4.0

本次版本补全了 CPU/GPU 硬件监控指标、降低了监控与界面的资源占用，并新增可选的会话级目标游戏优先级提升。

#### 新增功能

- **CPU 实时遥测**：性能概览的 CPU 卡片新增实时频率（Windows 性能计数器）、封装功耗（Windows Energy Meter）与 ACPI 热区温度；系统不提供对应计数器时自动隐藏。
- **通用 GPU 监控**：GPU 占用率与专用显存占用改由 Windows `GPU Engine` / `GPU Adapter Memory` 性能计数器读取，支持 AMD / Intel / NVIDIA；显卡型号与显存总量来自 DXGI，并按适配器 LUID 绑定同一块显卡（混合显卡优先展示独立显卡）。NVIDIA 显卡在 `nvidia-smi` 可用时继续补充温度与驱动版本。
- **目标游戏优先级提升（默认关闭）**：在「偏好设置 → 一键加速选项」开启后，启动加速或在会话期间检测到目标游戏启动时，仅将所选游戏进程提升到高于正常优先级；停止加速或正常退出时恢复原优先级。支持游戏在会话内退出后重新启动，并校验进程创建时间避免 PID 复用。
- **窗口最小化自动降频**：窗口最小化时自动降低监控采样频率与界面重绘频率（CPU/内存 2s、进程/磁盘 5s、GPU 5s、界面 2s），恢复窗口后立即回到正常档位。

#### 优化

- 当前电源方案改用系统 API 读取，不再周期性启动 `powercfg`。
- `nvidia-smi` 仅在存在 NVIDIA 显卡时查询，失败后退避重试（60s / 最小化 120s）；GPU 指标瞬时缺测时保留最近有效读数。
- 监控快照改为 `Arc` 共享，进程名集合不再随界面刷新深拷贝；CPU 功耗与热区温度改为 2s 采样（最小化 4s）。
- 进程结束、后台清理与优先级恢复增加进程启动时间 / Win32 创建时间校验，降低 PID 复用导致的误操作风险。
- GPU 检测状态与实时读数分离：系统未提供 GPU 性能计数器时，仍可显示已识别显卡的型号与显存，缺失指标以「—」展示。
- 首页游戏预设、显卡扫描列表等界面减少每帧内存分配与整表克隆。

#### 兼容性与安全

- 继续以普通权限运行；关闭进程、修改系统设置与优先级提升仅在显式操作后执行。
- 会话结束或正常退出时恢复电源方案、Windows 游戏模式与目标游戏进程优先级。
- 全进程内存裁剪保持禁用，默认不结束任何后台进程；游戏、反作弊与语音进程继续受保护。
- 新增 macOS 交叉编译检查（`aarch64-apple-darwin`、`x86_64-apple-darwin`，`-D warnings`），非 Windows 目标保持零警告编译通过（软件功能仍面向 Windows）。

#### 已知限制

- CPU 封装核心温度与非 NVIDIA 显卡温度需要内核驱动或厂商 SDK，本版本不提供；ACPI 热区温度来自系统热区，不等同于 CPU 核心温度。
- GPU 温度与驱动信息仅在 NVIDIA 且 `nvidia-smi` 可用时显示；多 NVIDIA 显卡时温度取首个设备。
- 安装包未做代码签名，SmartScreen 可能提示未知发布者。

#### 验证

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets --release -- -W clippy::all`
- `cargo test --locked --release`（169 项通过）
- Windows release 构建、只读诊断与 GUI smoke test 通过
- GitHub Actions：Windows CI、`macos-cross-check`、Release 工作流全部通过

**完整变更**：https://github.com/zhang-forever/Game-Accelerator/compare/v1.3.1...v1.4.0

下载附件与校验文件见 [GitHub Releases](https://github.com/zhang-forever/Game-Accelerator/releases/tag/v1.4.0)。

## 在自己的电脑上试用

如果已拿到便携包，完整解压到自己可写的目录，双击 `GameAccelerator\Start.cmd`。配置保存在同目录的 `data` 中；启动时使用普通用户权限，需要额外权限的操作可通过界面里的管理员按钮请求 UAC。

也可以使用 Windows 安装包（MSI）：双击后按向导选择任意可写目录（例如 `D:\software\GameAccelerator`），安装和卸载均无需管理员权限，会自动创建开始菜单与桌面快捷方式，并可在 Windows“设置 → 应用”或“控制面板 → 程序和功能”中卸载。

从本仓库运行：

1. 准备 Windows x64、Rust MSVC 工具链、Visual Studio C++ Build Tools 和 Windows SDK。
2. 在仓库根目录运行 `cargo run --release` 启动界面；需要分发文件时，用 `scripts\build-local.ps1` 生成便携目录 `dist\GameAccelerator` 及 `dist\` 下的便携 ZIP 包，用 `scripts\build-installer.ps1` 生成 MSI 安装包。

   ```powershell
   cargo run --release
   ```

3. 在「性能概览」首页或「偏好设置」中选择游戏预设，或填写 / 浏览任意游戏 EXE，先保留默认开关。点击「启动加速」，游戏期间保持软件运行。
4. 游戏结束后点击「停止并恢复原设置」或正常关闭软件，恢复本次会话修改前的电源计划、Windows 游戏模式以及已开启的目标游戏进程优先级。查看状态提示确认操作结果。

本地源码可构建 1.7.0 的便携 ZIP 和 Windows MSI 安装包，GitHub 下载文件与版本以 Releases 的实际附件为准。旧版 v1.0.0 的 EXE 不包含本文的会话恢复和默认行为。

## 默认行为与恢复范围

默认启用 Windows 游戏模式和高性能电源计划，**默认关闭结束后台进程**。全进程内存裁剪已禁用；目标游戏优先级提升默认关闭，可在「偏好设置」中开启，仅作用于当前目标游戏并在会话结束时恢复。内置游戏预设只是常见竞技游戏的快捷入口；任意游戏 EXE 都可用于识别目标进程（手动输入、浏览 EXE 或从已检测到的游戏列表选择）。

| 操作 | 何时执行 | 停止或退出后的行为 |
|------|----------|--------------------|
| 会话内电源计划与游戏模式 | 手动启动加速后 | 尝试恢复启动加速前的设置；失败会显示原因 |
| 后台进程关闭 | 用户启用该选项，或在进程页手动操作 | 已关闭的程序不会自动重启，未保存内容不能恢复 |
| 全进程内存裁剪 | 已禁用 | 不执行全系统进程裁剪 |
| 目标游戏优先级提升 | 用户开启该选项后，在游戏运行时启动加速，或会话期间检测到游戏启动 / 重启 | 停止或退出时尝试恢复原优先级 |
| 「系统优化」「显卡设置」页手动修改 | 用户点击对应开关或按钮 | 会持续保留，部分需要重启；不属于会话自动恢复范围 |

正常停止或退出会执行会话恢复。写入电源计划或游戏模式前，程序先保存原值。异常退出后，请用同一配置目录重新打开，点击「恢复电源与游戏模式」。程序只恢复仍与本次加速写入值一致的设置。已关闭的程序、进程优先级以及旧版仅含文字的会话记录无法通过此按钮恢复。请在 Windows 中核对结果。高性能电源可能增加耗电、风扇噪声和温度。

Windows 上的概览磁盘吞吐来自物理磁盘总计数器，进程页显示各进程的 I/O，两处数值不一定相加相等。最小化期间暂停界面绘制，继续处理采样、优先级追踪和退出恢复。完整的 HarmonyOS Sans SC 字体随程序压缩分发，启动时不再额外加载微软雅黑。

该工具管理本机资源与 Windows 设置。帧率和联机延迟效果需要在实际电脑和游戏中测量，项目没有游戏厂商的反作弊兼容认证。首次试用内置竞技游戏预设对应的游戏时保持默认选项。

## 功能与输入要求

- 「性能概览」显示 CPU（实时频率、功耗、ACPI 热区温度）、内存、显卡和进程信息，遥测区域包含实时曲线、磁盘与网络、线程负载页签；CPU 功耗来自 Windows Energy Meter，热区温度为系统 ACPI 热区读数（不可用时隐藏，不等于核心温度）。GPU 占用率与专用显存来自 Windows GPU Engine / GPU Adapter Memory 性能计数器（系统提供该计数器时支持各厂商显卡），显卡型号来自 DXGI；NVIDIA 显卡在有 `nvidia-smi` 时补充驱动版本与温度。窗口最小化时自动降低监控采样和界面刷新频率，恢复窗口后立即恢复。
- 「进程管理」支持分类概览、进程树与进程列表三种视图，分类覆盖更完整的进程类别，显示磁盘 I/O，可在资源管理器中定位程序文件，保留搜索、排序和关闭前确认。结束前保存对应应用中的工作，系统保护列表并不保证每个第三方应用都可关闭。
- 「系统优化」提供电源、游戏模式等手动设置以及可随时恢复的开机启动项管理；禁用启动项使用 Windows 标准 StartupApproved 机制，不会删除原启动项，可随时重新启用；界面会报告权限或系统功能不可用的情况。
- 游戏进程识别可输入 **EXE 文件名或完整路径**，例如 `VALORANT-Win64-Shipping.exe`；任意游戏均可使用，不要求匹配内置预设。也可在「偏好设置」点击「浏览 EXE…」调用系统文件选择对话框，或在「已检测到的游戏」列表中选择。
- 「显卡设置」页只读扫描本机常见游戏库目录（WeGame、Steam 及 `libraryfolders.vdf` 中的自定义库、Riot、Epic、GOG、EA / Origin、Ubisoft、Battle.net、Xbox、HoYoPlay 等），自动发现已安装游戏而不修改这些目录；「偏好设置」中同样列出全部已检测游戏并可直接设为当前目标游戏。检测到的游戏可一键设为 Windows 高性能显卡首选项，也可对全部未配置游戏批量设置，其他游戏仍可手动输入 EXE 完整路径。
- 「偏好设置」可管理后台清理黑名单，历史遗留或已失效的条目（受保护或在允许列表中）会单独标记，支持“清理无效项”和“一键清空”；条目较多时默认折叠，可展开查看。
- Windows GPU 首选项必须输入 **已经存在的 EXE 绝对路径**，例如 `E:\Games\Example\game.exe`。只写文件名不能正确定位 Windows 的每应用显卡设置。
- Windows GPU 首选项取决于显卡、驱动和 Windows 支持，按界面实际结果判断。CPU 核心停车修改、NVIDIA PowerMizer 注册表修改和遥测任务停用已移除或停用。软件不会自动启动游戏。

## 本地构建、便携包与 MSI 安装包

```powershell
git clone https://github.com/zhang-forever/Game-Accelerator.git
cd Game-Accelerator
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-local.ps1
```

脚本使用 `cargo build --locked --release`，不安装工具、不修改系统设置，保留用户的 `CARGO_HOME` 等环境配置。已有发布构建时可只打包：

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-local.ps1 -SkipBuild
```

默认读取 `target\release\game-accelerator.exe`；设置 `CARGO_TARGET_DIR` 时使用对应目录。可用 `-OutputDirectory <目录>` 指定输出位置，相对路径以仓库根目录为准。默认输出包括：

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

打包不会清空已有目录；便携包仅包含上述分发文件，不打包使用时生成的 `data` 配置或诊断报告。可用 `Get-FileHash -Algorithm SHA256` 核对 ZIP 与 EXE 的校验值。

直接双击 EXE 也可以运行，配置默认使用用户的配置目录。`Start.cmd` 指定 `--config-dir "%~dp0data"`，让便携包使用独立配置。没有自动托盘或启动时自动加速功能。

### MSI 安装包

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-installer.ps1
```

已有发布构建时可加 `-SkipBuild`。脚本读取 `Cargo.toml` 版本与 `target\release\game-accelerator.exe`（同样支持 `CARGO_TARGET_DIR`），校验 EXE 为 Windows x64 后调用 WiX v5 构建，同样支持 `-OutputDirectory`。需要先安装 WiX v5 命令行工具：

```powershell
dotnet tool install --global wix --version 5.0.2
wix extension add -g WixToolset.UI.wixext/5.0.2
```

默认输出：

```text
dist/
├── GameAccelerator-1.7.0-windows-x64.msi
└── GameAccelerator-1.7.0-windows-x64.msi.sha256
```

MSI 为按用户安装（per-user），安装向导可选择任意可写目录，默认位于 `%LOCALAPPDATA%\Programs\Game Accelerator`；创建开始菜单与桌面快捷方式，无需管理员权限，升级时按固定 UpgradeCode 自动替换旧版本。安装包定义位于 `wix/main.wxs`，许可证文本位于 `wix/License.rtf`。

## 诊断与常见问题

双击便携目录里的 `Diagnostics.cmd`，等待完成。成功后生成 `data\diagnostics.toml`，失败时显示退出码。诊断读取系统状态并写入报告，不启动加速，不调整电源、注册表、服务或进程。命令行入口为 `game-accelerator.exe --diagnose <报告文件>`，可配合 `--config-dir <目录>`；普通 GUI 使用不需要这些参数。脚本使用 `start /wait` 等待 GUI 子系统的 EXE 完成，以读取真实退出码。

| 问题 | 处理方式 |
|------|----------|
| 首次运行提示找不到 Cargo、链接器或 SDK | 安装 Rust MSVC 工具链与 Visual Studio C++ Build Tools/Windows SDK，重新打开终端再运行；已构建的便携包无需编译环境 |
| 无法写入配置或诊断报告 | 将整个便携目录移到自己的可写目录，避免直接在压缩包或受保护的安装目录中运行 |
| 操作显示权限不足 | 先查看具体失败项；确需权限时用界面的管理员按钮重新启动，留意 UAC 提示 |
| 游戏进程未找到 | 先启动游戏，再核对实际游戏 EXE；启动器名称与游戏进程可能不同 |
| 「显卡设置」没有温度 | GPU 占用率与显存占用来自 Windows PDH 计数器（`GPU Engine` / `GPU Adapter Memory`），型号与显存容量来自 DXGI；PDH 计数器不可用时占用率与显存占用可回退到 `nvidia-smi`，DXGI 不可用时型号与显存容量可回退到 `nvidia-smi`。温度仅 NVIDIA 显卡在驱动与 `nvidia-smi` 可用时显示。 |
| 停止后某项设置没有恢复 | 查看恢复错误；手动页修改与关闭程序本来就不在自动恢复范围内 |

## 开发与验证

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --release -- -W clippy::all
cargo test --locked --release
cargo build --locked --release
```

本机可运行 `game-accelerator.exe --smoke-test <directory>`，使用真实 egui 渲染器保存六张 PNG：五个页面以及进程列表视图，并生成 `report.toml`。测试过滤交互输入，保留正常界面的视觉状态；不启动加速、不保存配置，也不调整电源、注册表、服务或进程。例如：

```powershell
.\target\release\game-accelerator.exe --smoke-test .\ui-smoke
.\target\release\game-accelerator.exe --window-size 880x560 --smoke-test .\ui-smoke-small
```

`--window-size <宽x高>` 可指定初始窗口尺寸。上面的第二条命令用于检查最小窗口布局。截图文件为 `dashboard.png`、`settings.png`、`gpu.png`、`system.png`、`processes.png` 和 `process-list.png`。

CI 执行这些检查、只读诊断、便携包与 MSI 安装包构建，上传 ZIP、MSI 及校验文件。版本标签工作流会构建并发布 EXE、ZIP、MSI 和校验文件；修改工作流本身不会发布新版本。

主要目录：`src/app.rs` 管理界面与会话，`src/config` 保存配置，`src/core` 封装系统操作，`src/monitor` 采集监控数据，`src/ui` 提供各页面，`scripts/build-local.ps1` 生成便携 ZIP，`scripts/build-installer.ps1` 生成 MSI 安装包。

问题反馈请附版本、Windows 版本、失败动作与状态提示；诊断报告可帮助定位系统与权限问题。

## 许可证

[MIT](LICENSE) © 2026 mi
