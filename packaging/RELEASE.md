## iDock {VERSION} · Windows 11 x64

[下载离线 EXE 安装包](https://github.com/LeeeeCm/iDock/releases/download/{VERSION}/iDock-{VERSION}-Setup-x64.exe)

### 本次更新

- **桌面菜单**　从 Dock 九宫格或顶部菜单栏打开居中大面板，搜索桌面项目和应用，滚轮翻页。新版图标采用纯黑底和白色标志。
- **控制中心**　关闭顶栏也能查看时间、无线网络、电量和系统托盘，调节音量。日历新增农历、节日、节气和 2026、2027 年中国大陆调休标记。
- **窗口与多屏**　改善最大化窗口顶边反复跳动的问题。窗口列表优先显示本屏，按住 Shift 选择窗口可将其移到本屏。
- **文件与应用**　支持画图等 Windows 注册应用。点击固定文件夹即可展开和搜索，把文档拖到支持的应用图标中央可直接打开。右键应用可查看最近文档。
- **交互与状态**　拖动主分隔线调整图标大小，双击恢复默认。新增窗口收放动效。应用在标题或托盘中提供未读数和任务进度时，Dock 可显示相应提示。

### 安装与恢复

已安装 0.0.1 或 0.0.2 的用户可以在「控制中心 → 更多自定义 → 检查更新」中升级。若没有该入口，请先退出 iDock，再手动运行安装包。曾通过 `Install.cmd` 开启登录启动的用户，请先从原目录运行 `Disable.cmd`。

双击 EXE 完成当前用户安装。可从开始菜单打开「iDock 预览」，或双击桌面 iDock 接管任务栏。按 `Ctrl + Alt + Shift + D` 恢复 Windows 任务栏。

### 校验

本版包含 iDock 更新签名，尚无 Windows 发布者证书，系统可能显示 SmartScreen 提示。在下载目录执行 `Get-FileHash .\iDock-{VERSION}-Setup-x64.exe -Algorithm SHA256` 并核对下方结果。

`{SHA256}`

[使用说明](https://github.com/LeeeeCm/iDock/blob/{VERSION}/README.md) · [验证记录](https://github.com/LeeeeCm/iDock/blob/{VERSION}/DONE.md)
