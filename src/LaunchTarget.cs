using System.ComponentModel;
using System.Diagnostics;
using System.IO;

namespace IDock;

internal record LaunchTarget(string FileName, string? Argument = null, string? WorkingDirectory = null)
{
    internal static readonly LaunchTarget Files = new(
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe"));
    internal static readonly LaunchTarget Notes = new(Path.Combine(Environment.SystemDirectory, "notepad.exe"));
    internal static readonly LaunchTarget Calculator = new(Path.Combine(Environment.SystemDirectory, "calc.exe"));
    internal static readonly LaunchTarget Sample = new(Path.Combine(AppContext.BaseDirectory, "iDock.exe"), $"--sample={Environment.ProcessId}");

    public string? Launch(Display? screen=null)
    {
        if (!File.Exists(FileName)) return $"找不到 {Path.GetFileName(FileName)}";
        var start = new ProcessStartInfo(FileName) { UseShellExecute = false };
        if (Argument != null) start.Arguments = Argument;
        if (WorkingDirectory != null) start.WorkingDirectory = WorkingDirectory;
        try
        {
            using var process = Process.Start(start);
            if (process != null)
            {
                Timing.Mark("started", process.Id);
                if (screen!=null && NativeWindows.ProcessInfo(process.Id) is { } info)
                    _=NativeWindows.PlaceNew(this,process.Id,info.Born,screen);
            }
            return process == null ? "未能启动应用" : null;
        }
        catch (Exception ex) when (ex is Win32Exception or InvalidOperationException or IOException)
        {
            return ex.Message;
        }
    }
}
