## iDock {VERSION} · Windows 11 x64

[下载离线 EXE 安装包](https://github.com/LeeeeCm/iDock/releases/download/{VERSION}/iDock-{VERSION}-Setup-x64.exe)

### 0.0.2 修订版

- **菜单栏占位**　修复最大化、还原和跨屏切换应用时，窗口顶边可能跳动或被菜单栏遮挡的问题。调整分辨率和缩放后，关闭菜单栏时会释放相应的顶部空间。
- **任务栏恢复**　Windows 反复唤出任务栏时，iDock 会等动画稳定后再恢复顶部占位。守护进程异常退出时会暂停菜单栏，避免遮挡窗口。
- **应用启动**　从 Dock 启动需要管理员权限的应用时，由 Windows 请求确认。取消后可以重新点击启动，iDock 自身保持原权限。

已安装早期 0.0.2 的用户不会收到同版本升级提示。请先退出 iDock，再下载并运行上方的新安装包。

### 本次更新

- **窗口管理**　悬停在 Dock 图标上即可预览、切换或关闭窗口。右键图标还可以选择具体窗口，或请求应用新开窗口。
- **应用切换与台前调度**　在「控制中心 → 窗口管理」中可分别开启 Alt + Tab 应用切换、Win + Tab 窗口总览和台前调度。三项默认关闭。台前调度从屏幕侧边平滑滑入，移开鼠标后自动收起。
- **全屏与多屏**　全屏游戏和视频所在屏幕默认停用 Dock 和菜单栏，保留系统切换快捷键。普通最大化窗口仍可从边缘唤出 Dock。改进跨屏打开和恢复窗口的行为，减少鼠标穿过双屏接缝时的误触。
- **图标与托盘**　支持将启动器与应用合并到同一图标。改善带透明留白的图标显示，修复左右停靠时放大图标被裁切或遮挡的问题。右键打开应用菜单时，托盘面板保持展开。

### 安装与恢复

已安装 0.0.1 的用户可以在「控制中心 → 更多自定义 → 检查更新」中升级。若没有该入口，请先退出 iDock，再手动运行安装包。曾通过 `Install.cmd` 开启登录启动的用户，请先从原目录运行 `Disable.cmd`。

双击 EXE 完成当前用户安装。可从开始菜单打开「iDock 预览」，或双击桌面 iDock 接管任务栏。按 `Ctrl + Alt + Shift + D` 恢复 Windows 任务栏。

### 校验

本版包含 iDock 更新签名，尚无 Windows 发布者证书，系统可能显示 SmartScreen 提示。在下载目录执行 `Get-FileHash .\iDock-{VERSION}-Setup-x64.exe -Algorithm SHA256` 并核对下方结果。

`{SHA256}`

[使用说明](https://github.com/LeeeeCm/iDock/blob/{VERSION}/README.md) · [验证记录](https://github.com/LeeeeCm/iDock/blob/{VERSION}/DONE.md)
