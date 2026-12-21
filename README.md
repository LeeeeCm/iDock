<div align="center">
  <img src="assets/brand/iDock-256.png" width="104" height="104" alt="iDock">
  <h1>iDock</h1>
  <p>Windows 11 的悬浮程序坞与顶部菜单栏</p>
  <p>
    <a href="https://github.com/LeeeeCm/iDock/releases/download/0.0.1/iDock-0.0.1-Setup-x64.exe"><strong>下载 iDock 0.0.1 · Windows x64 EXE</strong></a>
    &nbsp; · &nbsp; <a href="https://github.com/LeeeeCm/iDock/releases/tag/0.0.1">发布说明与 SHA-256</a>
    &nbsp; · &nbsp; <a href="GOAL.md">设计</a>
    &nbsp; · &nbsp; <a href="DONE.md">验证记录</a>
  </p>
</div>

![iDock 液态玻璃、控制中心和无线网络面板](docs/evidence/desktop/scene-Liquid.png)

左侧长条用来打开和切换应用，右侧方块打开控制中心。Dock 悬浮在窗口之上。顶部菜单栏可选，启用后桌面图标和最大化窗口会让出相应空间。

上图由实际控件在合成背景上渲染，使用示例网络。下图从上至下为液态玻璃、磨砂玻璃、曜石黑和无界。

![四种外观](docs/evidence/desktop/materials.png)

接管任务栏后，单按左或右 Windows 键打开 iDock 开始菜单，再按一次收起。开始菜单底部固定提供锁定、睡眠、重启和关机。重启和关机会先请你确认，默认焦点在取消。

![iDock 开始菜单与关机确认](docs/evidence/desktop/start-power.png)

## 快速开始

iDock 0.0.1 适用于 Windows 11 x64。[下载离线安装程序](https://github.com/LeeeeCm/iDock/releases/download/0.0.1/iDock-0.0.1-Setup-x64.exe)，已包含 .NET 8 桌面运行时，无需另外安装依赖。

1. 如果正在使用旧版，请先从控制中心退出 iDock。之前用 `Install.cmd` 开启过登录启动的用户，请先在原目录运行 `Disable.cmd`，避免旧版再次启动。
2. 双击 `iDock-0.0.1-Setup-x64.exe`。安装仅对当前用户生效，不会自动接管任务栏或设置开机启动。
3. 在开始菜单打开「iDock 预览」可先体验外观，保留系统任务栏。退出预览后，双击桌面的 iDock 启动正式模式。
4. 要卸载，请先退出 iDock，再到 Windows 设置的「已安装的应用」中卸载。个人设置会保留。

安装程序尚未签名。可在下载目录运行 `Get-FileHash .\iDock-0.0.1-Setup-x64.exe -Algorithm SHA256`，将结果与[发布说明](https://github.com/LeeeeCm/iDock/releases/tag/0.0.1)中的 SHA-256 比对。

**恢复 Windows 任务栏**　按 `Ctrl + Alt + Shift + D`，或在控制中心关闭替换开关、退出 iDock。接管期间不要同时强制结束主程序和守护进程。若两者都被外部终止后任务栏没有恢复，在任务管理器中重新启动 Windows 资源管理器。

**自行构建的免安装版**　如果使用 `packaging/Build.ps1` 的本地输出，请安装 .NET 8 桌面运行时（x64），完整解压并运行 `Preview.cmd` 或 `Replace.cmd`。`Install.cmd` 和 `Disable.cmd` 用于添加和移除登录启动入口。

## 操作指南

| 操作 | 效果 |
| --- | --- |
| 单击左侧 Windows 图标 / 九宫格 | 分别打开开始面板和桌面菜单。Shift + 单击 Windows 图标可打开系统开始菜单 |
| 单按任一 Windows 键 | 在鼠标所在屏幕打开开始面板，可直接搜索。再次按下收起。接管期间仅判断单按与组合键，不保存输入内容。预览及恢复系统任务栏后不接管按键 |
| 搜索框 | 输入时可直接查看文字，滚动结果时输入框保持可见。长文本随光标横向滚动 |
| 开始面板底部 | 锁定、睡眠单击生效，睡眠可用性取决于电源设置，重启和关机需要再次确认。请先保存工作，按 Esc 取消 |
| 悬停、单击应用 | 图标与运行标记同步放大，点击后轻弹回位。右键可选择窗口、固定、最小化或关闭 |
| Alt + 单击 / Ctrl + 单击 | 最小化窗口 / 定位文件 |
| 拖动图标 | 预览并调整固定顺序，按 Esc 取消。空间不足时可展开「更多应用」 |
| 单击右侧方块 | 调整外观、圆角、折射、图标大小、缩放和停靠方向 |
| 靠近所在屏幕的停靠边缘 | 临时唤出被最大化或全屏窗口隐藏的 Dock |
| 单击顶部菜单栏 | 打开应用菜单、无线网络、音量、电池、日历和托盘等面板 |

**显示与隐私**　玻璃只读取浮层背后的局部画面，在本机内存中处理，不写入文件或上传。部分受保护窗口、远程桌面以及截图和录屏工具可能无法正确显示玻璃。可切换到曜石黑或无界停止取景。偏好设置保存在 `%LOCALAPPDATA%\iDock\desktop-v1.json`。

**兼容性**　能否切回前台由 Windows 和目标应用决定。某些托盘项只提供兼容入口，特定程序自绘的菜单可能保留自己的样式。切换显示器拓扑或资源管理器重启时，iDock 会优先释放接管。关闭「更多自定义」里的低内存模式并重新启动，可恢复默认硬件合成。

## 从源码构建

要生成离线 EXE，请准备 .NET 8 SDK、 PowerShell 7、WiX 5 和同版本的 `WixToolset.BootstrapperApplications.wixext`，运行 `pwsh -File packaging/Build-Installer.ps1`。`-Wix` 可指定编译器路径，`-Bal` 可指定扩展 DLL 路径。

要运行测试并生成本地免安装版，在 Windows 11 x64 安装 .NET 8 SDK，然后在仓库根目录运行以下命令。

```powershell
dotnet build tests/DockChecks.csproj -c Release
dotnet run --project tests/Controls/IDock.Controls.Tests.csproj -c Release
dotnet run --project tests/DockChecks.csproj -c Release -- --icon-motion
dotnet run --project tests/DockChecks.csproj -c Release -- --search-input
powershell.exe -NoProfile -File packaging/Build.ps1
powershell.exe -NoProfile -File tests/install-check.ps1
```

输出目录为 `dist/iDock`。构建脚本会同时生成 ZIP。正在使用已有版本时，可添加 `-SideBySide` 将新版本放在独立目录。更多实机测试说明见 [DONE.md](DONE.md)。

[矢量标志](assets/brand/idock-logo.svg) · [高清 PNG](assets/brand/iDock.png) · [Windows 图标](src/Assets/iDock.ico)
