using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
using IDock;

internal static class LauncherChecks
{
    private const string Launcher=@"D:\Games\Aurora\Launcher\Portal.exe";
    private const string Game=@"D:\Games\Aurora\Content\Bin\Player.exe";

    private static void Check(bool ok,string message)
    {
        if (!ok) throw new Exception(message);
        Console.WriteLine("PASS "+message);
    }

    internal static void Ancestry()
    {
        var chain=new Dictionary<int,LauncherLinks.ProcessInfo>
        {
            [1]=new(Launcher,100), [2]=new(@"D:\Games\Aurora\Proxy\Bridge.exe",200),
            [3]=new(@"D:\Games\Aurora\Content\Start.exe",300)
        };
        string? Resolve(string path) => LauncherLinks.Find(path,4,400,pid=>pid-1,
            pid=>chain.TryGetValue(pid,out var info) ? info : null);
        Check(Resolve(Game)==Launcher && Resolve(Game.ToLowerInvariant())==Launcher,"multiple launcher intermediaries and case-insensitive root");
        Check(Resolve(@"D:\Games\Aurora2\Player.exe")==null && Resolve(@"D:\Games\Other\Player.exe")==null,
            "sibling install and prefix collision stay separate");
        chain[2]=chain[2] with { Born=500 };
        Check(Resolve(Game)==null,"reused ancestor PID rejected");
        chain.Remove(2);
        Check(Resolve(Game)==null,"missing intermediate rejected");
        chain[3]=new(@"D:\Games\Aurora\星云启动器.exe",300);
        Check(Resolve(Game)==chain[3].Path,"localized launcher beside application");
        chain[3]=new(@"D:\Games\SharedLauncher.exe",300);
        Check(Resolve(Game)==null,"shared games directory does not prove product identity");
        chain[3]=new(@"D:\Games\Aurora\Editor.exe",300);
        Check(Resolve(Game)==null,"same folder without a launcher is insufficient");
    }

    private static DockWindow CreateDock(DesktopHost host)
    {
        var dock=new DockWindow(false,true,_=>Task.FromResult(new ProgramList([])),host);
        dock.Apply(host.Preferences);
        return dock;
    }

    internal static void Live(int pid,string path)
    {
        _=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(true,true);
        var pin=new SavedPin(Guid.NewGuid().ToString("N"),path);
        host.Change(new() { Pins=[pin],RecentApps=false });
        var dock=CreateDock(host);
        var windows=new NativeWindows();
        for(int i=0;i<2;i++)
        {
            var state=Task.Run(windows.Snapshot).GetAwaiter().GetResult();
            var body=state.Apps.Single(a=>a.Windows.Any(w=>w.Pid==pid));
            Check(path.Equals(body.LauncherPath,StringComparison.OrdinalIgnoreCase),"live launcher ancestor for "+body.Name);
            dock.UpdateApps(state);
            var groups=dock.GroupApplications();
            Check(groups[pin.Id].Main==body && groups.Values.Count(g=>g.Main==body)==1 &&
                dock.Dock.Items.Single(x=>x.Id==pin.Id).Running && !dock.Dock.Items.Any(x=>x.Id.StartsWith($"Running-{pid}-")),
                "live pin owns the actual application without a second icon");
        }
        dock.Close();
    }

    private static async Task LaunchPermissions()
    {
        var target=new LaunchTarget(Environment.ProcessPath!, "--profile \"测试 1\"", Environment.SystemDirectory);
        int calls=0;
        var error=await target.LaunchAsync(null,info=>
        {
            calls++;
            if (calls==1 && !info.UseShellExecute) throw new Win32Exception(740);
            Check(info.UseShellExecute && info.Verb=="" && info.FileName==target.FileName &&
                info.Arguments==target.Argument && info.WorkingDirectory==target.WorkingDirectory,
                "740 delegates the original executable and arguments to Windows");
            return null;
        });
        Check(calls==2 && error==null,"Shell success without a process handle");

        calls=0;
        error=await (target with { WorkingDirectory=null }).LaunchAsync(null,info=>
        {
            calls++;
            if (!info.UseShellExecute) throw new Win32Exception(740);
            Check(info.WorkingDirectory==Path.GetDirectoryName(target.FileName),"default launcher directory");
            throw new Win32Exception(1223);
        });
        Check(calls==2 && error=="已取消启动","cancelled consent is not retried");

        calls=0;
        error=await target.LaunchAsync(null,_=>{ calls++; throw new Win32Exception(5); });
        Check(calls==1 && error!=null && error.Contains("（5）") &&
            !error.Contains(target.Argument!),"access denied does not request elevation or display arguments");
    }

    internal static void Run()
    {
        LaunchPermissions().GetAwaiter().GetResult();
        Ancestry();
        _=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(true,true);
        var pin=new SavedPin(Guid.NewGuid().ToString("N"),Launcher);
        host.Change(new() { Pins=[pin] });
        var dock=CreateDock(host);
        var body=new RunningApp(Game,"Player",new(Game),[new(33,3,300,"Player"),new(34,3,300,"Second")],null)
            { LauncherPath=Launcher };
        var portal=new RunningApp(Launcher,"Portal",new(Launcher),[new(11,1,100,"Launcher")],null);
        dock.UpdateApps(new([portal,body],34));
        var group=dock.GroupApplications()[pin.Id];
        Check(dock.Dock.Items.Single() is { IsPinned:true, Running:true, Active:true } &&
            group.Main==body && group.Launcher==portal && group.Contains(11,1) && group.Contains(34,3) &&
            !group.Contains(34,4),"launcher and multiple body windows retain exact routing and minimize destinations");
        dock.UpdateApps(new([body],33));
        Check(dock.Dock.Items.Single().Id==pin.Id && dock.GroupApplications()[pin.Id].Main==body,"background launcher and active body");
        dock.UpdateApps(new([portal],11));
        Check(dock.Dock.Items.Single().Active && dock.GroupApplications()[pin.Id].Main==portal,"return to launcher after body exits");
        dock.UpdateApps(DesktopState.Empty);
        Check(!dock.Dock.Items.Single().Running && host.Preferences.Pins!.Single()==pin,"no duplicate recent or pin rewrite after exit");
        var other=body with { Id=Game+"2.exe",Target=new(Game+"2.exe"),Windows=[new(55,5,500,"Other")] };
        dock.UpdateApps(new([portal,body,other],0));
        Check(dock.Dock.Items.Count==3 && dock.GroupApplications()[pin.Id].Main==portal,"ambiguous siblings remain separate");
        dock.Apply(new() { Pins=[pin,new(Guid.NewGuid().ToString("N"),Game)] });
        dock.UpdateApps(new([body],33));
        Check(dock.Dock.Items.Count==2 && !dock.Dock.Items[0].Running && dock.Dock.Items[1].Active,"explicit body pin wins");
        dock.Apply(host.Preferences);
        var detached=body with { LauncherPath=null };
        dock.UpdateApps(new([detached],33));
        Check(dock.Dock.Items.Count==2,"unproven association starts separate");
        const BindingFlags flags=BindingFlags.NonPublic|BindingFlags.Instance;
        var menu=new ContextMenu();
        typeof(DockWindow).GetMethod("AddLinkChoices",flags)!.Invoke(dock,[menu,detached]);
        var choice=(MenuItem)((MenuItem)menu.Items[0]).Items[0];
        choice.RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
        Check(dock.Dock.Items.Count==1 && host.Preferences.Pins!.Single().LinkedApp==Game,"manual association from context menu");
        var store=new PreferencesStore(Path.Combine(AppContext.BaseDirectory,"fixtures",Guid.NewGuid()+".json"));
        Check(store.Save(host.Preferences) && store.Load().Pins!.Single().LinkedApp==Game,"association saved and reloaded");
        dock.Apply(store.Load());
        menu=new ContextMenu();
        typeof(DockWindow).GetMethod("AddUnlinkChoice",flags)!.Invoke(dock,[menu,pin.Id,dock.GroupApplications()[pin.Id]]);
        ((MenuItem)menu.Items[0]).RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
        dock.UpdateApps(new([body],33));
        Check(dock.Dock.Items.Count==2 && host.Preferences.Pins!.Single().Separate,"unlink prevents immediate automatic regrouping");
        dock.Apply(new() { Pins=[],RecentApps=false });
        dock.UpdateApps(new([body,portal],11));
        Check(dock.Dock.Items.Single().Active && dock.GroupApplications().Single().Value.Main==body,"unpinned launcher and child share a running item");
        dock.Close();
    }
}
