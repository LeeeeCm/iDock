using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;
using IDock;
using static SurfaceChecks;

internal static class SwitchingChecks
{
    private static void Check(bool value,string name)
    {
        if(!value) throw new Exception(name);
        Console.WriteLine("PASS "+name);
    }

    internal static void Logic()
    {
        var gesture=new SwitchGesture();
        var both=SwitchBindings.Apps|SwitchBindings.Overview;
        bool Key(int key,bool up,SwitchBindings bindings,SwitchCommand expected,bool alt=false,bool win=false,bool ctrl=false,bool shift=false)
        {
            bool consumed=gesture.Step(key,up,alt,win,shift,ctrl,bindings,out var result);
            if(result!=expected) throw new Exception($"key={key} expected {expected} got {result}");
            return consumed;
        }
        Check(!Key(9,false,0,SwitchCommand.None,alt:true) && !Key(9,false,0,SwitchCommand.None,win:true) &&
            !Key(9,false,both,SwitchCommand.None,alt:true,ctrl:true) &&
            !Key(9,false,both,SwitchCommand.None,win:true,shift:true),"disabled/fullscreen, AltGr and modified chords pass through");
        Check(Key(9,false,both,SwitchCommand.Next,alt:true) && Key(9,true,both,SwitchCommand.None) &&
            !Key(0xa4,true,both,SwitchCommand.Commit),"quick Alt+Tab commits on release");
        Check(Key(9,false,both,SwitchCommand.Previous,alt:true,shift:true) && Key(9,true,both,SwitchCommand.None) &&
            Key(40,false,both,SwitchCommand.Down,alt:true) && Key(40,true,both,SwitchCommand.None) &&
            Key(27,false,both,SwitchCommand.Cancel,alt:true) && Key(27,true,0,SwitchCommand.None) &&
            !Key(0xa5,true,both,SwitchCommand.None),"reverse, window navigation and cancel without activation");
        Check(Key(9,false,both,SwitchCommand.Overview,win:true) && Key(9,false,both,SwitchCommand.None,win:true) &&
            Key(9,true,0,SwitchCommand.None) && !Key(0x5b,true,both,SwitchCommand.None),"Win+Tab repeat and paired key-up");
        var history=new WindowHistory();
        WindowItem Item(int handle,string id,int monitor)
        {
            var w=new WindowRef(handle,handle,handle,id,monitor);
            return new(new(id,id,new(id),[w],null),w,id);
        }
        var a=Item(1,"Editor",1);
        var b=Item(2,"Browser",2);
        var c=Item(3,"Browser",1);
        history.Observe([a,b,c],1,[1,3,2]);
        var cycle=new AppCycle(history.Groups(),1,false);
        Check(cycle.Selected==c && cycle.Current.Length==2,"switch by app, preserve window order");
        cycle.MoveWindow(1);
        Check(cycle.Selected==b && history.Groups(2).Single().Single()==b,"per-display groups and window selection");
        history.Touch(2);
        Check(new AppCycle(history.Groups(),2,false).Selected==a,"quick switch returns to previous app");
        var reused=a with {Window=a.Window with { Born=444 }};
        history.Observe([reused,c,b],2,[2,3,1]);
        Check(history.Entries.Last()==reused,"reused HWND has no stale history");
        Check(NativeWindows.Preferred([b.Window,c.Window],1,2)==c.Window,"local window wins over foreground on other display");
        var watch=Stopwatch.StartNew();
        for(int i=0;i<10000;i++) cycle.Step(1);
        Console.WriteLine($"10,000 cached cycle steps {watch.Elapsed.TotalMilliseconds:F2} ms");
        Check(NativeWindows.RestoreOnce(["--restore-window","0","1","1"])!=0 &&
            NativeWindows.RestoreOnce(["--restore-window","1","1","1","extra"])!=0,"invalid restore requests rejected");
        var store=new PreferencesStore(Path.Combine(AppContext.BaseDirectory,"fixtures",Guid.NewGuid()+".json"));
        var prefs=store.Load();
        Check(prefs.WindowPreviews && !prefs.StageManager && !prefs.WindowOverview && !prefs.AppSwitcher,"new feature defaults");
        prefs=prefs with { WindowPreviews=false,StageManager=true,WindowOverview=true,AppSwitcher=true };
        Check(store.Save(prefs) && store.Load()==prefs,"window preferences round-trip");
    }

    internal static void Run()
    {
        Logic();
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,true);
        PanelFrameChecks.StartLab(host);
        var state=Task.Run(new NativeWindows().Snapshot).GetAwaiter().GetResult();
        host.ApplySnapshot(state);
        Pump(230);
        var dock=app.Windows.OfType<DockWindow>().First(w=>w.Screen!.Primary);
        dock.OpenSettings();
        Pump(200);
        dock.WindowOptions.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Pump(220);
        Check(dock.WindowPage.IsVisible && dock.PreviewWindows.IsChecked==true,"window settings page");
        foreach(var box in new[]{dock.SwitchApps,dock.OverviewWindows,dock.StageWindows})
        {
            box.IsChecked=true;
            box.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }
        Check(host.Preferences is { AppSwitcher:true, WindowOverview:true, StageManager:true },"switch controls applied");
        dock.CollapsePanels();
        Pump(320);
        var timer=Stopwatch.StartNew();
        host.Switch(SwitchCommand.Next);
        Check(host.Switching && !app.Windows.OfType<WindowGallery>().Any(),"quick path allocates no panel");
        Console.WriteLine($"first switch dispatch {timer.Elapsed.TotalMilliseconds:F2} ms");
        host.Switch(SwitchCommand.Cancel);
        Pump(150);
        Check(!host.Switching && !app.Windows.OfType<WindowGallery>().Any(),"cancel clears delayed show");
        host.Switch(SwitchCommand.Next);
        Pump(330);
        var view=app.Windows.OfType<WindowGallery>().Single(v=>v.Mode==GalleryMode.Switch);
        Check(view.IsVisible && view.Attached>0,"hold displays application row and live views");
        var times=new List<double>();
        for(int n=0;n<12;n++)
        {
            timer.Restart();
            host.Switch(SwitchCommand.Next);
            times.Add(timer.Elapsed.TotalMilliseconds);
            Pump(24);
        }
        Console.WriteLine($"warm switch dispatch median={times.Order().ElementAt(6):F2} worst={times.Max():F2} ms");
        host.Switch(SwitchCommand.Cancel);
        Check(host.ToggleOverview(),"overview command");
        Pump(350);
        var overviews=app.Windows.OfType<WindowGallery>().Where(v=>v.Mode==GalleryMode.Overview).ToArray();
        var monitors=Display.All();
        Check(overviews.Length==monitors.Length,"overview on each display");
        foreach(var overview in overviews)
        {
            var monitor=((DockWindow)overview.Owner).Screen!;
            Display.GetWindowRect(new WindowInteropHelper(overview).Handle,out var rect);
            Console.WriteLine($"overview {rect}, {overview.Count} windows, {overview.Attached} thumbnails");
            Check(rect==monitor.Bounds && overview.Count==state.Apps.SelectMany(a=>a.Windows).Count(w=>w.Monitor==monitor.Handle),
                "full display overview with correct local windows");
        }
        host.Switch(SwitchCommand.Cancel);
        // Drive edge timing independently of the real pointer in this lab.
        ((DispatcherTimer)typeof(DesktopHost).GetField("pointer",System.Reflection.BindingFlags.Instance |
            System.Reflection.BindingFlags.NonPublic)!.GetValue(host)!).Stop();
        var local=monitors.First(m=>state.Apps.Any(a=>a.Windows.Any(w=>w.Monitor==m.Handle)));
        var point=new EdgeBehavior.CursorPoint { X=local.Bounds.Left,Y=local.Bounds.Top+local.Bounds.Height/2 };
        host.StagePointer(point,0,false);
        host.StagePointer(point,45,false);
        var stage=app.Windows.OfType<WindowGallery>().Single(v=>v.Mode==GalleryMode.Stage);
        var sheet=stage.Sheet;
        bool motion=!dock.Dock.ReducedMotion && !SystemParameters.HighContrast;
        if (motion) Check(sheet.RenderTransform.Value.OffsetX<0 && sheet.Opacity<1,"left stage slides in");
        Pump(280);
        Check(stage.IsVisible && sheet.RenderTransform.Value.IsIdentity && sheet.Opacity==1,"stage settles");
        point.X+=local.Px(500);
        host.StagePointer(point,500,false);
        if (motion)
        {
            Check(stage.IsVisible && stage.StageExiting,"animated exit");
            Pump(55);
            var pose=sheet.RenderTransform.Value;
            var alpha=sheet.Opacity;
            point.X=local.Bounds.Left;
            host.StagePointer(point,560,false);
            Check(alpha is >0 and <1 && pose.OffsetX<0 && !stage.StageExiting &&
                sheet.RenderTransform.Value==pose && sheet.Opacity==alpha,"stage reverses without a jump");
            Pump(235);
            Check(stage.IsVisible && sheet.Opacity==1 && sheet.RenderTransform.Value.IsIdentity,"old exit cancelled");
            point.X+=local.Px(500);
            host.StagePointer(point,900,false);
            Pump(220);
        }
        Check(WindowThumbnail.LiveCount==0 && !app.Windows.OfType<WindowGallery>().Any(),"no leaked thumbnail registrations");
    }
}
