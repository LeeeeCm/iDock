## iDock {VERSION} · Windows 11 x64

[下载离线 EXE 安装包](https://github.com/LeeeeCm/iDock/releases/download/{VERSION}/iDock-{VERSION}-Setup-x64.exe)

### 本次更新

- 默认随当前用户登录 Windows 自动启动。可在控制中心首页关闭，更新时保留选择。

- 新增「控制中心 → 更多自定义 → 检查更新」。由你决定何时检查和安装。客户端先验证更新签名，再核对文件长度和 SHA-256。
- 左右 Windows 键切换开始菜单，支持锁定、睡眠、重启和关机。改进搜索框反差与输入体验。
- 修复控制中心切换到托盘时意外收起，以及双屏环境下控制中心展开越界的问题。
- 项目采用 MIT 许可证。

### 安装与恢复

旧版 0.0.1 没有更新入口，请先退出旧版并手动安装本次更新。若曾通过 `Install.cmd` 开启登录启动，请先从原目录运行 `Disable.cmd`。

双击 EXE 完成当前用户安装。可从开始菜单打开「iDock 预览」，或双击桌面 iDock 接管任务栏。按 `Ctrl + Alt + Shift + D` 恢复 Windows 任务栏。

### 校验

本版包含 iDock 更新签名，尚无 Windows 发布者证书，系统可能显示 SmartScreen 提示。在下载目录执行 `Get-FileHash .\iDock-{VERSION}-Setup-x64.exe -Algorithm SHA256` 并核对下方结果。

`{SHA256}`

[使用说明](https://github.com/LeeeeCm/iDock/blob/{VERSION}/README.md) · [验证记录](https://github.com/LeeeeCm/iDock/blob/{VERSION}/DONE.md)
