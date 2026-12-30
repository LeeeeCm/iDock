# iDock Rust 原生重构设计文档

- **日期**：2026-12-30
- **状态**：已确认路线（纯 Rust + Windows 原生图形栈，同仓库 `rust/` 并行重写，100% 视觉与功能等价迁移）
- **基线版本**：C# / .NET 8 WPF `0.0.4` + 工作区全部 21 个未提交改动

---

## 1. 背景与目标（Why）

iDock 当前基于 `.NET 8` + `WPF` 实现（约 15,137 行源码、7,727 行测试），已经具备成熟的液态玻璃实时折射、四向停靠、顶栏、托盘接管、DWM 缩略图、窗口切换/总览/台前调度和独立任务栏守护机制。但在资源占用上触及了托管运行时的硬底线：

- **双屏日常常驻**：专用工作集中位数 **63.9 MiB**（主进程 `53.8 MiB` + 无界面守护进程 `10.2 MiB`）。
- **面板开关内存滞留**：`--panel-lab` 压测中私有提交从 `119.2 MiB` 升至峰值 `240.7 MiB`，关闭面板静置 15 秒后仍停留在 **`237.9 MiB`**（CLR GC 堆与 WPF MIL 合成资源不主动回落）。
- **分发与启动开销**：离线安装包必须内嵌 .NET 8 桌面运行时（数十 MB），冷启动承担 JIT 与 WPF 初始化延迟。

本次重构的目标是**在前端视觉质量、文字清晰度、动效连贯性、中文 IME 体验与 Windows 11 壳层稳定性零降级（乃至更好）的前提下，全面迁移至纯 Rust + Windows 原生技术栈，从根本上移除 .NET/WPF 运行时开销**。

### 量化成功指标与口径说明（已定稿工程决策）

> **口径对齐**：严格沿用 [README.md](file:///f:/PROJECT001/iDock/README.md) 与 [DONE.md](file:///f:/PROJECT001/iDock/DONE.md) 的双口径——日常常驻使用无 UIA 介入的 **`WorkingSetPrivate`（专用工作集）**；面板开关压测使用 **`PrivateMemorySize64`（私有提交）**。
> **硬件底线与前端优先原则**：按用户“前端质量不能变”和 `GOAL.md`“资源优化不损失体验”，默认保留 **DirectComposition + Direct2D 1.1 硬件合成**（120Hz 原生逐像素透明、无撕裂）。M3 初期先在实机运行“双屏空窗底线探针”分离显卡用户态驱动固定底噪与 iDock 自身分配；若具体机器显卡驱动底噪本身超过 17 MiB，保持硬件合成默认并确保 **iDock 自身净增量 ≤ 8 MiB**，同时提供 `--low-memory` 软件合成模式（不加载 D3D11/DXGI，目标 ≤ 12 MiB）。

| 指标 | C#/.NET 8 基线 | Rust 重构目标（验收门禁） |
| --- | --- | --- |
| 守护进程 `--taskbar-guard` (`WorkingSetPrivate`) | 10.2 MiB | **≤ 2.5 MiB** |
| 主进程双屏日常常驻 (`WorkingSetPrivate`，液态玻璃 + 顶栏) | 53.8 MiB（合计 63.9 MiB） | **≤ 22 MiB**（合计 **≤ 25 MiB**，或显卡驱动空窗底噪 + ≤ 8 MiB；`--low-memory` 模式 **≤ 12 MiB**） |
| 面板压测关闭后 15s (`PrivateMemorySize64` 回落) | 240.7 → 237.9 MiB（回落 1%） | 关闭面板立即释放交换链、D2D 目标与玻璃缓冲，回落至 **静置基线 + ≤ 6 MiB** |
| 冷启动至首帧玻璃 (`firstGlassMs`) | ~400–800 ms | **≤ 150 ms** |
| 静止态整机平均 CPU | ~0.1–0.3% | **≤ 0.1%**（无静止轮询重绘） |
| 单二进制体积（Release + LTO + strip） | ~70+ MB（含 .NET 运行时） | **≤ 8 MB**（无外部运行时依赖） |
| 前端视觉与交互等价度 | `docs/render/*.png` & `DESIGN.md` | 四材质、折射、边缘高光、局部反差、动效曲线与布局 1:1 对齐 |

---

## 2. 目标、非目标与反目标

### Goals
1. **100% 功能与未提交改动等价**：完整覆盖 `0.0.4` 全部能力及当前工作区 21 个未提交改动（含 `SC_CLOSE` 优先+异步回退 `WM_CLOSE` 关闭流、`WindowGallery` 悬停预览标题条顶置与隐藏顶栏关闭按钮、`TrayService` x64 句柄零扩展、`NIM_SETVERSION` 兜底匹配、启动即扫 `HWND_MESSAGE`、`TrayMenuSkin` 1800ms 弹窗窗口与动态 `Extend`、`BarPanel.Tray` 慢首次右键兼容与 `TrayContext` UIA 属性过滤）。
2. **前端视觉质量零退化**：精确复刻 `Liquid` / `Frost` / `Black` / `Clear` 四材质、`LiveLens` 光学折射/反射/4-pass 盒式模糊、`GlassPanel.Rim` 12 段自适应边缘高光、`glint` 指针弹簧光斑、逐控件 `LocalContrast`、12 层 EvenOdd 外投影、所有弹簧/缓动曲线及高对比度/减弱动效无障碍模式。
3. **数据与升级无缝兼容**：完全读写现有 `%LOCALAPPDATA%\iDock\desktop-v1.json`、注册表 `HKCU\Software\iDock\Preferences\LoginDisabled`、相同 WiX `UpgradeCode`、相同 ECDSA P-256 更新公钥（`src/update-key.spki`）与签名协议、相同全部 CLI 开关。
4. **安全与可恢复原则不退让**：沿用 `GOAL.md` 的一切安全边界——不写死系统任务栏、守护进程独立恢复、先注册 `Ctrl+Alt+Shift+D` 才接管、安全路径/重解析点校验、下载安装包保留 `:Zone.Identifier` 并二次 SHA-256 校验。

### Non-Goals
- **不追求跨平台，且与 C# 基线一致仅面向 Windows 11 x64**（`x86_64-pc-windows-msvc`）：与 `GOAL.md` 一致仅保证 Windows 11 XAML 任务栏/托盘全功能，保留 `>= 10.0.19041` 的 `WDA_EXCLUDEFROMCAPTURE` 版本守卫，**不新增 Windows 10 旧式 `ToolbarWindow32` / `NotifyIconOverflowWindow` 托盘适配**。
- **不改视觉设计语言或重做 UI 风格**：忠实还原既有设计与令牌，不借重构擅自改版布局或配色。
- **不删除或修改现有 `src/` / `tests/` 的 C# 代码和用户 21 个未提交改动**：在全部 6 个里程碑验收通过并获用户明确授权替换前，现有 `src/` 与 `tests/` 保持完全只读；面向单二进制 Rust 产物的 PowerShell 验收脚本放在 `rust/scripts/` 下（沿用 `tests/*.ps1` 同口径测量逻辑）。

### Anti-Goals（只要发生即视为失败）
- 引入 WebView2 / Chromium / Electron / Node / .NET 运行时导致内存不降反升。
- 字体渲染发虚、中文 IME 组字框错位/回车误触发启动、或混合 DPI（100% + 150%）裁切错位。
- 面板关闭后显存/D2D 位图/玻璃缓冲泄漏或长期滞留不释放。
- 守护进程或主进程崩溃后无法自动恢复系统任务栏与工作区。

---

## 3. 技术路线对比（Approaches）

| 候选方案 | 方案简述 | 权衡与取舍 |
| --- | --- | --- |
| **方案 A（已选定）**：纯 Rust + Windows 原生图形栈 (`windows-rs` + DirectComposition / Direct2D 1.1 / DirectWrite / D3D11) | 零外部运行时；DirectWrite 原生字体与 TSF/IMM32 输入法；DirectComposition 逐像素透明合成 + 原生兼容 `DwmRegisterThumbnail`；`LiveLens` 支持 D3D11 Shader GPU 加速 + CPU 低内存回退；针对 iDock 仅有的 4 类窗口自建轻量保留模式 UI + 弹簧动画层 | **选定理由**：唯一同时满足“常驻 ≤ 25 MiB、无运行时、120Hz 原生透明无闪烁、完美兼容 DWM 缩略图与系统托盘、视觉不降反升”的路线。代价是需自研小型 UI/布局层，但 iDock 界面表面高度收敛（约 1000 行 XAML），可控且完全无框架掣肘 |
| **方案 B**：纯 Rust + 跨平台 GUI 框架（GPUI / iced / egui） | 用现成跨平台框架写界面，用 `windows-rs` 写系统层 | `egui`/`iced` 的中文字体/IME 与精致毛玻璃质感不达标；`GPUI` 面向单主窗编辑器，对多屏无焦点透明壳层、自定义实时折射、系统托盘覆层及 `DwmRegisterThumbnail` 需深度魔改，脆弱且依赖重 |
| **方案 C**：混合架构（Rust 守护/玻璃引擎 + 保留 C#/WPF UI） | 仅把守护进程和 `LiveLens` 迁至 Rust，界面不动 | 仅省 ~10–15 MiB，主进程仍受制于 .NET CLR + WPF MIL 合成与 238 MiB 滞留问题，安装包仍需捆绑 .NET 运行时，无法达成核心目标 |
| **已淘汰**：Tauri / WebView2 | Rust 后端 + HTML/CSS 前端 | 多透明浮窗下 Chromium 进程常驻 120–300+ MiB，比现状更重，且与 `DwmRegisterThumbnail`、`WDA_EXCLUDEFROMCAPTURE` 严重冲突 |

---

## 4. 总体架构与 Cargo Workspace 规划

在仓库根目录新增 `rust/` 目录作为独立 Cargo Workspace，**完全不触动 `src/` 与 `tests/` 下的既有 C# 代码及未提交修改**。

```text
f:\PROJECT001\iDock\
├── src/                      # 原 C#/WPF（只读对照，保留 21 个未提交改动）
├── tests/                    # 原验证套件（PowerShell 基准脚本可复用指向 Rust 产物）
├── rust/                     # 新增纯 Rust Workspace
│   ├── Cargo.toml            # Workspace 配置（LTO, opt-level="z"/"s" 或 3 按 crate 优化, strip）
│   └── crates/
│       ├── idock-core/       # 纯逻辑与跨模块模型（零 GUI 依赖，全单元测试）
│       ├── idock-win32/      # Win32/COM/Shell/Tray/Guard/Input/Audio/WLAN/Update
│       ├── idock-glass/      # LiveGlass 取景 + LiveLens 光学（CPU + D3D11 GPU）+ Rim/Contrast
│       ├── idock-ui/         # DirectComposition + Direct2D + DirectWrite 保留模式 UI 与动效引擎
│       ├── idock-app/        # 最终单一可执行文件 iDock.exe（含 --taskbar-guard / --restore-window）
│       └── idock-checks/     # Rust 对标验证工具（离屏渲染对照、行为回归、压测、验签检查）
└── packaging/                # M6 新增并行 Rust 打包脚本，验收后统一切换
```

### 二进制形态与启动分发（与现有完全兼容）
单可执行文件 `iDock.exe`（`#![windows_subsystem = "windows"]`），在 `main()` 最早期按参数分流，确保极低启动开销：
1. `--restore-window <hwnd> <pid> <born>` → 直接执行 UAC 单次恢复并返回码 `0/2/3/4`（不初始化 D3D/D2D/DWrite）。
2. `--taskbar-guard <parent_pid>` → 直接运行轻量 Win32 消息循环（`GetMessageW` + `SetTimer` + `SetWinEventHook` + stdin 后台读线程），**不加载任何 D3D/D2D/DWrite/WIC DLL**，使守护进程常驻压在 **1–2 MiB**。
3. `--sample=<pid>` / `--probe` → 测试/探针窗口模式，30 秒自动退出。
4. `--preview` → 预览模式（无单实例锁、不接管任务栏、不写偏好、不注册自身托盘、禁更新/禁改自启）。
5. 默认 / `--replace` → 抢占单实例互斥锁 `Local\iDock.Desktop.v1`，等待主 `Shell_TrayWnd` 可见（上限 10s，200ms 步进），启动 `DesktopHost` 并接管任务栏。
6. 组合标志：`--timing`、`--reduce-motion`、`--low-memory`。

---

## 5. 各子系统详细设计

### 5.1 `idock-core`（无 UI 依赖，100% 单元测试覆盖）

- **配置持久化 (`preferences.rs`)**：
  - 精确兼容 `%LOCALAPPDATA%\iDock\desktop-v1.json` 的全部字段名（PascalCase，如 `Version`, `Finish`, `Tone`, `Edge`, `TopBar`, `MenuHide`, `Pins`, `KnownWindowsPins` 等）和字符串枚举名（`Liquid`/`Frost`/`Black`/`Clear`、`System`/`Mist`/`Graphite`、`Left`/`Top`/`Right`/`Bottom`、`FullScreen`/`Always`/`Desktop`/`Never`）。
  - 完整保留 `SavedPin` 校验规则（`Files`/`Notes`/`Calculator`、`Win-<32hex>`、或 `<32hex>` + 绝对路径；去重 `Id`；`LinkedApp` 须为本地 `.exe`）、数值夹逼区间、损坏/未知版本进入 `read_only = true` 保护原件、以及同目录 `.tmp` 原子替换写。
- **物理动画数学 (`motion.rs`)**：
  - 临界阻尼解析弹簧（与 `DockWindow.Appearance.cs` 逐项一致：`c = v + rate * d; decay = exp(-rate * dt); pos = target + (d + dt * c) * decay; vel = (v - rate * dt * c) * decay`，收敛阈值 `|d| <= 0.0005 && |v| <= 0.025`）。
  - 悬停放大波形 `lens_pose`（`t = clamp(dist/(size+spacing)/1.65, -1, 1)`、`scale = 1 + (zoom/100)*cos²(tπ/2)`、`offset = size*zoom*0.009*sin(tπ/2)`、边缘衰减 `1.7 * icon_size`）、`lens_overflow`、点击轻弹 `Feedback`（`94ms` 升 / `202ms` 落）、`PanelMotion` 剩程公式 `round(ms * (0.36 + 0.64 * sqrt(rem)))` 及全部缓动（Cubic EaseOut/EaseInOut、Sine EaseOut/EaseInOut）、飞行缩略图 `FlightPose`（`205ms`）。
- **布局与交互状态机**：
  - `DockPlacement` & `EdgeBehavior` & `EdgeIntent`（6 DIP 带、3 DIP 40ms 驻留、多屏错位接缝、沿边滑动过滤、按住拖拽屏蔽）。
  - `DockDragTracker`（48 DIP / 200ms 拖出取消固定、重排目标索引）、`DockDropClassifier`、`DockKeyboardMap`、`Overflow::visible_count`、`DockActivity`（未读数与任务进度正则）。
  - `WindowHistory` & `AppCycle`、`WindowRouter`（5000ms 防重复启动锁、多窗选择与跨屏路由状态机）、`GalleryLayout`（Preview/Switch/Overview/Stage 行列尺寸公式）。
- **历法 (`chinese_dates.rs`)**：
  - 1:1 移植 `ChineseDates.cs`：2020–2035 年香港天文台二十四节气表、2026–2027 年国务院放假/调休表、公历/母父节，以及与 .NET `ChineseLunisolarCalendar` 校验一致的 1901–2100 农历编码表（含闰月与除夕，M1 阶段直接用单元测试与 .NET 2020–2035 全日期输出逐日核对零差异）。
- **签名验证 (`update.rs`)**：
  - 嵌入 `src/update-key.spki`（编译期 `include_bytes!`），使用纯 Rust `p256`（ECDSA NIST P-256 + SHA-256 + IEEE P1363 固定长度签名验证）+ `sha2`，100% 复现 `UpdatePackage::verify` 逻辑（拒绝缺失/重复标记、`>2048` 字节、版本与 tag 不匹配、`size <= 0 || > 256 MiB`、URL 白名单构造）。

### 5.2 `idock-glass`（实时液态玻璃与低内存缓冲架构）

这是决定“前端质量不变 + 内存大幅降低”的核心模块。

1. **取景与零拷贝缓冲 (`capture.rs`, `buffers.rs`)**：
   - 使用 `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` 排除自身窗口（Windows 10 19041+ 校验）。
   - 每通道独立复用 `CreateDIBSection` (32bpp BGRA) + 紧凑 `Vec<u32>` 双缓冲（`previous` + `output`），**在面板不可见/关闭时立即 `Drop` 释放所有 DIB 与缓冲内存**（彻底消除 C# 版的 238 MiB 滞留）。
   - 保持与 `LiveGlass.cs` 相同的节流与运动追帧状态机：单在途 job 背压、静止 18 帧后降频 `40ms → 100ms`、窗口移动事件触发 `FollowMotion`（`180ms` 窗口内按 8ms 最小间隔追帧）、单通道失败 3 次清空重试、睡眠/显示重置递增 `generation` 丢弃旧帧。
2. **精确 CPU `LiveLens` + 单纹理直传（已定稿工程决策） (`lens.rs`)**：
   - 因取景源为 `CreateDIBSection` CPU 内存，且 `Luminance`、`Rim` 13 点边缘采样和逐控件 `LocalContrast`（`3×7` 网格）均直接读取处理后的 BGRA 像素，本阶段**采用纯 Rust 零分配高性能 CPU `LiveLens`（1:1 复现 `LiveLens.cs` 定点 4-pass 盒式模糊、四象限对称 `Ray` 1/256 折射剖面、`Reflect` 外向采样、侧边转置与步进 32 亮度统计），完成后单次 `CopyFromMemory` 更新每通道唯一 1 张 `ID2D1Bitmap1`**。
   - **取舍依据**：完全省去每通道 3–4 张 GPU 中间纹理、HLSL 着色器状态和 GPU→CPU 反差/边缘回读，既降低显存与私有提交，又确保光学效果与 C# 基线逐像素一致；Dock/顶栏单帧计算耗时亚毫秒且静止帧跳过重算。仅当 M3/M4 实机 4K 高刷压测表明动态背景 CPU 成为瓶颈时，再作为增量优化引入 D3D11 GPU 路径。
3. **边缘高光、阴影与逐控件局部反差 (`rim.rs`, `contrast.rs`, `shadow.rs`)**：
   - `Rim`：完全按 `GlassPanel.Rim.cs` 采样 13 个停靠点生成顶部/底部 12 段渐变弧（`0.94px`/`0.9px`）与 `0.79px` 内缩唇线 `Lip`。
   - `Shadow`：缓存 12 层同心 EvenOdd 圆角环 `ID2D1Geometry`（仅尺寸/圆角变化时重建，关闭即释放）。
   - `LocalContrast`：每 120ms 节流对注册控件中心 `3×7` 网格采样亮度（迟滞 `112/130`），驱动独立控件的 `Ink`/`Cutout` 过渡色（`#111317` ↔ `#FFFFFF`）。

### 5.3 `idock-ui`（DirectComposition + Direct2D 1.1 + DirectWrite 原生 UI 引擎）

全进程共享 **1 个 `ID3D11Device` + 1 个 `ID2D1Device` + 1 个 `IDCompositionDevice` + 1 个 `IDWriteFactory`**（而非每窗口建独立 GPU 上下文），这是将多窗口常驻内存压到 10–20 MiB 的决定性设计：

1. **窗口与透明合成 (`window.rs`, `compositor.rs`)**：
   - 每个浮窗（DockWindow、MenuBar、BarPanel、WindowGallery、ContextMenu、DesktopOverlay、FlightOverlay）是原生 Win32 分层/无边框窗口（`WS_POPUP`，按需 `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP`）。
   - 使用 `DXGI_SWAP_CHAIN_DESC1` (`DXGI_ALPHA_MODE_PREMULTIPLIED`, `DXGI_FORMAT_B8G8R8A8_UNORM`, `BufferCount = 2`, `DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL`) 绑定到 `IDCompositionVisual` + `IDCompositionTarget`。
   - **低内存模式 (`--low-memory`)**：切换为 `ID2D1DCRenderTarget` / `UpdateLayeredWindow` 软件合成路径，不创建 D3D11/DXGI 交换链（进一步把显存提交降为 0）。
   - **隐藏即回收策略**：`BarPanel`、`WindowGallery`、`DesktopOverlay`、`ContextMenu` 在关闭动画结束后立即释放其 `IDXGISwapChain1`、D2D 目标位图与玻璃缓冲，仅保留轻量元数据；下次打开在 <10ms 内按需重建。
   - **混合 DPI**：开启 `PerMonitorV2` 清单，响应 `WM_DPICHANGED`，按当前显示器 `Scale` 调整渲染目标 DIP 与物理像素尺寸。
2. **排版、图标与中文输入法 (`text.rs`, `ime.rs`, `artwork.rs`)**：
   - **DirectWrite**：全局缓存常用字号的 `IDWriteTextFormat`（`Segoe UI Variable Text` + 自动中文回退 `Microsoft YaHei UI`，图标用 `Segoe MDL2 Assets`），抗锯齿 `D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE`（透明玻璃层必备，杜绝 ClearType 透明底黑边）。
   - **中文 IME (`SearchInput`)**：自绘单行输入框完整处理 `WM_CHAR`、`WM_IME_STARTCOMPOSITION`、`WM_IME_COMPOSITION`（读取 `GCS_COMPSTR`/`GCS_RESULTSTR`/`GCS_CURSORPOS` 绘制组字下划线并设置 `composing = true` 屏蔽 Enter 误启动）、`WM_IME_ENDCOMPOSITION`，并用 `ImmSetCompositionWindow` 将系统候选窗精准锚定到光标下方；完整支持剪贴板（Ctrl+C/V/X/A）、选区高亮、闪烁光标及局部反差色。
   - **矢量与位图资产**：直接用 D2D 路径几何还原 `DockArt.xaml` 中的内置图标（`IDockMark`、Windows 徽标、`FilesArt`、`NotesArt`、`CalculatorArt`、`LaunchpadGlyph`、搜索/任务视图/回收站/控制中心/电池/托盘箭头），Shell 图标通过 WIC/DIB 转为 `ID2D1Bitmap1` 并沿用 96 项 FIFO 缓存与单色剪影 `OpacityMask` 着色（对应 `BarPanel.IsStencil`）。
3. **保留模式控件与声明式组件树 (`layout.rs`, `widgets.rs`, `theme.rs`)**：
   - 仅构建 iDock 实际需要的轻量布局容器与控件（无通用大型 DOM 负担）：
     - 布局：`Stack`（水平/垂直）、`DockPanel`、`UniformGrid`、`ScrollView`（含 `130ms` 平滑滚轮与自动悬浮滚动条 `VerticalScroll`）、`Overlay/Canvas`、`TransformGroup`（支持 90° 侧停精确旋转矩阵与缩放/平移）。
     - 控件：`GlassSurface`（含 4 材质 + `FadeMs=210ms` 跨材质淡入淡出 + `glint` + `Rim` + `Shadow`）、`ToolButton` / `IconButton`（`ControlMotion` 105/125ms 悬停、72/145ms 按压缩放）、`DockSlider`（含圆球投影与悬停/拖拽放大 `1.08`/`1.15`）、`ToggleSwitch`（`39×23` 轨道、`#32B977`、`SwitchMotion` 行程动画）、`SearchInput`、`MaterialPreview`（`70×44` 缩略材质预览）、`ContextMenu`（含级联子菜单与平滑弹出）、`Tooltip`（`310ms`/`340ms` 延迟，按停靠方向弹出）。
   - **按需驱动帧循环（零空转）**：维护动画时钟列表（弹簧、Tween、`PanelMotion`、`ControlMotion`）。仅当有活跃动画或输入事件时，以显示器刷新率（`DwmFlush` 或高精度多媒体定时器/WaitableTimer）驱动渲染；全部动画收敛后立即回到纯事件等待（`MsgWaitForMultipleObjectsEx`），实现静止态 0 帧渲染与接近 0% CPU。
   - **UI Automation 无障碍提供程序与 `timing-<pid>.log` 埋点（`uia.rs`, `timing.rs`）**：
     - 为全部交互控件实现原生 Win32 UIA Provider（`IRawElementProviderSimple` + `IRawElementProviderFragmentRoot`/`Fragment` + `IInvokeProvider` + `IToggleProvider` + `IRangeValueProvider` + `IWindowProvider` + `ElementProviderFromPoint`，并按既有 `AutomationId` 暴露 `ControlCenter`/`Overflow`/`DockItem_<id>`/`Start`/`Settings`/`Quit`/`Dismiss` 等标识），满足 Windows 无障碍并支撑 `rust/scripts/` 自动化验收脚本。
     - `timing-<pid>.log` 完整对齐核心事件名（`frequency`、`software-composition`、`live-frame`、`glass-bitmap`、`guard-exit`、`dock-visible`、`dock-hidden`、`window-target`、`sample-buffers`、`sample-pixels`、`exit`）。

### 5.4 `idock-win32`（系统集成与全部 21 个未提交改动落点）

所有 Win32/COM 边界均通过官方 `windows` crate 实现，并严格复现已盘点的全部细节：

1. **任务栏守护与工作区 (`guard.rs`, `taskbar.rs`, `shell_layout.rs`)**：
   - `TaskbarGuard` 完整沿用 stdin/stdout 行协议（`<pid/hwnd/primary,...>|menu|dock` → `ready` → 1s `live-menu`/`live-dock` 心跳，6s 超时与 EOF 兜底恢复）及全部退出码 `0/2/3/4/5/6/7/8`。
   - `TaskbarOpacity`（`WS_EX_LAYERED` + `alpha=0` 防闪层与精确恢复）、`NativeTaskbarMode`（`ABM_GETSTATE`/`ABM_SETSTATE` + 仅在已存在 `TaskbarLocation` 键时切底边并还原）、`MenuAppBar`（`SHAppBarMessage` 每屏 31 DIP 预留）+ `MenuReservations`（4s 静默/600ms 退避 + `FitMaximized`）。
   - 接管前强制注册 `RegisterHotKey(0x1D0C, Ctrl+Alt+Shift+D)`，失败则拒绝接管。
2. **窗口管理、安全关闭与 DWM 缩略图 (`windows.rs`, `running_apps.rs`, `launcher_links.rs`, `placement.rs`, `thumbnail.rs`, `shell_hook.rs`)**：
   - `SameWindow(hwnd, pid, born)` 身份防复用；`FocusTarget` 8 层模态弹窗追查；UIPI 跨权限 `WM_SYSCOMMAND/SC_RESTORE` 与 `--restore-window` UAC 单次恢复；`WindowTarget` `HSHELL_GETMINRECT` 栈边界校验与 Win11 `POINTS` 编码。
   - **完整落实现有未提交关闭流**：`CloseOutcome { Closed, NeedsAttention, Denied, Stale }`、`CanSysClose` 检查、先 `AllowSetForegroundWindow(pid)` 再投递 `WM_SYSCOMMAND/SC_CLOSE`（300ms 轮询）→ 吞消息未前台时补发 `WM_CLOSE`（250ms 轮询）→ 需注意/被拒时自动激活目标窗口展示保存弹窗。
   - **DWM 实时缩略图**：直接对原生 Win32 `WindowGallery` / `FlightOverlay` HWND 调用 `DwmRegisterThumbnail` + `DwmUpdateThumbnailProperties`，随动画帧同步更新 `Destination` 与 `Opacity`（在 DirectComposition 窗口上原生合成，无任何分层冲突）。
3. **系统托盘代理与换肤 (`tray_service.rs`, `tray_discovery.rs`, `tray_items.rs`, `tray_context.rs`, `tray_skin.rs`, `tray_snapshot.rs`, `app_tray.rs`)**：
   - **完整落实未提交托盘升级**：
     - 零尺寸 `Shell_TrayWnd` 代理窗在独立消息线程运行；`dwData == 1/3` 严格对 32 位 `owner`/`hIcon` 零扩展（`u32 as usize as isize`）；`NIM_SETVERSION` 增加无标志 `rawGuid` 与 `(Owner, Id, Pid, Thread)` 唯一兜底匹配；广播 `TaskbarCreated` 后后台立即扫描 `HWND_MESSAGE`（按句柄去重）；`ContextRect` 支持非空 GUID 时 `owner == 0`。
     - `TrayContext` 直接调用 COM `IUIAutomation`（`CreatePropertyCondition(30012, "SystemTray.NormalButton")` + 校验 `IsEnabled` + `IUIAutomationElement3::ShowContextMenu`）。
     - `TrayMenuSkin` 保留 `#32768` 点击穿透玻璃覆层 + 32ms 状态同步，以及自绘弹窗 `1800ms` 初始等待、`Extend(ms)` 动态续期、`panelPath` 路径匹配与 48px 托盘容差、`GetWindowRgnBox` 透明边距扣除。
     - `BarPanel.Tray` 轮询式 `WaitPopup`、`PreviousKey` 慢响应回退不误触重开，以及 `AppTray` 右键前 `Activate`。
4. **输入钩子、Shell 目录与系统硬件 (`input_hooks.rs`, `programs.rs`, `registered_apps.rs`, `windows_pins.rs`, `shell_artwork.rs`, `documents.rs`, `audio.rs`, `wlan.rs`, `session.rs`, `login_startup.rs`, `app_menus.rs`, `updater.rs`)**：
   - `StartKey` / `SwitchGesture` 独立低级键盘钩子线程（`WH_KEYBOARD_LL` + `PassThrough` 全屏无锁数组 + `0xE8` 修饰键屏蔽）。
   - `ProgramsCatalog`（只读 `IShellLinkW` + 逐级无重解析点固定盘校验）、`RegisteredApps`（AUMID 校验 + `shell:AppsFolder` 15s 缓存）、`WindowsPins`（`Taskband\Favorites` 二进制解析 + `KnownWindowsPins` 合并）、`ShellArtwork`（`IShellItemImageFactory` + 反留白阶梯选帧 + 灰框/预乘 Alpha 修复）、`DocumentActions`（60 扩展名白名单 + 脚本宿主黑名单 + `IApplicationActivationManager`）。
   - `SystemSound`（Core Audio COM）、`NetworkAccess`（`wlanapi` + 临时 WPA2/Open XML，绝不读取已存密钥）、`SessionCommands`（`LockWorkStation`、`SeShutdownPrivilege` 作用域 `SetSuspendState`、`shutdown.exe /r /s /t 0`）、`LoginStartup`（`Startup\iDock.lnk` 与 `LoginDisabled` 双向保护）、`AppMenus`（只读 `GetMenuItemInfoW`）、`UpdateSession`（使用 `WinHTTP` Windows 原生 TLS 栈——**零 OpenSSL/rustls 体积与内存负担**——完成 GitHub 检查、流式限速下载、`:Zone.Identifier` 写入与二次 SHA-256 校验）。

### 5.5 交由实现阶段自行敲定的细节（Left to the Builder）
- `windows` crate 具体次版本号及按需启用的 feature 清单（最小化编译体积与链接时间）。
- `idock-glass` GPU Shader 编译方式（离线编译 DXBC 嵌入 vs 首次运行时 `D3DCompile` 编译并缓存）与 CPU SIMD 优化细节，只要与 CPU 金标准误差 `<= 1 LSB`。
- `idock-ui` 内部控件 ID、脏区重绘粒度及图元缓存数据结构，只要满足静止 0% CPU、关闭面板即刻释放缓冲、且视觉/行为与基准一致。
- `Cargo.toml` Release profile 参数（`lto = "thin"` vs `"fat"`、`codegen-units = 1`、`panic = "abort"`）按最终体积与速度实测调优。

---

## 6. 分阶段实施路线与验证门禁（M1 → M6）

每个里程碑均可独立构建、运行与实测验证，绝不在未验收的情况下堆砌下一阶段：

| 里程碑 | 交付内容 | 必须通过的真实运行验证 |
| --- | --- | --- |
| **M1：Workspace + Core + 极简守护进程** | 搭建 `rust/` Workspace；交付完整 `idock-core`（配置/动画/布局状态机/农历/ECDSA 验签）与 `idock-win32` 的 `--taskbar-guard`、`--restore-window`、`LoginStartup`、`ShellLayout`、`TaskbarOpacity` | `cargo test` 全绿；农历 2020–2035 与 C# 逐日一致；ECDSA 验签与现有公钥/测试向量一致；运行 `--taskbar-guard` 实测私有工作集 **≤ 2.5 MiB** 并通过工作区预留/恢复测试 |
| **M2：实时液态玻璃与 4 材质引擎** | 交付 `idock-glass`（`DesktopPixels`、`LiveLens` 零分配纯 Rust CPU、`LiveGlass`、`Rim`、`Shadow`、`LocalContrast`）及离屏对比工具 `idock-checks` | 离屏渲染 4 材质、折射 0/50/100%、边缘反差 PNG，与 `docs/render/` 视觉核查对齐；单帧耗时微基准（Dock/MenuBar < 1 ms）；面板释放后 `GlassBuffers` 占用归零 |
| **M3：DirectComposition UI 引擎 + Dock + 顶栏** | 先跑双屏空窗底线探针确认驱动底噪；交付 `idock-ui` 核心（DComp/D2D/DWrite/IME/UIA/动效/控件）与 `DockWindow` + `MenuBar` + `AppMenus` + `RunningApps` + 拖拽重排/抓手缩放/溢出/未读徽章/四向停靠/全屏隐藏 | `--preview` 实机启动截图核查四材质与混合 DPI；`rust/scripts/startup-check.ps1` 与双屏常驻 `WorkingSetPrivate` 测量；拖拽重排、点击弹跳、四向停靠、搜索框中文 IME 组字实测通过 |
| **M4：桌面菜单 + 设置面板 + 系统/托盘面板** | 交付全屏 7×4 桌面/应用菜单、全部设置页、控制中心、Wi-Fi、音量、电池、日历、文件夹/溢出面板、`TrayService` + `TrayDiscovery` + `TrayContext` + `TrayMenuSkin` + `AppTray` | 全部 21 个未提交改动中的托盘与关闭用例回归通过；`idock-checks --panel-lab` 压测验证关闭面板后 `PrivateMemorySize64` 即时回落；截图核查设置页、日历、Wi-Fi、托盘、桌面菜单 |
| **M5：窗口管理（预览 / Alt+Tab / Win+Tab / 台前调度）** | 交付 `WindowThumbnail` (DWM 缩略图)、`WindowGallery`（含 Preview 标题顶置与隐藏顶栏关闭按钮）、`StartKey`、`SwitchGesture`、`StageManager`、`FlightOverlay`、完整 `CloseWindowAsync` | 验证悬停预览右上角关闭最小化窗口、模态框拉起、`SC_CLOSE → WM_CLOSE` 回退、Alt+Tab 105ms 轻按/长按、Win+Tab 多屏总览、台前调度边缘意图与动画折返 |
| **M6：签名更新器 + 打包脚本 + 总验收** | 交付 WinHTTP `UpdateSession`、Rust 便携包与 WiX v5 离线安装包脚本（复用原 `UpgradeCode` 与公钥）、`rust/scripts/` 全套自动化验收（烟测/内存/启动/接管/安装），`idock-checks` 覆盖核心离屏与系统回归 | 双屏实测常驻与回落达标、单文件体积 ≤ 8 MB、验签与安装/卸载/自启退订全绿；经用户最终确认后再决定切换默认发布入口与归档旧版 C# |
