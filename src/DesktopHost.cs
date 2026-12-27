using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Threading;

namespace IDock;

internal sealed partial class DesktopHost : IDisposable
{
    private readonly PreferencesStore? store;
    private readonly bool reduced;
    private readonly NativeWindows windows = new();
    private readonly List<ScreenDock> screens = [];
    private Display[] layoutDisplays = [];
    private readonly DispatcherTimer tick = new() { Interval = TimeSpan.FromSeconds(1) };
    private readonly DispatcherTimer save = new() { Interval = TimeSpan.FromMilliseconds(350) };
    private readonly DispatcherTimer layout = new() { Interval = TimeSpan.FromMilliseconds(45) };
    private readonly DispatcherTimer releaseMenu = new() { Interval = TimeSpan.FromMilliseconds(160) };
    private readonly DispatcherTimer events = new(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(16) };
    private readonly DispatcherTimer coverage = new(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(65) };
    private readonly DispatcherTimer pointer = new(DispatcherPriority.Input) { Interval = TimeSpan.FromMilliseconds(22) };
    private DesktopEvents? watcher;
    private LiveGlass? glass;
    private long nextScan;
    private long nextNetwork;
    private bool readingNetwork;
    private bool again;
    private TaskbarGuard? guard;
    private StartKey? startKey;
    private AppTray? appTray;
    internal UpdateSession Updates { get; } = new();
    private readonly LoginStartup? loginStartup;
    internal LoginStartup.State StartupState { get; private set; } = new(false,false,"预览模式不更改启动项");

    internal void RefreshStartup(bool? enable=null)
    {
        if (disposed || loginStartup==null) return;
        StartupState=enable.HasValue ? loginStartup.Set(enable.Value) : loginStartup.Read();
        foreach (var screen in screens) screen.Dock.RefreshStartup();
    }
    internal TrayService? Notifications { get; private set; }
    internal Func<SessionAction,Task<bool>> SessionCommand { get; }
    private WindowTarget? windowTarget;
    private bool preparing;
    private bool reservationFailed;
    private bool disposed, scanning, dirty;
    private string? warning;
    private const int Rescue = 0x1D0C;
    private nint hotKey;
    public bool Preview { get; }
    internal WindowsPin[] Imports { get; private set; } = [];
    public DesktopPreferences Preferences { get; private set; }
    public bool Replacing => preparing || guard != null;
    public string Message => warning ?? (Preview ? "预览模式，不接管任务栏，也不保存修改。" :
        Replacing ? "按 Ctrl+Alt+Shift+D 恢复系统任务栏。退出 iDock 也会恢复。" :
        "仅本次运行生效。替换后可按 Ctrl+Alt+Shift+D 恢复。");

    [DllImport("user32", SetLastError = true)] private static extern bool RegisterHotKey(nint hwnd, int id, uint modifiers, uint vk);
    [DllImport("user32")] private static extern bool UnregisterHotKey(nint hwnd, int id);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern uint RegisterWindowMessage(string message);
    private readonly uint taskbarCreated = RegisterWindowMessage("TaskbarCreated");

    public DesktopHost(bool reduced, bool preview,PreferencesStore? preferencesStore=null,
        Func<SessionAction,Task<bool>>? sessionCommand=null)
    {
        this.reduced = reduced;
        Preview = preview;
        if (!preview) loginStartup=LoginStartup.ForUser();
        SessionCommand=sessionCommand??SessionCommands.Execute;
        store = preview ? null : preferencesStore??PreferencesStore.User();
        Preferences = store?.Load() ?? new();
        if (store?.ReadOnly == true) warning = "设置文件无法读取，已保留原件。修改只在本次运行有效。";
        layout.Tick += (_, _) => { layout.Stop(); Arrange(); };
        releaseMenu.Tick += (_,_) =>
        {
            releaseMenu.Stop();
            if (!disposed && !Preferences.TopBar) guard?.Pulse(false);
        };
        save.Tick += (_, _) => Flush();
        tick.Tick += (_, _) => Tick();
        events.Tick += (_, _) => { events.Stop(); Scan(); };
        coverage.Tick += (_, _) => { coverage.Stop(); CheckCoverage(); };
        pointer.Tick += (_, _) =>
        {
            if (Switching) return;
            if (!EdgeBehavior.GetCursorPos(out var p)) return;
            long now=Environment.TickCount64;
            bool pressed=EdgeBehavior.PointerPressed();
            foreach (var screen in screens) screen.Pointer(p.X, p.Y, now, screen.Dock.Interacting, pressed);
            if (Preferences.StageManager) StagePointer(p,now,pressed);
        };
    }

    public void Start(bool replace)
    {
        var displays = Display.All();
        if (displays.Length == 0) { Exit(); return; }
        glass = new LiveGlass();
        screens.Add(new ScreenDock(this, displays[0], reduced));
        Application.Current.MainWindow = screens[0].Dock;
        SystemParameters.StaticPropertyChanged += OnSystemChange;
        watcher = new DesktopEvents(RequestScan, hwnd => guard?.OnShow(hwnd), resize: () =>
        {
            if (!disposed && !coverage.IsEnabled) coverage.Start();
        }, move: () => glass?.FollowMotion());
        if (replace && !Preview) ToggleReplacement();
        else { Configure(); layout.Stop(); Arrange(); }
        tick.Start();
        CheckCoverage();
        // Enter WPF's dispatcher before starting async scans. This also works
        // for hosts which call Start before their first dispatcher frame.
        screens[0].Dock.Dispatcher.BeginInvoke(DispatcherPriority.ContextIdle,() =>
        {
            if (disposed) return;
            Tick();
            LoadWindowsPins();
        });
    }

    internal void RegisterIcon()
    {
        if (!disposed && !Preview) appTray??=new AppTray(this,screens[0].Dock,taskbarCreated);
    }

    internal DockWindow PointerDock()
    {
        if (EdgeBehavior.GetCursorPos(out var p))
            foreach (var screen in screens)
            {
                var b=screen.Monitor.Bounds;
                if (p.X>=b.Left && p.X<b.Right && p.Y>=b.Top && p.Y<b.Bottom) return screen.Dock;
            }
        return screens[0].Dock;
    }

    private async void LoadWindowsPins()
    {
        WindowsPin[] imported;
        try { imported = await Task.Run(WindowsPins.Read); }
        catch (Exception e) when (e is InvalidOperationException or Win32Exception or COMException or System.IO.IOException)
        {
            Timing.Mark("pin-scan-failed");
            return;
        }
        if (disposed) return;
        Imports = imported;
        Preferences = Preferences with
        {
            Pins = WindowsPins.Merge(Preferences.Pins,Preferences.KnownWindowsPins,imported),
            KnownWindowsPins = imported.Select(p=>p.Id).ToArray()
        };
        // Read-only until a real preference change. Leave open settings and
        // other overlays alone when the shell finishes loading its icons.
        foreach (var screen in screens) screen.Dock.ImportPins(Preferences);
    }

    private void OnSystemChange(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName is nameof(SystemParameters.HighContrast) or nameof(SystemParameters.ClientAreaAnimation))
            Configure();
    }

    public void Change(DesktopPreferences value)
    {
        if (disposed) return;
        bool slider = Preferences != value && Preferences with
        {
            IconSize=value.IconSize, Spacing=value.Spacing, Refraction=value.Refraction,
            Roundness=value.Roundness, Response=value.Response, Zoom=value.Zoom
        } == value;
        if (Preferences.TopBar!=value.TopBar && guard!=null)
        {
            // Keep the desktop inset until the 125 ms retreat has finished.
            // A reversal cancels the release instead of reflowing Explorer twice.
            releaseMenu.Stop();
            if (!value.TopBar && !screens[0].Dock.Dock.ReducedMotion) releaseMenu.Start();
            else guard.Pulse(value.TopBar);
        }
        Preferences = value;
        dirty = true;
        if (slider)
        {
            bool dragging = screens.Any(s => s.Dock.DraggingSlider);
            foreach (var screen in screens) screen.Dock.AdjustSliders(value,dragging);
        }
        else Configure();
        save.Stop();
        save.Start();
    }

    private void Flush()
    {
        save.Stop();
        if (!dirty) return;
        dirty = false;
        if (store != null && !store.Save(Preferences))
        {
            warning = "设置未保存，已有文件保持不变。";
            if (!disposed) Configure();
        }
    }

    private void Configure()
    {
        if (disposed) return;
        EndSwitch();
        HideStage();
        foreach (var screen in screens) screen.Configure();
        UpdatePointer();
        Schedule();
    }

    private void Schedule()
    {
        if (!disposed && !layout.IsEnabled) layout.Start();
    }

    private void Arrange()
    {
        var displays = Display.All();
        if (displays.Length == 0 || disposed || screens.Count == 0) return;
        if (Replacing && (screens.Count != displays.Length ||
            !screens.Select(x=>x.Monitor.Device).ToHashSet().SetEquals(displays.Select(d=>d.Device))))
        {
            StopReplacement("显示器已变化，已恢复系统任务栏。");
        }
        if (!displays.SequenceEqual(layoutDisplays)) { EndSwitch(); HideStage(); }
        layoutDisplays=displays;
        for (int i = 0; i < screens.Count; i++) screens[i].Arrange(displays[i]);
    }

    private void Tick()
    {
        if (disposed) return;
        foreach (var screen in screens) screen.TopBar?.UpdatePower();
        if (guard != null && !guard.Pulse()) StopReplacement("任务栏守护进程已停止，已请求恢复 Windows 任务栏。");
        if (Environment.TickCount64 >= nextScan && !scanning) Scan();
        else CheckCoverage();
        if (Preferences.TopBar && !readingNetwork && Environment.TickCount64>=nextNetwork) ReadNetwork();
    }

    private async void ReadNetwork()
    {
        readingNetwork=true;
        bool? online=null;
        try { online=await Task.Run(System.Net.NetworkInformation.NetworkInterface.GetIsNetworkAvailable); }
        catch (System.Net.NetworkInformation.NetworkInformationException) { }
        finally
        {
            readingNetwork=false;
            nextNetwork=Environment.TickCount64+15000;
        }
        if (!disposed) foreach (var screen in screens) screen.TopBar?.NetworkStatus(online);
    }

    private void CheckCoverage()
    {
        if (disposed) return;
        // Some shells reset work areas without broadcasting WM_SETTINGCHANGE.
        // Check on coalesced foreground/resize events, never release on focus.
        if (guard!=null && Preferences.TopBar && screens.Any(s=>s.Monitor.MissingMenuInset()) &&
            !guard.Pulse()) StopReplacement("任务栏守护进程已停止，已暂停顶部菜单栏并恢复 Windows 任务栏。");
        var front = NativeWindows.Front();
        if (front.Own) return;
        if (front.Handle!=0) history.Touch(front.Handle);
        if (screens.Count == 1) screens[0].Coverage(front);
        else
        {
            var local = NativeWindows.LocalFronts(screens.Select(s=>s.Monitor).ToArray());
            if (local == null) return;
            var activeMonitor=front.Handle==0 ? 0 : WindowTarget.MonitorFromWindow(front.Handle,0);
            for (int i=0;i<screens.Count;i++)
            {
                var selected=activeMonitor==screens[i].Monitor.Handle || EdgeBehavior.Covers(front,screens[i].Monitor,true)
                    ? front : local[i];
                // A system flyout may have no usable monitor. Preserve the
                // focus-gap signal even when falling back to local z-order.
                if (front.Transient && front.Handle==0) selected=selected with { Transient=true };
                screens[i].Coverage(selected);
            }
        }
        bool full=screens.Any(s=>s.Fullscreen && (front.Transient || EdgeBehavior.Covers(front,s.Monitor)));
        if (full || (Switching && switchOrigin!=front.Handle && !front.Transient)) EndSwitch();
        foregroundFullscreen=full;
        if (stageScreen?.Fullscreen==true) HideStage();
        UpdatePointer();
    }

    private void UpdatePointer()
    {
        pointer.IsEnabled = !disposed && screens.Any(s => s.WatchEdges || Preferences.StageManager && !s.Fullscreen);
        UpdateBindings();
        if (startKey != null)
            startKey.PassThrough = screens.Any(s => s.SuppressOverlays)
                ? screens.Where(s => s.SuppressOverlays).Select(s => s.Monitor.Bounds).ToArray() : [];
    }

    private void RequestScan()
    {
        if (disposed) return;
        if (scanning) again = true;
        else if (!events.IsEnabled) events.Start();
    }

    private async void Scan()
    {
        if (scanning) return;
        scanning = true;
        CheckCoverage();
        nextScan = Environment.TickCount64 + 4000;
        try
        {
            var state = await Task.Run(windows.Snapshot);
            if (disposed) return;
            ApplySnapshot(state);
        }
        catch (Exception ex) when (ex is Win32Exception or InvalidOperationException or ArgumentException)
        { Timing.Mark("window-scan-failed"); }
        finally
        {
            scanning = false;
            if (again) { again = false; RequestScan(); }
        }
    }

    internal void ApplySnapshot(DesktopState state)
    {
        if (disposed || screens.Count==0) return;
        foreach (var screen in screens) screen.Update(state);
        history.Observe(screens[0].Dock.WindowItems(state),state.Foreground,state.ZOrder);
        RefreshGalleries();
        UpdateBindings();
    }

    private bool AcquireGuard()
    {
        var next = new TaskbarGuard();
        var dispatcher=screens[0].Dock.Dispatcher;
        next.Exited+=()=>dispatcher.BeginInvoke(() =>
        {
            if (!disposed && guard==next)
                StopReplacement("任务栏守护进程已停止，已暂停顶部菜单栏并恢复 Windows 任务栏。");
        });
        if (!next.Start(Preferences.TopBar)) { next.Dispose(); return false; }
        guard = next;
        return true;
    }

    public void ToggleReplacement()
    {
        if (Preview || disposed) return;
        if (Replacing) { StopReplacement(); return; }
        warning = null;
        var displays = Display.All();
        nint hwnd = new WindowInteropHelper(screens[0].Dock).Handle;
        if (displays.Length == 0 || !RegisterHotKey(hwnd, Rescue, 0x4007, 0x44))
        {
            Fail("无法注册恢复快捷键 Ctrl+Alt+Shift+D，系统任务栏保持原状。");
            return;
        }
        hotKey = hwnd;
        // The guardian reserves only the menu strip after takeover succeeds.
        reservationFailed=false;
        preparing = true;
        for (int i = 0; i < displays.Length; i++)
        {
            if (i > 0) screens.Add(new ScreenDock(this, displays[i], reduced));
        }
        Configure();
        Arrange();
        if (!preparing) return;
        preparing = false;
        if (!AcquireGuard())
        {
            Fail("未能安全接管 Explorer 任务栏。请检查任务栏是否可见，或是否已有其他替换程序。");
            return;
        }
        Notifications=new TrayService(guard!.Bars.Single(t=>t.Primary),taskbarCreated);
        Notifications.Changed+=RequestScan;
        windowTarget = new WindowTarget(screens[0].Dock,hwnd =>
        {
            if (disposed || WindowTarget.GetWindowThreadProcessId(hwnd,out int pid)==0 || pid==Environment.ProcessId) return null;
            nint monitor = WindowTarget.MonitorFromWindow(hwnd,2);
            var screen = screens.FirstOrDefault(s=>s.Monitor.Handle==monitor);
            return screen?.Dock.IconBounds(hwnd,pid,screen.Monitor);
        });
        startKey=new StartKey(ToggleStart,() =>
        {
            warning="快捷键不可用，仍可从 Dock 打开开始菜单和任务视图。";
            Configure();
        },Switch);
        UpdatePointer();
        Timing.Mark("desktop-ready");
    }

    internal void ToggleStart()
    {
        if (disposed || screens.Count==0) return;
        foreach (var screen in screens)
        {
            if (screen.TopBar?.Panel is { ShowingStart:true } panel) { panel.ExitPanel(); return; }
            if (screen.Dock.CloseStart()) return;
        }
        PointerDock().ShowStart();
    }

    private void Fail(string error)
    {
        StopReplacement(error);
        screens[0].Dock.OpenSettings();
    }

    private void StopReplacement(string? reason = null)
    {
        EndSwitch();
        HideStage();
        releaseMenu.Stop();
        if (reason!=null) Timing.Mark("release-reason-"+reason);
        Timing.Mark("release-start");
        startKey?.Dispose();
        startKey=null;
        windowTarget?.Dispose();
        windowTarget=null;
        if (Notifications!=null) Notifications.Changed-=RequestScan;
        Notifications?.Dispose();
        Notifications=null;
        preparing = false;
        warning = reason;
        reservationFailed=reason!=null;
        if (hotKey != 0) UnregisterHotKey(hotKey, Rescue);
        hotKey = 0;
        guard?.Dispose();
        guard = null;
        Timing.Mark("release-trays");
        while (screens.Count > 1)
        {
            screens[^1].Dispose();
            screens.RemoveAt(screens.Count - 1);
        }
        Configure();
        Timing.Mark("release-end");
    }

    public void Exit()
    {
        if (disposed) return;
        Dispose();
        Application.Current.Shutdown();
    }

    public void Dispose()
    {
        if (disposed) return;
        disposed = true;
        Updates.Dispose();
        appTray?.Dispose();
        glass?.Dispose();
        watcher?.Dispose();
        events.Stop();
        coverage.Stop();
        pointer.Stop();
        SystemParameters.StaticPropertyChanged -= OnSystemChange;
        tick.Stop();
        layout.Stop();
        StopReplacement();
        foreach (var screen in screens) screen.Dispose();
        screens.Clear();
        Flush();
    }

    internal sealed class ScreenDock : IDisposable
    {
        private readonly DesktopHost host;
        internal Display Monitor;
        internal readonly DockWindow Dock;
        private readonly HwndSource source;
        private MenuBar? bar;
        private MenuBar? retiring;
        private bool closing, exposed, menuExposed;
        public bool Covered { get; private set; }
        internal bool Fullscreen { get; private set; }
        internal bool SuppressOverlays => Fullscreen && !host.Preferences.AllowInFullscreen;
        private bool HideDock => Covered || host.Preferences.AutoHideDock;
        private bool HideMenu => bar != null && (Covered && !Fullscreen
            ? host.Preferences.HideMenuOnMaximize || (!Replacing && !host.Preview)
            : SuppressOverlays || EdgeBehavior.HideMenu(host.Preferences.MenuHide, Fullscreen));
        internal bool WatchEdges => !SuppressOverlays && (HideDock || HideMenu);
        internal MenuBar? TopBar => bar;
        private long leaveAfter, menuLeaveAfter;
        private EdgeIntent dockIntent, menuIntent;
        private Foreground lastExternal;
        private DockEdge Edge => host.Preferences.Edge;
        private PixelRect Available => Fullscreen || Replacing ? Monitor.Bounds : Monitor.Work;
        private GlassPanel.Scene? glassScene;
        private int? anchor;
        [StructLayout(LayoutKind.Sequential)]
        private struct WindowPos
        {
            public nint Handle, After;
            public int X, Y, Width, Height;
            public uint Flags;
        }
        private bool Replacing => host.preparing || host.guard != null;

        public ScreenDock(DesktopHost host, Display display, bool reduced)
        {
            this.host = host;
            Monitor = display;
            Dock = new DockWindow(false, reduced, ProgramsCatalog.Load, host);
            Dock.Screen=display;
            Dock.ShowPanelRequested += RevealDock;
            Dock.WindowActivatedFromDock += ReturnToApplication;
            Dock.SizeChanged += (_, _) => { if (!Dock.Adjusting || anchor == null) host.Schedule(); };
            Dock.OpticsChanged += UpdateOptics;
            Dock.Closed += (_, _) => { if (!closing) host.Exit(); };
            Dock.Show();
            source = (HwndSource)PresentationSource.FromVisual(Dock);
            source.AddHook(Message);
        }

        private nint Message(nint hwnd, int msg, nint w, nint l, ref bool handled)
        {
            if (closing || host.disposed) return 0;
            if (msg==0x0021 && ((l.ToInt64()>>16)&0xffff)==0x0201)
                Dock.BeforeMouseActivation(NativeWindows.ForegroundHandle);
            // Anchor the new window rectangle in the same native transaction as
            // SizeToContent, before WPF paints a panel at the previous origin.
            if (msg == 0x0046 && l != 0 && anchor is int edge)
            {
                var pos = Marshal.PtrToStructure<WindowPos>(l);
                if ((pos.Flags & 1) == 0 && pos.Width > 0 && pos.Height > 0)
                {
                    (pos.X, pos.Y) = Edge.Place(Available, edge, pos.Width, pos.Height, Monitor.Scale);
                    pos.Flags &= ~2u;
                    Marshal.StructureToPtr(pos, l, false);
                }
            }
            if (msg == 0x0312 && w == Rescue)
            {
                handled = true;
                Dock.Dispatcher.BeginInvoke(() => { if (host.Replacing) host.StopReplacement(); });
            }
            if (msg is 0x007E or 0x001A or 0x02E0) host.Schedule();
            if (msg is 0x007E or 0x031E || (msg==0x0218 && w is 6 or 7 or 18))
            {
                host.glass?.RefreshDisplay();
                host.Schedule();
            }
            if (msg == 0x001A && host.Preferences is { Finish: Finish.Clear, Tone: PanelTone.System } &&
                l != 0 && Marshal.PtrToStringUni(l) == "ImmersiveColorSet")
                Dock.Dispatcher.BeginInvoke(() => { if (!closing) Configure(); });
            if (host.taskbarCreated != 0 && msg == host.taskbarCreated && this == host.screens.FirstOrDefault())
                Dock.Dispatcher.BeginInvoke(() =>
                {
                    // The new notification area also announces TaskbarCreated.
                    if (!host.disposed && host.Replacing && host.Notifications?.ShellIntact!=true)
                        host.StopReplacement("Explorer 已重启，已退出替换模式。");
                });
            return 0;
        }

        public void Configure()
        {
            Dock.DismissPreview();
            // An edge change swaps the axes. A Y coordinate from the old
            // edge used as X can move a secondary HWND onto another monitor
            // during the first SizeToContent pass and force a DPI change.
            bool changedEdge=arrangedEdge.HasValue && arrangedEdge!=Edge;
            dockIntent=menuIntent=default;
            if (changedEdge) anchor=null;
            Dock.Apply(host.Preferences);
            Covered = EdgeBehavior.Covers(lastExternal, Monitor, true);
            Fullscreen = EdgeBehavior.Covers(lastExternal, Monitor);
            bool entering=host.guard!=null && bar==null && host.Preferences.TopBar;
            bool reversing=entering && retiring!=null;
            if (host.Preferences.TopBar && !host.reservationFailed)
            {
                if (reversing)
                {
                    bar=retiring;
                    retiring=null;
                }
                if (bar == null)
                {
                    bar = new MenuBar(Dock, host);
                    bar.Closed += (sender, _) =>
                    {
                        if (sender==retiring) retiring=null;
                        if (sender == bar && !closing)
                        {
                            bar = null;
                            host.Change(host.Preferences with { TopBar = false });
                        }
                    };
                    bar.Show();
                }
                bar.Apply(host.Preferences.Finish);
            }
            else
            {
                var old = bar;
                bar = null;
                if (old!=null)
                {
                    if (host.guard!=null && !Dock.Dock.ReducedMotion)
                    {
                        retiring=old;
                        old.Reveal(false,true,() =>
                        {
                            if (retiring==old) old.Close();
                        });
                    }
                    else old.Close();
                }
            }
            if (HideDock && Dock.Interacting) exposed = true;
            if (!HideDock) exposed = false;
            if (!HideMenu) menuExposed = false;
            SetVisibility(reversing);
            if (changedEdge) Arrange(Monitor);
            if (entering && !reversing && !HideMenu && bar!=null && !Dock.Dock.ReducedMotion)
            {
                bar.Opacity=0;
                bar.Reveal(true,true);
            }
        }

        private DockEdge? arrangedEdge;
        public void Arrange(Display screen)
        {
            if (Monitor!=screen) Dock.DismissPreview();
            Dock.Screen=screen;
            arrangedEdge=Edge;
            Monitor = screen;
            var area = Available;
            double scale = screen.Scale;
            int x = area.Left;
            Dock.MaxWidth = Math.Max(1, Math.Floor(area.Width / scale));
            Dock.MaxHeight = Math.Max(1, Math.Floor(area.Height / scale));
            Dock.StabilizeLayout();
            int menuHeight = bar == null ? 0 : AppBars.MenuHeight(screen);
            Dock.LimitStrip(Edge.IsSide() ? Math.Max(1,area.Height-2*menuHeight)/scale : area.Width/scale);
            if (bar != null) Display.Move(bar, x, area.Top, area.Width, menuHeight);
            int edge = Edge.Boundary(area) + (Edge == DockEdge.Top && (!HideMenu || menuExposed || HideDock) ? menuHeight : 0);
            anchor = edge;
            if (Display.GetWindowRect(source.Handle, out var rect))
            {
                var point = Edge.Place(area, edge, rect.Width, rect.Height, scale);
                Display.Move(Dock, point.X, point.Y);
            }
            Dock.ArrangeSettings(area with { Top=area.Top+menuHeight },scale,edge);
            UpdateOptics(Dock.VisibleRefraction);
            Dock.Picker.QueueLens();
            Dock.Settings.QueueLens();
            bar?.Bar.QueueLens();
        }

        private void UpdateOptics(double refraction)
        {
            var context = new GlassPanel.Scene(refraction, !Dock.Dock.ReducedMotion, host.glass);
            if (glassScene != context)
            {
                Dock.Resources["GlassScene"] = glassScene = context;
                Dock.UpdatePopupOptics(context);
            }
            if (bar != null && !Equals(bar.Resources["GlassScene"], context))
            {
                bar.Resources["GlassScene"] = context;
                if (bar.Panel != null) bar.Panel.Resources["GlassScene"] = context;
                if (bar.OpenMenu?.IsOpen==true) bar.OpenMenu.Resources["GlassScene"]=context;
            }
        }

        public void Update(DesktopState snapshot)
        {
            Dock.UpdateApps(snapshot);
            bar?.Update(snapshot.ForDisplay(Monitor.Handle));
        }

        public void Coverage(Foreground front)
        {
            if (Fullscreen && front.Transient && NativeWindows.StillFullscreen(lastExternal.Handle,Monitor)) return;
            lastExternal = front;
            bool now = EdgeBehavior.Covers(front, Monitor, true);
            bool fullscreen = EdgeBehavior.Covers(front, Monitor);
            if (now == Covered && fullscreen == Fullscreen)
            {
                // Explorer may reorder our layered window while restoring an
                // application. Repair only a visible Dock whose native state
                // disagrees with WPF; never raise a covered, hidden Dock.
                if (!HideDock && Dock.IsHitTestVisible && Dock.Topmost && !Display.IsTopmost(source.Handle))
                {
                    Display.RaiseOverlay(source.Handle);
                    Timing.Mark("dock-reassert",Monitor.Handle);
                }
                return;
            }
            Covered = now;
            Fullscreen = fullscreen;
            dockIntent=menuIntent=default;
            waitForEdgeExit=false;
            exposed = false;
            menuExposed = false;
            anchor = null;
            if (now && !SuppressOverlays) Dock.CollapsePanels();
            SetVisibility(host.glass!=null);
            host.Schedule();
            Timing.Mark(fullscreen ? "overlay-hide" : now ? "overlay-maximize" : "overlay-exit", Monitor.Handle);
        }

        public void Pointer(int x, int y, long now, bool interacting, bool pressed=false)
        {
            if (!WatchEdges) return;
            bool Reveal(ref EdgeIntent intent, DockEdge edge, bool shown) =>
                intent.Reveal(edge, Monitor, Available, host.layoutDisplays, x, y, now, Covered && !Fullscreen, pressed, shown);
            if (HideMenu && bar != null)
            {
                bool atTop = Reveal(ref menuIntent,DockEdge.Top,menuExposed);
                bool together = Edge == DockEdge.Top && exposed && interacting;
                if (atTop || together || (menuExposed && bar.Interacting)) menuLeaveAfter = now + 360;
                bool reveal = atTop || together || (menuExposed && now < menuLeaveAfter);
                if (menuExposed != reveal)
                {
                    menuExposed = reveal;
                    bar.Reveal(reveal, !Dock.Dock.ReducedMotion);
                    if (Edge == DockEdge.Top && !HideDock) host.Schedule();
                }
            }
            if (!HideDock) return;
            bool near = Reveal(ref dockIntent,Edge,exposed || waitForEdgeExit);
            if (waitForEdgeExit)
            {
                if (near) return;
                waitForEdgeExit=false;
            }
            if (near || (exposed && interacting)) leaveAfter = now + 480;
            bool visible = near || (exposed && now < leaveAfter);
            if (visible == exposed) return;
            exposed = visible;
            Dock.Overlay(visible, true, true);
            Timing.Mark(visible ? "overlay-open" : "overlay-close", Monitor.Handle);
        }

        private bool waitForEdgeExit;
        internal void ReturnToApplication()
        {
            // An activated game can already cover this monitor. In that
            // case coverage does not change and hover would hold the Dock
            // over the game until the cursor moves away.
            if (closing || !HideDock || !exposed) return;
            exposed=false;
            leaveAfter=0;
            waitForEdgeExit=EdgeBehavior.GetCursorPos(out var p) &&
                (Edge.Near(Available,p.X,p.Y,Monitor.Px(6)) || Edge.Near(Monitor.Bounds,p.X,p.Y,Monitor.Px(6)));
            Dock.Overlay(false,true,true);
        }

        private void RevealDock()
        {
            if (SuppressOverlays) return;
            waitForEdgeExit=false;
            if (!HideDock || exposed) return;
            exposed = true;
            leaveAfter = Environment.TickCount64 + 480;
            Dock.Overlay(true, true, true);
        }

        private void SetVisibility(bool animate=false)
        {
            // Fullscreen takes precedence over pending reveals, open panels and
            // menu policy. Finish immediately even during a slide on this screen.
            Dock.IsEnabled = !SuppressOverlays;
            if (bar != null) bar.IsEnabled = !SuppressOverlays;
            if (SuppressOverlays)
            {
                exposed = menuExposed = waitForEdgeExit = false;
                Dock.DismissForFullscreen();
                retiring?.Close();
                animate = false;
            }
            bool show = !HideDock || exposed;
            Dock.Overlay(show, true, animate && Dock.IsHitTestVisible!=show);
            // The menu owner can change maximized coverage during a tray handoff.
            if (!SuppressOverlays && HideMenu && bar?.Panel?.TrayContextOpen==true) menuExposed=true;
            bool showMenu = !HideMenu || menuExposed;
            bar?.Reveal(showMenu, animate && !Dock.Dock.ReducedMotion && bar.IsHitTestVisible!=showMenu);
        }

        public void Dispose()
        {
            closing = true;
            Dock.ShowPanelRequested -= RevealDock;
            Dock.WindowActivatedFromDock -= ReturnToApplication;
            if (!source.IsDisposed) source.RemoveHook(Message);
            bar?.Close();
            retiring?.Close();
            if (Dock.IsVisible) Dock.Close();
        }
    }
}
