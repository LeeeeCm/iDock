<div align="center">
  <img src="assets/brand/iDock-256.png" width="92" height="92" alt="iDock">
  <h1>iDock</h1>
  <p>Windows 11 上的悬浮程序坞与顶部菜单栏</p>
  <p>
    <a href="https://github.com/LeeeeCm/iDock/releases/download/0.0.1/iDock-0.0.1-Setup-x64.exe"><strong>下载 0.0.1 · Windows x64 离线安装包</strong></a>
    &nbsp; · &nbsp; <a href="https://github.com/LeeeeCm/iDock/releases/latest">发布说明与校验值</a>
    &nbsp; · &nbsp; <a href="LICENSE">MIT 许可证</a>
  </p>
  <p><img src="docs/preview/frost.png" alt="磨砂玻璃 Dock" width="280"> &nbsp; <img src="docs/preview/dock.png" alt="曜石黑 Dock" width="280"></p>
</div>

按一下 Windows 键，直接输入应用名称。把窗口最大化，Dock 就让出视野。要切换应用，把鼠标移向当前屏幕的停靠边缘即可。

左侧 Windows 图标打开开始菜单，九宫格打开桌面菜单。中间放固定项和运行中的应用，右侧独立方块打开控制中心。**Dock 悬浮显示，不占工作区。** 可选的顶部菜单栏会为桌面图标和最大化窗口留出高度。

## 先试用，再接管

1. 下载 [iDock 安装程序](https://github.com/LeeeeCm/iDock/releases/latest)。已内置 .NET 8 桌面运行时，仅安装到当前用户，默认在登录 Windows 后自动启动。
2. 在开始菜单打开 **iDock 预览**。预览保留系统任务栏，不保存设置，也不接管 Windows 键。
3. 退出预览，双击桌面 **iDock** 进入正式模式。点击右侧方块，在控制中心首页切换 **开机自启动**。关闭后不影响当前会话，更新时保留选择。需要恢复系统任务栏时，按 **Ctrl + Alt + Shift + D**，也可以在控制中心关闭替换开关或退出。

> 更新或卸载前请先退出旧版。如果曾用旧免安装版的 `Install.cmd` 添加登录启动，请先用原目录的 `Disable.cmd` 移除入口。若主程序和守护进程均被外部结束，任务栏未恢复，可在任务管理器中重启 Windows 资源管理器。

## 界面预览

<table>
  <tr>
    <td width="50%" align="center"><strong>控制中心 · 磨砂玻璃</strong></td>
    <td width="50%" align="center"><strong>菜单栏面板 · 曜石黑</strong></td>
  </tr>
  <tr>
    <td valign="top" align="center"><img src="docs/preview/settings.png" alt="控制中心可以选择材质、位置、图标大小、圆角和折射强度" width="372"></td>
    <td valign="top" align="center"><img src="docs/preview/calendar.png" alt="月份和日期面板" width="366"><br><img src="docs/preview/volume.png" alt="音量滑块和静音开关" width="366"></td>
  </tr>
</table>

以上画面截自 Windows 实机预览模式。为保护隐私，未展示个人固定项、运行中的第三方应用、桌面内容和网络列表。

<details>
<summary>查看更多自定义选项</summary>

<img src="docs/preview/options.png" alt="图标间距、放大幅度、响应速度和低内存模式" width="372">

</details>

## 日常操作

| 想做什么 | 操作 |
| --- | --- |
| 打开开始菜单 | 单按左或右 Windows 键，在鼠标所在屏幕展开，再按一次收起。保留 Win + E、Win + D 等系统组合键 |
| 使用原生开始菜单 | 按住 Shift 单击 Dock 左端的 Windows 图标 |
| 找到应用或桌面文件 | 在开始菜单或九宫格中输入关键词。搜索框固定在结果上方，长文本跟随光标滚动 |
| 管理窗口 | 单击切换，右键选择窗口或管理固定项。Alt + 单击最小化，Ctrl + 单击定位文件 |
| 整理图标 | 拖动预览新位置，按 Esc 取消。放不下的应用会折叠进「更多应用」，支持分页和搜索 |
| 使用双屏 | 每块屏幕独立判断最大化与全屏。Dock 可停在四条边，鼠标靠近对应边缘时浮出 |
| 查看系统状态 | 顶栏提供 Wi-Fi、声音、电池、日历与托盘入口。部分托盘应用保留自己的菜单或只支持兼容入口 |
| 电源与锁屏 | 开始菜单底部可锁定、睡眠、重启和关机。重启和关机需确认，默认聚焦取消 |

## 外观与动效

- **液态玻璃** 根据背后窗口画面实时计算模糊、折射和边缘光影。文字与光标按局部明暗调整反差。
- **磨砂玻璃、曜石黑与无界** 分别适合柔和背景、稳定深色界面和只保留图标的桌面。
- 图标大小、间距、圆角、折射强度、放大幅度与响应速度可调。运行指示点随图标缩放，点击时从当前放大状态轻弹回位。
- 默认使用硬件合成，尊重系统减少动画和高对比设置。低内存模式使用软件合成，重启后生效，可能影响高刷新率流畅度。

## 内存实测

Windows 11 x64，双屏，缩放 100% 和 150%。以下数字是一次本机采样，随显示器、显卡驱动、应用数量和后台活动变化。

| 场景 | 指标 | 结果 |
| --- | --- | ---: |
| 日常运行 · 主程序 | 专用工作集中位数 | 53.8 MiB |
| 日常运行 · 任务栏守护进程 | 专用工作集中位数 | 10.2 MiB |
| 日常运行 · 两进程合计 | 同一时刻合计后取中位数 | **63.9 MiB** |
| 日常运行 · 两进程合计 | 专用工作集范围 | 35.1–124.4 MiB |

日常样本取自运行中的 0.0.1，开启液态玻璃、顶栏与硬件合成，折射强度 50%。约 48 秒内采集 30 次。以 32 GiB 内存计算，合计中位数约占 **0.20%**。专用工作集仅统计进程独占的驻留内存，不含共享页和显存。

<details>
<summary>展开面板时的内存变化与测量方式</summary>

单独运行 `DockChecks.exe --panel-lab`，用固定图案驱动真实玻璃渲染，在两个显示器上依次打开和收起菜单栏控制面板、日历及 Dock 控制中心。测试进程每 25 毫秒采样一次，使用**专用提交量**，包含测试程序和画面缓冲。这个数值与上面的专用工作集不能直接相加或比较。

| 测试阶段 | 专用提交量 |
| --- | ---: |
| 启动后约 2 秒 | 119.2 MiB |
| 整轮峰值 | 240.7 MiB |
| 全部收起后静置约 15 秒 | 237.9 MiB |

各面板关闭后玻璃缓冲回到基线，进程提交量仍高于刚启动时。运行时和图形系统会保留部分内存供复用。详见 [验证记录](DONE.md)。

</details>

## 更新与安全

在正式模式打开 **控制中心 → 更多自定义 → 检查更新**。只有主动点击才会联系 GitHub。发现新版本后，由你选择是否下载并安装。客户端会校验发布签名、版本、文件大小和 SHA-256，验证失败时停止安装。

早期同版本客户端没有更新入口，需要手动安装一次新 EXE。更新签名用于验证 iDock 的发布内容。安装程序尚未使用 Windows 发布者证书签名，首次下载仍可能出现 SmartScreen 提示。可在下载目录执行以下命令，并与[发布说明](https://github.com/LeeeeCm/iDock/releases/latest)中的摘要核对。

```powershell
Get-FileHash .\iDock-0.0.1-Setup-x64.exe -Algorithm SHA256
```

玻璃取景仅在本机处理。接管 Windows 键时只判断单按与组合键，不记录输入内容。偏好设置保存在 `%LOCALAPPDATA%\iDock\desktop-v1.json`。受保护的窗口、远程桌面和录屏工具可能影响玻璃显示。

## 开发与贡献

在 Windows 11 x64 安装 .NET 8 SDK 和 PowerShell 7，在仓库根目录运行：

```powershell
pwsh -File packaging/Test-Build.ps1
dotnet run --project src/iDock.csproj -c Release -- --preview
```

[贡献指南](CONTRIBUTING.md) · [签名与发布流程](packaging/README.md) · [安全反馈](SECURITY.md) · [设计目标](GOAL.md) · [测试说明](DONE.md)

[矢量标志](assets/brand/idock-logo.svg) · [高清 PNG](assets/brand/iDock.png) · [Windows 图标](src/Assets/iDock.ico)

源代码采用 [MIT 许可证](LICENSE)。
