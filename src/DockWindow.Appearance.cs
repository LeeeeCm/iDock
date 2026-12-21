using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;

namespace IDock;

public partial class DockWindow
{
    private DesktopPreferences preferences = new();
    private bool applying;
    private Brush Selection => (Brush)Resources["Selection"];

    internal static void Palette(FrameworkElement window, DesktopPreferences prefs, bool animate=false)
    {
        bool light = GlassPanel.Light(prefs);
        window.Resources["PanelStyle"] = prefs;
        window.Resources["Ink"] = SystemParameters.HighContrast ? SystemColors.WindowTextBrush :
            GlassPanel.Brush(light ? "#252831" : "#F6F7F9");
        window.Resources["Cutout"] = SystemParameters.HighContrast ? SystemColors.WindowBrush :
            GlassPanel.Brush(light ? "#FAFCFF" : "#182337");
        GlassPanel.SetColor(window,"Accent",SystemParameters.HighContrast ? SystemColors.HighlightBrush :
            GlassPanel.Brush(light ? "#6889AD" : "#8DAFD2"),animate);
        window.Resources["Hover"] = GlassPanel.Brush(light ? "#10223448" : "#14FFFFFF");
        window.Resources["Selection"] = GlassPanel.Brush(light ? "#26769BC3" : "#3D9AB8D5");
    }

    private void Change(DesktopPreferences updated)
    {
        if (host == null) Apply(updated);
        else host.Change(updated);
    }

    internal ContextMenu ThemedMenu(FrameworkElement anchor, System.Windows.Controls.Primitives.PlacementMode placement)
    {
        var popup = new ContextMenu { PlacementTarget = anchor, Placement = placement, MaxHeight = 560,
            Style = (Style)FindResource("PanelMenu") };
        Palette(popup, preferences);
        if (Resources["GlassScene"] is GlassPanel.Scene context) popup.Resources["GlassScene"] = context;
        popup.Resources[typeof(MenuItem)] = FindResource("PanelEntry");
        popup.Resources[typeof(Separator)] = FindResource("PanelSeparator");
        popup.Opened += (_, _) =>
        {
            if (Dock.ReducedMotion) return;
            popup.BeginAnimation(OpacityProperty, Motion(.2, 1, 130));
            var shift = new TranslateTransform();
            popup.RenderTransform = shift;
            shift.BeginAnimation(TranslateTransform.YProperty, Motion(placement == System.Windows.Controls.Primitives.PlacementMode.Bottom ? -6 : 6, 0, 155));
        };
        return popup;
    }

    internal void Apply(DesktopPreferences value)
    {
        EndAdjustment();
        applying = true;
        bool refresh = value.Indicators != preferences.Indicators || value.RecentApps != preferences.RecentApps;
        if (preferences != value) StopLens();
        if (preferences.Pins != value.Pins && value.Pins != null) RestorePins(value.Pins);
        bool wasClear = preferences.Finish == Finish.Clear;
        preferences = value;
        bool animate = IsLoaded && value.Magnify && !forceReduced && SystemParameters.ClientAreaAnimation && !SystemParameters.HighContrast;
        Palette(this,value,animate);
        bool clear = value.Finish == Finish.Clear;
        if (!animate || wasClear != clear)
        {
            AppearanceMotion.Shadow(Strip,clear && !SystemParameters.HighContrast ?
                new DropShadowEffect { BlurRadius=4, Opacity=.55, ShadowDepth=1 } : null,animate);
        }
        Surface.Apply(value.Finish,animate:animate);
        Dot.Apply(value.Finish,animate:animate);
        Picker.ApplyPanel(value,animate);
        Settings.ApplyPanel(value,animate);
        trayPanel?.Theme(value);
        if (menu?.IsOpen == true) Palette(menu,value,animate);
        bool optionsMotion = animate && BasicSettings.IsVisible && wasClear != clear;
        AppearanceMotion.ShowOption(ToneOptions,clear,optionsMotion);
        AppearanceMotion.ShowOption(LensOptions,!clear,optionsMotion);
        AppearanceMotion.Select(ToneMark,(int)value.Tone,animate);
        foreach (var button in new[] { FollowTheme,Mist,Graphite })
            System.Windows.Automation.AutomationProperties.SetItemStatus(button,
                Grid.GetColumn(button)==(int)value.Tone ? "已选择" : "");
        AppearanceMotion.Select(FinishMark,(int)value.Finish,animate);
        foreach (var button in new[] { Liquid,Frost,Black,ClearLook })
            System.Windows.Automation.AutomationProperties.SetItemStatus(button,
                Grid.GetColumn(button)==(int)value.Finish ? "已选择" : "");
        SliderValues(value);
        RenderGeometry(value.IconSize,value.Spacing,value.Roundness,value.Refraction,true);
        LensOptions.IsEnabled = value.Finish == Finish.Liquid;
        LensSlider.Opacity = LensOptions.IsEnabled ? 1 : .5;
        SearchSwitch.IsChecked = value.Search;
        ViewSwitch.IsChecked = value.TaskView;
        BinSwitch.IsChecked = value.RecycleBin;
        MemorySwitch.IsChecked=value.LowMemory;
        MemorySwitch.IsEnabled=host is { Preview:false };
        foreach (var (button, on) in new[] { (SystemSearch, value.Search), (TaskView, value.TaskView), (RecycleBin, value.RecycleBin) })
        {
            button.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        }
        Dock.ReducedMotion = !value.Magnify || forceReduced || !SystemParameters.ClientAreaAnimation;
        if (Dock.ReducedMotion) ResetLens();
        Magnify.IsEnabled = !forceReduced && SystemParameters.ClientAreaAnimation;
        Magnify.IsChecked = !Dock.ReducedMotion;
        MenuSwitch.IsChecked = value.TopBar;
        AutoDock.IsChecked = value.AutoHideDock;
        MaximizeHide.IsChecked = value.HideMenuOnMaximize;
        AllowFullscreen.IsChecked = value.AllowInFullscreen;
        PreviewWindows.IsChecked = value.WindowPreviews;
        SwitchApps.IsChecked = value.AppSwitcher;
        OverviewWindows.IsChecked = value.WindowOverview;
        StageWindows.IsChecked = value.StageManager;
        MaximizeHide.IsEnabled = value.TopBar;
        RunningDots.IsChecked = value.Indicators;
        Recents.IsChecked = value.RecentApps;
        WindowsMode.IsChecked = value.WindowsClick;
        ClickHelp.Text = value.WindowsClick ? "再次点击最小化，多窗口时先选择。" : "点击回到应用，多窗口时再次点击可选择窗口。按住 Alt 点击可最小化。";
        MenuModes.IsEnabled = value.TopBar;
        MenuHelp.Text = !value.TopBar ? "在控制中心开启顶部菜单栏后可设置。" :
            !value.AllowInFullscreen ? "当前仅在桌面应用以上设置。全屏时两栏始终隐藏，移到边缘也不会唤出。" :
            value.Edge == DockEdge.Top ? "移到顶部唤出菜单栏。顶部停靠的 Dock 在菜单栏下方展开。" :
            "指针移到屏幕顶部唤出菜单栏。Dock 在自己的停靠边缘展开。";
        foreach (var (button, mode) in new[] { (FullOnly, MenuHiding.FullScreen), (DesktopOnly, MenuHiding.Desktop),
                     (AlwaysHide, MenuHiding.Always), (NeverHide, MenuHiding.Never) })
        {
            button.Background = value.MenuHide == mode ? Selection : Brushes.Transparent;
            System.Windows.Automation.AutomationProperties.SetItemStatus(button, value.MenuHide == mode ? "已选择" : "");
        }
        if (!value.RecentApps) recent.Clear();
        if (refresh) Publish(null);
        MenuSwitch.IsEnabled = host != null;
        ReplaceSwitch.IsEnabled = host is { Preview: false };
        ReplaceSwitch.IsChecked = host?.Replacing == true;
        RefreshStartup();
        applying = false;
    }

    private void SelectFinish(object sender, RoutedEventArgs e) =>
        Change(preferences with { Finish = sender == Liquid ? Finish.Liquid : sender == Frost ? Finish.Frost :
            sender == ClearLook ? Finish.Clear : Finish.Black });

    private void ToneChanged(object sender, RoutedEventArgs e) => Change(preferences with
        { Tone = sender == Mist ? PanelTone.Mist : sender == Graphite ? PanelTone.Graphite : PanelTone.System });

    private void SlideSize(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (!applying && IsLoaded) Change(preferences with { IconSize = e.NewValue });
    }

    private void SlideRound(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (!applying && IsLoaded) Change(preferences with { Roundness = e.NewValue });
    }

    private void SlideLens(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (!applying && IsLoaded) Change(preferences with { Refraction = e.NewValue });
    }

    private void ToggleMotion(object sender, RoutedEventArgs e) => Change(preferences with { Magnify = Magnify.IsChecked == true });
    private void AdjustDetails(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (!applying && IsLoaded)
            Change(preferences with { Spacing = GapSlider.Value, Zoom = ZoomSlider.Value, Response = SpeedSlider.Value });
    }

    private void ToggleCommands(object sender, RoutedEventArgs e) => Change(preferences with
    {
        Search = SearchSwitch.IsChecked == true, TaskView = ViewSwitch.IsChecked == true, RecycleBin = BinSwitch.IsChecked == true
    });
    private void SearchWindows(object sender, RoutedEventArgs e) => SystemAction(ShellKey.Search);
    private void ToggleMemory(object sender,RoutedEventArgs e) => Change(preferences with { LowMemory=MemorySwitch.IsChecked==true });
    private void ViewTasks(object sender, RoutedEventArgs e) => SystemAction(ShellKey.TaskView);
    private void OpenRecycleBin(object sender, RoutedEventArgs e) => Report(ShellCommands.Open("shell:RecycleBinFolder"));
    private void RestoreLook(object sender, RoutedEventArgs e) => Change(new()
    {
        Pins = preferences.Pins, KnownWindowsPins = preferences.KnownWindowsPins,
        TopBar = preferences.TopBar, MenuHide = preferences.MenuHide, LowMemory = preferences.LowMemory,
        AutoHideDock = preferences.AutoHideDock, HideMenuOnMaximize = preferences.HideMenuOnMaximize,
        AllowInFullscreen = preferences.AllowInFullscreen,
        WindowPreviews=preferences.WindowPreviews, AppSwitcher=preferences.AppSwitcher,
        WindowOverview=preferences.WindowOverview, StageManager=preferences.StageManager,
        WindowsClick = preferences.WindowsClick, RecentApps = preferences.RecentApps, Indicators = preferences.Indicators
    });

    private void BehaviorChanged(object sender, RoutedEventArgs e) => Change(preferences with
    {
        AutoHideDock = AutoDock.IsChecked == true, HideMenuOnMaximize = MaximizeHide.IsChecked == true,
        AllowInFullscreen = AllowFullscreen.IsChecked == true,
        WindowPreviews=PreviewWindows.IsChecked==true, AppSwitcher=SwitchApps.IsChecked==true,
        WindowOverview=OverviewWindows.IsChecked==true, StageManager=StageWindows.IsChecked==true,
        WindowsClick = WindowsMode.IsChecked == true, Indicators = RunningDots.IsChecked == true,
        RecentApps = Recents.IsChecked == true
    });
    private void MenuPolicy(object sender, RoutedEventArgs e) => Change(preferences with
    {
        MenuHide = sender == AlwaysHide ? MenuHiding.Always : sender == NeverHide ? MenuHiding.Never :
            sender == DesktopOnly ? MenuHiding.Desktop : MenuHiding.FullScreen
    });

    private void BehaviorOptions(object sender, RoutedEventArgs e) => Options(false, !BehaviorPage.IsVisible);
    private void MoreOptions(object sender, RoutedEventArgs e) => Options(!Details.IsVisible);
    private void WindowOptionsClick(object sender,RoutedEventArgs e) => Options(false,windows:!WindowPage.IsVisible);
    private void Options(bool advanced, bool behavior = false, bool windows=false)
    {
        PanelTitle.Text = windows ? "窗口管理" : behavior ? "交互设置" : advanced ? "更多自定义" : "控制中心";
        WindowOptions.Content=windows ? "返回" : "窗口管理";
        WindowPage.Visibility=windows ? Visibility.Visible : Visibility.Collapsed;
        Behavior.ToolTip = Behavior.Content = behavior ? "返回" : "交互";
        Customize.ToolTip = Customize.Content = advanced ? "返回" : "更多自定义";
        BehaviorPage.Visibility = behavior ? Visibility.Visible : Visibility.Collapsed;
        BasicSettings.Visibility = advanced || behavior || windows ? Visibility.Collapsed : Visibility.Visible;
        Details.Visibility = advanced ? Visibility.Visible : Visibility.Collapsed;
        if (Settings.IsVisible && !Dock.ReducedMotion) Present(windows ? WindowPage : behavior ? BehaviorPage : advanced ? Details : BasicSettings, .5);
    }
    private void ToggleTopBar(object sender, RoutedEventArgs e) => Change(preferences with { TopBar = MenuSwitch.IsChecked == true });
    private void ToggleReplacement(object sender, RoutedEventArgs e) => host?.ToggleReplacement();

    internal void RefreshStartup()
    {
        var state=host?.StartupState ?? new LoginStartup.State(false,false);
        StartAtLogin.IsEnabled=state.Editable;
        StartAtLogin.IsChecked=state.Enabled;
        StartAtLogin.ToolTip=state.Help ?? "登录 Windows 后自动启动 iDock";
        System.Windows.Automation.AutomationProperties.SetHelpText(StartAtLogin,(string)StartAtLogin.ToolTip);
        Explanation.Text=state.Editable && state.Help!=null ? state.Help : host?.Message ?? "仅本次运行生效，退出后恢复 Windows 任务栏。";
    }

    // UI Automation can change IsChecked without raising Click. Refreshes from
    // other monitors must not register a second shortcut.
    private void StartAtLoginChanged(object sender,RoutedEventArgs e)
    {
        if (host is not { Preview:false, StartupState.Editable:true } || !IsLoaded) return;
        bool enabled=((CheckBox)sender).IsChecked==true;
        if (enabled!=host.StartupState.Enabled) host.RefreshStartup(enabled);
    }

    private void HideSettings()
    {
        Dismiss(Settings);
        ControlCenter.Focus();
    }

    internal void CollapsePanels()
    {
        if (Picker.IsVisible) SetPicker(false);
        // A deferred Deactivated callback can run while the settings fade is in
        // progress. Never move focus back to the Dock during a panel handoff.
        if (Settings.IsVisible) Dismiss(Settings);
    }

    internal void DismissForFullscreen()
    {
        StopLens();
        if (menu != null) menu.IsOpen = false;
        trayPanel?.Close();
        StopLoading();
        Picker.Visibility = Settings.Visibility = Visibility.Collapsed;
    }

    internal void OpenSettings()
    {
        if (!IsEnabled) return;
        host?.RefreshStartup();
        ShowPanelRequested?.Invoke();
        if (Picker.IsVisible) { SetPicker(false); Picker.Visibility = Visibility.Collapsed; }
        if (!IsActive) Activate();
        Options(false);
        if (host?.Replacing==true) PrepareSettings();
        Present(Settings, .9);
        if (settingsWindow is { } pane)
        {
            if (!pane.IsVisible)
            {
                pane.Opacity=0;
                PositionSettings();
                pane.Show();
                pane.UpdateLayout();
                PositionSettings();
                pane.Opacity=1;
            }
            pane.Activate();
            PositionSettings();
        }
        (preferences.Finish switch
        {
            Finish.Liquid => Liquid, Finish.Frost => Frost, Finish.Clear => ClearLook, _ => Black
        }).Focus();
    }

    private void ToggleSettings(object sender, RoutedEventArgs e)
    {
        if (Settings.IsVisible && Settings.IsHitTestVisible) HideSettings();
        else OpenSettings();
    }

    internal void Report(bool ok)
    {
        Light.SetResult(ok);
        Light.ToolTip = ok ? null : "无法完成操作，请重试";
    }

    internal void SystemAction(ShellKey command)
    {
        CollapsePanels();
        if (command==ShellKey.TaskView && host?.ToggleOverview()==true) return;
        Report(ShellCommands.Invoke(command));
    }

    private void StartMenu(object sender, RoutedEventArgs e)
    {
        if (Keyboard.Modifiers.HasFlag(ModifierKeys.Shift)) SystemAction(ShellKey.Start);
        else OpenDockPanel(Start, PanelPage.Start);
    }
    private void RevealDesktop(object sender, RoutedEventArgs e) => SystemAction(ShellKey.Desktop);
    private BarPanel? trayPanel;
    internal bool CloseStart()
    {
        if (trayPanel is not { ShowingStart:true }) return false;
        trayPanel.DismissStart();
        return true;
    }

    internal void ShowStart()
    {
        if (!IsEnabled) return;
        var origin=NativeWindows.StartOrigin(NativeWindows.ForegroundHandle);
        ShowPanelRequested?.Invoke();
        OpenDockPanel(Start,PanelPage.Start);
        if (trayPanel!=null) trayPanel.StartOrigin=origin;
    }
    internal void UpdatePopupOptics(GlassPanel.Scene context)
    {
        if (trayPanel!=null) trayPanel.Resources["GlassScene"]=context;
        if (menu?.IsOpen==true) menu.Resources["GlassScene"]=context;
    }
    private void OpenTray(object sender, RoutedEventArgs e) => OpenDockPanel(ControlCenter, PanelPage.Tray);
    private void OpenDockPanel(Button anchor, PanelPage page)
    {
        if (host == null || !IsEnabled) return;
        CollapsePanels();
        if (trayPanel?.Anchor == anchor && trayPanel.IsHitTestVisible) { trayPanel.ExitPanel(); return; }
        if (trayPanel?.Anchor == anchor && trayPanel.IsVisible)
        {
            trayPanel.Retarget(anchor,page);
            return;
        }
        trayPanel?.ExitPanel();
        var panel = trayPanel = new BarPanel(null, anchor, this, host);
        panel.Closed += (_, _) => { if (trayPanel==panel) trayPanel=null; };
        panel.Open(page);
    }

    private static DoubleAnimation Motion(double from, double to, int ms) =>
        new(from, to, TimeSpan.FromMilliseconds(ms))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut }, FillBehavior = FillBehavior.Stop
        };

    private void Present(FrameworkElement panel, double origin)
    {
        ResetLens();
        bool reversing = panel.IsVisible && !panel.IsHitTestVisible;
        panel.IsHitTestVisible = true;
        panel.Visibility = Visibility.Visible;
        if (Dock.ReducedMotion)
        {
            panel.BeginAnimation(OpacityProperty,null);
            panel.Opacity=1;
            panel.RenderTransform = Transform.Identity;
            if (panel is GlassPanel) panel.CacheMode=null;
            return;
        }
        var (x, y) = preferences.Edge.Direction();
        panel.RenderTransformOrigin = new Point(x == 0 ? origin : (x + 1) * .5, y == 0 ? origin : (y + 1) * .5);
        PanelMotion.Play(panel,preferences.Edge,true,reversing,OpenMs,FadeMs,() => (panel as GlassPanel)?.QueueLens());
    }

    private void Dismiss(FrameworkElement panel)
    {
        if (!panel.IsHitTestVisible) return;
        panel.IsHitTestVisible = false;
        if (Dock.ReducedMotion || !panel.IsVisible)
        { panel.Visibility = Visibility.Collapsed; return; }
        PanelMotion.Play(panel,preferences.Edge,false,true,115,115,() =>
        {
            if (!panel.IsHitTestVisible) panel.Visibility = Visibility.Collapsed;
        });
    }

    private void AnimatePage(bool toDesktop)
    {
        if (Dock.ReducedMotion) return;
        var slide = new TranslateTransform();
        Results.RenderTransform = slide;
        slide.BeginAnimation(TranslateTransform.XProperty, Motion(toDesktop ? -12 : 12, 0, 160));
        Results.BeginAnimation(OpacityProperty, Motion(.25, 1, 130));
    }

    private const double LensLift=12, PeakZoom=.58, BounceLift=8;
    // The icon grows from the outer edge. The strip already supplies 11 DIPs
    // of padding on the inside; reserve the remaining travel beyond the glass.
    private static double LensOverflow(double size,double zoom,double lift=0) =>
        Math.Max(0,(size+LensLift)*zoom+lift-11);

    internal static (double Scale, double Offset) Lens(double distance, double size, double zoom = 32, double spacing = 10)
    {
        double t = Math.Clamp(distance / (size + spacing) / 1.65, -1, 1);
        double influence = Math.Cos(t * Math.PI / 2);
        return (1 + zoom / 100 * influence * influence, size * zoom * .009 * Math.Sin(t * Math.PI / 2));
    }

    // A critically damped response with an analytic step. Reversing a pointer
    // gesture preserves velocity, independent of the monitor's refresh rate.
    internal struct Spring
    {
        public double Position, Velocity;
        public bool Step(double target, double dt, double rate)
        {
            double displacement = Position - target;
            double c = Velocity + rate * displacement;
            double decay = Math.Exp(-rate * dt);
            Position = target + (displacement + dt * c) * decay;
            Velocity = (Velocity - rate * dt * c) * decay;
            if (Math.Abs(Position - target) > .0005 || Math.Abs(Velocity) > .025) return true;
            Position = target;
            Velocity = 0;
            return false;
        }
    }

    internal static FrameworkElement IconUnit(Button button) =>
        VisualTreeHelper.GetParent(button) is Grid { Name:"IconUnit" } pair ? pair : button;

    private sealed class Slot(Button button, double center, double falloff)
    {
        public readonly Button Button = button;
        public readonly FrameworkElement Visual = IconUnit(button);
        public readonly ScaleTransform Zoom = new();
        public readonly TranslateTransform Shift = new();
        public Spring Size, Distance;
        public readonly double Center = center, Falloff = falloff;
    }

    private readonly List<Slot> animated = [];
    private Slot? beforeDivider, afterDivider;
    private double? pointer;
    private long lastTick;
    private bool tracking;

    private static IEnumerable<Button> IconButtons(DependencyObject parent)
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
        {
            var child = VisualTreeHelper.GetChild(parent, i);
            if (child is Button button) { if (button.IsVisible) yield return button; }
            else foreach (var nested in IconButtons(child)) yield return nested;
        }
    }

    private void PointAtDock(object sender, MouseEventArgs e)
    {
        if (!Dock.ReducedMotion && Dot.IsMouseOver && !Dock.IsDraggingItem)
            Dot.Illuminate(e.GetPosition(Dot).X);
        if (e.LeftButton==MouseButtonState.Pressed && Dock.IsMouseCaptureWithin && !Dock.IsDraggingItem) return;
        if (Dock.ReducedMotion || Dock.IsDraggingItem || e.LeftButton == MouseButtonState.Pressed ||
            Picker.IsVisible || Settings.IsVisible || !Surface.IsMouseOver)
        { ResetLens(); return; }
        Aim(e.GetPosition(Surface).X);
    }

    internal void Aim(double x)
    {
        if (Dock.ReducedMotion) return;
        if (releasedAt is double last && Math.Abs(x-last)<4) return;
        releasedAt=null;
        pointer = x;
        Surface.Illuminate(x);
        PrepareSlots();
        Track();
    }

    private void PrepareSlots()
    {
        if (animated.Count == 0)
        {
            double split=Divider.TranslatePoint(new Point(Divider.ActualWidth/2,0),Surface).X;
            foreach (var button in IconButtons(Surface))
            {
                double center = button.TranslatePoint(new Point(button.ActualWidth / 2, 0), Surface).X;
                var slot = new Slot(button, center, Math.Clamp(Math.Min(center, Surface.ActualWidth - center) /
                    (preferences.IconSize * 1.7), 0, 1));
                slot.Visual.RenderTransformOrigin = new Point(.5, preferences.Edge is DockEdge.Right or DockEdge.Top ? 0 : 1);
                slot.Visual.RenderTransform = new TransformGroup { Children = { slot.Zoom, slot.Shift } };
                animated.Add(slot);
                if (center<split && (beforeDivider==null || center>beforeDivider.Center)) beforeDivider=slot;
                if (center>split && (afterDivider==null || center<afterDivider.Center)) afterDivider=slot;
            }
        }
    }

    private void Track()
    {
        if (tracking) return;
        tracking = true;
        lastTick = System.Diagnostics.Stopwatch.GetTimestamp();
        CompositionTarget.Rendering += AnimateLens;
    }

    internal const int OpenMs = 185, FadeMs = 135;
    internal const double HoverRate = 72;
    private void AnimateLens(object? sender, EventArgs e)
    {
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        double dt = System.Diagnostics.Stopwatch.GetElapsedTime(lastTick, now).TotalSeconds;
        lastTick = now;
        bool moving = false;
        double elapsed = bouncing==null ? FeedbackMs : System.Diagnostics.Stopwatch.GetElapsedTime(feedbackStart,now).TotalMilliseconds;
        foreach (var slot in animated)
        {
            if (slot==bouncing && elapsed<FeedbackMs)
            {
                AnimateFeedback(slot,elapsed);
                moving=true;
                continue;
            }
            if (slot==bouncing)
            {
                AnimateFeedback(slot,FeedbackMs);
                bouncing=null;
                feedbackId=null;
            }
            if (pointer==null && elapsed<RiseMs) continue;
            var (scale, offset) = pointer is double x ? Lens(slot.Center - x, preferences.IconSize, preferences.Zoom, preferences.Spacing) : (1d, 0d);
            double rate = preferences.Response * (pointer.HasValue ? 1 : .6);
            moving |= slot.Size.Step(scale - 1, dt, rate);
            moving |= slot.Distance.Step(offset * slot.Falloff, dt, rate);
            slot.Zoom.ScaleX = slot.Zoom.ScaleY = 1 + slot.Size.Position;
            slot.Shift.X = slot.Distance.Position;
            slot.Shift.Y = (preferences.Edge is DockEdge.Right or DockEdge.Top ? LensLift : -LensLift) * slot.Size.Position;
        }
        // Reuse the two current spring positions. The rule always bisects the
        // visible gap, including on reversal, without a separate animation.
        if (beforeDivider is { } left && afterDivider is { } right)
        {
            double a=left.Size.Position, b=right.Size.Position;
            double leftEdge=left.Shift.X + a*left.Button.ActualWidth/2;
            double rightEdge=right.Shift.X - b*right.Button.ActualWidth/2;
            DividerShift.X=(leftEdge+rightEdge)/2;
            double inward=preferences.Edge is DockEdge.Right or DockEdge.Top ? 1 : -1;
            DividerShift.Y=(left.Shift.Y+right.Shift.Y)/2 +
                inward*(a*left.Button.ActualHeight+b*right.Button.ActualHeight)/4;
            DividerStretch.ScaleY=1+(a+b)/2;
        }
        FollowSections();
        if (!moving)
        {
            tracking = false;
            CompositionTarget.Rendering -= AnimateLens;
            if (!pointer.HasValue) StopLens();
        }
    }

    private void LeaveDock(object sender, MouseEventArgs e)
    {
        releasedAt=null;
        ResetLens();
    }
    private void ResetLens()
    {
        if (Dock.ReducedMotion) { StopLens(); return; }
        if (!pointer.HasValue) return;
        Surface.Illuminate(null);
        pointer = null;
        Track();
    }

    private void StopLens(bool preserveFeedback=false)
    {
        if (tracking) CompositionTarget.Rendering -= AnimateLens;
        tracking = false;
        pointer = null;
        Surface.Illuminate(null);
        bouncing=null;
        if (!preserveFeedback) feedbackId=null;
        foreach (var slot in animated) slot.Visual.RenderTransform = Transform.Identity;
        animated.Clear();
        beforeDivider=afterDivider=null;
        DividerShift.X=DividerShift.Y=0;
        DividerStretch.ScaleY=1;
        FollowSections();
    }
}
