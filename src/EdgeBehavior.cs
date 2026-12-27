using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace IDock;

// Values match ABE_LEFT / ABE_TOP / ABE_RIGHT / ABE_BOTTOM.
internal enum DockEdge { Left, Top, Right, Bottom }
internal readonly record struct Foreground(nint Handle, PixelRect Rect, bool Maximized, bool Own, bool Transient=false);

internal static class EdgeBehavior
{
    internal static bool IsSide(this DockEdge edge) => edge is DockEdge.Left or DockEdge.Right;
    internal static (int X, int Y) Direction(this DockEdge edge) => edge switch
    {
        DockEdge.Left => (-1, 0), DockEdge.Top => (0, -1), DockEdge.Right => (1, 0), _ => (0, 1)
    };
    internal static bool Near(this DockEdge edge, PixelRect monitor, int x, int y, int band)
    {
        if (x < monitor.Left || x >= monitor.Right || y < monitor.Top || y >= monitor.Bottom) return false;
        return edge switch
        {
            DockEdge.Left => x - monitor.Left < band,
            DockEdge.Right => monitor.Right - x <= band,
            DockEdge.Top => y - monitor.Top < band,
            _ => monitor.Bottom - y <= band
        };
    }

    internal static (int X, int Y) Place(this DockEdge edge, PixelRect area, int outer, int w, int h, double scale)
    {
        int gap = (int)Math.Round(3 * scale);
        int x = area.Left + Math.Max(0, area.Width - w) / 2;
        int y = area.Top + Math.Max(0, area.Height - h) / 2;
        return edge switch
        {
            DockEdge.Left => (outer + gap, y),
            DockEdge.Right => (outer - w - gap, y),
            DockEdge.Top => (x, outer + gap),
            _ => (x, outer - h - gap)
        };
    }

    internal static int Boundary(this DockEdge edge, PixelRect area) => edge switch
    {
        DockEdge.Top => area.Top, DockEdge.Left => area.Left, DockEdge.Right => area.Right, _ => area.Bottom
    };

    internal static bool HideMenu(MenuHiding mode, bool full) => mode switch
    {
        MenuHiding.Always => true, MenuHiding.Never => false,
        MenuHiding.Desktop => !full, _ => full
    };

    internal static bool Covers(Foreground active, Display screen, bool includeMaximized = false)
    {
        var box = active.Rect;
        if (active.Handle == 0 || box.Width <= 0 || box.Height <= 0) return false;
        if (box.Covers(screen.Bounds) && !active.Maximized) return true;
        if (!includeMaximized) return false;
        var area = screen.Work;
        if (active.Maximized)
        {
            int x = box.Left + box.Width / 2, y = box.Top + box.Height / 2;
            return x >= screen.Bounds.Left && x < screen.Bounds.Right && y >= screen.Bounds.Top && y < screen.Bounds.Bottom;
        }
        return box.Covers(new(area.Left + 1, area.Top + 1, area.Right - 1, area.Bottom - 1));
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct CursorPoint { public int X, Y; }
    [DllImport("user32")] internal static extern bool GetCursorPos(out CursorPoint p);
    [DllImport("user32")] private static extern short GetAsyncKeyState(int key);
    internal static bool PointerPressed() => GetAsyncKeyState(1)<0 || GetAsyncKeyState(2)<0;
}

internal sealed partial class NativeWindows
{
    // Sample z-order once. Focus on one monitor must never be used as
    // evidence that a maximized window on a different monitor disappeared.
    internal static Foreground[]? LocalFronts(Display[] displays)
    {
        var result = new Foreground[displays.Length];
        int remaining = displays.Length;
        bool complete = EnumWindows((hwnd,_) =>
        {
            if (!IsWindowVisible(hwnd) || IsIconic(hwnd) || !IsApp(hwnd) ||
                GetWindowThreadProcessId(hwnd,out int pid)==0 || pid==Environment.ProcessId) return true;
            nint monitor = MonitorFromWindow(hwnd,0);
            int index = Array.FindIndex(displays,d=>d.Handle==monitor);
            if (index < 0 || result[index].Handle!=0 ||
                DwmGetWindowAttribute(hwnd,14,out int cloaked,sizeof(int))==0 && cloaked!=0) return true;
            var local = InspectFront(hwnd);
            if (local.Handle==0) return true;
            result[index] = local;
            return --remaining>0;
        },0);
        return complete || remaining==0 ? result : null;
    }

    public static Foreground Front()
    {
        nint hwnd = GetForegroundWindow();
        // Foreground can be temporarily null while a system flyout takes focus.
        if (hwnd == 0 || GetWindowThreadProcessId(hwnd, out int pid) == 0) return new(0,default,false,false,true);
        if (pid == Environment.ProcessId) return new(hwnd, default, false, true);
        return InspectFront(hwnd);
    }

    internal static bool StillFullscreen(nint hwnd, Display monitor) =>
        hwnd!=0 && DwmGetWindowAttribute(hwnd,14,out int cloaked,sizeof(int))==0 && cloaked==0 &&
        EdgeBehavior.Covers(InspectFront(hwnd),monitor);

    internal static Foreground InspectFront(nint hwnd)
    {
        if (hwnd == GetShellWindow()) return default;
        if (!IsWindowVisible(hwnd) || IsIconic(hwnd) || !Display.GetWindowRect(hwnd, out var bounds))
            return new(0,default,false,false,true);
        var cls = new StringBuilder(128);
        GetClassName(hwnd, cls, cls.Capacity);
        string name=cls.ToString();
        if (name is "WorkerW" or "Progman") return default;
        if (name is "Shell_TrayWnd" or "Shell_SecondaryTrayWnd" or "TopLevelWindowForOverflowXamlIsland" or
            "Windows.UI.Core.CoreWindow" or "MultitaskingViewFrame") return new(0,default,false,false,true);
        bool transient=name is "IME" or "MSCTFIME UI" or "#32768" or "tooltips_class32" || !IsApp(hwnd);
        // A borderless full-screen window can also carry WS_MAXIMIZE.
        return new(hwnd, bounds, IsZoomed(hwnd) && (GetStyle(hwnd, -16) & 0x00C00000) != 0, false, transient);
    }
}

public partial class DockWindow
{
    internal bool Interacting => PreviewOpen || Picker.IsVisible || Settings.IsVisible || trayPanel != null || menu?.IsOpen == true ||
        IsMouseCaptureWithin || Dock.IsDraggingItem || IsMouseOver || (IsActive && IsKeyboardFocusWithin &&
            System.Windows.Input.InputManager.Current.MostRecentInputDevice is System.Windows.Input.KeyboardDevice);
    private int slideVersion;

    private void UpdateMargin(DockEdge edge, double size)
    {
        double rise = Math.Max(32,Math.Ceiling(LensOverflow(size,PeakZoom,BounceLift)+3));
        Body.Margin = edge switch
        {
            DockEdge.Left => new(9,17,rise,17),
            DockEdge.Right => new(rise,17,9,17),
            DockEdge.Top => new(17,9,17,rise),
            _ => new(17,rise,17,9)
        };
    }

    private void Orient(DockEdge edge, double size)
    {
        if (!Equals(Resources["DockTipPosition"],PopupSide)) Resources["DockTipPosition"] = PopupSide;
        bool vertical = edge.IsSide();
        SizeGrip.Cursor=vertical ? System.Windows.Input.Cursors.SizeWE : System.Windows.Input.Cursors.SizeNS;
        bool first = edge is DockEdge.Left or DockEdge.Top;
        UpdateMargin(edge,size);
        Body.Orientation = vertical ? System.Windows.Controls.Orientation.Horizontal : System.Windows.Controls.Orientation.Vertical;
        if ((Body.Children[0] == StripSlot) != first)
        {
            Body.Children.Remove(StripSlot);
            Body.Children.Insert(first ? 0 : Body.Children.Count, StripSlot);
        }
        if (Strip.LayoutTransform.Value.IsIdentity == vertical || !Resources.Contains("IconOrientation"))
        {
            // An exact quarter turn keeps the rotated width equal to the slot.
            // The residual cosine of 90° can otherwise give a long strip a
            // WPF layout clip that cuts off enlarged icons at the glass edge.
            Strip.LayoutTransform = vertical ? new MatrixTransform(0,1,-1,0,0,0) : Transform.Identity;
            Resources["IconOrientation"] = vertical ? new MatrixTransform(0,-1,1,0,0,0) : Transform.Identity;
        }
        Dock.VerticalDock = vertical;
        Strip.VerticalAlignment = VerticalAlignment.Center;
        Settings.VerticalAlignment = vertical ? VerticalAlignment.Center : VerticalAlignment.Bottom;
        Picker.VerticalAlignment = VerticalAlignment.Center;
        Settings.Margin = edge switch
        {
            DockEdge.Left => new(10, 0, 0, 0),
            DockEdge.Right => new(0, 0, 10, 0),
            DockEdge.Top => new(0, 10, 0, 0),
            _ => new(0, 0, 0, 10)
        };
        if (desktopPanel==null) Picker.Margin=Settings.Margin;
        foreach (var (button, candidate) in new[] { (AtLeft, DockEdge.Left), (AtTop, DockEdge.Top),
                                                    (AtBottom, DockEdge.Bottom), (AtRight, DockEdge.Right) })
            button.Background = candidate == edge ? Selection : Brushes.Transparent;
    }

    private void SelectEdge(object sender, RoutedEventArgs e)
    {
        DockEdge edge = sender == AtLeft ? DockEdge.Left : sender == AtRight ? DockEdge.Right :
            sender == AtTop ? DockEdge.Top : DockEdge.Bottom;
        Change(preferences with { Edge = edge });
    }

    internal void Overlay(bool visible, bool top, bool animate)
    {
        if (!visible) DismissPreview();
        int version = ++slideVersion;
        var (x, y) = preferences.Edge.Direction();
        double distance = preferences.IconSize + 44;
        var old = Body.RenderTransform as TranslateTransform;
        var slide = new TranslateTransform();
        double fromX = old?.X ?? (visible ? x * distance : 0);
        double fromY = old?.Y ?? (visible ? y * distance : 0);
        double alpha = Opacity == 0 ? 0 : Body.Opacity;
        slide.X = fromX;
        slide.Y = fromY;
        Body.RenderTransform = slide;
        IsHitTestVisible = visible;
        void Complete()
        {
            if (slideVersion != version || closed) return;
            Opacity = visible ? 1 : 0;
            Topmost = top && visible;
            if (IsVisible)
            {
                var handle=new System.Windows.Interop.WindowInteropHelper(this).Handle;
                if (!visible) Display.SetWindowPos(handle,1,0,0,0,0,0x213);
                else if (top && !Display.IsTopmost(handle))
                    Display.RaiseOverlay(handle);
                Timing.Mark(visible ? "dock-visible" : "dock-hidden",handle);
            }
            Body.RenderTransform = Transform.Identity;
            Body.BeginAnimation(OpacityProperty,null);
            Body.Opacity = 1;
        }
        if (!animate || Dock.ReducedMotion || !IsVisible) { Complete(); return; }
        bool horizontal=x!=0;
        double start=horizontal ? fromX : fromY;
        double end=visible ? 0 : (x+y)*distance;
        double remaining=Math.Max(Math.Abs(start-end)/distance,Math.Abs(alpha-(visible ? 1 : 0)));
        int travel=PanelMotion.DurationFor(visible ? 175 : 145,remaining);
        Body.Opacity = alpha;
        Body.BeginAnimation(OpacityProperty,PanelMotion.Fade(alpha,visible?1:0,
            Math.Min(travel,PanelMotion.DurationFor(visible ? 120 : 145,remaining)),old!=null));
        if (visible)
        {
            Topmost = true;
            Opacity = 1;
            Surface.Prime();
            Display.RaiseOverlay(new System.Windows.Interop.WindowInteropHelper(this).Handle);
        }
        else StopLens();
        var transform = new DoubleAnimation(start,end,TimeSpan.FromMilliseconds(travel))
        {
            EasingFunction = old!=null ? new SineEase { EasingMode=EasingMode.EaseInOut }
                : new CubicEase { EasingMode = visible ? EasingMode.EaseOut : EasingMode.EaseInOut }
        };
        transform.Completed += (_, _) => Complete();
        slide.BeginAnimation(horizontal ? TranslateTransform.XProperty : TranslateTransform.YProperty, transform);
    }
}
