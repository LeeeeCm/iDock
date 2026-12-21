<div align="center">
  <img src="assets/brand/iDock-256.png" width="104" height="104" alt="iDock">
  <h1>iDock</h1>
  <p>Windows 11 的悬浮程序坞与顶部菜单栏</p>
  <p>
    <a href="https://github.com/LeeeeCm/iDock/releases/download/0.0.1/iDock-0.0.1-win-x64.zip"><strong>下载 0.0.1 · Windows x64</strong></a>
    &nbsp; · &nbsp; <a href="https://github.com/LeeeeCm/iDock/releases/tag/0.0.1">发布说明与校验文件</a>
    &nbsp; · &nbsp; <a href="GOAL.md">设计</a>
    &nbsp; · &nbsp; <a href="DONE.md">验证记录</a>
  </p>
</div>

![iDock 液态玻璃、控制中心和无线网络面板](docs/evidence/desktop/scene-Liquid.png)

左侧长条用来打开和切换应用，右侧方块打开控制中心。Dock 悬浮在窗口之上。顶部菜单栏可选，启用后桌面图标和最大化窗口会让出相应空间。

上图由实际控件在合成背景上渲染，使用示例网络。下图从上至下为液态玻璃、磨砂玻璃、曜石黑和无界。

![四种外观](docs/evidence/desktop/materials.png)

开始菜单底部固定提供锁定、重启和关机。重启和关机会先请你确认，默认焦点在取消。

![iDock 开始菜单与关机确认](docs/evidence/desktop/start-power.png)

## 快速开始

iDock 0.0.1 适用于 Windows 11 x64，需要 .NET 8 桌面运行时（x64）。如果启动时提示缺少运行时，请从 https://dotnet.microsoft.com/download/dotnet/8.0 获取 Windows 的 .NET Desktop Runtime。下载 ZIP 后完整解压，保留各文件的相对位置。

1. 初次使用建议先运行 `Preview.cmd`。它在主屏展示 iDock，保留系统任务栏，不写入设置。关闭预览后再继续。
2. 运行 `iDock.exe` 或 `Replace.cmd` 即可在本次会话接管任务栏。每次只运行一个正式实例。
3. 需要随登录启动时运行 `Install.cmd`，它将程序复制到当前用户目录，创建开始菜单和登录启动快捷方式。要取消这两个入口，请运行 `Disable.cmd`。程序和个人设置会保留。

**恢复 Windows 任务栏**　按 `Ctrl + Alt + Shift + D`，或在控制中心关闭替换开关、退出 iDock。接管期间不要同时强制结束主程序和守护进程。若两者都被外部终止后任务栏没有恢复，在任务管理器中重新启动 Windows 资源管理器。

程序与脚本未进行代码签名。可使用发布页的 SHA256SUMS.txt 核对下载文件。系统策略限制脚本执行时，可直接使用解压目录中的程序。

## 操作指南

| 操作 | 效果 |
| --- | --- |
| 单击左侧 Windows 图标 / 九宫格 | 分别打开开始面板和桌面菜单。Shift + 单击 Windows 图标可打开系统开始菜单 |
| 开始面板底部 | 锁定立即生效，重启和关机需要再次确认。请先保存工作，按 Esc 取消 |
| 悬停、单击应用 | 图标与运行标记同步放大，点击后轻弹回位。右键可选择窗口、固定、最小化或关闭 |
| Alt + 单击 / Ctrl + 单击 | 最小化窗口 / 定位文件 |
| 拖动图标 | 预览并调整固定顺序，按 Esc 取消。空间不足时可展开「更多应用」 |
| 单击右侧方块 | 调整外观、圆角、折射、图标大小、缩放和停靠方向 |
| 靠近所在屏幕的停靠边缘 | 临时唤出被最大化或全屏窗口隐藏的 Dock |
| 单击顶部菜单栏 | 打开应用菜单、无线网络、音量、电池、日历和托盘等面板 |

**显示与隐私**　玻璃只读取浮层背后的局部画面，在本机内存中处理，不写入文件或上传。部分受保护窗口、远程桌面以及截图和录屏工具可能无法正确显示玻璃。可切换到曜石黑或无界停止取景。偏好设置保存在 `%LOCALAPPDATA%\iDock\desktop-v1.json`。

**兼容性**　能否切回前台由 Windows 和目标应用决定。某些托盘项只提供兼容入口，特定程序自绘的菜单可能保留自己的样式。切换显示器拓扑或资源管理器重启时，iDock 会优先释放接管。关闭「更多自定义」里的低内存模式并重新启动，可恢复默认硬件合成。

## 从源码构建

在 Windows 11 x64 安装 .NET 8 SDK，然后在仓库根目录运行以下命令。

```powershell
dotnet build tests/DockChecks.csproj -c Release
dotnet run --project tests/Controls/IDock.Controls.Tests.csproj -c Release
dotnet run --project tests/DockChecks.csproj -c Release -- --icon-motion
powershell.exe -NoProfile -File packaging/Build.ps1
powershell.exe -NoProfile -File tests/install-check.ps1
```

输出目录为 `dist/iDock`。构建脚本会同时生成 ZIP。正在使用已有版本时，可添加 `-SideBySide` 将新版本放在独立目录。更多实机测试说明见 [DONE.md](DONE.md)。

[矢量标志](assets/brand/idock-logo.svg) · [高清 PNG](assets/brand/iDock.png) · [Windows 图标](src/Assets/iDock.ico)
