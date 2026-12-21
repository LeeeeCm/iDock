using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Threading;

namespace IDock;

internal sealed class DockPlacement : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    private struct RectPx { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo { public int Size; public RectPx Bounds, Work; public int Flags; }
    [DllImport("user32")] private static extern nint MonitorFromPoint(long origin, uint flags);
    [DllImport("user32")] private static extern bool GetMonitorInfo(nint monitor, ref MonitorInfo info);
    [DllImport("user32")] private static extern bool GetWindowRect(nint window, out RectPx rect);
    [DllImport("user32")] private static extern bool SetWindowPos(nint window, nint after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32")] private static extern uint GetDpiForWindow(nint window);

    private readonly Window dock;
    private readonly HwndSource source;
    private DispatcherOperation? queued;
    private bool closed;

    public DockPlacement(Window dock)
    {
        this.dock = dock;
        source = (HwndSource)PresentationSource.FromVisual(dock);
        source.AddHook(Message);
        dock.SizeChanged += OnSize;
        Schedule();
    }

    private void OnSize(object sender, SizeChangedEventArgs e) => Schedule();

    private nint Message(nint hwnd, int msg, nint w, nint l, ref bool handled)
    {
        // Display topology, work area, or DPI. Let WPF finish its own layout first.
        if (msg is 0x007E or 0x001A or 0x02E0) Schedule();
        return 0;
    }

    private void Schedule()
    {
        if (!closed && queued?.Status != DispatcherOperationStatus.Pending)
            queued = dock.Dispatcher.BeginInvoke(DispatcherPriority.Loaded, Place);
    }

    internal static (int X, int Y) Bottom(int left, int top, int right, int bottom,
        int width, int height, double scale) =>
        (left + Math.Max(0, right - left - width) / 2,
         Math.Max(top, bottom - height - (int)Math.Round(3 * scale)));

    private void Place()
    {
        var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
        // The primary monitor always contains desktop origin. Never reuse an old HMONITOR.
        if (closed || !GetMonitorInfo(MonitorFromPoint(0, 1), ref info) ||
            !GetWindowRect(source.Handle, out var current)) return;
        var a = info.Work;
        double scale = Math.Max(96u, GetDpiForWindow(source.Handle)) / 96d;
        dock.MaxWidth = Math.Max(1, Math.Floor((a.Right - a.Left) / scale));
        dock.MaxHeight = Math.Max(1, Math.Floor((a.Bottom - a.Top) / scale));
        var (x, y) = Bottom(a.Left, a.Top, a.Right, a.Bottom,
            current.Right - current.Left, current.Bottom - current.Top, scale);
        if (current.Left != x || current.Top != y)
            SetWindowPos(source.Handle, 0, x, y, 0, 0, 0x15); // no resize, z-order change or activation
    }

    public void Dispose()
    {
        closed = true;
        queued?.Abort();
        dock.SizeChanged -= OnSize;
        if (!source.IsDisposed) source.RemoveHook(Message);
    }
}
