using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

namespace IDock;

[StructLayout(LayoutKind.Sequential)]
internal record struct PixelRect(int Left, int Top, int Right, int Bottom)
{
    public readonly int Width => Right - Left;
    public readonly int Height => Bottom - Top;
    public readonly bool Covers(PixelRect b) => Left <= b.Left && Top <= b.Top && Right >= b.Right && Bottom >= b.Bottom;
}

internal record Display(nint Handle, PixelRect Bounds, PixelRect Work, bool Primary, double Scale)
{
    // HMONITOR can change during a mode switch even on the same display.
    internal string Device { get; init; } = Handle.ToString();
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    private struct MonitorInfoEx
    {
        public MonitorInfo Info;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string Device;
    }
    [DllImport("user32",EntryPoint="GetMonitorInfoW")]
    private static extern bool GetMonitorInfoEx(nint monitor,ref MonitorInfoEx info);
    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo { public int Size; public PixelRect Bounds, Work; public int Flags; }
    private delegate bool MonitorCallback(nint monitor, nint dc, nint rect, nint data);
    [DllImport("user32")] private static extern bool EnumDisplayMonitors(nint dc, nint clip, MonitorCallback callback, nint data);
    [DllImport("user32")] private static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);
    [DllImport("user32")] private static extern nint MonitorFromRect(ref PixelRect rect,uint flags);

    internal static GlassInsets ReflectionMargin(PixelRect box,int pixels)
    {
        var monitor=MonitorFromRect(ref box,0);
        var info=new MonitorInfo { Size=Marshal.SizeOf<MonitorInfo>() };
        if (monitor==0 || !GetMonitorInfo(monitor,ref info)) return default;
        var bounds=info.Bounds;
        return new(Math.Clamp(box.Left-bounds.Left,0,pixels),Math.Clamp(box.Top-bounds.Top,0,pixels),
            Math.Clamp(bounds.Right-box.Right,0,pixels),Math.Clamp(bounds.Bottom-box.Bottom,0,pixels));
    }
    [DllImport("shcore")] private static extern int GetDpiForMonitor(nint monitor, int type, out uint x, out uint y);
    [DllImport("user32")] internal static extern bool GetWindowRect(nint hwnd, out PixelRect rect);
    [DllImport("user32",EntryPoint="GetWindowLongW")] private static extern int GetStyle(nint hwnd,int index);
    [DllImport("user32",EntryPoint="SetWindowLongW")] private static extern int SetStyle(nint hwnd,int index,int value);
    internal static bool IsTopmost(nint hwnd) => (GetStyle(hwnd,-20)&8)!=0;
    [DllImport("user32")] internal static extern bool SetWindowPos(nint hwnd, nint after, int x, int y, int width, int height, uint flags);

    // Shell surfaces are tools, not applications. Set this before the first
    // Show, preserving activation so search and keyboard menus still work.
    internal static void ExcludeFromSwitcher(Window window)
    {
        window.ShowInTaskbar=false;
        window.SourceInitialized+=(_,_) =>
        {
            const int extended=-20, toolWindow=0x80, appWindow=0x40000;
            var handle=new WindowInteropHelper(window).Handle;
            SetStyle(handle,extended,(GetStyle(handle,extended) | toolWindow) & ~appWindow);
        };
    }

    internal static void IgnorePointer(Window window)
    {
        var handle=new WindowInteropHelper(window).Handle;
        SetStyle(handle,-20,GetStyle(handle,-20)|0x08000020); // NOACTIVATE | TRANSPARENT
    }

    internal static void RaiseOverlay(nint handle)
    {
        // Do not reorder WPF's hidden owner or sibling displays. On a restore
        // Windows sometimes leaves the layered window at HWND_BOTTOM even
        // after a successful request. Move to the front of the normal band
        // before retrying, without activating the Dock.
        const uint flags=0x213; // NOOWNERZORDER | NOACTIVATE | NOMOVE | NOSIZE
        SetWindowPos(handle,-1,0,0,0,0,flags);
        if (IsTopmost(handle)) return;
        SetWindowPos(handle,0,0,0,0,0,flags);
        SetWindowPos(handle,-1,0,0,0,0,flags);
        Timing.Mark(IsTopmost(handle) ? "dock-raised" : "dock-raise-missed",handle);
    }

    public static Display[] All()
    {
        var list = new List<Display>();
        EnumDisplayMonitors(0, 0, (monitor, _, _, _) =>
        {
            var details = new MonitorInfoEx { Info=new() { Size=Marshal.SizeOf<MonitorInfoEx>() } };
            if (GetMonitorInfoEx(monitor, ref details))
            {
                var info=details.Info;
                double scale = GetDpiForMonitor(monitor, 0, out uint dpi, out _) == 0 && dpi >= 96 ? dpi / 96d : 1;
                list.Add(new Display(monitor, info.Bounds, info.Work, (info.Flags & 1) != 0, scale) { Device=details.Device });
            }
            return true;
        }, 0);
        return list.OrderByDescending(d => d.Primary).ThenBy(d => d.Handle).ToArray();
    }

    internal bool MissingMenuInset()
    {
        var info=new MonitorInfo { Size=Marshal.SizeOf<MonitorInfo>() };
        return GetMonitorInfo(Handle,ref info) && info.Bounds==Bounds &&
            info.Work.Top-info.Bounds.Top<AppBars.MenuHeight(this);
    }

    public int Px(double dip) => (int)Math.Round(dip * Scale);

    public static void Move(Window window, int x, int y, int? width = null, int? height = null)
    {
        nint hwnd = new WindowInteropHelper(window).Handle;
        if (!GetWindowRect(hwnd, out var current)) return;
        int w = width ?? current.Width, h = height ?? current.Height;
        if (current.Left != x || current.Top != y || current.Width != w || current.Height != h)
            SetWindowPos(hwnd, 0, x, y, w, h, 0x14); // SWP_NOACTIVATE | SWP_NOZORDER
    }

    public (int Top, int Bottom) OccupiedByTray(IEnumerable<Tray> trays)
    {
        foreach (var tray in trays)
        {
            if (!GetWindowRect(tray.Handle, out var rect) || rect.Left != Bounds.Left || rect.Right != Bounds.Right) continue;
            if (rect.Top == Bounds.Top && rect.Bottom == Work.Top) return (rect.Height, 0);
            if (rect.Bottom == Bounds.Bottom && rect.Top == Work.Bottom) return (0, rect.Height);
        }
        return default;
    }
}
