## iDock {VERSION} · Windows 11 x64

[下载离线 EXE 安装包](https://github.com/LeeeeCm/iDock/releases/download/{VERSION}/iDock-{VERSION}-Setup-x64.exe)

### 本次更新

- 默认允许系统截图捕获程序坞和菜单栏。支持在无遮挡的视频壁纸上直接读取实时背景，窗口重叠时自动切换兼容采样，保留液态玻璃折射和动态取色。
- 优化双屏常驻内存和弹窗关闭后的资源回收。默认使用 WARP 绘制、DirectComposition 合成，支持通过 `--gpu` 优先使用物理显卡。
- 程序坞右侧独立按钮可打开系统托盘。优化最近使用、时钟布局与菜单栏展开空间，避免遮挡灵动岛。
- 桌面菜单支持局部悬停放大和首屏图标复用，减少重复打开时的等待。

### 安装

升级前请先退出正在运行的 iDock。双击 EXE 完成当前用户安装。可从开始菜单打开「iDock 预览」，或双击桌面 iDock 接管任务栏。按 `Ctrl + Alt + Shift + D` 恢复 Windows 任务栏。

### 校验

本版包含 iDock 更新签名，尚无 Windows 发布者证书，系统可能显示 SmartScreen 提示。在下载目录执行 `Get-FileHash .\iDock-{VERSION}-Setup-x64.exe -Algorithm SHA256` 并核对下方结果。

`{SHA256}`

[使用说明](https://github.com/LeeeeCm/iDock/blob/{VERSION}/README.md) · [更新日志](https://github.com/LeeeeCm/iDock/blob/{VERSION}/CHANGELOG.md)
