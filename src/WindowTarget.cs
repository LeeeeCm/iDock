using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using IDock.Controls;

namespace IDock;

// Let the Windows compositor perform its normal minimize and restore animation.
// Register only the primary Dock, and answer for the source window's monitor.
internal sealed class WindowTarget : IDisposable
{
    [DllImport("user32")] private static extern bool RegisterShellHookWindow(nint window);
    [DllImport("user32")] private static extern bool DeregisterShellHookWindow(nint window);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern int RegisterWindowMessage(string name);
    [DllImport("kernel32")] private static extern void GetCurrentThreadStackLimits(out nuint low,out nuint high);
    [DllImport("user32")] internal static extern nint MonitorFromWindow(nint window,uint flags);
    [DllImport("user32")] internal static extern uint GetWindowThreadProcessId(nint window,out int pid);
    private readonly int message = RegisterWindowMessage("SHELLHOOK");
    private readonly HwndSource source;
    private readonly Func<nint,PixelRect?> locate;
    internal int Replies { get; private set; }
    internal WindowTarget(Window owner,Func<nint,PixelRect?> locate)
    {
        source=(HwndSource)PresentationSource.FromVisual(owner);
        this.locate=locate;
        if (message==0 || !RegisterShellHookWindow(source.Handle)) return;
        source.AddHook(Receive);
        registered=true;
    }
    private bool registered;

    internal static PixelRect Encode(PixelRect existing,PixelRect destination)
    {
        if (existing.Right!=0 || existing.Bottom!=0) return destination;
        // Windows 11 can deliver two signed, packed POINTS in this RECT.
        static int Pair(int a,int b) => (ushort)a | (b<<16);
        return new(Pair(destination.Left,destination.Top),Pair(destination.Right,destination.Bottom),0,0);
    }

    private nint Receive(nint hwnd,int msg,nint w,nint l,ref bool handled)
    {
        if (msg!=message || w!=5 || !registered) return 0;
        Timing.Mark("window-query");
        GetCurrentThreadStackLimits(out var low,out var high);
        if ((nuint)l<low || (nuint)l>high-(nuint)(IntPtr.Size+16) || l%IntPtr.Size!=0) return 0;
        nint app=Marshal.ReadIntPtr(l);
        if (app==0 || locate(app) is not { } rect || rect.Width<=0 || rect.Height<=0 ||
            rect.Left<short.MinValue || rect.Top<short.MinValue || rect.Right>short.MaxValue || rect.Bottom>short.MaxValue) return 0;
        var pointer=l+IntPtr.Size;
        var existing=Marshal.PtrToStructure<PixelRect>(pointer);
        Marshal.StructureToPtr(Encode(existing,rect),pointer,false);
        Replies++;
        Timing.Mark("window-target",rect.Top);
        handled=true;
        return 1;
    }

    public void Dispose()
    {
        if (!registered || source.IsDisposed) return;
        registered=false;
        source.RemoveHook(Receive);
        DeregisterShellHookWindow(source.Handle);
    }
}

public partial class DockWindow
{
    internal PixelRect? IconBounds(nint window,int pid,Display monitor)
    {
        string? key = running.FirstOrDefault(entry=>entry.Value.Windows.Any(w=>w.Handle==window && w.Pid==pid)).Key;
        if (!IsLoaded) return null;
        var button = key==null ? null : IconButtons(Dock).FirstOrDefault(b=>b.DataContext is DockItemState item && item.Id==key);
        if (button==null && OverflowItems.Any(i=>i.Id==key)) button=Overflow;
        // A fresh app may minimize before its first background window scan,
        // or while WPF is replacing item containers. Keep the same Dock edge.
        FrameworkElement anchor=button ?? (FrameworkElement)Surface;
        if (anchor.ActualWidth<1 || anchor.ActualHeight<1) return null;
        var center=anchor.PointToScreen(new(anchor.ActualWidth/2,anchor.ActualHeight/2));
        if (Body.RenderTransform is System.Windows.Media.TranslateTransform slide)
            center -= Body.PointToScreen(new())-Body.PointToScreen(new(-slide.X,-slide.Y));
        var bounds=monitor.Bounds;
        int size=Math.Clamp(monitor.Px(button?.ActualWidth ?? Dock.IconSize),1,Math.Min(bounds.Width,bounds.Height));
        int x=Math.Clamp((int)Math.Round(center.X-size/2d),bounds.Left,bounds.Right-size);
        int y=Math.Clamp((int)Math.Round(center.Y-size/2d),bounds.Top,bounds.Bottom-size);
        return new(x,y,x+size,y+size);
    }
}
