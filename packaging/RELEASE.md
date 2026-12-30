## iDock {VERSION} · Windows 11 x64

[下载离线 EXE 安装包](https://github.com/LeeeeCm/iDock/releases/download/{VERSION}/iDock-{VERSION}-Setup-x64.exe)

### 本次更新

- **Rust 原生桌面版**　无需安装 .NET。统一使用内嵌 Inter 字体，中文沿用系统字体回退。
- **灵动岛**　支持刘海与胶囊。展开后左侧控制媒体播放、音量和进度，右侧显示时间与日期。支持滚轮倒计时、到时提醒和文件暂存。
- **应用搜索**　新增 iDock 搜索界面，开始菜单和桌面菜单可搜索 Apple Music 等 Microsoft Store 应用。
- **多屏交互**　改进最大化时的菜单栏隐藏和空间释放，修复跨屏点击无法收起面板、任务视图图标被遮挡及退出后任务栏恢复的问题。

- **托盘右键菜单**　应用打开菜单前即可读取当前图标的位置。改善菜单先在屏幕底部出现、再跳回点击处的问题，并适配不同缩放比例的显示器。
- **桌面菜单图标**　修复部分 Windows 应用快捷方式缺少图标、深色背景下单色图标难以辨认，以及部分图标出现白框的问题。
- **iDock 托盘图标**　与桌面快捷方式统一使用黑底白色标志。

### 安装与恢复

已安装 0.0.1 至 0.0.3 的用户可以在「控制中心 → 更多自定义 → 检查更新」中升级。若没有该入口，请先退出 iDock，再手动运行安装包。曾通过 `Install.cmd` 开启登录启动的用户，请先从原目录运行 `Disable.cmd`。

双击 EXE 完成当前用户安装。可从开始菜单打开「iDock 预览」，或双击桌面 iDock 接管任务栏。按 `Ctrl + Alt + Shift + D` 恢复 Windows 任务栏。

### 校验

本版包含 iDock 更新签名，尚无 Windows 发布者证书，系统可能显示 SmartScreen 提示。在下载目录执行 `Get-FileHash .\iDock-{VERSION}-Setup-x64.exe -Algorithm SHA256` 并核对下方结果。

`{SHA256}`

[使用说明](https://github.com/LeeeeCm/iDock/blob/{VERSION}/README.md) · [更新日志](https://github.com/LeeeeCm/iDock/blob/{VERSION}/CHANGELOG.md)
