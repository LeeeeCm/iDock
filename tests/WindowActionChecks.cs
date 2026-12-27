using System.Diagnostics;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;
using IDock;
using static SurfaceChecks;

internal static class WindowActionChecks
{
    [DllImport("user32")] private static extern bool PostMessage(nint hwnd,int msg,nint w,nint l);
    [DllImport("user32")] private static extern nint GetWindow(nint hwnd,int command);
    [DllImport("user32")] private static extern bool IsWindowEnabled(nint hwnd);
    [DllImport("user32")] private static extern bool IsWindow(nint hwnd);

    internal static void Fixture(string token)
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnMainWindowClose };
        var main=new Window { Title=token+"-A",Width=280,Height=160,ShowActivated=false };
        var other=new Window { Title=token+"-B",Width=270,Height=150,ShowActivated=false };
        main.SourceInitialized+=(_,_)=>((HwndSource)PresentationSource.FromVisual(main)).AddHook(
            (nint hwnd,int msg,nint w,nint l,ref bool handled)=>
            {
                if (msg==0x8051)
                {
                    handled=true;
                    main.Dispatcher.BeginInvoke(()=>new Window { Title=token+"-modal",Width=160,Height=90,Owner=main }.ShowDialog());
                }
                return 0;
            });
        main.Loaded+=(_,_)=>other.Show();
        var timeout=new DispatcherTimer { Interval=TimeSpan.FromSeconds(25) };
        timeout.Tick+=(_,_)=>app.Shutdown();
        timeout.Start();
        app.Run(main);
    }

    private static void Wait(Func<bool> condition,string label)
    {
        var timer=Stopwatch.StartNew();
        while (!condition() && timer.ElapsedMilliseconds<3000) Pump(10);
        if (!condition()) throw new Exception(label);
        Console.WriteLine("PASS "+label);
    }

    internal static void Run()
    {
        _=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        string token="DockActions-"+Guid.NewGuid().ToString("N");
        var native=new NativeWindows();
        var router=new WindowRouter(native);
        var target=new LaunchTarget(Environment.ProcessPath!);
        using var desktop=new DesktopHost(true,true);
        var host=new DockWindow(false,true,_=>Task.FromResult(new ProgramList([])),desktop) { ShowActivated=true };
        host.Show();
        var input=new Window { Title=token+"-input",Width=170,Height=90,Topmost=true,
            WindowStartupLocation=WindowStartupLocation.CenterScreen,Content="iDock 测试窗口" };
        WindowRef[] Find()=>native.Find(target).Where(w=>w.Title.StartsWith(token)).ToArray();
        if (router.Open(target with { Argument="--window-pair "+token }).Result.Kind!=ActionKind.Started)
            throw new Exception("Could not launch test app");
        try
        {
            Wait(()=>Find().Length==2,"launched two independent windows");
            var a=Find().Single(w=>w.Title==token+"-A");
            var b=Find().Single(w=>w.Title==token+"-B");
            host.Apply(new() { WindowsClick=true,RecentApps=false,Pins=[] });
            host.UpdateApps(new([new(target.FileName,"Fixture",target,[a,b],null)],a.Handle));
            var dockItem=host.Dock.Items.Single();
            const BindingFlags flags=BindingFlags.Instance|BindingFlags.NonPublic;
            void FocusDock()
            {
                var handle=new WindowInteropHelper(host).Handle;
                if (!host.Activate())
                {
                    input.Show();
                    var pad=new WindowInteropHelper(input).Handle;
                    if (NativeWindows.ForegroundHandle!=pad)
                        System.Windows.Automation.AutomationElement.FromHandle(pad).SetFocus();
                    Wait(()=>NativeWindows.ForegroundHandle==pad,"test input window focus");
                    host.Activate();
                    input.Hide();
                }
                Wait(()=>NativeWindows.ForegroundHandle==handle,"Dock received test focus");
            }
            ContextMenu Menu(string method)
            {
                FocusDock();
                typeof(DockWindow).GetMethod(method,flags)!.Invoke(host,[dockItem,host.Launchpad]);
                var menu=(ContextMenu?)typeof(DockWindow).GetField("menu",flags)!.GetValue(host);
                if (menu?.IsOpen!=true) throw new Exception("Menu missing "+method);
                Pump(90);
                return menu;
            }
            void Click(MenuItem entry)
            {
                Console.WriteLine($"Before input: A={a.Handle} B={b.Handle} Dock={new WindowInteropHelper(host).Handle} foreground={NativeWindows.ForegroundHandle}");
                entry.RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
                Pump(120);
                Console.WriteLine($"After input: foreground={NativeWindows.ForegroundHandle} feedback={host.Light.ToolTip}");
            }
            void Activate(WindowRef selected,bool dialog=false)
            {
                FocusDock();
                var task=router.Open(target,selected);
                Wait(()=>task.IsCompleted,"activation completed");
                var fg=NativeWindows.ForegroundHandle;
                if (task.Result.Kind!=ActionKind.Active || (dialog ? GetWindow(fg,4) : fg)!=selected.Handle)
                    throw new Exception($"Expected {(dialog ? "modal" : "window")} {selected.Handle}, foreground={fg}, {task.Result.Kind}");
                Console.WriteLine($"PASS foreground verified {selected.Title} modal={dialog}");
            }
            Click((MenuItem)Menu("ActivatePin").Items[0]);
            Wait(()=>NativeWindows.ForegroundHandle==a.Handle,"Dock chooser activated A");
            Click((MenuItem)Menu("OpenPinMenu").Items[1]);
            Wait(()=>NativeWindows.ForegroundHandle==b.Handle,"Dock context menu switched to B");
            if (!NativeWindows.ChangeWindow(target,a,false)) throw new Exception("minimize request failed");
            Wait(()=>NativeWindows.Minimized(a),"minimize A");
            Activate(a);
            if (NativeWindows.ChangeWindow(target,b with { Born=b.Born+1 },true)) throw new Exception("close validation failed");
            var context=Menu("OpenPinMenu");
            var close=context.Items.OfType<MenuItem>().Single(m=>Equals(m.Header,"关闭指定窗口"));
            Click((MenuItem)close.Items[1]);
            context.IsOpen=false;
            Wait(()=>!IsWindow(b.Handle) && IsWindow(a.Handle),"close only B, stale identity rejected");
            PostMessage(a.Handle,0x8051,0,0);
            Wait(()=>!IsWindowEnabled(a.Handle),"owner blocked by modal");
            if (NativeWindows.ChangeWindow(target,a,true)) throw new Exception("Close bypassed modal");
            Activate(a,true);
            var dialog=NativeWindows.ForegroundHandle;
            if (GetWindow(dialog,4)!=a.Handle) throw new Exception("Wrong modal");
            PostMessage(dialog,0x10,0,0);
            Wait(()=>IsWindowEnabled(a.Handle),"modal dismissed");
            Activate(a);
            NativeWindows.ChangeWindow(target,a,true);
            Wait(()=>!IsWindow(a.Handle),"closed final window");
        }
        finally
        {
            foreach (var window in Find()) NativeWindows.ChangeWindow(target,window,true);
            input.Close();
            host.Close();
        }
    }
}
