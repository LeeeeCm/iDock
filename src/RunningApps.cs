using Microsoft.Win32.SafeHandles;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace IDock;

internal sealed record RunningApp(string Id, string Name, LaunchTarget Target, WindowRef[] Windows, ImageSource? Icon)
{
    internal string? AppId { get; init; }
    internal string? LauncherPath { get; init; }
    public bool IsActive(nint foreground) => Windows.Any(w => w.Handle == foreground);
    public bool CanPin => !Id.StartsWith("host:", StringComparison.Ordinal) &&
                          !Target.FileName.StartsWith(@"\\", StringComparison.Ordinal);
}

internal sealed record DesktopState(RunningApp[] Apps, nint Foreground)
{
    internal nint[] ZOrder { get; init; }=[];
    public static readonly DesktopState Empty = new([], 0);
    public RunningApp? Active => Apps.FirstOrDefault(a => a.IsActive(Foreground));
    internal DesktopState ForDisplay(nint monitor)
    {
        var local = Apps.Select(app => app with { Windows = app.Windows.Where(w => w.Monitor == monitor).ToArray() })
            .Where(app => app.Windows.Length != 0).ToArray();
        return new(local, local.Any(a => a.IsActive(Foreground)) ? Foreground : 0);
    }
}

internal sealed partial class NativeWindows
{
    [DllImport("user32", EntryPoint = "GetWindowLongW")] private static extern int GetStyle(nint hwnd, int index);
    [DllImport("user32")] private static extern bool IsZoomed(nint hwnd);
    [DllImport("user32")] private static extern nint MonitorFromWindow(nint hwnd, uint flags);
    [DllImport("user32")] private static extern nint GetShellWindow();
    [DllImport("user32")] private static extern bool PostMessage(nint hwnd, uint msg, nint w, nint l);
    [DllImport("user32")] private static extern nint SendMessageTimeout(nint hwnd, uint msg, nint w, nint l, uint flags, uint ms, out nint result);
    [DllImport("user32")] private static extern bool DestroyIcon(nint icon);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct FileInfo
    {
        public nint Icon;
        public int IconIndex;
        public uint Attributes;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 80)] public string Type;
    }
    [DllImport("shell32", CharSet = CharSet.Unicode)]
    private static extern nint SHGetFileInfo(string path, uint attributes, out FileInfo info, uint size, uint flags);

    private static bool IsApp(nint hwnd)
    {
        int style = GetStyle(hwnd, -20);
        return (style & 0x08000080) == 0 && (GetWindow(hwnd, 4) == 0 || (style & 0x40000) != 0);
    }

    internal static ImageSource? IconFor(string path, nint hwnd = 0)
    {
        nint icon = 0;
        bool owned = false;
        try
        {
            if (path.Length >= 3 && path[1] == ':' && new DriveInfo(path[..3]).DriveType == DriveType.Fixed &&
                ShellArtwork.Load(path,minimumSourceSize:48) is { } artwork) return artwork;
            if (hwnd != 0) SendMessageTimeout(hwnd, 0x7F, 1, 0, 0x22, 45, out icon); // WM_GETICON, ICON_BIG
            if (icon == 0 && path.Length >= 3 && path[1] == ':' &&
                new DriveInfo(path[..3]).DriveType == DriveType.Fixed &&
                SHGetFileInfo(path, 0, out var file, (uint)Marshal.SizeOf<FileInfo>(), 0x100) != 0)
            {
                icon = file.Icon;
                owned = true;
            }
            if (icon == 0) return null;
            var image = Imaging.CreateBitmapSourceFromHIcon(icon, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
            image.Freeze();
            return image;
        }
        catch (Exception ex) when (ex is ArgumentException or IOException or Win32Exception or COMException or NotSupportedException)
        { return null; }
        finally { if (owned && icon != 0) DestroyIcon(icon); }
    }

    private readonly Dictionary<string, ImageSource?> icons = new(StringComparer.OrdinalIgnoreCase);
    private nint lastActive;
    [DllImport("kernel32", CharSet=CharSet.Unicode, ExactSpelling=true)]
    private static extern int GetApplicationUserModelId(SafeProcessHandle process, ref int size, StringBuilder id);
    private sealed record Entry(string Id, string Name, LaunchTarget Target, WindowRef Window,string? AppId);

    private static Entry? ReadApp(nint hwnd)
    {
        if (!IsWindowVisible(hwnd) || !IsApp(hwnd) || hwnd == GetShellWindow() ||
            GetWindowThreadProcessId(hwnd, out int pid) == 0 || pid == Environment.ProcessId ||
            (DwmGetWindowAttribute(hwnd, 14, out int cloaked, sizeof(int)) == 0 && cloaked != 0)) return null;
        var title = new StringBuilder(512);
        if (GetWindowText(hwnd, title, title.Capacity) == 0) return null;
        using var process = OpenProcess(0x1000, false, pid);
        if (process.IsInvalid || !GetProcessTimes(process, out long born, out _, out _, out _)) return null;
        int length = 1024;
        var name = new StringBuilder(length);
        if (!QueryFullProcessImageName(process, 0, name, ref length)) return null;
        string path = name.ToString();
        var target = new LaunchTarget(path);
        string label = Path.GetFileNameWithoutExtension(path);
        if (target.FileName.Equals(LaunchTarget.Files.FileName, StringComparison.OrdinalIgnoreCase))
        {
            if (!Matches(LaunchTarget.Files, process, hwnd, title.ToString())) return null;
            target = LaunchTarget.Files;
            label = "文件资源管理器";
        }
        else if (label.Equals("Notepad", StringComparison.OrdinalIgnoreCase) && Matches(LaunchTarget.Notes, process, hwnd, title.ToString()))
        {
            target = LaunchTarget.Notes;
            label = "记事本";
        }
        else if (label.StartsWith("Calc", StringComparison.OrdinalIgnoreCase) && Matches(LaunchTarget.Calculator, process, hwnd, title.ToString()))
        {
            target = LaunchTarget.Calculator;
            label = "计算器";
        }
        bool proxy = label.Equals("ApplicationFrameHost", StringComparison.OrdinalIgnoreCase) ||
                     label.Equals("mmc", StringComparison.OrdinalIgnoreCase) ||
                     label.Equals("rundll32", StringComparison.OrdinalIgnoreCase);
        string key = proxy ? $"host:{pid}:{hwnd}" : target.FileName;
        var appId = new StringBuilder(256);
        int size = appId.Capacity;
        return new(key, proxy ? title.ToString() : label, target, new(hwnd, pid, born, title.ToString(), MonitorFromWindow(hwnd,2)),
            GetApplicationUserModelId(process,ref size,appId)==0 ? appId.ToString() : null);
    }

    // Called serially on a worker thread. Keep groups in first-seen order, not
    // in the z order that changes under the mouse during an activation.
    private readonly List<string> order = [];
    public DesktopState Snapshot()
    {
        nint foreground = GetForegroundWindow();
        GetWindowThreadProcessId(foreground, out int owner);
        if (owner != Environment.ProcessId) lastActive = foreground;
        var entries = new List<Entry>();
        if (!EnumWindows((hwnd, _) =>
        {
            if (ReadApp(hwnd) is { } entry) entries.Add(entry);
            return true;
        }, 0)) throw new Win32Exception();

        var groups = entries.GroupBy(e => e.Id, StringComparer.OrdinalIgnoreCase)
            .ToDictionary(g => g.Key, g => g.ToArray(), StringComparer.OrdinalIgnoreCase);
        foreach (var old in order.Where(key => !groups.ContainsKey(key)).ToArray())
        {
            order.Remove(old);
            icons.Remove(old);
        }
        foreach (var id in groups.Keys)
            if (!order.Contains(id, StringComparer.OrdinalIgnoreCase)) order.Add(id);
        var apps = order.Select(id =>
        {
            var group = groups[id];
            var first = group[0];
            if (!icons.TryGetValue(id, out var icon)) icons[id] = icon = IconFor(first.Target.FileName, first.Window.Handle);
            return new RunningApp(id, first.Name, first.Target, group.Select(e => e.Window).ToArray(), icon) { AppId = first.AppId };
        }).ToArray();
        IdentifyLaunchers(apps);
        var active = entries.FirstOrDefault(e => e.Window.Handle == lastActive);
        if (active == null || IsIconic(lastActive)) lastActive = 0;
        return new(apps, lastActive) { ZOrder=entries.Select(e=>e.Window.Handle).ToArray() };
    }

    public static bool ChangeWindow(LaunchTarget target, WindowRef selected, bool close)
    {
        if (!SameWindow(selected, Inspect(target, selected.Handle))) return false;
        if (close && !IsWindowEnabled(selected.Handle)) return false;
        return close ? PostMessage(selected.Handle, 0x10, 0, 0) : ShowWindowAsync(selected.Handle, 6);
    }

    public static bool Minimized(WindowRef window) => IsIconic(window.Handle);
}
