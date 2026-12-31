## iDock {VERSION} · Windows 11 x64

[下载离线 EXE 安装包](https://github.com/LeeeeCm/iDock/releases/download/{VERSION}/iDock-{VERSION}-Setup-x64.exe)

### 本次更新

- 修复单按左、右 Win 键打开开始菜单时 iDock 可能直接退出的问题。
- 调整 Win+S、Win+Tab 和 Alt+Tab 的按键处理顺序，避免模拟按键期间重复访问键盘状态。
- 在 Windows 文件属性中显示 iDock 的版本号，方便确认升级结果。

### 安装与恢复

已安装 0.0.1 至 0.0.4 的用户可以在「控制中心 → 更多自定义 → 检查更新」中升级。若没有该入口，请先退出 iDock，再手动运行安装包。曾通过 `Install.cmd` 开启登录启动的用户，请先从原目录运行 `Disable.cmd`。

双击 EXE 完成当前用户安装。可从开始菜单打开「iDock 预览」，或双击桌面 iDock 接管任务栏。按 `Ctrl + Alt + Shift + D` 恢复 Windows 任务栏。

### 校验

本版包含 iDock 更新签名，尚无 Windows 发布者证书，系统可能显示 SmartScreen 提示。在下载目录执行 `Get-FileHash .\iDock-{VERSION}-Setup-x64.exe -Algorithm SHA256` 并核对下方结果。

`{SHA256}`

[使用说明](https://github.com/LeeeeCm/iDock/blob/{VERSION}/README.md) · [更新日志](https://github.com/LeeeeCm/iDock/blob/{VERSION}/CHANGELOG.md)
