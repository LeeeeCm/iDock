using IDock;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Threading;
using static SurfaceChecks;

// Explicit interactive test only. Send chords solely with the test pad focused
// and a verified empty modifier state; never use the user's app list.
internal static class ShortcutChecks
{
    [DllImport("user32")] private static extern short GetAsyncKeyState(int key);
    [DllImport("user32")] private static extern void keybd_event(byte key,byte scan,uint flags,nuint extra);

    internal static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,true);
        PanelFrameChecks.StartLab(host);
        host.Change(new() { AppSwitcher=true,WindowOverview=true });
        var pad=new Window { Title="DockActions-"+Guid.NewGuid().ToString("N")+"-input",Width=170,Height=90,
            Topmost=true,WindowStartupLocation=WindowStartupLocation.CenterScreen,Content="iDock 快捷键测试" };
        var target=new LaunchTarget(Environment.ProcessPath!);
        using var child=Process.Start(new ProcessStartInfo(target.FileName,"--window-pair DockKeySample")
            { UseShellExecute=false,CreateNoWindow=true })!;
        var native=new NativeWindows();
        WindowRef[] Windows()=>native.Find(target).Where(w=>w.Pid==child.Id).ToArray();
        try
        {
            for(int i=0;i<100 && Windows().Length!=2;i++) Pump(40);
            var windows=Windows().Select(w=>w with { Monitor=WindowTarget.MonitorFromWindow(w.Handle,2) }).ToArray();
            if (windows.Length!=2) throw new Exception("Missing fixture");
            host.ApplySnapshot(new([new(target.FileName,"Sample",target,windows,null)],windows[0].Handle));
            pad.Show();
            nint hwnd=new WindowInteropHelper(pad).Handle;
            bool Ready()=>NativeWindows.ForegroundHandle==hwnd && new[]{1,2,9,16,17,18,91,92}.All(k=>GetAsyncKeyState(k)>=0);
            void Focus()
            {
                pad.Activate();
                for(int i=0;i<80 && !Ready();i++) Pump(50);
                if (!Ready()) throw new Exception("Test pad not focused or input busy");
            }
            Focus();
            var commands=new List<SwitchCommand>();
            bool failed=false;
            using var keys=new StartKey(()=>failed=true,()=>failed=true,c=>{commands.Add(c);host.Switch(c);});
            keys.Bindings=SwitchBindings.Apps|SwitchBindings.Overview;
            Pump(200);
            void Chord(byte key,bool hold)
            {
                if (failed || !Ready()) throw new Exception("Shortcut input interrupted");
                keybd_event(key,0,0,0);
                try
                {
                    keybd_event(9,0,0,0);
                    keybd_event(9,0,2,0);
                    Pump(hold ? 300 : 12);
                    if (key==0xa4 && app.Windows.OfType<WindowGallery>().Any()!=hold)
                        throw new Exception("Quick/held visual mismatch");
                }
                finally {keybd_event(key,0,2,0);}
            }
            Chord(0x5b,false);
            Pump(350);
            if (failed || !host.Switching || commands.Single()!=SwitchCommand.Overview)
                throw new Exception("Win+Tab failed "+string.Join(",",commands));
            Console.WriteLine("PASS native Win+Tab opened overview without Start");
            host.Switch(SwitchCommand.Cancel);
            foreach(bool held in new[]{true,false})
            {
                Focus();
                commands.Clear();
                Chord(0xa4,held);
                var timer=Stopwatch.StartNew();
                while(timer.ElapsedMilliseconds<1000 && (commands.Count<2 || !windows.Any(w=>w.Handle==NativeWindows.ForegroundHandle))) Pump(5);
                Console.WriteLine($"Alt+Tab held={held} commands={string.Join(",",commands)} foreground={NativeWindows.ForegroundHandle} activation={timer.Elapsed.TotalMilliseconds:F2}ms");
                if (!commands.SequenceEqual(new[]{SwitchCommand.Next,SwitchCommand.Commit}) || host.Switching ||
                    !windows.Any(w=>w.Handle==NativeWindows.ForegroundHandle)) throw new Exception("Alt+Tab focus not granted");
            }
        }
        finally
        {
            foreach(var w in Windows()) NativeWindows.ChangeWindow(target,w,true);
            pad.Close();
        }
    }
}
