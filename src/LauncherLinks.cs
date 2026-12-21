using Microsoft.Win32.SafeHandles;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace IDock;

internal static class LauncherLinks
{
    internal readonly record struct ProcessInfo(string Path, long Born);

    // Require both a real parent chain and a product installation directory.
    // A shared drive, a launcher-like name, or a matching title alone is not evidence.
    internal static string? Find(string executable, int pid, long born, Func<int,int> parent,
        Func<int,ProcessInfo?> inspect)
    {
        if (!LocalExecutable(executable)) return null;
        for (int depth=0; depth<8; depth++)
        {
            pid=parent(pid);
            if (pid<=0 || inspect(pid) is not { } process || process.Born>=born) break;
            born=process.Born;
            if (process.Path.Equals(executable,StringComparison.OrdinalIgnoreCase)) continue;
            if (!LocalExecutable(process.Path)) break;
            string name=Path.GetFileNameWithoutExtension(process.Path);
            string folder=Path.GetDirectoryName(process.Path)!;
            bool launcherFolder=Path.GetFileName(folder).Equals("Launcher",StringComparison.OrdinalIgnoreCase);
            if (!launcherFolder && !name.EndsWith("Launcher",StringComparison.OrdinalIgnoreCase) &&
                !name.EndsWith("Bootstrapper",StringComparison.OrdinalIgnoreCase) &&
                !name.EndsWith("启动器") && !name.EndsWith("登录器") && !name.EndsWith("登陆器")) continue;

            var root=launcherFolder ? Path.GetDirectoryName(folder) : folder;
            if (string.IsNullOrEmpty(root) || Path.GetPathRoot(root)==root ||
                Path.GetFileName(root).ToUpperInvariant() is "GAMES" or "APPS" or "PROGRAM FILES" or
                    "PROGRAM FILES (X86)" or "PROGRAMS" or "DESKTOP" or "DOWNLOADS" or "游戏") return null;
            if (executable.StartsWith(root+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase))
                return process.Path;
            return null;
        }
        return null;
    }

    internal static bool LocalExecutable(string path) => path.Length>3 && path[1]==':' &&
        Path.IsPathFullyQualified(path) && path.EndsWith(".exe",StringComparison.OrdinalIgnoreCase);
}

internal sealed partial class NativeWindows
{
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    private struct ProcessEntry
    {
        internal uint Size, Usage;
        internal int Pid;
        internal nuint Heap;
        internal uint Module, Threads;
        internal int Parent, Priority;
        internal uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=260)] internal string Name;
    }

    [DllImport("kernel32")] private static extern SafeFileHandle CreateToolhelp32Snapshot(uint flags,uint id);
    [DllImport("kernel32",CharSet=CharSet.Unicode)] private static extern bool Process32First(SafeFileHandle snapshot,ref ProcessEntry entry);
    [DllImport("kernel32",CharSet=CharSet.Unicode)] private static extern bool Process32Next(SafeFileHandle snapshot,ref ProcessEntry entry);

    private static Dictionary<int,int> Parents()
    {
        var result=new Dictionary<int,int>();
        using var snapshot=CreateToolhelp32Snapshot(2,0); // TH32CS_SNAPPROCESS
        var entry=new ProcessEntry { Size=(uint)Marshal.SizeOf<ProcessEntry>() };
        if (!snapshot.IsInvalid && Process32First(snapshot,ref entry))
            do { result[entry.Pid]=entry.Parent; } while (Process32Next(snapshot,ref entry));
        return result;
    }

    internal static LauncherLinks.ProcessInfo? ProcessInfo(int pid)
    {
        using var process=OpenProcess(0x1000,false,pid);
        if (process.IsInvalid || !GetProcessTimes(process,out long born,out _,out _,out _)) return null;
        int length=1024;
        var name=new StringBuilder(length);
        return QueryFullProcessImageName(process,0,name,ref length) ? new(name.ToString(),born) : null;
    }

    // Snapshot runs serially off the UI thread. Walk each new process once,
    // sharing a single process table even when several new windows arrive.
    private Dictionary<(int Pid,long Born),string?> launchers=[];

    private void IdentifyLaunchers(RunningApp[] apps)
    {
        Dictionary<int,int>? parents=null;
        var next=new Dictionary<(int,long),string?>();
        int Parent(int pid) => (parents??=Parents()).GetValueOrDefault(pid);
        for (int i=0;i<apps.Length;i++)
        {
            var app=apps[i];
            if (!app.CanPin || app.AppId!=null) continue;
            string? common=null;
            bool first=true;
            foreach (var window in app.Windows)
            {
                var key=(window.Pid,window.Born);
                if (!next.TryGetValue(key,out var path))
                {
                    if (!launchers.TryGetValue(key,out path))
                        path=LauncherLinks.Find(app.Id,window.Pid,window.Born,Parent,ProcessInfo);
                    next[key]=path;
                }
                if (first) common=path;
                else if (!string.Equals(common,path,StringComparison.OrdinalIgnoreCase)) common=null;
                first=false;
            }
            if (common!=null) apps[i]=app with { LauncherPath=common };
        }
        launchers=next;
    }
}
