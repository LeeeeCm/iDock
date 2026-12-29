using IDock;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;
using static SurfaceChecks;

// Drive only the custom WPF button for the disposable fixture and its own menu.
internal static class TrayInteractionChecks
{
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    private struct IconData
    {
        public int Size;
        public nint Owner;
        public uint Id,Flags,Message;
        public nint Icon;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=128)] public string Tip;
        public uint State,Mask;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=256)] public string Info;
        public uint Version;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=64)] public string Title;
        public uint InfoFlags;
        public Guid Guid;
        public nint Balloon;
    }
    [DllImport("shell32",CharSet=CharSet.Unicode)] private static extern bool Shell_NotifyIcon(uint cmd,ref IconData item);
    [StructLayout(LayoutKind.Sequential)]
    private struct Identifier { public int Size; public nint Owner; public uint Id; public Guid Guid; }
    [DllImport("shell32")] private static extern int Shell_NotifyIconGetRect(ref Identifier item,out PixelRect rect);
    [DllImport("user32")] private static extern nint LoadIcon(nint module,nint id);
    [DllImport("user32")] private static extern bool SetCursorPos(int x,int y);
    [DllImport("user32")] private static extern bool SetForegroundWindow(nint hwnd);
    [DllImport("user32")] private static extern nint CreatePopupMenu();
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern bool AppendMenu(nint menu,uint flags,nint id,string title);
    [DllImport("user32")] private static extern uint TrackPopupMenu(nint menu,uint flags,int x,int y,int reserved,nint hwnd,nint data);
    [DllImport("user32")] private static extern bool EndMenu();
    [DllImport("user32")] private static extern bool DestroyMenu(nint menu);
    [DllImport("user32")] private static extern uint GetDoubleClickTime();
    [StructLayout(LayoutKind.Sequential)]
    private struct MouseInput
    {
        public nuint Type;
        public int X,Y;
        public uint Data,Flags,Time;
        public nuint Extra;
    }
    [DllImport("user32")] private static extern nint WindowFromPoint(EdgeBehavior.CursorPoint point);
    [DllImport("user32")] private static extern uint SendInput(uint count,MouseInput[] events,int size);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern uint RegisterWindowMessage(string name);
    [DllImport("user32")] private static extern bool PostMessage(nint window,uint message,nint w,nint l);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern nint FindWindowEx(nint parent,nint after,string cls,string? title);
    [DllImport("user32")] private static extern bool GetMenuItemRect(nint window,nint menu,uint index,out PixelRect rect);
    [DllImport("user32")] private static extern nint SendMessageTimeout(nint window,uint message,nint w,nint l,uint flags,uint timeout,out nint result);

    private static string Name(int pid)=>"iDockTrayTest"+pid;
    internal static void Owner(bool late=false,bool messageOnly=false)
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        using var source=new HwndSource(new HwndSourceParameters("iDockTrayTest"){
            WindowStyle=0, ParentWindow=messageOnly ? -3 : 0 });
        using var popup=messageOnly ? new HwndSource(new HwndSourceParameters("iDockTrayPopup"){WindowStyle=0}) : null;
        var created=RegisterWindowMessage("TaskbarCreated");
        bool modern=false;
        var data=new IconData { Owner=source.Handle,Id=56,Flags=7,Message=0x8071,Size=Marshal.SizeOf<IconData>(),
            Icon=LoadIcon(0,32512),Tip=Name(Environment.ProcessId),Title="",Info="" };
        source.AddHook((nint h,int msg,nint w,nint l,ref bool handled)=>
        {
            if (msg==0x8072) { EndMenu(); app.Shutdown(); return 0; }
            if (msg==created && !late || msg==0x8077)
            {
                data.Flags=7;
                data.Icon=LoadIcon(0,32512);
                Console.WriteLine($"readded={Shell_NotifyIcon(0,ref data)}");
                return 0;
            }
            if (msg==0x8078)
            {
                data.Flags=6;
                data.Icon=LoadIcon(0,32515);
                Console.WriteLine($"partial={Shell_NotifyIcon(1,ref data)}");
                return 0;
            }
            if (msg==0x8074)
            {
                data.Flags=2;
                data.Icon=LoadIcon(0,32513);
                Console.WriteLine($"image={Shell_NotifyIcon(1,ref data)}");
            }
            if (msg==0x8076)
            {
                data.Flags=2;
                for(int i=0;i<24;i++)
                {
                    data.Icon=LoadIcon(0,i%2==0 ? 32515 : 32513);
                    if (!Shell_NotifyIcon(1,ref data)) throw new Exception("Burst modification failed");
                }
                data.Icon=LoadIcon(0,32512);
                Console.WriteLine($"burst={Shell_NotifyIcon(1,ref data)}");
            }
            if (msg==0x8075)
            {
                data.Version=4;
                modern=Shell_NotifyIcon(4,ref data);
                Console.WriteLine($"modern={modern}");
            }
            if (msg==0x8073)
            {
                data.Flags=6;
                data.Tip=Name(Environment.ProcessId)+" updated";
                data.Icon=LoadIcon(0,32515);
                Console.WriteLine($"changed={Shell_NotifyIcon(1,ref data)}");
            }
            if (msg!=data.Message) return 0;
            if (modern)
            {
                Console.WriteLine($"v4-{(int)l&65535:x}-{(int)l>>16}-{(short)w}-{(short)(w>>16)}");
                l=(int)l&65535;
            }
            if (l==0x201) Console.WriteLine("down");
            if (l==0x202) Console.WriteLine("left");
            if (l==0x203) Console.WriteLine("double");
            if (l==(modern ? 0x7b : 0x205) && EdgeBehavior.GetCursorPos(out var pos))
            {
                Console.WriteLine("right");
                var query=new Identifier { Size=Marshal.SizeOf<Identifier>(),Owner=h,Id=data.Id };
                if (Shell_NotifyIconGetRect(ref query,out var icon)>=0)
                    Console.WriteLine($"anchor={icon.Left+icon.Width/2},{icon.Top+icon.Height/2}");
                var menuOwner=popup?.Handle ?? h;
                SetForegroundWindow(menuOwner);
                var menu=CreatePopupMenu();
                AppendMenu(menu,0,1,"Exit iDock test fixture");
                AppendMenu(menu,3,2,"Disabled action");
                var timer=new DispatcherTimer { Interval=TimeSpan.FromMilliseconds(3500) };
                timer.Tick+=(_,_)=>{timer.Stop();EndMenu();};
                timer.Start();
                uint command=TrackPopupMenu(menu,0x102,pos.X-420,pos.Y+220,0,menuOwner,0);
                timer.Stop();
                DestroyMenu(menu);
                if (command==1)
                {
                    Console.WriteLine($"deleted={Shell_NotifyIcon(2,ref data)}");
                    Console.WriteLine("clean-exit");
                    app.Dispatcher.BeginInvoke(()=>app.Shutdown());
                }
            }
            return 0;
        });
        if (!Shell_NotifyIcon(0,ref data)) throw new Exception("Could not create fixture");
        Console.WriteLine("ready "+source.Handle);
        var timeout=new DispatcherTimer { Interval=TimeSpan.FromSeconds(35) };
        timeout.Tick+=(_,_)=>app.Shutdown();
        timeout.Start();
        try { app.Run(); } finally { Shell_NotifyIcon(2,ref data); }
    }

    internal static void Audit()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,false);
        var traces=new ConcurrentQueue<(int pid,int op,int flags,bool match,bool callback)>();
        TrayService.RegistrationTrace=(pid,op,flags,match,callback)=>traces.Enqueue((pid,op,flags,match,callback));
        host.Start(true);
        Pump(2300);
        var icons=host.Notifications?.Snapshot() ?? throw new Exception("No active tray");
        var bar=app.Windows.OfType<MenuBar>().First();
        bar.Reveal(true,false);
        bar.Tray.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Pump(1400);
        if (bar.Panel==null || TrayItems.NativeVisible) throw new Exception("Tray unavailable");
        var tiles=bar.Panel.TrayButtons.Select(t=>(TrayItems.Entry)t.Tag).ToArray();
        icons=host.Notifications.Snapshot();
        Console.WriteLine($"message-only requests={host.Notifications.MessageOnlyOwnersNotified}");
        Console.WriteLine($"live={icons.Length} callable={icons.Count(i=>i.Target.Callable)} tiles={tiles.Length} fallback={tiles.Count(t=>t.Live==null)}");
        // Group by the observed notification owners rather than assuming
        // the machine has any particular set of applications installed.
        foreach(var pid in icons.Select(i=>i.Target.Pid).Concat(traces.Select(t=>t.pid)).Distinct().Order())
        {
            var own=icons.Where(i=>i.Target.Pid==pid).ToArray();
            Console.WriteLine($"pid={pid} active={own.Length} callback={own.Count(i=>i.Target.Callable)} image={own.Count(i=>i.Image!=null)}");
            foreach(var t in traces.Where(t=>t.pid==pid).Take(8))
                Console.WriteLine($"  op={t.op} flags={t.flags:X} ownerMatch={t.match} hasCallbackValue={t.callback}");
        }
        bar.Panel.Close();
    }

    internal static void Panels()
    {
        var aligned=new PixelRect(1300,134,1620,665);
        if (TrayMenuSkin.Anchor(aligned,new(1448,104,1473,129),new(0,31,1920,1080))!=aligned)
            throw new Exception("A menu centered below its icon must not jump to a corner");
        if (!TrayMenuSkin.PanelStyle("UnregisteredPopup",0x96000000,0x200088) ||
            !TrayMenuSkin.PanelStyle("AnotherToolkit",0x96000000,0x80) ||
            TrayMenuSkin.PanelStyle("tooltips_class32",0x96000000,0x88) ||
            TrayMenuSkin.PanelStyle("Notification",0x96000000,0x08000088) ||
            TrayMenuSkin.PanelStyle("Main",0x14cf0000,0x40118) ||
            TrayMenuSkin.PanelStyle("Main",0x14c80000,0x40110) ||
            TrayMenuSkin.PanelStyle("Browser",0x96cf0000,0x200088) ||
            TrayMenuSkin.PanelStyle("#32768",0x96000000,0x200088))
            throw new Exception("Tray panels must exclude normal windows and native menus");
        var work=new PixelRect(0,31,1920,1080);
        var ego=new PixelRect(53,907,240,1116);
        var cc=new PixelRect(1133,312,1753,1072);
        if (TrayMenuSkin.Anchor(ego,new(1447,104,1472,129),work)!=new PixelRect(1459,116,1646,325) ||
            TrayMenuSkin.Anchor(cc,new(1509,158,1534,183),work)!=new PixelRect(901,170,1521,930) ||
            TrayMenuSkin.Anchor(cc,new(-172,940,-147,965),new(-1920,-41,0,1000))!=new PixelRect(-780,192,-160,952))
            throw new Exception("Tray panel did not follow the clicked display");
        var clip=new PixelRect(300,229,620,760);
        var target=new PixelRect(1509,158,1534,183);
        var placed=TrayMenuSkin.Anchor(cc,target,work,clip);
        if (!TrayMenuSkin.PanelStyle("UnregisteredHost",0x14c80000,0x40118,true) ||
            TrayMenuSkin.PanelStyle("UnregisteredHost",0x14c80000,0x40118,false) ||
            TrayMenuSkin.PanelStyle("#32770",0x14c80000,0x40118,true) ||
            placed!=new PixelRect(1221,-59,1841,701) ||
            TrayMenuSkin.Anchor(placed,target,work,clip)!=placed)
            throw new Exception("Visible tray region must anchor without resizing the host or drifting");
        var resized=new PixelRect(-874,-98,-99,852);
        var newRegion=new PixelRect(300,97,620,760);
        if (TrayMenuSkin.Anchor(resized,new(-586,119,-561,144),new(-1920,-41,0,1000),newRegion)
            !=new PixelRect(-874,34,-99,984))
            throw new Exception("DPI transition left the anchor inside the panel instead of at its edge");
        Console.WriteLine("PASS generic tray panel styles, negative display coordinates and visible regions");
    }

    private static void ContextRoutes()
    {
        Panels();
        var source=new TrayItems([]);
        var live=new TrayService.Item("live","Test","Test",null,false,new(1,2,3,4,0x8001,4));
        int calls=0;
        var fallback=new TrayItems.Entry("tile","Test",null,()=>false,()=>++calls>0,null);
        if (!source.Merge([fallback],[live])[0].Context() ||
            source.Merge([fallback,fallback with {Key="other"}],[live])[0].Context() ||
            source.Merge([fallback],[live,live with {Key="other"}])[0].Context() ||
            source.Merge([fallback with { Name="Test app" }],[live])[0].Context() || calls!=1)
            throw new Exception("Tray compatibility route must have a unique exact match");
        Console.WriteLine("PASS exact tray menu fallback and duplicate suppression");
    }

    internal static void Run(bool replace=false,bool late=false,bool first=false,bool messageOnly=false)
    {
        ContextRoutes();
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,!replace);
        if (!replace) host.Start(false);
        if (first)
        {
            host.Start(true);
            for (int i=0;i<100 && host.Notifications?.IsReceiver!=true;i++) Pump(30);
            if (host.Notifications?.IsReceiver!=true) throw new Exception("Receiver unavailable before launch");
        }
        var signals=new ConcurrentQueue<string>();
        var mode=first || messageOnly ? "--tray-owner-message" : late ? "--tray-owner-late" : "--tray-owner";
        using var fixture=Process.Start(new ProcessStartInfo(Environment.ProcessPath!,mode)
            { UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true })!;
        fixture.OutputDataReceived+=(_,e)=>{ if (e.Data!=null) signals.Enqueue(e.Data); };
        fixture.BeginOutputReadLine();
        EdgeBehavior.GetCursorPos(out var original);
        int x=0,y=0;
        nint owner=0;
        try
        {
            for(int i=0;i<90 && signals.IsEmpty;i++) Pump(50);
            if (!signals.TryDequeue(out var result) || !result.StartsWith("ready ")) throw new Exception("Fixture unavailable");
            owner=(nint)long.Parse(result[6..]);
            if (WindowTarget.GetWindowThreadProcessId(owner,out int pid)==0 || pid!=fixture.Id) throw new Exception("Wrong fixture");
            if (replace)
            {
                if (!first) host.Start(true);
                Pump(1150);
                if (!host.Replacing || host.Notifications==null) throw new Exception("No taskbar replacement");
                var live=host.Notifications.Snapshot();
                if (first)
                {
                    if (signals.Any(s=>s.StartsWith("readded=")) ||
                        live.Count(i=>i.Target.Owner==owner && i.Target.Callable)!=1)
                        throw new Exception("Initial registration did not supply the callback");
                    Console.WriteLine("PASS iDock ready before message-only owner, callback without re-registration");
                }
                Console.WriteLine($"registered={live.Length} callbacks={live.Count(i=>i.Target.Callable)} bitmaps={live.Count(i=>i.Image!=null)} fixture={live.Count(i=>i.Target.Pid==pid)} signals={string.Join(",",signals)}");
            }
            var bar=app.Windows.OfType<MenuBar>().First();
            string expected=Name(pid);
            Button Target()
            {
                for(int i=0;i<65;i++)
                {
                    if (TrayItems.NativeVisible) throw new Exception("Native overflow surfaced");
                    var tile=bar.Panel?.TrayButtons.SingleOrDefault(b=>AutomationProperties.GetName(b)
                        .Trim().EndsWith(expected,StringComparison.Ordinal));
                    if (tile!=null && Window.GetWindow(tile)==bar.Panel) return tile;
                    Pump(50);
                }
                throw new Exception($"Custom fixture tile missing, signals={string.Join(",",signals)}");
            }
            Button Open()
            {
                if (bar.Panel==null)
                {
                    bar.Reveal(true,false);
                    bar.Tray.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    Pump(360);
                }
                return Target();
            }
            Pump(540);
            var originalTile=Open();
            if (late)
            {
                var initialEntry=(TrayItems.Entry)originalTile.Tag;
                if (initialEntry.Live!=null) throw new Exception("Fixture must begin in compatibility mode");
                if (messageOnly) Console.WriteLine("PASS message-only owner before iDock, no callback until new registration");
                var clock=Stopwatch.StartNew();
                PostMessage(owner,0x8078,0,0);
                for(int i=0;i<120 && ((TrayItems.Entry)originalTile.Tag).Icon==initialEntry.Icon;i++) Pump(10);
                var partialEntry=(TrayItems.Entry)originalTile.Tag;
                if (partialEntry.Live!=null || partialEntry.Icon==null || partialEntry.Icon==initialEntry.Icon ||
                    Target()!=originalTile) throw new Exception("No image for partial registration");
                Console.WriteLine($"PASS partial image update before callback {clock.ElapsedMilliseconds}ms");
                PostMessage(owner,0x8077,0,0);
                for(int i=0;i<120 && ((TrayItems.Entry)originalTile.Tag).Live==null;i++) Pump(10);
                if (Target()!=originalTile || ((TrayItems.Entry)originalTile.Tag).Live?.Target.Owner!=owner)
                    throw new Exception("Failed to upgrade the existing tile");
                Console.WriteLine("PASS late callback upgrade with no replacement or duplicate tile");
            }
            if (replace)
            {
                if (originalTile.Tag is not TrayItems.Entry { Live:{ Image:not null } item } || item.Target.Pid!=pid)
                    throw new Exception("No active live test tile");
                Console.WriteLine($"PASS fixture registered, live={host.Notifications!.Snapshot().Length} total={bar.Panel!.TrayButtons.Count()}");
                static int[] Pixels(System.Windows.Media.Imaging.BitmapSource source)
                {
                    var image=new System.Windows.Media.Imaging.FormatConvertedBitmap(source,System.Windows.Media.PixelFormats.Bgra32,null,0);
                    int[] pixels=new int[image.PixelWidth*image.PixelHeight];
                    image.CopyPixels(pixels,image.PixelWidth*4,0);
                    return pixels;
                }
                var beforePixels=Pixels(item.Image);
                var time=Stopwatch.StartNew();
                PostMessage(owner,0x8074,0,0);
                for(int i=0;i<100 && ((TrayItems.Entry)originalTile.Tag).Icon==item.Image;i++) Pump(10);
                var icon=(TrayItems.Entry)originalTile.Tag;
                if (icon.Live?.Image is not { } bitmap || beforePixels.SequenceEqual(Pixels(bitmap)) ||
                    icon.Name!=item.Name || Target()!=originalTile || originalTile.Content is not Image { Source:var displayed } ||
                    displayed!=bitmap)
                    throw new Exception("Icon-only change was not reflected");
                Console.WriteLine($"PASS icon-only change same tile and tooltip {time.ElapsedMilliseconds}ms");
                PostMessage(owner,0x8076,0,0);
                for(int i=0;i<150 && !signals.Contains("burst=True");i++) Pump(10);
                Pump(120);
                if (!signals.Contains("burst=True") || originalTile.Content is not Image { Source:System.Windows.Media.Imaging.BitmapSource final } ||
                    !beforePixels.SequenceEqual(Pixels(final)) || Target()!=originalTile)
                    throw new Exception("Latest pixels lost during burst");
                Console.WriteLine("PASS 25 rapid icon changes, final pixels matched");
            }
            var initial=(originalTile.Tag as TrayItems.Entry)?.Icon;
            PostMessage(owner,0x8073,0,0);
            expected+=" updated";
            if (Target()!=originalTile) throw new Exception("Tooltip update replaced the tile");
            var updated=(originalTile.Tag as TrayItems.Entry)?.Icon;
            if (bar.Panel!.Rows.Children[1] is not TextBlock status ||
                !status.Text.Contains(expected,StringComparison.Ordinal)) throw new Exception("Status change not visible");
            Console.WriteLine($"PASS live tray status changed in-place, image present={updated!=null} image changed={updated!=initial}");
            originalTile.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Pump((int)GetDoubleClickTime()+450);
            if (!signals.Contains("left")) throw new Exception("No native left click");
            Console.WriteLine("PASS native left via custom WPF tile");
            void DoubleClick(bool modern)
            {
                var tile=Open();
                tile.BringIntoView();
                Pump(100);
                var at=tile.PointToScreen(new Point(tile.ActualWidth/2,tile.ActualHeight/2));
                x=(int)at.X; y=(int)at.Y;
                SetCursorPos(x,y);
                Pump(30);
                var h=new WindowInteropHelper(bar.Panel!).Handle;
                if (!tile.IsMouseOver || !Display.GetWindowRect(h,out var rect) || Target()!=tile)
                    throw new Exception("Test tile not under pointer");
                var before=signals.Count;
                var sequence=new MouseInput[] { new(){Flags=2},new(){Flags=4},new(){Flags=2},new(){Flags=4} };
                if (!EdgeBehavior.GetCursorPos(out var pointer) || pointer.X!=x || pointer.Y!=y ||
                    WindowFromPoint(pointer)!=h || tile.Tag is not TrayItems.Entry { Live:{} selected } ||
                    selected.Target.Owner!=owner || selected.Target.Pid!=fixture.Id || fixture.HasExited ||
                    SendInput(4,sequence,Marshal.SizeOf<MouseInput>())!=4) throw new Exception("Lost fixture hit target");
                Pump(510);
                var received=signals.Skip(before).ToArray();
                Console.WriteLine(string.Join(",",received));
                if (!received.Where(s=>s is "left" or "double" or "down").SequenceEqual(new[]{"down","left","double","left"}))
                    throw new Exception("Wrong double-click order");
                if (modern && !received.Contains($"v4-203-56-{x}-{y}")) throw new Exception("Invalid v4 icon id or coordinates");
                Console.WriteLine($"PASS native double click version={(modern ? 4 : 0)}");
            }
            if (replace)
            {
                DoubleClick(false);
                PostMessage(owner,0x8075,0,0);
                Pump(220);
                DoubleClick(true);
            }
            else
            {
            var tile=Open();
            tile.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            tile.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Pump((int)GetDoubleClickTime()+300);
            if (signals.Count(s=>s=="left")!=2) throw new Exception("Double click repeated the single action");
            Console.WriteLine("PASS second click suppressed duplicate toggle (no native double claim)");
            }
            var target=Open();
            target.BringIntoView();
            Pump(90);
            var center=target.PointToScreen(new Point(target.ActualWidth*.5,target.ActualHeight*.5));
            var openedPanel=bar.Panel!;
            x=(int)center.X; y=(int)center.Y;
            SetCursorPos(x,y);
            Pump(65);
            void Context()
            {
                SetCursorPos(x,y);
                Pump(45);
                target.RaiseEvent(new System.Windows.Input.MouseButtonEventArgs(System.Windows.Input.Mouse.PrimaryDevice,
                    Environment.TickCount,System.Windows.Input.MouseButton.Right){ RoutedEvent=UIElement.PreviewMouseRightButtonUpEvent });
            }
            Context();
            Pump(580);
            if (TrayItems.NativeVisible) throw new Exception("Native overflow surfaced");
            if (!signals.Contains("right")) throw new Exception("No native right click");
            if (replace && !signals.Contains($"anchor={x},{y}"))
                throw new Exception("Application got a stale shell rectangle before creating its first menu");
            if (bar.Panel!=openedPanel || !openedPanel.IsVisible || !openedPanel.IsHitTestVisible)
                throw new Exception("Tray disappeared while opening an application menu");
            Console.WriteLine($"PASS native right, menu overlays={TrayMenuSkin.Attached}");

            nint Popup()
            {
                nint h=0;
                while ((h=FindWindowEx(0,h,"#32768",null))!=0)
                    if (WindowTarget.GetWindowThreadProcessId(h,out int ownerPid)!=0 && ownerPid==pid) return h;
                return 0;
            }
            var popup=Popup();
            if (popup==0 || !PostMessage(popup,0x100,0x1b,0)) throw new Exception("Missing fixture menu");
            Pump(260);
            if (Popup()!=0 || bar.Panel!=openedPanel || !openedPanel.IsHitTestVisible)
                throw new Exception("Cancelling the application menu dismissed the tray");
            Context();
            Pump(580);
            popup=Popup();
            if (signals.Count(s=>s=="right")!=2 || bar.Panel!=openedPanel || !openedPanel.IsHitTestVisible)
                throw new Exception("Reopening tray context failed or duplicated a command");
            Console.WriteLine("PASS Esc dismisses only the application menu, second right click reopens it");
            if (popup==0 || SendMessageTimeout(popup,0x1e1,0,0,0x22,40,out var menu)==0 ||
                !GetMenuItemRect(0,menu,0,out var entry)) throw new Exception("Fixture popup missing");
            Console.WriteLine($"Fixture popup first row={entry} pointer={x},{y}");
            if (x<entry.Left-20 || x>entry.Right+20 || y<entry.Top-64 || y>entry.Bottom+64) throw new Exception("Detached tray menu");
            if (Environment.GetEnvironmentVariable("IDOCK_TEST_CAPTURE_TRAY")=="1")
            {
                var skin=app.Windows.OfType<Window>().Single(w=>w.IsVisible && w.IsHitTestVisible==false &&
                    new WindowInteropHelper(w).Handle!=0 && Display.GetWindowRect(new WindowInteropHelper(w).Handle,out var bounds) &&
                    bounds.Covers(entry) && bounds.Width<entry.Width+40);
                Checks.Capture((FrameworkElement)skin.Content,"tray-context");
            }
            if (TrayMenuSkin.Attached!=2) throw new Exception("Expected one overlay per menu");
            if (WindowTarget.GetWindowThreadProcessId(popup,out int targetPid)==0 || targetPid!=pid)
                throw new Exception("Lost fixture menu");
            PostMessage(popup,0x100,0x28,0);
            Pump(80);
            PostMessage(popup,0x100,0x0D,0);
            for(int i=0;i<45 && !fixture.HasExited;i++) Pump(50);
            if (!fixture.HasExited || fixture.ExitCode!=0 || !signals.Contains("clean-exit"))
                throw new Exception($"Fixture did not exit cleanly. Exited={fixture.HasExited} events={string.Join(",",signals)}");
            Console.WriteLine("PASS native Exit received through skin, fixture process exited code 0");
            if (replace && (!signals.Contains("deleted=True") || host.Notifications!.Snapshot().Any(i=>i.Target.Pid==pid)))
                throw new Exception("Stale live tile after delete");
            if (replace) Console.WriteLine("PASS removed icon after NIM_DELETE");
        }
        finally
        {
            foreach(var tray in app.Windows.OfType<BarPanel>().ToArray()) tray.Close();
            Pump(280);
            if (owner!=0 && WindowTarget.GetWindowThreadProcessId(owner,out int id)!=0 && id==fixture.Id) PostMessage(owner,0x8072,0,0);
            if (EdgeBehavior.GetCursorPos(out var now) && now.X==x && now.Y==y) SetCursorPos(original.X,original.Y);
            if (!fixture.WaitForExit(4000) && !fixture.HasExited) fixture.Kill();
        }
    }
}
