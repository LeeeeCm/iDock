using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Net.NetworkInformation;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace IDock;

public partial class MenuBar : Window
{
    private readonly DockWindow dock;
    private readonly DesktopHost host;
    private DesktopState state = DesktopState.Empty;
    private ContextMenu? popup;
    internal ContextMenu? OpenMenu => popup;
    internal BarPanel? Panel { get; private set; }
    internal bool Interacting => IsMouseOver || popup?.IsOpen == true || Panel != null || IsMouseCaptureWithin ||
        (IsActive && IsKeyboardFocusWithin && InputManager.Current.MostRecentInputDevice is KeyboardDevice);

    internal void Reveal(bool visible, bool animate,Action? done=null)
    {
        if (!visible && popup != null) popup.IsOpen = false;
        if (!visible) Panel?.Close();
        double height = Math.Max(1, ActualHeight);
        var offset = new TranslateTransform();
        bool reversing=Bar.RenderTransform is TranslateTransform;
        double from = Bar.RenderTransform is TranslateTransform previous ? previous.Y : Opacity == 0 ? -height : 0;
        double alpha = Opacity==0 ? 0 : Bar.Opacity;
        offset.Y = from;
        Bar.RenderTransform = offset;
        IsHitTestVisible = visible;
        void FinishSlide()
        {
            if (Bar.RenderTransform != offset || !IsVisible) return;
            Topmost = visible;
            Opacity = visible ? 1 : 0;
            Bar.RenderTransform = Transform.Identity;
            Bar.BeginAnimation(OpacityProperty,null);
            Bar.Opacity = 1;
            if (visible) Bar.QueueLens();
            done?.Invoke();
        }
        if (!animate) { FinishSlide(); return; }
        double remaining=Math.Max(Math.Abs(from-(visible ? 0 : -height))/height,Math.Abs(alpha-(visible ? 1 : 0)));
        int travel=PanelMotion.DurationFor(visible ? 155 : 125,remaining);
        Bar.Opacity=alpha;
        Bar.BeginAnimation(OpacityProperty,PanelMotion.Fade(alpha,visible?1:0,
            Math.Min(travel,PanelMotion.DurationFor(visible ? 120 : 125,remaining)),reversing));
        if (visible) { Topmost = true; Opacity = 1; Bar.Prime(); }
        var motion = new DoubleAnimation(from, visible ? 0 : -height, TimeSpan.FromMilliseconds(travel))
        {
            EasingFunction = new SineEase { EasingMode = reversing || !visible ? EasingMode.EaseInOut : EasingMode.EaseOut }
        };
        motion.Completed += (_, _) => FinishSlide();
        offset.BeginAnimation(TranslateTransform.YProperty, motion);
    }

    internal MenuBar(DockWindow dock, DesktopHost host)
    {
        this.dock = dock;
        this.host = host;
        InitializeComponent();
        Display.ExcludeFromSwitcher(this);
        Bar.SlidingRoot = Bar;
        UpdatePower();
        SizeChanged += (_, _) =>
        {
            FrontName.MaxWidth = Math.Clamp(ActualWidth - 620, 64,192);
            Desktop.Visibility = ActualWidth < 710 ? Visibility.Collapsed : Visibility.Visible;
            Panel?.Position();
            RefreshHeadings();
        };
        Apply(host.Preferences.Finish);
        Update(DesktopState.Empty);
        Closed += (_, _) => { menuTracking.Stop(); if (popup != null) popup.IsOpen = false; Panel?.Close(); };
        LocationChanged += (_, _) => Panel?.Position();
    }

    internal void Apply(Finish finish)
    {
        var prefs = host.Preferences with { Finish = finish };
        bool motion = IsLoaded && !dock.Dock.ReducedMotion && !SystemParameters.HighContrast;
        DockWindow.Palette(this,prefs,motion);
        Bar.Apply(finish,true,true,motion);
        AppearanceMotion.Shadow(Bar,finish == Finish.Clear && !SystemParameters.HighContrast ?
            new System.Windows.Media.Effects.DropShadowEffect { BlurRadius=4,ShadowDepth=1,Opacity=.75 } : null,motion);
        if (popup?.IsOpen == true) DockWindow.Palette(popup,prefs,motion);
        Panel?.Theme(prefs);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PowerInfo
    {
        public byte AC, Flags, Percent, Status;
        public uint Time, Full;
    }
    [DllImport("kernel32")] private static extern bool GetSystemPowerStatus(out PowerInfo status);

    internal void UpdatePower()
    {
        bool present = GetSystemPowerStatus(out var battery) && battery.Flags < 128 && battery.Percent <= 100;
        Battery.Visibility = present ? Visibility.Visible : Visibility.Collapsed;
        if (present) ShowPower(battery.Percent,(battery.Flags & 8)!=0,battery.Status==1);
    }

    private (int,bool,bool)? displayedPower;
    internal void ShowPower(int percent,bool charging,bool saving)
    {
        if (displayedPower == (percent,charging,saving)) return;
        displayedPower = (percent,charging,saving);
        double from = BatteryFill.Width;
        BatteryFill.Width = 19d*percent/100;
        if (IsLoaded && !dock.Dock.ReducedMotion)
            BatteryFill.BeginAnimation(WidthProperty,new DoubleAnimation(from,19d*percent/100,TimeSpan.FromMilliseconds(240))
                { FillBehavior=FillBehavior.Stop });
        Charge.Text = $"{percent}%";
        Bolt.Visibility = charging ? Visibility.Visible : Visibility.Collapsed;
        if (SystemParameters.HighContrast || !charging && !saving && percent>20)
            BatteryFill.SetResourceReference(System.Windows.Shapes.Shape.FillProperty,"Ink");
        else BatteryFill.Fill = GlassPanel.Brush(charging ? "#37C77C" : percent<=20 ? "#F05B51" : "#E4B238");
        Battery.ToolTip = $"电量 {percent}%" + (charging ? " · 充电中" : saving ? " · 节能模式" : "");
    }

    internal void Update(DesktopState snapshot)
    {
        if (popup?.IsOpen != true)
        {
            state = snapshot;
            FrontName.Text = state.Active?.Name ?? "桌面";
            FrontIcon.Source=state.Active?.Icon;
            FrontIcon.Visibility=FrontIcon.Source==null ? Visibility.Collapsed : Visibility.Visible;
            System.Windows.Automation.AutomationProperties.SetName(Current, FrontName.Text);
            RefreshHeadings();
        }
        Clock.Content = DateTime.Now.ToString("M月d日  ddd    HH:mm", CultureInfo.GetCultureInfo("zh-CN"));
    }

    internal void NetworkStatus(bool? online)
    {
        Network.Content = online switch { true=>"\uE701", false=>"\uF384", _=>"\uE774" };
    }

    private void Menu(Button anchor, Action<ContextMenu> populate)
    {
        Panel?.ExitPanel();
        if (popup != null) popup.IsOpen = false;
        if (!IsActive) Activate();
        anchor.Focus();
        popup = dock.ThemedMenu(anchor, PlacementMode.Bottom);
        populate(popup);
        TrackMenus(popup, anchor);
        popup.IsOpen = true;
    }

    private static void Item(ContextMenu menu, string label, Action action) => DockWindow.MenuAction(menu, label, action);

    private void OpenHome(object sender, RoutedEventArgs e) => Menu(Home, menu =>
    {
        Item(menu, "Windows 开始菜单", () => Dispatcher.BeginInvoke(() =>
        {
            if (IsVisible) Present(Home,PanelPage.Start);
        }));
        DockWindow.MenuAction(menu, "系统设置", () => dock.Report(ShellCommands.Open("ms-settings:")),iconPath:MenuArtwork.SettingsPath);
        string taskManager=Path.Combine(Environment.SystemDirectory,"Taskmgr.exe");
        DockWindow.MenuAction(menu,"任务管理器",()=>dock.Report(ShellCommands.Open(taskManager)),iconPath:taskManager);
        menu.Items.Add(new Separator());
        Item(menu, "iDock 控制中心", dock.OpenSettings);
        if (!host.Preview) Item(menu, host.Replacing ? "恢复 Windows 任务栏" : "替换 Windows 任务栏", host.ToggleReplacement);
        Item(menu, "退出 iDock", host.Exit);
    });

    private void ActiveMenu(object sender, RoutedEventArgs e) => Menu(Current, menu =>
    {
        if (state.Active is { } app)
        {
            var window = app.Windows.First(w => w.Handle == state.Foreground);
            foreach (var entry in app.Windows)
                DockWindow.MenuAction(menu, entry.Title, () => dock.SelectWindow(app, entry),app.Icon).IsChecked = entry.Handle == window.Handle;
            menu.Items.Add(new Separator());
            if (app.CanPin)
                Item(menu, "在资源管理器中显示", () => dock.ShowLocation(app.Target.FileName));
            Item(menu, "最小化", () => dock.MinimizeWindow(app.Target,window));
            Item(menu, "关闭窗口", () => dock.Report(NativeWindows.ChangeWindow(app.Target, window, true)));
        }
        else Item(menu, "打开桌面菜单", () => dock.SetPicker(true));
    });

    private void FileMenu(object sender, RoutedEventArgs e) => Menu(Files, menu =>
    {
        DockWindow.MenuAction(menu,"文件资源管理器",()=>dock.Report(ShellCommands.Open(LaunchTarget.Files.FileName)),iconPath:LaunchTarget.Files.FileName);
        Item(menu, "桌面文件夹", () => dock.Report(ShellCommands.Open(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory))));
        Item(menu, "文档", () => dock.Report(ShellCommands.Open(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments))));
        Item(menu, "回收站", () => dock.Report(ShellCommands.Open("shell:RecycleBinFolder")));
    });

    private void ViewMenu(object sender, RoutedEventArgs e) => Menu(View, menu =>
    {
        foreach (var (style, name) in new[] { (Finish.Liquid, "液态玻璃"), (Finish.Frost, "磨砂玻璃"), (Finish.Black, "曜石黑"), (Finish.Clear, "无界") })
            DockWindow.MenuAction(menu, name, () => host.Change(host.Preferences with { Finish = style })).IsChecked = host.Preferences.Finish == style;
        menu.Items.Add(new Separator());
        Item(menu, "显示桌面", () => dock.SystemAction(ShellKey.Desktop));
        Item(menu, "隐藏顶部菜单栏", () => host.Change(host.Preferences with { TopBar = false }));
    });

    private void WindowMenu(object sender, RoutedEventArgs e) => Menu(Windows, menu =>
    {
        Item(menu, "任务视图", () => dock.SystemAction(ShellKey.TaskView));
        if (state.Apps.Length > 0) menu.Items.Add(new Separator());
        foreach (var app in state.Apps)
        foreach (var window in app.Windows)
            DockWindow.MenuAction(menu, window.Title, () => dock.SelectWindow(app, window),app.Icon).IsChecked = window.Handle == state.Foreground;
    });

    internal void TrayExpanded(bool expanded)
    {
        double from = TrayArrow.Angle;
        double to = expanded ? 180 : 0;
        if (TrayArrow.GetAnimationBaseValue(RotateTransform.AngleProperty).Equals(to)) return;
        TrayArrow.BeginAnimation(RotateTransform.AngleProperty,null);
        TrayArrow.Angle = to;
        if (!dock.Dock.ReducedMotion && IsVisible)
            TrayArrow.BeginAnimation(RotateTransform.AngleProperty,new DoubleAnimation(from,to,TimeSpan.FromMilliseconds(160))
                { FillBehavior=FillBehavior.Stop });
        System.Windows.Automation.AutomationProperties.SetItemStatus(Tray,expanded ? "已展开" : "已收起");
    }

    private void Present(Button anchor, PanelPage page)
    {
        if (popup != null) popup.IsOpen = false;
        if (Panel?.Anchor == anchor && Panel.IsHitTestVisible) { Panel.ExitPanel(); return; }
        if (anchor==Tray) TrayExpanded(true);
        anchor.SetResourceReference(BackgroundProperty, "Selection");
        if (Panel is { IsVisible:true } current)
        {
            if (current.Anchor!=anchor)
            {
                current.Anchor.ClearValue(BackgroundProperty);
                if (current.Anchor==Tray) TrayExpanded(false);
            }
            current.Retarget(anchor,page);
            return;
        }
        var panel = Panel = new BarPanel(this, anchor, dock, host);
        panel.Closed += (_, _) =>
        {
            if (Panel==panel || Panel?.Anchor!=panel.Anchor) panel.Anchor.ClearValue(BackgroundProperty);
            if (panel.Anchor==Tray && Panel==panel) TrayExpanded(false);
            if (Panel == panel) Panel = null;
        };
        panel.Open(page);
    }

    private void OpenTray(object sender, RoutedEventArgs e) => Present(Tray, PanelPage.Tray);
    private void Power(object sender, RoutedEventArgs e) => Present(Battery, PanelPage.Power);
    private void QuickSettings(object sender, RoutedEventArgs e) => Present(Network, PanelPage.Network);
    private void Mixer(object sender, RoutedEventArgs e) => Present(Volume, PanelPage.Volume);
    private void Notifications(object sender, RoutedEventArgs e) => Present(Clock, PanelPage.Calendar);
    private void DesktopMenu(object sender, RoutedEventArgs e)
    {
        Panel?.ExitPanel();
        dock.SetPicker(true);
    }
    private void FindApp(object sender, RoutedEventArgs e) => Present(Search, PanelPage.Search);
    private void Controls(object sender, RoutedEventArgs e) => Present(Center, PanelPage.Center);
}
