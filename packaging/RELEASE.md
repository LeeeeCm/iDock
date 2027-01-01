## iDock {VERSION} · Windows 11 x64

[下载离线 EXE 安装包](https://github.com/LeeeeCm/iDock/releases/download/{VERSION}/iDock-{VERSION}-Setup-x64.exe)

### 本次更新

- 全屏应用切出后直接按 Alt+Tab 返回时，默认由 Windows 处理。通过 Dock 恢复全屏应用时保留原屏幕和尺寸，跳过缩略图动画，避免在窗口尚未恢复时反复请求显示。
- 修复原生托盘菜单跨屏缩放导致的文字裁切。应用强制在不同缩放的屏幕创建菜单时保留原位置。
- 修复同一应用的多个托盘图标丢失、名称相近的图标误合并和图案重复的问题。单色图标随背景调整明暗。
- 修复跨屏右键菜单定位，直接回调发送失败时尝试通过资源管理器打开菜单。
- 修复在系统托盘右键退出应用后，已退出应用的图标仍留在面板中的问题。托盘打开时会自动刷新，取消菜单不会移除图标。
- 修复快速启动后立即退出时，键盘监听线程可能一直等待、导致 iDock 无法退出的问题。
- 修复读取部分含中文或其他多字节字符的托盘应用路径时可能闪退的问题。
- 修复调整桌面工作区时，重复收到系统通知可能导致任务栏守护进程退出的问题。

### 安装与恢复

本次为 0.0.6 同版本修订。已安装早期 0.0.6 的用户请退出 iDock，手动下载并运行本页安装包。

已安装 0.0.1 至 0.0.5 的用户可以在「控制中心 → 更多自定义 → 检查更新」中升级。若没有该入口，请先退出 iDock，再手动运行安装包。曾通过 `Install.cmd` 开启登录启动的用户，请先从原目录运行 `Disable.cmd`。

双击 EXE 完成当前用户安装。可从开始菜单打开「iDock 预览」，或双击桌面 iDock 接管任务栏。按 `Ctrl + Alt + Shift + D` 恢复 Windows 任务栏。

### 校验

本版包含 iDock 更新签名，尚无 Windows 发布者证书，系统可能显示 SmartScreen 提示。在下载目录执行 `Get-FileHash .\iDock-{VERSION}-Setup-x64.exe -Algorithm SHA256` 并核对下方结果。

`{SHA256}`

[使用说明](https://github.com/LeeeeCm/iDock/blob/{VERSION}/README.md) · [更新日志](https://github.com/LeeeeCm/iDock/blob/{VERSION}/CHANGELOG.md)
