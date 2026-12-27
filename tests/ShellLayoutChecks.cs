using IDock;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;
using static SurfaceChecks;

internal static class ShellLayoutChecks
{
    [System.Runtime.InteropServices.DllImport("user32")] private static extern int GetWindowRgnBox(nint hwnd,out PixelRect region);
    [System.Runtime.InteropServices.DllImport("user32",EntryPoint="GetWindowLongW")] private static extern int WindowStyle(nint hwnd,int index);
    [System.Runtime.InteropServices.DllImport("user32")] private static extern bool GetLayeredWindowAttributes(nint hwnd,out uint key,out byte alpha,out uint flags);
    private static (bool Layered,uint Key,byte Alpha,uint Flags) Layer(Tray bar)
    {
        if ((WindowStyle(bar.Handle,-20)&0x80000)==0) return default;
        if (!GetLayeredWindowAttributes(bar.Handle,out var key,out var alpha,out var flags))
            throw new Exception("Unreadable taskbar transparency");
        return (true,(flags&1)!=0?key:0,(flags&2)!=0?alpha:(byte)0,flags);
    }
    [System.Runtime.InteropServices.DllImport("user32")] private static extern bool ShowWindowAsync(nint hwnd,int command);
    [System.Runtime.InteropServices.DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(nint hwnd,int attribute,out PixelRect box,int size);
    private sealed class VisibilityProbe(Tray[] bars) : IDisposable
    {
        private readonly ExplorerTrays shell=new();
        private volatile bool stop;
        private Thread? thread;
        private readonly int[] exposed=new int[bars.Length],peak=new int[bars.Length];
        private readonly double[] milliseconds=new double[bars.Length];
        private int samples,unprotected;
        internal void Start()
        {
            thread=new Thread(()=>
            {
                var watch=System.Diagnostics.Stopwatch.StartNew();
                double previous=0;
                var screens=Display.All();
                while(!stop)
                {
                    double now=watch.Elapsed.TotalMilliseconds;
                    samples++;
                    for(int i=0;i<bars.Length;i++)
                    {
                        var t=bars[i];
                        bool clear=TaskbarOpacity.Transparent(t);
                        if (!clear) unprotected++;
                        if (!shell.Shown(t) || !Display.GetWindowRect(t.Handle,out var r)) continue;
                        if (exposed[i]==0) Console.WriteLine($"First exposure primary={t.Primary} at={now:F1}ms sample={samples} y={r.Top}");
                        exposed[i]++;
                        milliseconds[i]+=now-previous;
                        int kind=GetWindowRgnBox(t.Handle,out var clip);
                        if (kind==1) continue;
                        if (kind>1) r=new(r.Left+clip.Left,r.Top+clip.Top,r.Left+clip.Right,r.Top+clip.Bottom);
                        foreach(var s in screens)
                            if (r.Right>s.Bounds.Left && r.Left<s.Bounds.Right)
                                peak[i]=Math.Max(peak[i],Math.Min(r.Bottom,s.Bounds.Bottom)-Math.Max(r.Top,s.Bounds.Top));
                    }
                    previous=now;
                    Thread.Sleep(2);
                }
            }) {IsBackground=true};
            thread.Start();
        }
        public void Dispose()
        {
            if (thread==null) return;
            stop=true;
            thread.Join();
            thread=null;
            Console.WriteLine($"alpha gaps={unprotected}/{samples*bars.Length}");
            for(int i=0;i<bars.Length;i++)
                Console.WriteLine($"primary={bars[i].Primary} visible={exposed[i]}/{samples} approxMs={milliseconds[i]:F1} rawHeightPx={peak[i]}");
        }
        public bool Exposed=>exposed.Any(x=>x!=0);
        public bool LostProtection=>unprotected!=0;
    }
    [System.Runtime.InteropServices.DllImport("user32")] private static extern bool SetForegroundWindow(nint hwnd);
    [System.Runtime.InteropServices.DllImport("user32")] private static extern bool IsZoomed(nint hwnd);
    [System.Runtime.InteropServices.DllImport("user32",EntryPoint="FindWindowW",CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
    private static extern nint FindWindow(string? type,string name);
    [System.Runtime.InteropServices.DllImport("user32",EntryPoint="SystemParametersInfoW")]
    private static extern bool SetArea(uint code,uint param,ref PixelRect area,uint flags);
    [System.Runtime.InteropServices.DllImport("user32",EntryPoint="SendMessageTimeoutW")]
    private static extern nint Notify(nint hwnd,uint message,nint w,nint l,uint flags,uint timeout,out nint result);

    private static void ResetWorkArea()
    {
        var listener=FindWindow(null,"iDock work area");
        if (listener==0 || WindowTarget.GetWindowThreadProcessId(listener,out int pid)==0)
            throw new Exception("Missing guard listener");
        using var guard=System.Diagnostics.Process.GetProcessById(pid);
        if (guard.MainModule?.FileName!=Environment.ProcessPath || pid==Environment.ProcessId)
            throw new Exception("Unexpected work area listener");
        var screens=Display.All();
        foreach(var screen in screens)
        {
            var reset=screen.Work with {Top=screen.Bounds.Top};
            var timer=System.Diagnostics.Stopwatch.StartNew();
            if (!SetArea(0x2f,0,ref reset,0) || !screen.MissingMenuInset())
                throw new Exception("Could not simulate a shell reset");
            // The host UI is blocked here. The independent guard must repair
            // the top edge before returning, without waiting for a heartbeat.
            if (Notify(listener,0x001a,0x2f,0,0x22,500,out _)==0 || !Display.All().SequenceEqual(screens))
                throw new Exception("Work area remained wrong after WM_SETTINGCHANGE");
            Console.WriteLine($"PASS work area reset on {screen.Handle} repaired in {timer.Elapsed.TotalMilliseconds:F1}ms");
        }
    }

    // Simulate a shell component repeatedly clearing an owned inset. Count
    // transitions, not just the result after the final heartbeat.
    private static void RepeatedReset()
    {
        var listener=FindWindow(null,"iDock work area");
        if (listener==0 || WindowTarget.GetWindowThreadProcessId(listener,out int pid)==0)
            throw new Exception("Missing test guard");
        using var guard=System.Diagnostics.Process.GetProcessById(pid);
        if (guard.MainModule?.FileName!=Environment.ProcessPath || pid==Environment.ProcessId)
            throw new Exception("Unexpected work area listener");
        foreach (var screen in Display.All())
        {
            for(int i=0;i<90 && screen.MissingMenuInset();i++) Pump(50);
            if (screen.MissingMenuInset()) throw new Exception("Missing initial work area");
            int transitions=0;
            for(int i=0;i<10;i++)
            {
                var reset=screen.Work with { Top=screen.Bounds.Top };
                if (!screen.MissingMenuInset())
                {
                    if (!SetArea(0x2f,0,ref reset,0)) throw new Exception("Failed to reset work area");
                    transitions++;
                }
                if (Notify(listener,0x001a,0x2f,0,0x22,500,out _)==0) throw new Exception("Guard timed out");
                Pump(45);
            }
            for(int i=0;i<40 && screen.MissingMenuInset();i++) Pump(50);
            Pump(250);
            Console.WriteLine($"reset burst display={screen.Device} transitions={transitions} restored={!screen.MissingMenuInset()}");
            if (transitions is <1 or >2 || Display.All().Single(d=>d.Device==screen.Device).Work!=screen.Work)
                throw new Exception("Work area oscillated or did not recover");
        }
    }

    private static void SwitchAndMaximize(Dictionary<nint,Window> maximized)
    {
        var displays=Display.All();
        var anchors=maximized.ToDictionary(pair=>pair.Key,pair=>new System.Windows.Interop.WindowInteropHelper(pair.Value).Handle);
        var menus=Application.Current.Windows.OfType<MenuBar>().Select(w=>new System.Windows.Interop.WindowInteropHelper(w).Handle)
            .ToDictionary(h=>WindowTarget.MonitorFromWindow(h,0));
        int samples=0, switches=0;
        using var stop=new CancellationTokenSource();
        var watch=Task.Run(() =>
        {
            while (!stop.IsCancellationRequested)
            {
                var current=Display.All();
                if (current.Length!=displays.Length) throw new Exception("Display count changed");
                foreach (var screen in current)
                {
                    var expected=displays.Single(d=>d.Handle==screen.Handle);
                    if (screen.Work!=expected.Work || !Display.GetWindowRect(menus[screen.Handle],out var menu) ||
                        menu.Top!=screen.Bounds.Top || menu.Bottom!=expected.Work.Top ||
                        DwmGetWindowAttribute(anchors[screen.Handle],9,out var frame,16)!=0 || frame.Top!=expected.Work.Top)
                        throw new Exception($"Unstable menu, work area or maximized frame on {screen.Handle} at sample {samples}: {screen.Work}");
                }
                samples++;
                Thread.Sleep(5);
            }
        });
        try
        {
            using var peer=System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(Environment.ProcessPath!,"--latency-window")
                { UseShellExecute=false })!;
            try
            {
                for(int i=0;i<100 && peer.MainWindowHandle==0;i++) { Pump(30); peer.Refresh(); }
                var h=peer.MainWindowHandle;
                if (h==0) throw new Exception("Missing external fixture");
                void Focus(nint target)
                {
                    if (!SetForegroundWindow(target) && NativeWindows.ForegroundHandle!=target)
                        System.Windows.Automation.AutomationElement.FromHandle(target).SetFocus();
                    for(int i=0;i<20 && NativeWindows.ForegroundHandle!=target;i++) Pump(20);
                    if (NativeWindows.ForegroundHandle!=target)
                        throw new Exception($"Foreground switch {switches} failed: {NativeWindows.ForegroundHandle} expected {target}");
                    switches++;
                    Pump(110);
                }
                foreach (var screen in displays)
                {
                    Display.SetWindowPos(h,0,screen.Work.Left+120,screen.Work.Top+130,520,310,0x14);
                    Pump(200);
                    for(int i=0;i<5;i++)
                    {
                        Focus(h);
                        ShowWindowAsync(h,3);
                        Pump(340);
                        if (!IsZoomed(h) || DwmGetWindowAttribute(h,9,out var frame,16)!=0 ||
                            frame.Top!=screen.Work.Top || frame.Bottom!=screen.Work.Bottom)
                            throw new Exception("External maximized window missed work area");
                        Focus(anchors[screen.Handle]);
                        Focus(h);
                        ShowWindowAsync(h,9);
                        Pump(280);
                        if (IsZoomed(h)) throw new Exception("Restore failed");
                        Focus(anchors[screen.Handle]);
                    }
                }
            }
            finally { if (!peer.HasExited) peer.CloseMainWindow(); }
        }
        finally { stop.Cancel(); watch.GetAwaiter().GetResult(); }
        if (samples<100) throw new Exception("Insufficient stability samples");
        Console.WriteLine($"PASS {displays.Length*5} maximize/restore cycles, {switches} focus checks, {samples} samples per display");
    }
    public static void Run(bool stress=false,bool force=false,bool stability=false,bool burst=false)
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var before=Display.All();
        var original=new ExplorerTrays().Visible();
        if (!original.Any(t=>t.Primary)) throw new Exception("Requires a visible primary taskbar");
        var layers=original.Select(Layer).ToArray();
        var icons=DesktopGridChecks.Read();
        var maximized=new Dictionary<nint,Window>();
        foreach (var screen in before)
        {
            var sample=new Window { Width=340, Height=190, Title="iDock Work Area Test",ShowActivated=false };
            sample.Show();
            Display.Move(sample,screen.Bounds.Left+100,screen.Bounds.Top+110);
            sample.WindowState=WindowState.Maximized;
            maximized.Add(screen.Handle,sample);
        }
        Pump(400);
        var restore=maximized.ToDictionary(p=>p.Key,p=>p.Value.RestoreBounds);
        void CheckFrames(Display[] displays)
        {
            foreach(var d in displays)
            {
                var sample=maximized[d.Handle];
                var hwnd=new System.Windows.Interop.WindowInteropHelper(sample).Handle;
                if (sample.WindowState!=WindowState.Maximized || sample.RestoreBounds!=restore[d.Handle])
                    throw new Exception($"Restore bounds changed {restore[d.Handle]} -> {sample.RestoreBounds}");
                if (DwmGetWindowAttribute(hwnd,9,out var bounds,16)!=0 ||
                    Math.Abs(bounds.Top-d.Work.Top)>1 || Math.Abs(bounds.Bottom-d.Work.Bottom)>1)
                    throw new Exception($"Maximized frame {bounds} expected {d.Work}");
            }
        }
        CheckFrames(before);
        var file=System.IO.Path.GetFullPath($".artifacts/workarea-{Guid.NewGuid():N}.json");
        using(var host=new DesktopHost(false,false,new PreferencesStore(file)))
        {
            host.Start(true);
            void Settle(bool enabled)
            {
                bool Ready(Display d) => d.Work==d.Bounds with {Top=d.Bounds.Top+(enabled?AppBars.MenuHeight(d):0)};
                Pump(400);
                for(int i=0;i<45 && !Display.All().All(Ready);i++) Pump(50);
                var screens=Display.All();
                var shell=new ExplorerTrays();
                for(int i=0;i<=20;i++)
                {
                    var visible=shell.Visible();
                    if (visible.Length==0) break;
                    foreach(var t in visible)
                    {
                        Display.GetWindowRect(t.Handle,out var r);
                        var kind=GetWindowRgnBox(t.Handle,out var clip);
                        Console.WriteLine($"additional wait={i*40} primary={t.Primary} y={r.Top} clipKind={kind} height={clip.Height}");
                    }
                    Pump(40);
                }
                foreach(var s in screens)
                    Console.WriteLine($"topbar={enabled} display={s.Handle} top={s.Work.Top-s.Bounds.Top} bottom={s.Bounds.Bottom-s.Work.Bottom}");
                CheckFrames(screens);
                DesktopGridChecks.Check(screens,icons,enabled);
                if (!host.Replacing || !screens.All(Ready) || new ExplorerTrays().Visible().Length!=0 ||
                    app.Windows.OfType<MenuBar>().Count()!= (enabled ? screens.Length : 0))
                    throw new Exception($"Menu lifecycle or work area mismatch. replacing={host.Replacing} native={new ExplorerTrays().Visible().Length} menus={app.Windows.OfType<MenuBar>().Count()}");
                Console.WriteLine("PASS reservations and taskbars");
            }
            Settle(true);
            if (burst)
            {
                // Start the idle scenario after Explorer finishes its initial animation.
                var steady=Display.All();
                for(int i=0;i<100;i++)
                {
                    Pump(40);
                    if (!Display.All().SequenceEqual(steady)) throw new Exception("Idle work area changed before reset");
                    CheckFrames(steady);
                }
                Console.WriteLine("PASS static maximized windows throughout 100 idle samples");
                RepeatedReset();
                CheckFrames(Display.All());
            }
            if (stability)
            {
                SwitchAndMaximize(maximized);
                ResetWorkArea();
                CheckFrames(Display.All());
            }
            if (!original.All(TaskbarOpacity.Transparent)) throw new Exception("Missing zero alpha");
            if (force)
            {
                using var forced=new VisibilityProbe(original);
                forced.Start();
                for(int i=0;i<12;i++)
                {
                    foreach(var tray in original)
                    {
                        if (!new ExplorerTrays().Exists(tray) || !TaskbarOpacity.Transparent(tray))
                            throw new Exception("Unexpected Explorer or missing zero alpha");
                        if (!ShowWindowAsync(tray.Handle,8)) throw new Exception("Show request failed");
                    }
                    Pump(90);
                }
                // Verify alpha throughout the entire burst, including the
                // normal one-second watchdog recovery window.
                Pump(320);
                for(int i=0;i<20 && new ExplorerTrays().Visible().Length!=0;i++) Pump(50);
                forced.Dispose();
                if (forced.LostProtection) throw new Exception("Native taskbar could paint during a forced show");
                if (new ExplorerTrays().Visible().Length!=0) throw new Exception("Show flag not reset after burst");
                var recovered=Display.All();
                if (recovered.Length!=before.Length || recovered.Any(s=>s.Work!=s.Bounds with { Top=s.Bounds.Top+AppBars.MenuHeight(s) }))
                    throw new Exception("Menu reservation not restored after forced taskbar show");
                CheckFrames(recovered);
                Console.WriteLine($"PASS recovered menu and maximized frames on {recovered.Length} displays after forced show");
                Console.WriteLine("PASS forced shell show requests remained transparent");
            }
            using var probe=new VisibilityProbe(original);
            probe.Start();
            foreach(bool enabled in new[]{false,true,false,true})
            {
                host.Change(host.Preferences with {TopBar=enabled});
                Settle(enabled);
            }
            host.Change(host.Preferences with {TopBar=false});
            Pump(70);
            host.Change(host.Preferences with {TopBar=true});
            Settle(true);
            if (stress)
            {
                for(int i=0;i<36;i++)
                {
                    host.Change(host.Preferences with {TopBar=i%2!=0});
                    Pump(40+i%5*15);
                    if (i%6==5) Settle(true);
                }
                Console.WriteLine("PASS 36 rapid menu toggles");
            }
            Pump(600);
            probe.Dispose();
            if (probe.LostProtection) throw new Exception("Taskbar opacity restored too early");
            if (probe.Exposed) throw new Exception("Native taskbar surfaced during transition");
            Console.WriteLine("PASS continuous native visibility check");
        }
        for(int i=0;i<40 && (!Display.All().SequenceEqual(before) || !original.SequenceEqual(new ExplorerTrays().Visible()));i++) Pump(50);
        if (!Display.All().SequenceEqual(before) || !original.SequenceEqual(new ExplorerTrays().Visible()))
            throw new Exception("Did not restore the original work area");
        Pump(250);
        CheckFrames(before);
        DesktopGridChecks.Check(before,icons,false);
        if (!layers.SequenceEqual(original.Select(Layer)) || original.Any(t=>GetWindowRgnBox(t.Handle,out _)==1))
            throw new Exception("Native taskbar opacity, style or clipping not restored");
        Console.WriteLine("PASS original Explorer layer attributes restored");
        foreach(var sample in maximized.Values) sample.Close();
        Console.WriteLine("PASS restored original work areas and native shell");
    }

    internal static void Motion()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,true);
        host.Start(false);
        Pump(720);
        var bar=app.Windows.OfType<MenuBar>().Single();
        bar.Reveal(true,false);
        var wash=(Border)bar.Clock.Template.FindName("HoverWash",bar.Clock);
        var hit=(FrameworkElement)bar.Clock.Template.FindName("Hit",bar.Clock);
        Console.WriteLine($"start opacity={wash.Opacity} fade={ControlMotion.GetFade(wash)} hovered={bar.Clock.IsMouseOver}");
        ControlMotion.SetFade(wash,1);
        ControlMotion.SetSize(hit,.92);
        Pump(38);
        Console.WriteLine($"hover={wash.Opacity:F3} press={hit.RenderTransform.Value.M11:F3}");
        if (ControlMotion.Enabled(wash) && (wash.Opacity is <=0 or >=1 || hit.RenderTransform.Value.M11 is <=.92 or >=1))
            throw new Exception("No transition");
        double mid=wash.Opacity;
        ControlMotion.SetFade(wash,0);
        ControlMotion.SetSize(hit,1);
        if (Math.Abs(wash.Opacity-mid)>.04) throw new Exception("Hover reversal jumped");
        Pump(220);
        if (wash.Opacity!=0 || !hit.RenderTransform.Value.IsIdentity) throw new Exception("Stale visual");
        Console.WriteLine("PASS hover, press, reversal");
        void Click(Button button) =>button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Click(bar.Center);
        var firstPanel=bar.Panel ?? throw new Exception("Missing first panel");
        Pump(55);
        Click(bar.Clock);
        if (bar.Panel!=firstPanel || app.Windows.OfType<BarPanel>().Count()!=1)
            throw new Exception("Overlapping menu surfaces during switch");
        Pump(70);
        Click(bar.Center);
        Pump(280);
        if (bar.Panel!=firstPanel || bar.Panel.Anchor!=bar.Center || app.Windows.OfType<BarPanel>().Count()!=1)
            throw new Exception("Stale panel after rapid switching");
        Console.WriteLine("PASS rapid panel retarget");
        var viewer=bar.Panel.Scroll;
        bar.Panel.Rows.Children.Add(new Border{Height=1800});
        Pump(120);
        viewer.RaiseEvent(new MouseWheelEventArgs(Mouse.PrimaryDevice,Environment.TickCount,-120)
            { RoutedEvent=Mouse.PreviewMouseWheelEvent });
        Pump(60);
        var partial=viewer.VerticalOffset;
        Pump(180);
        double end=viewer.VerticalOffset;
        Console.WriteLine($"wheel={partial:F1} -> {end:F1}");
        if (ControlMotion.Enabled(viewer) && SystemParameters.WheelScrollLines>0 && (partial<=0 || partial>=end))
            throw new Exception("Missing scroll transition");
        Console.WriteLine("PASS scroll easing");
        bar.Panel.Close();
    }
}
