using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;
using IDock;
using static SurfaceChecks;

internal static class PanelFrameChecks
{
    internal static void Continuity()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var store=new PreferencesStore(System.IO.Path.GetFullPath($".artifacts/motion-{Guid.NewGuid():N}.json"));
        if (!store.Save(new() { MenuHide=MenuHiding.Never })) throw new Exception("Test settings");
        using var host=new DesktopHost(false,false,store);
        StartLab(host);
        Pump(1100);
        var bars=app.Windows.OfType<MenuBar>().OrderBy(w=>w.Left).ToArray();
        var docks=app.Windows.OfType<DockWindow>().OrderBy(w=>w.Left).ToArray();
        if(bars.Length==0 || bars.Length!=docks.Length) throw new Exception("Missing displays");
        long baseline=GlassBuffers.BytesInUse;
        int windows=app.Windows.Count;
        double jump=0;
        var watch=Stopwatch.StartNew();
        void Click(Button b)=>b.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        void Reverse(Button button,GlassPanel panel)
        {
            var pose=panel.RenderTransform.Value;
            double alpha=panel.Opacity;
            Click(button);
            var next=panel.RenderTransform.Value;
            jump=Math.Max(jump,Math.Abs(next.M11-pose.M11));
            jump=Math.Max(jump,Math.Abs(next.OffsetX-pose.OffsetX));
            jump=Math.Max(jump,Math.Abs(next.OffsetY-pose.OffsetY));
            jump=Math.Max(jump,Math.Abs(panel.Opacity-alpha));
            if (jump>.001) throw new Exception($"Discontinuous pose at reversal {jump:F4}");
        }
        for(int cycle=0;cycle<40;cycle++)
        {
            int index=cycle%bars.Length;
            var dock=docks[index];
            var bar=bars[index];
            Click(bar.Center);
            Pump(70);
            var panel=bar.Panel??throw new Exception("No center");
            Reverse(bar.Center,panel.Sheet);
            Pump(24);
            Reverse(bar.Center,panel.Sheet);
            Pump(85);
            Click(bar.Clock);
            Pump(55);
            Click(bar.Center);
            Pump(230);
            if (bar.Panel!=panel || !panel.Sheet.HasFrame || panel.Sheet.Opacity!=1 ||
                panel.Sheet.CacheMode!=null || !panel.Sheet.RenderTransform.Value.IsIdentity)
                throw new Exception("Retarget failed or retained a transition layer");
            Click(bar.Center);
            Pump(165);
            if(cycle%4<2)
            {
                Click(dock.ControlCenter);
                Pump(80);
                Reverse(dock.ControlCenter,dock.Settings);
                Pump(20);
                Reverse(dock.ControlCenter,dock.Settings);
                Pump(260);
                if (!dock.Settings.HasFrame || dock.Settings.Opacity!=1) throw new Exception("Settings reopen failed");
                Click(dock.ControlCenter);
                Pump(960);
            }
            Pump(170);
            if (app.Windows.Count!=windows || GlassBuffers.BytesInUse!=baseline || bar.Panel!=null)
                throw new Exception($"Cycle {cycle} windows={app.Windows.Count}/{windows} buffers={GlassBuffers.BytesInUse}/{baseline}");
            if (cycle%5==4)
                Console.WriteLine($"cycles={cycle+1} seconds={watch.Elapsed.TotalSeconds:F1} windows={windows} buffers={baseline} jump={jump:F6}");
        }
        Console.WriteLine("PASS 40 panel cycles, 20 settings cycles, no stale transitions or channels");
    }

    internal static void Bounds(bool lab=false,bool topBar=true)
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var store=new PreferencesStore(System.IO.Path.GetFullPath($".artifacts/bounds-{Guid.NewGuid():N}.json"));
        if (!store.Save(new() { MenuHide=MenuHiding.Never, Refraction=50, TopBar=topBar })) throw new Exception("Test configuration");
        using var host=new DesktopHost(false,false,store);
        if(lab) StartLab(host); else host.Start(true);
        Pump(1600);
        if (!host.Replacing) throw new Exception("No replacement");
        foreach (var dock in app.Windows.OfType<DockWindow>().ToArray())
        {
            if (lab)
            {
                foreach(var side in Enum.GetValues<DockEdge>())
                {
                    host.Change(host.Preferences with { Edge=side,IconSize=48 });
                    Pump(280);
                    if (!Display.GetWindowRect(new WindowInteropHelper(dock).Handle,out var dockRect))
                        throw new Exception("Missing Dock");
                    var display=Display.All().Single(d=>d.Bounds.Covers(dockRect));
                    for (int i=0;i<3;i++)
                    {
                        dock.OpenSettings();
                        var owned=Window.GetWindow(dock.Settings);
                        void Verify()
                        {
                            if (owned==null || !owned.IsVisible || owned.Owner!=dock ||
                                !Display.GetWindowRect(new WindowInteropHelper(owned).Handle,out var rect) ||
                                !display.Bounds.Covers(rect)) throw new Exception($"Offscreen settings {side} pass={i}");
                            int offset=side.IsSide() ? rect.Top+rect.Bottom-display.Bounds.Top-display.Bounds.Bottom :
                                rect.Left+rect.Right-display.Bounds.Left-display.Bounds.Right;
                            if (Math.Abs(offset)>display.Px(55) || side switch {
                                DockEdge.Left=>rect.Left<dockRect.Left+display.Px(48),
                                DockEdge.Top=>rect.Top<dockRect.Top+display.Px(48),
                                DockEdge.Right=>rect.Right>dockRect.Right-display.Px(48),
                                _=>rect.Bottom>dockRect.Bottom-display.Px(48)
                            }) throw new Exception($"Misplaced {side} pass={i} panel={rect} dock={dockRect}");
                        }
                        Verify();
                        Pump(30);
                        Verify();
                        dock.Behavior.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                        Pump(160);
                        Verify();
                        dock.CollapsePanels();
                        Pump(i==0 ? 35 : 950);
                    }
                    Console.WriteLine($"PASS cold, reversal, recreated, page resize {side} dpi={display.Scale}");
                }
            }
            dock.OpenSettings();
            Pump(410);
            var pane=Window.GetWindow(dock.Settings);
            if (pane?.Owner!=dock || !dock.Quit.IsVisible) throw new Exception("Missing owned settings");
            foreach(var edge in Enum.GetValues<DockEdge>())
            {
                host.Change(host.Preferences with { Edge=edge,IconSize=48 });
                Pump(370);
                var dpi=VisualTreeHelper.GetDpi(dock).DpiScaleX;
                if (!dock.Settings.HasFrame || !dock.Surface.HasFrame || !pane.IsVisible ||
                    Math.Abs(VisualTreeHelper.GetDpi(pane).DpiScaleX-dpi)>.01 ||
                    !Display.GetWindowRect(new WindowInteropHelper(dock).Handle,out var strip) ||
                    !Display.GetWindowRect(new WindowInteropHelper(pane).Handle,out var panel))
                    throw new Exception($"Lost glass, DPI or settings window {edge} glass={dock.Settings.HasFrame} strip={dock.Surface.HasFrame} visible={pane.IsVisible} active={pane.IsActive} dpi={dpi}/{VisualTreeHelper.GetDpi(pane).DpiScaleX} origin={pane.Left},{pane.Top} dock={dock.Left},{dock.Top}");
                var screen=Display.All().Single(d=>d.Bounds.Covers(strip));
                if (!screen.Bounds.Covers(panel) || (edge.IsSide()?strip.Width:strip.Height)>210*dpi)
                    throw new Exception($"Oversized or offscreen {edge} {strip} {panel}");
                var origin=dock.Settings.PointToScreen(new());
                var (dx,dy)=edge.Direction();
                double worst=0;
                foreach(int size in new[]{52,60,71,78,65,51,48})
                {
                    dock.AdjustSliders(host.Preferences with {IconSize=size},true);
                    dock.UpdateLayout();
                    var delta=dock.Settings.PointToScreen(new())-origin;
                    worst=Math.Max(worst,(delta+new Vector(dx,dy)*(size-48)*dpi).Length);
                    Pump(12);
                }
                if (worst>1) throw new Exception($"Position drift {edge} {worst:F1}px");
                Console.WriteLine($"PASS dpi={dpi} edge={edge} strip={strip.Width}x{strip.Height} panel={panel.Width}x{panel.Height} drift={worst:F1}");
            }
            dock.CollapsePanels();
            Pump(280);
            if (pane.IsVisible || dock.Settings.HasFrame) throw new Exception("Hidden settings retained a live frame");
        }
    }

    // Repeat the same operations without loading UI Automation into the app.
    // Sample private commit (not the working set) independently of the UI.
    internal static void Memory(bool lab=false)
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var path=System.IO.Path.GetFullPath($".artifacts/window-{Guid.NewGuid():N}.json");
        var store=new PreferencesStore(path);
        if (!store.Save(new() { MenuHide=MenuHiding.Never, Refraction=50 })) throw new Exception("Test configuration");
        using var host=new DesktopHost(false,false,store);
        if (lab) StartLab(host); else host.Start(true);
        if (!host.Replacing || RenderOptions.ProcessRenderMode!=RenderMode.Default || RenderCapability.Tier==0)
            throw new Exception("Hardware test requires an accelerated desktop");
        using var process=Process.GetCurrentProcess();
        using var stop=new CancellationTokenSource();
        long peak=0;
        var observer=new Thread(()=>
        {
            while (!stop.IsCancellationRequested)
            {
                process.Refresh();
                long current=process.PrivateMemorySize64;
                if (current>peak) Interlocked.Exchange(ref peak,current);
                Thread.Sleep(25);
            }
        }) { IsBackground=true };
        observer.Start();
        void Report(string phase)
        {
            using var p=Process.GetCurrentProcess();
            Console.WriteLine($"{phase} peak={Interlocked.Read(ref peak)/1048576d:F1} end={p.PrivateMemorySize64/1048576d:F1} heap={GC.GetGCMemoryInfo().TotalCommittedBytes/1048576d:F1} allocated={GC.GetTotalAllocatedBytes()/1048576d:F1}");
        }
        try
        {
            Pump(2000);
            Report("idle");
            long standing=GlassBuffers.BytesInUse;
            if (lab && standing==0) throw new Exception("No glass channels");
            var bars=app.Windows.OfType<MenuBar>().OrderBy(w=>w.Left).ToArray();
            var docks=app.Windows.OfType<DockWindow>().OrderBy(w=>w.Left).ToArray();
            if (bars.Length!=docks.Length || bars.Length==0) throw new Exception("Missing bars");
            for (int i=0;i<bars.Length;i++)
            {
                var bar=bars[i];
                var dock=docks[i];
                foreach(var button in lab ? new[]{bar.Center,bar.Clock,dock.ControlCenter} : new[]{bar.Center,bar.Clock,bar.Tray,dock.ControlCenter})
                {
                    bool settings=button==dock.ControlCenter;
                    void Click()=>button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    Click();
                    Pump(settings?850:620);
                    if (!(settings ? dock.Settings.HasFrame : bar.Panel?.Sheet.HasFrame==true))
                        throw new Exception($"No live backdrop on {button.Name}, pane={bar.Panel?.IsVisible}, sheet={bar.Panel?.Sheet.IsVisible}, region={bar.Panel?.Sheet.Region()}, menu={bar.Bar.HasFrame}, dock={dock.Surface.HasFrame}, active={bar.Panel?.IsActive}");
                    Report(i+"-"+button.Name);
                    long during=GlassBuffers.BytesInUse;
                    Click();
                    Pump(settings?900:260);
                    if (lab)
                    {
                        Console.WriteLine($"buffers={standing} open={during} closed={GlassBuffers.BytesInUse}");
                        if (during<=standing || GlassBuffers.BytesInUse!=standing)
                            throw new Exception("Unexpected panel buffers after dismissal");
                        if (settings && (dock.Settings.HasFrame || Window.GetWindow(dock.Settings)!=dock))
                            throw new Exception("Retained settings surface");
                    }
                }
            }
            Pump(3900);
            Report("rest");
            if (lab)
            {
                Pump(11500);
                Report("extended");
            }
            Console.WriteLine("PASS hardware panel lifecycle tier="+(RenderCapability.Tier>>16));
        }
        finally { stop.Cancel();observer.Join(); }
    }

    // Exercise full-size panels on a separate test desktop without a
    // taskbar lease, notification service, global hotkeys or Explorer.
    internal static void StartLab(DesktopHost host)
    {
        const System.Reflection.BindingFlags flags=System.Reflection.BindingFlags.Instance|System.Reflection.BindingFlags.NonPublic;
        var type=typeof(DesktopHost);
        type.GetField("preparing",flags)!.SetValue(host,true);
        var source=new int[2560*800];
        for(int i=0;i<source.Length;i++) source[i]=i%160<80 ? 0x223b55 : 0xd4dfe8;
        type.GetField("glass",flags)!.SetValue(host,new LiveGlass((rect,consume)=>
        {
            int count=rect.Width*rect.Height;
            if (count>source.Length) throw new InvalidOperationException("Fixture too small");
            consume(source.AsSpan(0,count));
            return true;
        }));
        var list=(List<DesktopHost.ScreenDock>)type.GetField("screens",flags)!.GetValue(host)!;
        foreach(var monitor in Display.All()) list.Add(new DesktopHost.ScreenDock(host,monitor,false));
        foreach(var screen in list) {screen.Configure();screen.Arrange(screen.Monitor);}
    }

    // Interactive A/B harness. Use the same real windows, source resolution,
    // icons and effects for both WPF compositors. Only preferences are isolated.
    public static void Run(bool software,bool lab=false)
    {
        if (software) RenderOptions.ProcessRenderMode=RenderMode.SoftwareOnly;
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var path=System.IO.Path.GetFullPath($".artifacts/frame-{Guid.NewGuid():N}.json");
        using var host=new DesktopHost(false,false,new PreferencesStore(path));
        if (lab) StartLab(host); else host.Start(true);
        if (!host.Replacing) throw new Exception("No replacement");
        Pump(2000);
        using var process=Process.GetCurrentProcess();
        Console.WriteLine($"renderer={RenderOptions.ProcessRenderMode} tier={RenderCapability.Tier>>16}");
        var docks=app.Windows.OfType<DockWindow>().OrderBy(w=>w.Left).ToArray();
        var bars=app.Windows.OfType<MenuBar>().OrderBy(w=>w.Left).ToArray();
        if (bars.Length!=docks.Length) throw new Exception("Missing bars");
        for(int i=0;i<docks.Length;i++)
        {
            var dock=docks[i];
            var bar=bars[i];
            if (dock.Dock.ReducedMotion) throw new Exception("Animation disabled");
            void Center() => bar.Center.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            void Settings() => dock.ControlCenter.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            foreach(bool settings in new[]{false,true})
            {
                Action toggle=settings ? Settings : Center;
                toggle();
                Pump(450);
                if (!(settings ? dock.Settings.HasFrame : bar.Panel?.Sheet.HasFrame==true))
                    throw new Exception("No warm glass");
                toggle();
                Pump(360);
                int frames=0;
                var gaps=new List<double>();
                var starts=new List<double>();
                var sw=new Stopwatch();
                var cpu=process.TotalProcessorTime;
                var total=Stopwatch.StartNew();
                for(int j=0;j<4;j++)
                {
                    var last=0d;
                    double scale=double.NaN;
                    void Sample(object? s,EventArgs e)
                    {
                        var pane=settings ? dock.Settings : bar.Panel?.Sheet;
                        if (pane==null || !pane.IsVisible) return;
                        double current=pane.RenderTransform.Value.M11;
                        if (current==scale || current>=1) return;
                        double now=sw.Elapsed.TotalMilliseconds;
                        if (last==0) starts.Add(now);
                        else gaps.Add(now-last);
                        frames++;
                        last=now;
                        scale=current;
                    }
                    CompositionTarget.Rendering+=Sample;
                    sw.Restart();
                    try { toggle(); Pump(330); }
                    finally { CompositionTarget.Rendering-=Sample; }
                    if (!(settings ? dock.Settings.HasFrame : bar.Panel?.Sheet.HasFrame==true))
                        throw new Exception("Lost animated panel");
                    toggle();
                    Pump(250);
                }
                process.Refresh();
                var usage=(process.TotalProcessorTime-cpu).TotalMilliseconds/total.Elapsed.TotalMilliseconds*100/Environment.ProcessorCount;
                if (gaps.Count==0) throw new Exception("Missing intermediate frames");
                gaps.Sort();
                Console.WriteLine($"dpi={VisualTreeHelper.GetDpi(dock).DpiScaleX} panel={(settings?"settings":"menu")} frames={frames/4d:F1} meanMs={gaps.Average():F2} p95Ms={gaps[(int)(gaps.Count*.95)]:F2} firstMs={starts.Average():F2} cpu={usage:F2}% private={process.PrivateMemorySize64/1048576d:F1}");
                Pump(800);
            }
        }
    }
}
