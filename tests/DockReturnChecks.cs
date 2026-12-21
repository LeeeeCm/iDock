using IDock;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Threading;
using static SurfaceChecks;

internal static class DockReturnChecks
{
    [DllImport("user32")] private static extern nint WindowFromPoint(EdgeBehavior.CursorPoint point);

    internal static void Overlay()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,true);
        var display=Display.All()[0];
        var bounds=display.Bounds;
        var video=new Window { WindowStyle=WindowStyle.None, ResizeMode=ResizeMode.NoResize,
            ShowActivated=false, ShowInTaskbar=false, Background=System.Windows.Media.Brushes.SlateGray };
        video.Show();
        Display.Move(video,bounds.Left,bounds.Top,bounds.Width,bounds.Height);
        var handle=new WindowInteropHelper(video).Handle;
        using var screen=new DesktopHost.ScreenDock(host,display,false);
        screen.Configure();
        screen.Arrange(display);
        int x=(bounds.Left+bounds.Right)/2,y=bounds.Bottom-1;
        if (!Display.GetWindowRect(handle,out var rectangle) || rectangle!=bounds)
            throw new Exception("Expected borderless window covering the monitor");
        screen.Coverage(new Foreground(handle,rectangle,false,false));
        screen.Pointer(x,bounds.Top,Environment.TickCount64,false);
        screen.Pointer(x,y,Environment.TickCount64,true);
        Pump(230);
        static bool Hidden(Window window) => !window.IsHitTestVisible && !window.Topmost && window.Opacity==0;
        if (!screen.Fullscreen || screen.WatchEdges || !Hidden(screen.Dock) || !Hidden(screen.TopBar!))
            throw new Exception("Default fullscreen edge activated Dock or menu");
        Console.WriteLine("PASS fullscreen ignores both edges by default");
        foreach (int row in new[]{bounds.Top, bounds.Top+display.Px(12), y-display.Px(38), y})
        {
            var hit=WindowFromPoint(new() { X=x, Y=row });
            if (hit==new WindowInteropHelper(screen.Dock).Handle || hit==new WindowInteropHelper(screen.TopBar!).Handle)
                throw new Exception($"iDock intercepted native hit at {x},{row}");
            Console.WriteLine($"PASS native hit at {x},{row} bypasses iDock, video={hit==handle}");
        }
        var flyout=new Window { WindowStyle=WindowStyle.ToolWindow, Width=160, Height=60,
            ShowInTaskbar=false, ShowActivated=false, Owner=video };
        flyout.Show();
        var temporary=NativeWindows.InspectFront(new WindowInteropHelper(flyout).Handle);
        if (!temporary.Transient || temporary.Handle==0) throw new Exception("Unrecognized tool window");
        foreach (var front in new[] { temporary, new Foreground(0,default,false,false,true), temporary })
        {
            screen.Coverage(front);
            screen.Pointer(x,bounds.Top,Environment.TickCount64,false);
            screen.Pointer(x,y,Environment.TickCount64,false);
            if (!screen.Fullscreen || screen.WatchEdges || !Hidden(screen.Dock) || !Hidden(screen.TopBar!))
                throw new Exception("Temporary foreground broke fullscreen suppression");
        }
        screen.Coverage(new(99,display.Work,true,false));
        if (screen.Fullscreen || !screen.WatchEdges) throw new Exception("Real app switch retained fullscreen");
        screen.Coverage(new(handle,rectangle,false,false));
        flyout.Close();
        video.Close();
        screen.Coverage(new(0,default,false,false,true));
        if (screen.Fullscreen) throw new Exception("Closed fullscreen window held suppression");
        Console.WriteLine("PASS tool window and focus gap preserve fullscreen until real switch or close");
        screen.Coverage(new(99,bounds,false,false));
        screen.Dock.OpenSettings();
        screen.Dock.SetPicker(true);
        screen.Dock.ShowStart();
        if (screen.Dock.Settings.IsVisible || screen.Dock.Picker.IsVisible || screen.Dock.CloseStart() ||
            !Hidden(screen.Dock)) throw new Exception("Panel request bypassed fullscreen policy");
        host.Change(host.Preferences with { AllowInFullscreen=true });
        screen.Configure();
        screen.Pointer(x,y,Environment.TickCount64,false);
        Pump(230);
        if (!screen.Dock.IsHitTestVisible || !screen.Dock.Topmost) throw new Exception("Missing edge reveal");
        screen.ReturnToApplication();
        screen.Pointer(x,y-40,Environment.TickCount64,true);
        Pump(230);
        if (screen.Dock.IsHitTestVisible || screen.Dock.Topmost || screen.Dock.Opacity!=0)
            throw new Exception("Hover kept the Dock above the full-screen app");
        Console.WriteLine("PASS hovered Dock retreats on successful app return");
        screen.Pointer(x,y,Environment.TickCount64,false);
        Pump(230);
        if (!screen.Dock.IsHitTestVisible || !screen.Dock.Topmost) throw new Exception("Cannot reveal again");
        Console.WriteLine("PASS next edge visit reveals Dock");
        screen.Pointer(x,bounds.Top,Environment.TickCount64,false);
        host.Change(host.Preferences with { AllowInFullscreen=false, MenuHide=MenuHiding.Never });
        screen.Configure();
        Pump(260);
        if (!Hidden(screen.Dock) || !Hidden(screen.TopBar!) || screen.WatchEdges)
            throw new Exception("In-flight reveal survived fullscreen suppression");
        screen.Coverage(new Foreground(99,display.Work,true,false));
        screen.Pointer(x,y-1,100,false);
        screen.Pointer(x,y,122,false,pressed:true);
        screen.Pointer(x,y,166,false);
        if (screen.Dock.IsHitTestVisible) throw new Exception("Maximized scrollbar press opened Dock");
        screen.Pointer(x,y-40,188,false);
        screen.Pointer(x,y,Environment.TickCount64,false);
        if (!screen.Dock.IsHitTestVisible) throw new Exception("Direct edge contact added a timer tick");
        Pump(260);
        if (!screen.Dock.IsEnabled || !screen.Dock.IsHitTestVisible || !screen.TopBar!.IsHitTestVisible ||
            !screen.TopBar.IsEnabled || !screen.WatchEdges) throw new Exception("Maximized edge reveal did not recover");
        Console.WriteLine("PASS suppression cancels reveals and releases on maximize");
    }

    internal static void Fixture()
    {
        var app=new Application();
        var window=new Window
        {
            Title="iDock Borderless Fixture", WindowStyle=WindowStyle.None, ResizeMode=ResizeMode.NoResize,
            Width=640,Height=400,WindowStartupLocation=WindowStartupLocation.CenterScreen,
            WindowState=WindowState.Minimized
        };
        var timeout=new DispatcherTimer {Interval=TimeSpan.FromSeconds(12)};
        timeout.Tick+=(_,_)=>window.Close();
        timeout.Start();
        app.Run(window);
    }

    internal static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var host=new Window { Title="Dock gesture",Width=140,Height=60 };
        host.Show();
        var target=new LaunchTarget(Environment.ProcessPath!);
        var windows=new NativeWindows();
        using var child=Process.Start(new ProcessStartInfo(target.FileName,"--borderless-fixture") { UseShellExecute=false,CreateNoWindow=true })!;
        try
        {
            WindowRef? current=null;
            for(int i=0;i<100 && current==null;i++)
            {
                Pump(35);
                current=windows.Find(target).FirstOrDefault(w=>w.Pid==child.Id && NativeWindows.Minimized(w));
            }
            if (current is not { } game) throw new Exception("Missing minimized test process");
            if (!DockWindow.ShouldMinimize(true,game,game.Handle,false) ||
                DockWindow.ShouldMinimize(true,game,0,false) ||
                DockWindow.ShouldMinimize(true,game,game.Handle,true) ||
                DockWindow.ShouldMinimize(true,game,new WindowInteropHelper(host).Handle,false) ||
                DockWindow.ShouldMinimize(false,game,game.Handle,false))
                throw new Exception("Stale foreground toggled background window");
            Console.WriteLine("PASS foreground, desktop, minimized, other application and restore-only policy");
            if (windows.Activate(target,game with { Born=game.Born+1 }).Result!=ActionKind.Stale ||
                !NativeWindows.Minimized(game)) throw new Exception("Invalid identity was allowed");
            Console.WriteLine("PASS stale process rejected before restore");
            host.Activate();
            Console.WriteLine($"foreground before request={NativeWindows.ForegroundHandle} host={new WindowInteropHelper(host).Handle}");
            var sw=Stopwatch.StartNew();
            var task=windows.Activate(target,game);
            double returned=sw.Elapsed.TotalMilliseconds;
            while (!task.IsCompleted && sw.ElapsedMilliseconds<2400) Pump(5);
            if (!task.IsCompleted || NativeWindows.Minimized(game) || task.Result==ActionKind.Stale)
                throw new Exception("Failed to restore borderless fixture");
            Console.WriteLine($"PASS borderless restore returned={returned:F2}ms completed={sw.Elapsed.TotalMilliseconds:F2}ms focus={task.Result} foreground={NativeWindows.ForegroundHandle} target={game.Handle}");
            if (task.Result!=ActionKind.Active) throw new Exception("Foreground not granted on test desktop");
        }
        finally
        {
            if (!child.HasExited) {child.CloseMainWindow();child.WaitForExit(2000);}
            host.Close();
        }
    }
}
