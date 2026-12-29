# iDock 桌面交互

Windows 键鼠操作沿用 .NET 8 WPF 自绘玻璃体系。DockWindow.Palette 提供 Ink 正文和 Hover 悬停色，GlassPanel 管理材质。DockWindow.xaml 的桌面网格用 102 DIP 内容列、64 DIP 图标、14/18 标题，列表图标为 22 DIP。MenuArtwork 加载失败保留符号。BarPanel.Tray.cs 的托盘图标为 24 DIP，单色符号跟随 Ink，品牌图标保留原色。

桌面菜单按显示器可用空间分页，窄屏保留搜索、分区和翻页，Esc 收起。托盘右键菜单以屏幕物理像素定位，贴边时向可用方向打开，保留系统键盘操作和子菜单。仅支持桌面。

托盘在右键回调前记录点击坐标，以此为中心向本次操作的已注册图标提供 24 DIP 的屏幕矩形。允许应用贴边或居中展开。仅对偏离点击处的弹窗做位置校正。自绘面板需核实所属进程、窗口样式与本次新出现的窗口，按可见区域对齐，保留透明边距。跨屏缩放后重新计算。主窗口、原有窗口、提示和子菜单不随之移动。右键菜单打开时不叠加托盘图标提示。

用 dotnet run --project tests/DockChecks.csproj -- 加 --desktop-panel、--tray-session、--tray-panels 或 --tray-actions 分别检查桌面分页与搜索、托盘图标、面板定位和右键关闭重开。在 .artifacts 查看实际渲染，复查缩放、窄屏和多屏边缘。

在没有其他 iDock 实例接管任务栏时运行 --tray-events，验证独立应用在创建菜单前通过 Shell_NotifyIconGetRect 读取的图标中心与点击点一致。实机验收记录首次可见位置和稳定位置，区分内容高度变化和窗口位移。
