using Microsoft.Win32;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;

namespace IDock;

internal sealed partial class TrayService
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Identifier
    {
        public int Size;
        public nint Owner;
        public uint Id;
        public Guid Guid;
    }
    [DllImport("shell32")] private static extern int Shell_NotifyIconGetRect(ref Identifier item,out PixelRect rect);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern nint FindWindowEx(nint parent,nint after,string? name,string? title);

    private int checkedMessageWindows;
    internal int MessageOnlyOwnersNotified { get; private set; }
    // HWND_MESSAGE owners are excluded from the TaskbarCreated broadcast.
    // Send that same notification once, only for an existing icon confirmed
    // by the shell and the owner's exact executable in the current session.
    internal void CheckMessageOnly(List<TrayItems.Entry> entries)
    {
        if (created==0 || stopped || Interlocked.Exchange(ref checkedMessageWindows,1)!=0) return;
        try
        {
            using var settings=Registry.CurrentUser.OpenSubKey(@"Control Panel\NotifyIconSettings");
            if (settings==null) return;
            var candidates=new Dictionary<string,HashSet<uint>>(StringComparer.OrdinalIgnoreCase);
            foreach(var key in settings.GetSubKeyNames())
            {
                using var row=settings.OpenSubKey(key);
                if (row?.GetValue("UID") is not int uid || row.GetValue("ExecutablePath") is not string path ||
                    row.GetValue("InitialTooltip") is not string tip || string.IsNullOrWhiteSpace(tip) ||
                    !entries.Any(e=>e.Name==tip || e.Name.StartsWith(tip+" ",StringComparison.Ordinal))) continue;
                path=ExpandTrayPath(path);
                if (!Path.IsPathFullyQualified(path)) continue;
                if (!candidates.TryGetValue(path,out var ids)) candidates[path]=ids=[];
                ids.Add((uint)uid);
            }
            if (candidates.Count==0) return;
            var known=Snapshot().Where(a=>a.Target.Callable).Select(a=>a.Target.Pid).ToHashSet();
            var windows=new Dictionary<int,List<nint>>();
            nint h=0;
            while(!stopped && (h=FindWindowEx(-3,h,null,null))!=0)
            {
                if (WindowTarget.GetWindowThreadProcessId(h,out int pid)==0 || known.Contains(pid)) continue;
                if (!windows.TryGetValue(pid,out var list)) windows[pid]=list=[];
                list.Add(h);
            }
            foreach(var (path,ids) in candidates)
            foreach(var process in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(path)))
            using(process)
            {
                if (stopped || !windows.TryGetValue(process.Id,out var owners)) continue;
                try
                {
                    if (!path.Equals(process.MainModule?.FileName,StringComparison.OrdinalIgnoreCase)) continue;
                    foreach(var owner in owners)
                    foreach(uint id in ids)
                    {
                        var token=new Identifier { Size=Marshal.SizeOf<Identifier>(),Owner=owner,Id=id };
                        if (Shell_NotifyIconGetRect(ref token,out _)<0 || stopped || !ShellIntact ||
                            WindowTarget.GetWindowThreadProcessId(owner,out int current)==0 || current!=process.Id) continue;
                        if (SendNotifyMessage(owner,created,0,0)) MessageOnlyOwnersNotified++;
                        break;
                    }
                }
                catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException or NotSupportedException) { }
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Security.SecurityException or
            ArgumentException or System.ComponentModel.Win32Exception or InvalidOperationException) { }
    }

    internal static string ExpandTrayPath(string path)
    {
        if (path.StartsWith('{') && path.IndexOf('}') is int end && end>0)
        {
            var folder=path[..(end+1)].ToUpperInvariant() switch
            {
                "{6D809377-6AF0-444B-8957-A3773F02200E}"=>Environment.SpecialFolder.ProgramFiles,
                "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"=>Environment.SpecialFolder.ProgramFilesX86,
                "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"=>Environment.SpecialFolder.System,
                "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}"=>Environment.SpecialFolder.LocalApplicationData,
                _=>(Environment.SpecialFolder?)null
            };
            if (folder==null) return "";
            path=Environment.GetFolderPath(folder.Value)+path[(end+1)..];
        }
        return path;
    }
}
