# iDock Rust 重构分阶段实施计划

- **设计基线**：[2026-12-30-rust-rewrite-design.md](file:///f:/PROJECT001/iDock/docs/superpowers/specs/2026-12-30-rust-rewrite-design.md)
- **前置铁律**：严禁改动 `src/`、`tests/` 既有文件（完整保留用户 21 个未提交改动）；每个里程碑完成并跑通真实构建、测试、截图或内存实测后再进入下一里程碑。

---

## Milestone 1：Cargo Workspace + `idock-core` + 极简守护进程（`--taskbar-guard` / `--restore-window`）

### 交付文件
1. `rust/Cargo.toml`（Workspace + Release profile：`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`）
2. `rust/crates/idock-core/`：
   - `src/lib.rs`
   - `src/preferences.rs`：`DesktopPreferences`、`SavedPin`、`Finish`/`PanelTone`/`DockEdge`/`MenuHiding`、`PreferencesStore`（100% 兼容 `desktop-v1.json` 校验/只读保护/原子写）
   - `src/motion.rs`：临界阻尼解析弹簧、`lens_pose`/`lens_overflow`、点击轻弹 `Feedback`、`PanelMotion`、`FlightPose`、全部缓动曲线
   - `src/layout.rs`：`PixelRect`、`EdgeBehavior`、`EdgeIntent`、`DockPlacement`、`Overflow::visible_count`、`GalleryLayout`、`DockActivity` 正则解析
   - `src/controls.rs`：`DockDragTracker`、`DockDropClassifier`、`DockKeyboardMap`、`WindowHistory`、`AppCycle`、`WindowRouter` 纯状态机
   - `src/chinese_dates.rs`：1901–2100 农历编码表、2020–2035 节气表、2026–2027 调休表、公历/母父节
   - `src/update.rs`：嵌入 `src/update-key.spki`（ECDSA NIST P-256 + SHA-256 + P1363 验签）、`UpdatePackage::verify`、URL/大小/SHA-256 校验
   - `src/timing.rs`：`Timing` 低开销日志（`timing-<pid>.log` 格式完全对齐）
3. `rust/crates/idock-win32/`（M1 子集）：
   - `src/lib.rs`
   - `src/displays.rs`：`Display::all()`、`PerMonitorV2` 缩放、`ReflectionMargin`、`RaiseOverlay`、`OccupiedByTray`
   - `src/taskbar.rs`：`ExplorerTrays`、`TaskbarLease`、`TaskbarOpacity`
   - `src/shell_layout.rs`：`AppBars`、`NativeTaskbarMode`、`MenuAppBar`、`MenuReservations`、`FitMaximized`
   - `src/events.rs`：`DesktopEvents`（Out-of-Context `SetWinEventHook`）
   - `src/guard.rs`：`TaskbarGuard` 父侧与子侧 `run_guard()`（纯 Win32 消息泵，零图形 DLL 加载）
   - `src/restore.rs`：`WindowRestore`（`--restore-window` 单次恢复）
   - `src/login_startup.rs`：`LoginStartup`（`Startup\iDock.lnk` 与 `LoginDisabled` 注册表同步）
4. `rust/crates/idock-app/`：
   - `build.rs`：嵌入 `src/app.manifest`（`asInvoker` + `PerMonitorV2`）与 `src/Assets/iDock.ico`
   - `src/main.rs`：早期 CLI 分流（`--restore-window` / `--taskbar-guard` / `--sample=` / `--probe` / `--preview` / `--replace`）
5. `rust/crates/idock-checks/`：
   - `src/main.rs`：M1 验证入口（`--calendar`、`--update-signature`、`--login-startup`、`--edge-intent`、`--overflow`、`--guard-memory`）

### M1 验收命令
- `cargo test --workspace` 全绿
- 运行 C# `DockChecks --calendar` 与 Rust `idock-checks --calendar` 比对 2020–2035 全日期农历/节气/调休零差异
- Release 构建 `iDock.exe`，实测 `--taskbar-guard` 进程 `WorkingSetPrivate` **≤ 2.5 MiB**，确认零加载 `d3d11.dll`/`d2d1.dll`/`dwrite.dll`

---

## Milestone 2：`idock-glass` 实时液态玻璃与 4 材质渲染对标

### 交付文件
1. `rust/crates/idock-glass/`：
   - `src/lib.rs`
   - `src/buffers.rs`：紧凑像素缓冲与原子 `bytes_in_use()` 统计（Drop 即刻释放）
   - `src/capture.rs`：`DesktopPixels`（`CreateDIBSection` + `BitBlt` + `WDA_EXCLUDEFROMCAPTURE`）
   - `src/lens.rs`：零分配 1:1 `LiveLens`（4-pass 定点盒式模糊、`Ray` 剖面、四象限折射、`Reflect`、侧边旋转、步进 32 亮度）
   - `src/rim.rs`：12 段动态边缘高光色彩采样（`Tint`、`Light`）
   - `src/contrast.rs`：逐控件 `3×7` 局部反差状态机（112/130 迟滞、120ms 节流）
   - `src/live_glass.rs`：后台单在途采样线程、`40ms ↔ 100ms` 降频、`FollowMotion` 180ms 追帧、显示重置递增 generation、关闭面板即时回收通道
   - `src/palette.rs`：全部 4 材质色值、渐变停靠点、12 层 EvenOdd 阴影参数
2. `rust/crates/idock-checks/` 新增：
   - `--rays`、`--lens-buffers`、`--glass-flow`、`--render-materials`（生成合成背景上的 `materials.png`、`refraction.png`、`dock-rim-contrast.png` 到 `.artifacts/rust-render/` 并与 `docs/render/` 视觉核验）

### M2 验收命令
- `cargo test -p idock-glass` 全绿（含折射边界、侧边旋转、释放归零）
- `idock-checks --render-materials` 输出 PNG 并人工/模型读图核验与 `docs/render/` 视觉一致
- `idock-checks --glass-bench` 实测 600×70 与 1920×31 单帧耗时 **< 1 ms**

---

## Milestone 3：`idock-ui` 原生图形引擎 + `DockWindow` + `MenuBar`

### 交付文件
1. `rust/crates/idock-ui/`：
   - `src/device.rs`：进程级共享 `ID3D11Device` + `ID2D1Device` + `IDCompositionDevice` + `IDWriteFactory` + WIC + 软件 `--low-memory` 渲染后端
   - `src/surface.rs`：透明原生浮窗（DirectComposition SwapChain + `WS_EX_NOREDIRECTIONBITMAP` / 软件 `UpdateLayeredWindow`）、隐藏即销毁交换链、`WM_DPICHANGED`
   - `src/text.rs` & `src/ime.rs`：DirectWrite 排版缓存（`Segoe UI Variable Text` / `Microsoft YaHei UI` / `Segoe MDL2 Assets`）、`SearchInput`（IMM32 组字、光标定位、剪贴板、局部反差）
   - `src/vector_art.rs`：全部 `DockArt.xaml` 矢量图标（`IDockMark`、Windows 徽标、Files/Notes/Calculator、Launchpad 3×3、搜索/任务视图/回收站/控制中心/电池/箭头）
   - `src/glass_panel.rs`：`GlassSurface`（4 材质绘制 + `210ms` 跨材质淡入淡出 + `glint` 指针弹簧 + `Rim` + 12 层 EvenOdd `Shadow` + `LocalContrast`）
   - `src/widgets.rs` & `src/motion_clock.rs`：按需帧驱动时钟、`ToolButton`/`IconButton`、`DockSlider`、`ToggleSwitch`、`ScrollView`、`ContextMenu`、`Tooltip`、`MaterialPreview`、`DockActivity` 红点/进度条
   - `src/uia.rs`：Win32 UIA Provider（`Invoke`/`Toggle`/`RangeValue`/`Window`/`ElementProviderFromPoint`）
   - `src/dock_window.rs`：完整 Dock 主窗（四向停靠、精确 90° 侧转矩阵、悬停放大、点击弹跳、拖拽重排/取消固定、抓手缩放、分区线、溢出堆叠、自动隐藏滑入滑出）
   - `src/menu_bar.rs`：顶部 31 DIP 菜单栏（响应式隐藏、前台应用菜单镜像、电池/网络/音量/搜索/控制中心/时钟）
2. `rust/crates/idock-win32/` 增补：`running_apps.rs`（含未提交 `CloseOutcome`/`CanSysClose`/`CloseWindowAsync`）、`launcher_links.rs`、`window_placement.rs`、`shell_artwork.rs`、`shell_commands.rs`、`app_menus.rs`、`windows_pins.rs`、`launch_target.rs`。

### M3 验收
- 先运行空窗双屏底线探针记录驱动底噪
- `iDock.exe --preview` 实机运行并截图核查 4 材质、四向停靠、悬停放大、顶栏与混合 DPI
- 实测双屏 `--preview --timing` 首帧时间与 `WorkingSetPrivate`

---

## Milestone 4：桌面菜单、设置面板与全部系统/托盘面板

### 交付文件
1. `rust/crates/idock-win32/` 增补：
   - `programs.rs`、`registered_apps.rs`、`documents.rs`、`audio.rs`、`wlan.rs`、`session.rs`
   - `tray_service.rs`、`tray_discovery.rs`、`tray_items.rs`、`tray_context.rs`、`tray_skin.rs`、`tray_snapshot.rs`、`app_tray.rs`（完整落实全部 21 个未提交改动）
2. `rust/crates/idock-ui/` 增补：
   - `src/desktop_picker.rs`：全屏 7×4 桌面/应用网格菜单（分页、滚轮/键盘翻页、中文 IME 搜索、96 项异步 Shell 图标缓存与单色剪影着色）
   - `src/settings_panel.rs`：全部 4 分区设置页（外观、窗口管理、交互、更多设置）
   - `src/bar_panel.rs`：控制中心（MenuBar/Dock 双模式）、Wi-Fi、音量、电池、日历（7×6 农历/节气/调休）、托盘网格（含慢首次右键回退）、文件夹、溢出、开始菜单（底部固定电源条与重启/关机二次确认）

### M4 验收
- 实机截图验收设置页、日历、Wi-Fi、音量、托盘、全屏桌面菜单与开始菜单电源确认条
- 运行 `idock-checks --panel-lab` 验证关闭面板 15s 后 `PrivateMemorySize64` 回落至基线 `+ ≤ 6 MiB`
- 运行托盘回归（含慢首次右键 `360ms`、`HWND_MESSAGE` 发现、`NIM_SETVERSION` 兜底、`Shell_NotifyIconGetRect` 对齐）

---

## Milestone 5：窗口管理（DWM 缩略图、悬停预览、Alt+Tab、Win+Tab、台前调度）

### 交付文件
1. `rust/crates/idock-win32/` 增补：`thumbnail.rs`（`DwmRegisterThumbnail`）、`input_hooks.rs`（`StartKey` + `SwitchGesture` 独立低级键盘钩子线程）、`shell_hook.rs`（`HSHELL_GETMINRECT`）。
2. `rust/crates/idock-ui/` 增补：
   - `src/window_gallery.rs`：Preview（标题条顶置、隐藏顶栏关闭按钮、卡片关闭按钮 11 DIP）、Switch（105ms 轻按/长按、顶部应用条）、Overview（多屏独立总览）、Stage（左右边缘 40ms 驻留滑入与分组展开）
   - `src/flight_overlay.rs`：最小化/恢复 205ms 飞行缩略图
3. `rust/crates/idock-app/src/host.rs`：完整 `DesktopHost` 统筹（多屏拓扑变化、`Ctrl+Alt+Shift+D` 恢复热键、全屏覆盖判定、Stage/Switch 协调、`CloseWindowAsync` 统一闭环）。

### M5 验收
- 回归测试：`SC_CLOSE → WM_CLOSE` 回退、模态框阻塞 `NeedsAttention` 自动激活、最小化窗口通过悬停预览右上角关闭按钮彻底关闭、Alt+Tab / Win+Tab / 台前调度与 `preview-layout.png` 视觉核查。

---

## Milestone 6：签名更新器、Rust 安装包与双屏全量验收

### 交付文件
1. `rust/crates/idock-win32/src/updater.rs`：WinHTTP 检查更新、15 分钟流式限速下载、`:Zone.Identifier` 写入、二次 SHA-256 校验并启动安装程序。
2. `rust/scripts/`：单二进制版 `smoke.ps1`、`memory-check.ps1`、`startup-check.ps1`、`replacement.ps1`、`install-check.ps1`。
3. `packaging/Build-Rust.ps1` 与 `packaging/Build-RustInstaller.ps1`（复用既有 `UpgradeCode`、`iDock.wxs` / `Setup.wxs` 理念与 `Sign-Update.ps1` 签名流，零 .NET 运行时）。

### M6 最终验收门禁
- `cargo test --workspace` 全绿，零警告
- 单二进制 Release 体积 **≤ 8 MB**
- 实机 `rust/scripts/startup-check.ps1`、`smoke.ps1`、双屏 `WorkingSetPrivate` 常驻采集与 `panel-lab` 内存回落全部达标并附真实命令输出与截图证据
- 汇报完整对照数据（C# vs Rust），等待用户授权后再决定是否切换默认打包并归档旧版 C#。
