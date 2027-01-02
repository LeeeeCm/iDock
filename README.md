<div align="center">
  <img src="assets/brand/iDock-256.png" width="84" height="84" alt="iDock">
  <h1>iDock</h1>
  <p><strong>Windows 11 原生程序坞、菜单栏与灵动岛</strong></p>
  <p>常用应用放在手边，最大化时把空间还给窗口。每块显示器都能独立唤出 Dock。</p>
  <p>
    <a href="https://github.com/LeeeeCm/iDock/releases/latest"><strong>下载最新版 iDock · Windows x64</strong></a>
    &nbsp; · &nbsp; <a href="LICENSE">MIT 许可证</a>
  </p>
  <p><a href="#快速开始">快速开始</a>　<a href="#灵动岛与搜索">灵动岛与搜索</a>　<a href="CHANGELOG.md">更新日志</a>　<a href="#外观与动效">外观与动效</a>　<a href="#实机预览">实机预览</a>　<a href="#日常操作">日常操作</a>　<a href="#内存实测">内存实测</a></p>
  <img src="docs/render/scene-Liquid.png" width="100%" alt="液态玻璃主题下的顶部菜单栏、Wi-Fi 面板、控制中心和底部 Dock">
  <br>
  <sub>液态玻璃 · 本机渲染预览。使用 iDock 实际控件、合成背景和示例网络。</sub>
</div>

## 快速开始

1. **安装**　下载 [Windows x64 离线安装包](https://github.com/LeeeeCm/iDock/releases/latest)，双击安装。0.0.7 采用 Rust 原生桌面版，内嵌 Inter 字体，无需安装 .NET，仅安装到当前用户。
2. **先体验**　在开始菜单打开「iDock 预览」。它保留系统任务栏，不保存修改，也不接管 Windows 键。
3. **正式使用**　退出预览，双击桌面的 iDock。默认在登录 Windows 后启动。点击 Dock 右侧方块，打开「iDock 设置 → 外观」，即可关闭「开机自启动」。关闭不影响当前会话，更新时保留选择。

> **随时恢复系统任务栏**　按 <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Shift</kbd> + <kbd>D</kbd>，或在「控制中心 → iDock 设置」关闭「替换 Windows 任务栏」。退出 iDock 也会恢复。

## 灵动岛与搜索

在「iDock 设置 → 窗口管理 → 灵动岛」选择**刘海**或**胶囊**。悬停或点击屏幕顶部中央展开，点击外部或按 Esc 收起。应用最大化时仍可使用，前台全屏时默认隐藏。

| 媒体与时钟 | 倒计时 |
| --- | --- |
| ![左侧媒体控制，右侧时间和日期](docs/render/island-media.png) | ![按小时、分钟和秒设置倒计时](docs/render/island-timer.png) |

以上为 0.0.4 原生窗口截图，使用示例媒体数据。

- **音乐**　拖动顶部音量条调整系统音量。播放器支持定位时，拖动歌曲进度条并松开即可跳转。点击右侧时间打开日历。
- **倒计时**　点击秒表，将指针放在时、分、秒任意一列上滚动，或按住中键上下拖动。点击三角开始，到时灵动岛会展开提醒。
- **文件暂存**　把文件或文件夹拖到灵动岛，再从暂存页拖到目标窗口。从暂存列表移除不会删除原文件。
- **搜索**　接管任务栏后点击 Dock 上的放大镜或按 Win + S。可按应用、桌面、文件和设置筛选，方向键选择，Enter 打开。文件范围包括文档与下载目录的首层。开始菜单和桌面菜单的「应用」页也能查找 Apple Music 等商店应用。

## 外观与动效

<div align="center">
  <img src="docs/render/materials.png" width="596" alt="同一背景下的液态玻璃、磨砂玻璃、曜石黑、无界四种 Dock 外观">
  <br>
  <sub>从上到下依次为液态玻璃、磨砂玻璃、曜石黑和无界。点击下方图片可查看完整场景。</sub>
</div>

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/render/scene-Liquid.png"><img src="docs/render/scene-Liquid.png" width="100%" alt="液态玻璃场景"></a>
      <br><strong>液态玻璃</strong>　背后的窗口移动时，模糊、折射和边缘高光跟着变化。
    </td>
    <td width="50%" valign="top">
      <a href="docs/render/scene-Frost.png"><img src="docs/render/scene-Frost.png" width="100%" alt="磨砂玻璃场景"></a>
      <br><strong>磨砂玻璃</strong>　柔化背景纹理，让面板上的文字和图标更容易辨认。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <a href="docs/render/scene-Black.png"><img src="docs/render/scene-Black.png" width="100%" alt="曜石黑场景"></a>
      <br><strong>曜石黑</strong>　深色面板保持稳定的明暗对比，适合复杂背景。
    </td>
    <td valign="top">
      <a href="docs/render/scene-Clear.png"><img src="docs/render/scene-Clear.png" width="100%" alt="无界场景"></a>
      <br><strong>无界</strong>　隐藏 Dock 的底板和外圈。展开面板可选自动、雾白或石墨灰。
    </td>
  </tr>
</table>

<details>
<summary><strong>看细节 · 折射强度与明暗反差</strong></summary>

| 折射强度 0% / 50% / 100% | 深色 / 浅色 / 跨色背景 |
| :---: | :---: |
| <img src="docs/render/refraction.png" width="360" alt="三档折射强度下边缘的背景偏移"> | <img src="docs/render/dock-rim-contrast.png" width="360" alt="明暗分界处的玻璃边缘和图标反差"> |

把窗口边缘移到 Dock 后方，最容易看出折射强度的区别。文字和光标按所在位置的明暗调整反差。以上对比图由本机的渲染测试生成。

</details>

## 实机预览

左边的 Windows 图标打开开始菜单，九宫格进入桌面菜单。中间放固定项和运行中的应用，右侧独立方块打开控制中心。

<div align="center">
  <img src="docs/preview/frost.png" width="280" alt="磨砂玻璃 Dock 实机预览">
  &nbsp;
  <img src="docs/preview/dock.png" width="280" alt="曜石黑 Dock 实机预览">
</div>

<table>
  <tr>
    <th width="50%">iDock 设置 · 磨砂玻璃</th>
    <th width="50%">菜单栏面板 · 曜石黑</th>
  </tr>
  <tr>
    <td align="center" valign="top"><img src="docs/preview/settings.png" width="372" alt="材质、停靠方向、图标尺寸和开机自启动"></td>
    <td align="center" valign="top"><img src="docs/preview/calendar.png" width="366" alt="日历"><br><img src="docs/preview/volume.png" width="366" alt="音量滑块和静音开关"></td>
  </tr>
</table>

本节截图来自早期 Windows 实机预览，设置页和日历布局已更新。预览模式不读取个人桌面内容。预览中的系统接管、开机自启动和更新选项不可修改。

<details>
<summary><strong>更多自定义 · 间距、放大幅度、响应速度与低内存模式</strong></summary>

<img src="docs/preview/options.png" width="372" alt="更多自定义面板">

悬停时，图标与运行指示点同步放大。点击后，图标从当前放大位置轻弹并归位。默认以 DirectComposition 合成窗口，优先使用 WARP 绘制小面积内容，启动参数 `--gpu` 可以改为优先使用硬件绘制。支持跟随系统减少动画。低内存模式改用软件合成，重新启动 iDock 后生效，可能影响高刷新率下的流畅度。

</details>

## 日常操作

**打开桌面菜单。** 单击 Dock 九宫格或顶栏的「桌面」，在当前显示器中央浏览桌面项目和应用。用 <kbd>Ctrl</kbd> + <kbd>Tab</kbd> 切换分区，输入名称筛选，滚轮或 <kbd>Page Up</kbd>、<kbd>Page Down</kbd> 翻页。按 <kbd>Enter</kbd> 打开选中项，按 <kbd>Esc</kbd> 或点击面板外部收起。应用列表也支持通过 Windows 注册入口启动画图、时钟等应用。

**关闭顶栏后查看系统状态。** 单击 Dock 右侧方块查看时间、农历、Wi-Fi、音量和系统托盘。有电池的设备还会显示电量。单击日期展开日历，选择任意一天查看农历和节日。节气数据覆盖 2020 至 2035 年，中国大陆放假和调休标记覆盖 2026、2027 年。

**Dock 不占工作区。** 它可以停在任一屏幕的上、下、左、右边缘。顶部菜单栏默认预留空间。开启「最大化时隐藏菜单栏」后，本屏出现最大化窗口时菜单从中间向两侧滑出，释放顶部空间。还原最后一个最大化窗口后恢复。两块屏幕都有最大化窗口时，切换焦点不会唤出另一块屏幕的 Dock。

**全屏时默认隐藏 Dock 和菜单栏。** 在全屏游戏或视频所在的屏幕上，鼠标移到边缘或点击都不会唤出它们。其他屏幕和普通最大化窗口保持原有行为。需要在全屏时使用它们，可打开「控制中心 → iDock 设置 → 交互 → 全屏时允许使用 Dock 和菜单栏」，菜单栏会按原有的自动隐藏设置显示。

**唤出隐藏的 Dock。** 直接把鼠标推到屏幕外沿即可。两块屏幕相接时，在接缝稍停即可唤出，快速穿过不会触发。最大化窗口下，按住鼠标拖动进度条或滚动条时，Dock 会保持隐藏。松开后先移离边缘，再推到外沿即可唤出。

**启动器和应用共用一个图标。** iDock 会根据启动进程链和安装目录识别关联。点击固定图标可切回运行中的应用，退出后仍从启动器打开。无法自动识别时，右键本体图标，选择「关联到固定的启动器」。右键固定图标可取消关联或恢复自动关联。已分别固定的应用保留各自的位置。

**文件夹和文档。** 把文件夹拖到 Dock 固定，点击展开，按名称或最近修改排序，也可以直接搜索。将常用文档拖到支持的应用图标中央，用该应用打开。拖到图标间隙或按住 Shift 拖放仍为固定。右键「最近文档」列出本次通过该应用打开的文件和 Windows 最近项目中由它默认打开的文件。

**应用状态。** 对于在窗口标题或同进程托盘提示中提供未读数量、下载或传输百分比的应用，图标右上方显示未读数，底部显示进度条。数据随应用刷新，未提供的信息不会估算。

**调整大小。** 把 Dock 主分隔线向屏幕中央拖动放大，反向拖动缩小。按 Esc 取消，双击恢复默认图标大小。

**管理多个窗口。** 右键图标可切换到指定窗口，或在「关闭指定窗口」中选择要关闭的窗口。应用已在前台时，再次点击多窗口应用也能选择窗口。「新开窗口」会请求本地桌面应用再打开一个窗口，单实例应用可能复用当前窗口。

### 窗口管理

在「控制中心 → iDock 设置 → 窗口管理」可以分别开关以下功能。悬停预览默认开启，其余三项默认关闭。开启的切换快捷键在全屏和切出后仍由 iDock 接管，关闭对应开关可恢复 Windows 原生界面。点击 × 会请求应用正常退出。若应用拒绝关闭或仍在等待确认，iDock 不会主动切入该窗口。

| 功能 | 操作 |
| --- | --- |
| 悬停预览窗口 | 悬停在运行中的应用图标上，点击缩略图恢复或切换，点击 × 关闭对应窗口。无法预览的窗口显示图标和标题。 |
| Alt + Tab 应用切换 | 轻按返回上一个应用，按住 Alt 查看应用与窗口。Tab / Shift + Tab 切换应用，悬停图标点击 × 关闭该应用最近使用的窗口。按 ↓ 展开，点击预览的 × 关闭指定窗口。↑ ↓ 选择组内窗口，松开 Alt 确认，Esc 取消。 |
| Win + Tab 窗口总览 | 各屏幕独立显示本屏的窗口。点击选择或关闭，用方向键和 Enter 操作，Esc 或再次按 Win + Tab 退出。 |
| 台前调度 | 将鼠标推到屏幕左侧中段，点击最近使用的应用组切回窗口，点击 › 展开组内窗口。移开自动隐藏。Dock 停靠在左侧时改用右侧。 |

从 Dock 打开应用时优先使用本屏窗口，普通窗口可跟随点击所在的显示器。在窗口列表、预览、切换器或总览中指定窗口时，保留原屏幕。多屏窗口列表优先显示本屏，按住 Shift 点击列表项可请求移到本屏。全屏、权限受限或自行管理位置的应用可能保留原位置。

启动需要管理员权限的应用时，iDock 会交给 Windows 请求确认。取消后可以直接再次点击图标。切回已最小化的管理员窗口时，iDock 会先尝试窗口菜单中的「还原」命令。若窗口仍未还原，可以在提示中选择「以管理员权限恢复此窗口」，经系统确认后只处理这一次恢复请求。iDock 主进程始终以原权限运行。

| 操作 | 效果 |
| --- | --- |
| 单按 <kbd>Win</kbd> | 在鼠标所在屏幕打开开始菜单，再按一次收起。全屏时默认交给 Windows 处理。保留 Win + E、Win + D 等组合键 |
| <kbd>Shift</kbd> + 单击 Windows 图标 | 打开系统原生开始菜单 |
| 在开始菜单或九宫格输入关键词 | 搜索应用或桌面项目，滚动结果时输入框保持可见 |
| 单击 / 右键应用图标 | 切换到应用，或选择窗口、固定和关闭 |
| <kbd>Alt</kbd> / <kbd>Ctrl</kbd> + 单击 | 分别用于最小化和定位文件 |
| 拖动图标 | 预览要放置的位置，按 Esc 取消。空间不足时可展开「更多应用」分页搜索 |
| 鼠标靠近停靠边缘 | 临时唤出当前显示器的 Dock，离开后自动收起 |
| 单击顶栏状态图标 | 展开 Wi-Fi、音量、电池、日历或托盘面板。部分应用的托盘菜单保留原生样式 |

<details>
<summary><strong>开始菜单与电源操作 · 查看渲染预览</strong></summary>

<img src="docs/render/start-power.png" width="732" alt="开始菜单的固定电源栏与关机确认页">

锁定和睡眠单击生效。重启和关机需要再次确认，默认焦点在「取消」。截图使用系统应用示例，没有执行实际电源操作。

</details>

## 内存实测

> 以下是旧版 WPF 的历史数据，不能用于估算 0.0.4 Rust 版的内存占用。

**双屏日常运行，两进程合计的专用工作集中位数为 63.9 MiB**，约占 32 GiB 的 0.20%。这是一次本机采样，内存用量会随显示器、应用数量、驱动和操作变化。

| 主程序中位数 | 守护进程中位数 | 两进程合计中位数 | 合计范围 |
| ---: | ---: | ---: | ---: |
| 53.8 MiB | 10.2 MiB | **63.9 MiB** | 35.1–124.4 MiB |

Windows 11 x64，双屏缩放 100% 和 150%，开启液态玻璃、顶栏和硬件合成，折射强度 50%。在运行中的 0.0.1 上用约 48 秒采集 30 次，每次先合计再取中位数。专用工作集不含共享页与显存。

<details>
<summary>面板展开峰值与收起后内存</summary>

在独立测试桌面运行 <code>DockChecks.exe --panel-lab</code>，以固定图案驱动实际玻璃渲染，轮流展开和收起两个显示器上的菜单栏控制面板、日历和 Dock 控制中心。每 25 毫秒采样一次。

| 启动约 2 秒 | 整轮峰值 | 收起后静置约 15 秒 |
| ---: | ---: | ---: |
| 119.2 MiB | 240.7 MiB | 237.9 MiB |

这组数据是测试进程的**专用提交量**，包含测试程序和画面缓冲，与上方的常驻工作集口径不同。面板关闭后玻璃缓冲回到基线，进程提交量仍高于刚启动时。详见 [验证记录](DONE.md)。

</details>

## 更新与安全

在正式模式打开 **控制中心 → iDock 设置 → 更多设置 → 检查更新**。只有主动点击才会联系 GitHub。发现更高版本后，由你决定是否安装。客户端验证更新签名、版本、文件大小及 SHA-256，校验失败会停止安装。

**从旧版升级**　在控制中心的「更多自定义」中选择「检查更新」。如果没有该入口，请退出 iDock 后运行[最新安装包](https://github.com/LeeeeCm/iDock/releases/latest)。曾用旧免安装版的 `Install.cmd` 开启登录启动时，请先运行原目录的 `Disable.cmd`。

<details>
<summary>安装包校验、隐私和恢复方法</summary>

更新包已做应用内签名，尚无 Windows 发布者证书，首次下载可能出现 SmartScreen 提示。可在下载目录运行以下命令，与[发布说明](https://github.com/LeeeeCm/iDock/releases/latest)里的摘要比对。

```powershell
Get-FileHash .\iDock-*-Setup-x64.exe -Algorithm SHA256
```

玻璃取景仅在本机处理，Windows 键接管不记录输入内容。偏好设置保存在 `%LOCALAPPDATA%\iDock\desktop-v1.json`。受保护窗口、远程桌面和录屏工具可能影响玻璃显示。

卸载前请先退出 iDock。若主程序和守护进程均被外部结束后未恢复任务栏，可在任务管理器中重启 Windows 资源管理器。

</details>

## 开发与贡献

在 Windows 11 x64 安装 Rust stable MSVC、Visual Studio C++ 构建工具、.NET 8 SDK（旧版兼容性测试）和 PowerShell 7，进入仓库根目录后执行以下命令。

```powershell
pwsh -File packaging/Test-Build.ps1
cargo run --manifest-path rust/Cargo.toml --locked -p idock-app -- --preview
```

[贡献指南](CONTRIBUTING.md) · [签名与发布](packaging/README.md) · [安全反馈](SECURITY.md) · [设计目标](GOAL.md) · [测试说明](DONE.md)

[SVG 标志](assets/brand/idock-logo.svg) · [高清 PNG](assets/brand/iDock.png) · [Windows 图标](src/Assets/iDock.ico) · [MIT 许可证](LICENSE)
