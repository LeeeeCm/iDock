# iDock Dock 直接操作控件

独立 WPF 控件库，目标框架 `net8.0-windows`，命名空间 `IDock.Controls`。控件只读取宿主传入状态并通过事件报告用户意图；不保存布局、不写盘、不启动应用、不操作系统任务栏。

## 集成

把 `src/Controls/IDock.Controls.csproj` 作为项目引用加入主工程，或将本目录 `.cs/.xaml` 编译进主工程。宿主放置：

```xml
xmlns:controls="clr-namespace:IDock.Controls;assembly=IDock.Controls"
<controls:DockControl x:Name="Dock"
                      Items="{Binding DockItems}"
                      IconSize="{Binding DockIconSize}"
                      ReducedMotion="{Binding ReduceMotion}"/>
```

若不用绑定，也可直接设置：

```csharp
dock.Items = items;                    // IReadOnlyList<DockItemState>
dock.IconSize = 48;
dock.ReducedMotion = reduceMotion;
dock.ItemTemplate = customTemplate;    // 可选；默认模板显示名称
```

`DockItemState` 是只读输入：`Id`、`DisplayName`、`Kind`、`IsPinned`。控件不修改该列表或其元素。宿主是唯一状态所有者，收到意图后应用业务规则、生成新状态，再回写给 `Items` / `IconSize`。

## 对外事件

- `PinIntent`：外部文件拖入。`Paths` 为非目录路径，`InsertionIndex` 是请求插入位置。
- `StackIntent`：外部文件夹拖入。每个文件夹单独发一次，表示创建堆栈的意图，不读取或枚举文件夹内容。
- `ReorderIntent`：拖放重排或键盘重排。`TargetIndex` 是移除拖动项后的最终索引。
- `UnpinIntent`：拖离取消固定，或聚焦项目按 Delete。
- `InteractionCancelled`：Esc 或捕获丢失取消项目拖动。取消时不发对应业务意图。

控件内部拖动预览只影响插入线和取消固定提示，不会先改 `Items`。

## 直接操作约定

- 分隔线由宿主绘制，仅随相邻图标变化。图标尺寸由设置中的滑块控制，范围 24–96 DIP。
- 项目拖出 Dock 外超过 48 DIP，并连续停留超过 200 ms 后进入取消固定预备状态；此时释放才发 `UnpinIntent`。
- 拖回 Dock 边界内立即撤销取消固定预备状态；进出边界会重新计算 200 ms。
- 在 Dock 内释放时，如果目标位置不同则发 `ReorderIntent`。
- 外部 `FileDrop` 拖入：普通/不存在路径归入 `PinIntent`，现存目录归入 `StackIntent`。

## 键盘与 UI Automation

- Left / Right：在项目间移动焦点。
- Ctrl+Left / Ctrl+Right：把聚焦项目前移/后移一位并发 `ReorderIntent`。
- Delete：对聚焦项目发 `UnpinIntent`。
- Esc：取消进行中的项目拖动。

每个项目容器的 UIA `AutomationId` 为 `DockItem_<Id>`，名称为 `DisplayName`。项目可以通过 `FocusItem(id)` 聚焦，当前焦点通过 `FocusedItemId` 读取。分隔线不参与焦点导航。

## 减动与高对比

控件没有持续动画、逐帧回调或定时重排；插入线和提示均即时显隐。`ReducedMotion` 会初始化为 Windows 客户区动画偏好的反值，宿主也可显式覆盖。`UseHighContrast` 跟随 `SystemParameters.HighContrast`，高对比下外框加粗，插入线改用系统高亮色；键盘焦点框使用系统高亮色。

## 验证

在本模块根目录执行：

```powershell
dotnet build tests/Controls/IDock.Controls.Tests.csproj -c Release --nologo
& tests/Controls/bin/Release/net8.0-windows/IDock.Controls.Tests.exe
```

测试程序是无第三方依赖的 STA 控制台回归，覆盖尺寸映射与边界、键盘映射、拖入分类、48 DIP/200 ms 取消固定状态机、拖回撤销、重入计时、重排索引、取消，以及真实 WPF/UIA 焦点和输入只读性。

## 未包含

项目图标资源、点击启动、窗口切换、固定状态持久化、栈内容展示、多屏布局和 shell 拖放扩展均由宿主或其他模块负责。外部拖放的 `DragEventArgs` 不能在不启动真实 shell 拖拽的情况下直接构造，因此拖入分类以纯逻辑回归覆盖，完整文件管理器拖拽路径留待集成冒烟。
