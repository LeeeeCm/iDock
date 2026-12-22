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

    public Task<string?> LaunchAsync(Display? screen=null) => LaunchAsync(screen, Process.Start);

    internal async Task<string?> LaunchAsync(Display? screen, Func<ProcessStartInfo, Process?> startProcess)
    {
        if (!File.Exists(FileName)) return $"找不到 {Path.GetFileName(FileName)}";
        var start = new ProcessStartInfo(FileName) { UseShellExecute = false };
        if (Argument != null) start.Arguments = Argument;
        if (WorkingDirectory != null) start.WorkingDirectory = WorkingDirectory;
        try
        {
            Process? launched;
            try { launched = startProcess(start); }
            catch (Win32Exception ex) when (ex.NativeErrorCode == 740 && LauncherLinks.LocalExecutable(FileName))
            {
                // ERROR_ELEVATION_REQUIRED. Let the Shell apply the executable's
                // manifest and wait for consent off the Dock's dispatcher.
                start.UseShellExecute = true;
                start.WorkingDirectory = WorkingDirectory ?? Path.GetDirectoryName(FileName)!;
                launched = await Task.Run(() => startProcess(start));
            }
            using var process = launched;
            if (process != null)
            {
                Timing.Mark("started", process.Id);
                if (screen!=null && NativeWindows.ProcessInfo(process.Id) is { } info)
                    _=NativeWindows.PlaceNew(this,process.Id,info.Born,screen);
            }
            // The Shell can handle the request without returning a process handle.
            return process == null && !start.UseShellExecute ? "未能启动应用" : null;
        }
        catch (Win32Exception ex) when (ex.NativeErrorCode == 1223)
        {
            return "已取消启动";
        }
        catch (Win32Exception ex)
        {
            return $"无法启动 {Path.GetFileName(FileName)}（{ex.NativeErrorCode}）{new Win32Exception(ex.NativeErrorCode).Message}";
        }
        catch (Exception ex) when (ex is InvalidOperationException or IOException)
        {
            return ex.Message;
        }
    }
}
