# iDock 更新日志

## [0.0.6](https://github.com/LeeeeCm/iDock/releases/tag/0.0.6)

- 修复在系统托盘右键退出应用后，已退出应用的图标仍留在面板中的问题。托盘打开时会自动刷新，取消菜单不会移除图标。
- 修复快速启动后立即退出时，键盘监听线程可能一直等待、导致 iDock 无法退出的问题。
- 修复读取部分含中文或其他多字节字符的托盘应用路径时可能闪退的问题。
- 修复调整桌面工作区时，重复收到系统通知可能导致任务栏守护进程退出的问题。

## [0.0.5](https://github.com/LeeeeCm/iDock/releases/tag/0.0.5)

- 修复单按左、右 Win 键打开开始菜单时 iDock 可能直接退出的问题。
- 调整 Win+S、Win+Tab 和 Alt+Tab 的按键处理顺序，避免模拟按键期间重复访问键盘状态。
- 在 Windows 文件属性中显示 iDock 的版本号，方便确认升级结果。

## [0.0.4](https://github.com/LeeeeCm/iDock/releases/tag/0.0.4)

### 新增

- Windows 11 x64 桌面版改用 Rust 和 Direct2D，安装包无需 .NET 运行时。内嵌 [Inter](rust/crates/idock-ui/fonts/inter/OFL.txt)，中文由系统字体补齐。
- 灵动岛提供刘海和胶囊两种形态，支持媒体控制、时钟、日历、文件暂存和到时展开提醒。音量与支持定位的媒体进度均可拖动。
- iDock 接管任务栏时提供独立的 Win + S 搜索，支持应用、桌面、文件和设置分类。
- 多屏台前调度按所在屏幕展示窗口组，支持从屏幕边缘唤出。

### 改进与修复

- 菜单栏使用透明背景，按底色调整文字和图标。开启最大化隐藏后，菜单向两侧滑出并释放所在屏幕的顶部空间。灵动岛保留显示。
- 修复点击面板外部、透明边距或其他屏幕时面板未收起，以及退出 iDock 后原生任务栏无法正常使用的问题。
- 开始菜单和桌面菜单合并读取快捷方式和系统注册应用，补齐 Apple Music 等商店应用。搜索框增加闪烁插入光标。
- 任务视图将图标和标题放在窗口预览下方。修复深色 Dock 图标对比度不足、托盘菜单位置跳动和部分桌面图标缺失的问题。

### 升级

通过旧版的「检查更新」升级，或退出 iDock 后运行 Windows x64 安装包。使用旧免安装版开启过登录启动的用户，请先运行原目录中的 `Disable.cmd`，避免重复启动。详情见[安装与恢复](README.md#快速开始)。

## 早期版本

[0.0.3](https://github.com/LeeeeCm/iDock/releases/tag/0.0.3) · [0.0.2](https://github.com/LeeeeCm/iDock/releases/tag/0.0.2) · [0.0.1](https://github.com/LeeeeCm/iDock/releases/tag/0.0.1)
