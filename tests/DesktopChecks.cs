using IDock;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;

internal static class DesktopChecks
{
    private static void Check(bool ok, string name)
    {
        if (!ok) throw new Exception(name);
        Console.WriteLine("PASS desktop " + name);
    }

    private sealed class MockShell : ITrayWindows
    {
        public readonly Tray Primary = new(100, 1, true), Secondary = new(101, 1, false), InitiallyHidden = new(102, 1, false);
        public Dictionary<Tray, bool> State = [];
        public Tray? Refuse;
        public List<Tray> Changes = [];
        public MockShell()
        {
            State[Primary] = State[Secondary] = true;
            State[InitiallyHidden] = false;
        }
        public Tray[] Visible() => State.Where(kv => kv.Value).Select(kv => kv.Key).ToArray();
        public bool Shown(Tray bar) => State[bar];
        public bool Exists(Tray bar) => State.ContainsKey(bar);
        public bool SetVisible(Tray bar, bool visible)
        {
            Changes.Add(bar);
            if (bar == Refuse) return false;
            State[bar] = visible;
            return true;
        }
    }

    private static void Recovery()
    {
        var shell = new MockShell();
        var snapshot = shell.Visible();
        var lease = new TaskbarLease(shell, snapshot);
        Check(lease.Acquire() && shell.Visible().Length == 0, "two Explorer bars hidden");
        shell.State[shell.Secondary] = true;
        Check(lease.Maintain() && !shell.Shown(shell.Secondary), "Explorer reshow handled");
        Check(lease.Restore() && shell.Visible().SequenceEqual(snapshot) && !shell.Changes.Contains(shell.InitiallyHidden),
            "restore only originally visible bars");
        shell.Refuse = shell.Secondary;
        Check(!lease.Acquire() && shell.Visible().SequenceEqual(snapshot), "partial failure rolls back primary");
        shell.Refuse = null;
        Check(lease.Acquire(), "reacquire");
        shell.State.Remove(shell.Secondary);
        var replacement = shell.Secondary with { Process = 2 };
        shell.State[replacement] = false;
        Check(!lease.Maintain() && lease.Restore() && !shell.Changes.Contains(replacement), "Explorer restart and HWND reuse");
        Check(!lease.Acquire() && shell.Shown(shell.Primary), "stale snapshot rejected");
        var screen = new PixelRect(-2560, -80, 0, 1520);
        var display=new Display(5,screen,screen,false,1.5);
        var (top,claim)=MenuReservations.Plan(display,null,true);
        Check(top==-34 && claim!=null,"negative origin reservation");
        var moved=screen with { Top=120,Right=-160 };
        var resized=display with { Bounds=moved, Work=moved with { Top=166 } };
        Check(MenuReservations.Plan(resized,claim,false)==(120,null),"release after resolution and origin change");
        var (scaled,next)=MenuReservations.Plan(resized with { Scale=1 },claim,true);
        Check(scaled==151 && next?.Before==0,"DPI change preserves initial inset");
        Check(MenuReservations.Plan(resized with { Work=moved with { Top=205 } },claim,false)==(205,null),
            "foreign reservation survives release");
        var work=screen with { Top=top };
        Check(NativeWindows.NeedsFit(display,work,screen with { Left=-2564,Top=-83 }) &&
            !NativeWindows.NeedsFit(display,work,work) && !NativeWindows.NeedsFit(display,work,screen with { Right=-400 }),
            "fit DPI frame drift, skip aligned or partial windows");
        Check(NativeWindows.FrameCurrent(display,screen,screen with { Top=screen.Top-12,Bottom=screen.Bottom+12 }) &&
            !NativeWindows.FrameCurrent(display,screen,work with { Top=work.Top-12 }) &&
            !NativeWindows.FrameCurrent(display,work,screen with { Top=screen.Top-12 }),
            "stale compositor frame cannot double-apply menu movement");
        Check(StartKey.OverFullscreen([screen],new() { X=-1,Y=0 }) &&
            !StartKey.OverFullscreen([screen],new() { X=0,Y=0 }), "Win passthrough limited to fullscreen display");
        Check(DockEdge.Left.Place(screen, -2560, 160, 800, 1.5) == (-2556,320) &&
              DockEdge.Right.Place(screen, 0, 160, 800, 1.5) == (-164,320), "overlay coordinates at 150 percent");
        Check(DockEdge.Left.Near(screen, -2555, 0, 9) && !DockEdge.Left.Near(screen,-2561,0,9) &&
            DockEdge.Right.Near(screen,-1,0,9) && !DockEdge.Right.Near(screen,0,0,9) &&
            DockEdge.Top.Near(screen,-25,-80,9) && DockEdge.Bottom.Near(screen,-25,1519,9), "DPI bands exclude adjacent monitors");
        Check(!EdgeBehavior.Covers(new(1,screen,true,false), new(2,new(0,0,2560,1440),new(0,48,2560,1440),true,1)), "secondary maximized does not hide primary");
    }

    private static void Storage()
    {
        string root = Directory.CreateDirectory(Path.Combine(AppContext.BaseDirectory, "fixtures", Guid.NewGuid().ToString("N"))).FullName;
        string file = Path.Combine(root, "prefs.json");
        var store = new PreferencesStore(file);
        Check(store.Load().TopBar && !File.Exists(file), "no write on load");
        File.WriteAllText(file, "{\"Version\":1,\"MenuHide\":\"Never\"}");
        Check(store.Load() is { AllowInFullscreen:false, MenuHide:MenuHiding.Never }, "existing preferences default to quiet fullscreen");
        var prefs = new DesktopPreferences { IconSize = 66, TopBar = false, Finish = Finish.Frost, Magnify = false,
            MenuHide = MenuHiding.Desktop, AutoHideDock = true, HideMenuOnMaximize = true, AllowInFullscreen = true, Indicators = false, RecentApps = false, WindowsClick = true,
            Spacing = 14, Zoom = 36, Roundness = 83, Refraction = 58, Response = 66, TaskView = true, RecycleBin = true,
            Pins = [new("Files"), new(Guid.NewGuid().ToString("N"), root, true)] };
        Check(store.Save(prefs) && store.Save(prefs), "first write and atomic update");
        var read = store.Load();
        Check(read with { Pins = null } == prefs with { Pins = null } && read.Pins!.SequenceEqual(prefs.Pins) &&
            !File.ReadAllText(file).Contains("Replace"), "persist appearance and order without taskbar override");
        foreach (var invalid in new[] { "broken", "{\"Version\":99}", "{\"Pins\":[{\"Id\":\"Files\"},{\"Id\":\"Files\"}]}" })
        {
            File.WriteAllText(file, invalid);
            var broken = new PreferencesStore(file);
            broken.Load();
            Check(broken.ReadOnly && !broken.Save(prefs) && File.ReadAllText(file) == invalid, "preserve unsupported file");
        }
        var hidden = Path.Combine(root, "hidden.txt");
        File.WriteAllText(hidden, "");
        File.SetAttributes(hidden, FileAttributes.Hidden);
        Directory.CreateDirectory(Path.Combine(root, "folder"));
        var (rows, partial) = DockWindow.DesktopRows([root, root], CancellationToken.None);
        Check(!partial && rows.Length == 3 && rows.First().Id == "OpenDesktop" && rows.All(r => r.DesktopPath != hidden),
            "desktop hidden filter, folder and duplicate roots");
    }

    internal static void Run(DockWindow dock, Action<FrameworkElement, string> capture)
    {
        Recovery();
        Storage();
        Check(ShellCommands.Chord(ShellKey.Start) == (0x11, 0x1b) &&
              ShellCommands.Chord(ShellKey.Desktop) == (0x5b, 0x44), "native Ctrl+Esc and Win+D mappings");
        var left = DockWindow.Lens(-36, 48);
        var right = DockWindow.Lens(36, 48);
        Check(DockWindow.Lens(0, 48).Scale > left.Scale && left.Scale == right.Scale &&
            left.Offset == -right.Offset && DockWindow.Lens(150, 48).Scale == 1, "continuous symmetric lens");
        var file = new RunningApp(LaunchTarget.Files.FileName, "文件资源管理器", LaunchTarget.Files,
            [new(44, 22, 1, "文档"), new(45, 22, 1, "图片")], null);
        var other = new RunningApp("sample", "示例", new("sample"), [new(46, 23, 2, "示例")], null);
        var split = new DesktopState([file with { Windows = [file.Windows[0] with { Monitor = 1 },
            file.Windows[1] with { Monitor = 2 }] }], 44);
        Check(split.ForDisplay(1).Active?.Windows.Length == 1 && split.ForDisplay(2).Active == null &&
            split.ForDisplay(2).Apps.Single().Windows.Single().Handle == 45, "per-display menu targets");
        dock.UpdateApps(new([file, other], 44));
        Check(dock.Dock.Items.Count == 4 && dock.Dock.Items[0].Active && !dock.Dock.Items.Last().IsPinned &&
            dock.Dock.Items.Last().Running, "group pins and dynamic applications");
        dock.UpdateApps(new([file], 44));
        var stable = dock.Dock.Items;
        dock.UpdateApps(new([file], 44));
        Check(ReferenceEquals(stable, dock.Dock.Items) && stable.Count == 3, "closed apps removed and idle list stable");
        for (int i = 1; i <= 4; ++i)
        {
            string exe = Path.Combine(AppContext.BaseDirectory, "Test" + i + ".exe");
            var current = other with { Id = exe, Name = "Test" + i, Target = new(exe) };
            dock.UpdateApps(new([current], 46));
            Check(dock.Dock.Items.Count(x => x.DisplayName.StartsWith("Test" + i)) == 1, "recent running app deduplicated " + i);
        }
        dock.UpdateApps(DesktopState.Empty);
        Check(dock.Dock.Items.Count == 6 && dock.Dock.Items[3].DisplayName.StartsWith("Test4"), "three recent applications in order");
        dock.Apply(new() { RecentApps = false, Indicators = false });
        dock.UpdateApps(new([file], 44));
        Check(dock.Dock.Items.Count == 3 && !dock.Dock.Items[0].Running, "recent and indicator controls");
        dock.Apply(new());
        using var host = new DesktopHost(true, true);
        var bar = new MenuBar(dock, host) { Width = 1100, Topmost = false, ShowActivated = false };
        bar.Show();
        try
        {
            bar.Update(new([file], 44));
            bar.Apply(Finish.Liquid);
            bar.UpdateLayout();
            int w=(int)bar.Bar.ActualWidth, h=(int)bar.Bar.ActualHeight;
            var splitRegion = new GlassRegion(new(0,0,w,h),false,0,4,78,Finish.Liquid);
            var splitLens = new LiveLens(splitRegion);
            var splitColors = new int[w*h];
            for(int i=0;i<splitColors.Length;i++) splitColors[i] = i%w < w/2 ? 0xffffff : 0;
            splitLens.Render(splitColors);
            bar.Bar.PresentFrame(splitRegion,splitLens);
            Check(((System.Windows.Media.SolidColorBrush)bar.Home.Foreground).Color.R<64 &&
                  ((System.Windows.Media.SolidColorBrush)bar.Clock.Foreground).Color.R>200,"local light and dark menu contrast");
            bar.Bar.DropFrame();
            bar.ShowPower(25,false,false);
            Check(Math.Abs(bar.BatteryFill.Width-4.75)<.01,"quarter battery gauge");
            bar.ShowPower(80,true,false);
            Check(Math.Abs(bar.BatteryFill.Width-15.2)<.01 && bar.Bolt.Visibility==Visibility.Visible,"charging battery gauge");
            bar.UpdatePower();
            foreach (var finish in Enum.GetValues<Finish>())
            {
                dock.Apply(new() { Finish = finish });
                bar.Apply(finish);
                dock.UpdateLayout();
                bar.UpdateLayout();
                dock.Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
                Check(dock.Dot.ActualHeight == dock.Dot.ActualWidth && dock.Dot.ActualHeight == dock.Surface.ActualHeight &&
                    dock.Start.TranslatePoint(new(), dock.Strip).X < dock.Launchpad.TranslatePoint(new(), dock.Strip).X,
                    "horizontal i and Windows before grid " + finish);
                capture(dock.Frame, "dock-" + finish);
                capture(bar.Bar, "menu-" + finish);
            }
            dock.Apply(new());
            dock.OpenSettings();
            dock.UpdateLayout();
            Check(dock.LiquidPreview.Body.HasFrame && dock.LiquidPreview.Dot.HasFrame &&
                dock.FrostPreview.Body.HasFrame && !dock.BlackPreview.Body.HasFrame &&
                !dock.ClearLookPreview.Body.HasFrame && dock.LiquidPreview.Body.Region()==null &&
                dock.FrostPreview.Body.Region()==null, "four miniature materials without capture channels");
            Check(new[]{dock.LiquidPreview,dock.FrostPreview,dock.BlackPreview,dock.ClearLookPreview}.All(p=>
                p.Backdrop.Fill is System.Windows.Media.SolidColorBrush {Color.A:255} &&
                p.Backdrop.Fill==dock.LiquidPreview.Backdrop.Fill),"previews share one solid neutral background");
            capture(dock.Frame, "control-center");
            dock.Behavior.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            dock.UpdateLayout();
            capture(dock.Frame, "interaction");
            Check(dock.BehaviorPage.IsVisible && !dock.WindowsMode.IsChecked!.Value, "restore-on-click policy by default");
            dock.Behavior.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Check(dock.Settings.IsVisible && dock.Quit.IsVisible && !dock.Picker.IsVisible, "control center exit");
            dock.RoundSlider.Value = 0;
            Check(dock.LiquidPreview.Body.CornerRadius.TopLeft==0 && dock.BlackPreview.Dot.CornerRadius.TopLeft==0,
                "miniature corners follow slider");
            int priorFrames=dock.LiquidPreview.Body.FrameCount;
            dock.LensSlider.Value=35;
            Check(dock.LiquidPreview.Body.FrameCount>priorFrames,"miniature refraction updates");
            Check(dock.Surface.CornerRadius.TopLeft == 0 && dock.Dot.CornerRadius.TopLeft == 0, "square corners");
            dock.RoundSlider.Value = 100;
            Check(dock.Dot.CornerRadius.TopLeft == dock.Dot.Height / 2 && dock.Surface.CornerRadius == dock.Dot.CornerRadius, "capsule and disc");
            dock.Customize.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            dock.GapSlider.Value = 18;
            dock.SearchSwitch.IsChecked = dock.BinSwitch.IsChecked = dock.ViewSwitch.IsChecked = true;
            dock.SearchSwitch.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            dock.UpdateLayout();
            Check(dock.Details.IsVisible && dock.BasicSettings.IsVisible && dock.SettingsScroll.VerticalOffset>0 && dock.SystemSearch.IsVisible &&
                dock.TaskView.IsVisible && dock.RecycleBin.IsVisible && dock.Dock.SlotMargin.Left == 6, "advanced spacing and optional controls");
            capture(dock.Frame, "customize");
            dock.Defaults.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Check(!dock.SystemSearch.IsVisible && dock.RoundSlider.Value == 58 && dock.Dock.Items.Count == 3, "appearance reset keeps apps");
            dock.CollapsePanels();
            // Remove the two reorder fixtures before generating the design previews.
            dock.Apply(new() { Pins = [new("Files")] });
            bar.Activate();
            System.Windows.Input.Keyboard.ClearFocus();
            dock.Light.Visibility = Visibility.Hidden;
            MaterialChecks.Run(dock);
            dock.UpdateApps(DesktopState.Empty);
            PanelChecks.Run(dock, bar, host, capture);
            MenuChecks.Run(bar, capture);
        }
        finally { bar.Close(); }
        CheckOverlay(capture);
    }

    private static void CheckOverlay(Action<FrameworkElement, string> capture)
    {
        static void Pump(int ms)
        {
            var frame = new DispatcherFrame();
            var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(ms) };
            timer.Tick += (_, _) => { timer.Stop(); frame.Continue = false; };
            timer.Start();
            Dispatcher.PushFrame(frame);
        }
        using var host = new DesktopHost(false, true);
        var display = Display.All().First();
        var b = display.Bounds;
        using var screen = new DesktopHost.ScreenDock(host, display, false);
        var window = screen.Dock;
        screen.Configure();
        window.OpenSettings();
        Pump(300);
        var slider = window.RoundSlider;
        var track = (System.Windows.Controls.Primitives.Track)slider.Template.FindName("PART_Track", slider);
        var knob = (FrameworkElement)track.Thumb.Template.FindName("Knob",track.Thumb);
        var rail = (Border)slider.Template.FindName("Rail",slider);
        Check(knob.ActualWidth == 12 && track.Thumb.ActualWidth >= 24 && track.Thumb.ActualHeight >= 24 &&
              rail.ActualHeight == 4 && !slider.IsSnapToTickEnabled, "slim rail, small knob and wide drag target");
        window.CollapsePanels();
        Pump(50);
        if (!window.Dock.ReducedMotion) Check(window.Settings.Opacity is >0 and <1 &&
            window.Settings.RenderTransform.Value.M11 < 1, "panel shrinks and fades on exit");
        window.OpenSettings();
        Pump(320);
        Console.WriteLine($"Reopen active={window.IsActive} visible={window.Settings.IsVisible} enabled={window.Settings.IsHitTestVisible} alpha={window.Settings.Opacity} scale={window.Settings.RenderTransform.Value.M11}");
        Check(window.Settings.IsVisible && window.Settings.IsHitTestVisible && window.Settings.Opacity == 1 &&
            window.Settings.RenderTransform.Value.IsIdentity, "reopen cancels dismiss and settles");
        window.CollapsePanels();
        Pump(200);
        window.PulseIcon("Files");
        var icon = FindPin(window.Dock) ?? throw new Exception("Missing Files icon");
        var hit = (Border)icon.Template.FindName("Hit",icon);
        Pump(61);
        if (!window.Dock.ReducedMotion)
            Check(DockWindow.IconUnit(icon).RenderTransform.Value.M11 > 1 && hit.ActualWidth == icon.ActualWidth,
                "click lifts and enlarges artwork without layout change");
        Pump(270);
        Check(hit.RenderTransform.Value.IsIdentity && DockWindow.IconUnit(icon).RenderTransform.Value.IsIdentity, "icon feedback settles");
        window.Dock.ReducedMotion = true;
        window.PulseIcon("Files");
        Pump(60);
        Check(hit.RenderTransform.Value.IsIdentity && DockWindow.IconUnit(icon).RenderTransform.Value.IsIdentity, "reduced motion skips click feedback");
        static Button? FindPin(DependencyObject parent)
        {
            if (parent is Button { DataContext: IDock.Controls.DockItemState { Id: "Files" } } button) return button;
            for(int i=0; i<System.Windows.Media.VisualTreeHelper.GetChildrenCount(parent); i++)
                if (FindPin(System.Windows.Media.VisualTreeHelper.GetChild(parent,i)) is { } found) return found;
            return null;
        }
        foreach (var edge in new[] { DockEdge.Left, DockEdge.Right, DockEdge.Top, DockEdge.Bottom })
        {
            host.Change(host.Preferences with { Edge = edge, TopBar = false });
            screen.Configure();
            window.UpdateLayout();
            screen.Arrange(display);
            Pump(80);
            var surface = window.Surface.PointToScreen(new());
            Check(window.Topmost && Display.All().First().Work == display.Work, "normal overlay without reservation " + edge);
            var dot = window.Dot.PointToScreen(new());
            var win = window.Start.PointToScreen(new());
            var desk = window.Launchpad.PointToScreen(new());
            Check(edge.IsSide() ? dot.Y > surface.Y && desk.Y > win.Y && window.Frame.ActualHeight > window.Frame.ActualWidth
                                : dot.X > surface.X && desk.X > win.X && window.Frame.ActualWidth > window.Frame.ActualHeight,
                "orientation " + edge);
            capture(window.Frame, "edge-" + edge);
            var active = new Foreground(77, b, false, false);
            screen.Coverage(active);
            screen.Arrange(display);
            Check(screen.Covered && window.Opacity == 0 && !window.Topmost && !window.IsHitTestVisible, "covered " + edge);
            int cx = b.Left + b.Width / 2, cy = b.Top + b.Height / 2;
            screen.Pointer(cx, cy, 10, false);
            Check(window.Opacity == 0, "no accidental reveal " + edge);
            int x = edge == DockEdge.Left ? b.Left : edge == DockEdge.Right ? b.Right - 1 : cx;
            int y = edge == DockEdge.Top ? b.Top : edge == DockEdge.Bottom ? b.Bottom - 1 : cy;
            screen.Pointer(x, y, 30, false);
            Check(!screen.WatchEdges && !window.IsHitTestVisible && window.Opacity == 0, "fullscreen ignores edge " + edge);
            screen.Coverage(new(77, display.Work, true, false));
            screen.Pointer(x, y, 30, false);
            if (!window.Dock.ReducedMotion)
            {
                var slide = (System.Windows.Media.TranslateTransform)window.Body.RenderTransform;
                var direction = edge.Direction();
                Check(slide.X * direction.X + slide.Y * direction.Y >= 0, "inward translation " + edge);
            }
            Pump(240);
            Check(window.Opacity == 1 && window.Topmost && window.IsHitTestVisible &&
                Display.All().First().Work == display.Work, "floating over unchanged work area " + edge);
            screen.Pointer(cx, cy, 350, false);
            Check(window.Opacity == 1, "grace period " + edge);
            window.OpenSettings();
            screen.Pointer(cx, cy, 920, window.Interacting);
            Check(window.Opacity == 1 && window.Settings.IsVisible, "panel keeps overlay open " + edge);
            window.CollapsePanels();
            Pump(140);
            screen.Pointer(cx, cy, 2000, false);
            Pump(205);
            Check(window.Opacity == 0 && !window.Topmost, "retreat " + edge);
            screen.Coverage(default);
            screen.Arrange(display);
            Check(!screen.Covered && window.Opacity == 1 && window.Topmost &&
                Display.All().First().Work == display.Work, "regular overlay restored " + edge);
        }
        void Configure(DesktopPreferences options)
        {
            host.Change(options);
            screen.Configure();
            window.UpdateLayout();
            screen.Arrange(display);
        }
        Configure(new());
        screen.Coverage(new(77, display.Work, true, false));
        Check(screen.Covered && !screen.Fullscreen && !window.Topmost && screen.TopBar!.Topmost, "maximize hides only Dock by default");
        Configure(new() { HideMenuOnMaximize = true });
        Check(screen.Covered && !window.Topmost && !screen.TopBar!.Topmost, "independent menu hide on maximize");
        Configure(new() { MenuHide = MenuHiding.Always });
        Check(!window.Topmost && screen.TopBar!.Topmost, "maximized menu independent from desktop auto-hide");
        Configure(new() { AllowInFullscreen = true });
        screen.Coverage(new(77, b, false, false));
        screen.Arrange(display);
        int mid = b.Left + b.Width / 2;
        var bar = screen.TopBar!;
        screen.Pointer(mid, b.Top, 100, false);
        Pump(250);
        Check(bar.Topmost && bar.IsHitTestVisible && !window.Topmost, "top reveals menu alone");
        bar.Center.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Pump(230);
        Check(bar.Panel?.IsVisible == true && !window.Topmost, "control center remains attached to top bar");
        bar.Panel!.Close();
        window.CollapsePanels();
        screen.Pointer(mid, b.Top + b.Height / 2, Environment.TickCount64 + 2000, false);
        Pump(250);
        Check(!bar.Topmost && !window.Topmost, "both overlays retreat");
        screen.Pointer(mid, b.Bottom - 1, Environment.TickCount64 + 3000, false);
        Pump(230);
        Check(!bar.Topmost && window.Topmost, "bottom reveals dock alone");
        screen.Coverage(default);
        foreach (var mode in Enum.GetValues<MenuHiding>())
        {
            Configure(new() { MenuHide = mode });
            Check(bar.Topmost == (mode is MenuHiding.Never or MenuHiding.FullScreen), "desktop menu " + mode);
            screen.Coverage(new(77, b, false, false));
            Check(!bar.Topmost && !window.Topmost && !screen.WatchEdges, "fullscreen overrides menu " + mode);
            Configure(new() { MenuHide = mode, AllowInFullscreen = true });
            Check(bar.Topmost == (mode is MenuHiding.Never or MenuHiding.Desktop), "full menu " + mode);
            screen.Coverage(default);
        }
        Configure(new() { AutoHideDock = true });
        screen.Pointer(mid, b.Top + b.Height / 2, Environment.TickCount64 + 4000, false);
        Pump(200);
        Check(!window.Topmost && bar.Topmost && screen.WatchEdges, "desktop independent dock hiding");
        screen.Pointer(mid, b.Bottom - 1, Environment.TickCount64 + 4400, false);
        Pump(230);
        Check(window.Topmost && bar.Topmost && Display.All().First().Work == display.Work, "desktop reveal without reservation");
    }
}
