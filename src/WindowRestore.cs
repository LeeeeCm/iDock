using System.ComponentModel;
using System.Diagnostics;
using System.IO;

namespace IDock;

internal sealed partial class NativeWindows
{
    // Only the explicit menu action may ask Windows for consent. The helper
    // accepts no executable, command, or arbitrary window message.
    internal static async Task<bool> RequestRestore(LaunchTarget target,WindowRef window)
    {
        if (Environment.ProcessPath is not { } exe || !SameWindow(window,Inspect(target,window.Handle)) ||
            !Minimized(window)) return false;
        try
        {
            var start=new ProcessStartInfo(exe) { UseShellExecute=true,Verb="runas",
                WorkingDirectory=AppContext.BaseDirectory, WindowStyle=ProcessWindowStyle.Hidden };
            start.ArgumentList.Add("--restore-window");
            start.ArgumentList.Add(window.Handle.ToString());
            start.ArgumentList.Add(window.Pid.ToString());
            start.ArgumentList.Add(window.Born.ToString());
            using var helper=await Task.Run(()=>Process.Start(start));
            if (helper==null) return false;
            await helper.WaitForExitAsync();
            return helper.ExitCode==0 && SameWindow(window,Inspect(target,window.Handle)) && !Minimized(window);
        }
        catch (Exception e) when (e is Win32Exception or InvalidOperationException or IOException) { return false; }
    }

    internal static int RestoreOnce(string[] args)
    {
        if (args is not ["--restore-window",var handle,var process,var time] ||
            !nint.TryParse(handle,out var hwnd) || !int.TryParse(process,out var pid) ||
            !long.TryParse(time,out var born) || hwnd==0 || pid<=0 || born<=0) return 2;
        var entry=ReadApp(hwnd);
        if (entry==null || entry.Window.Pid!=pid || entry.Window.Born!=born || !IsIconic(hwnd))
            return 3;
        var result=new NativeWindows().Activate(entry.Target,entry.Window).GetAwaiter().GetResult();
        return result==ActionKind.Active ? 0 : 4;
    }
}
