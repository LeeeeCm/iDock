using System.ComponentModel;
using System.Runtime.InteropServices;

namespace IDock;

internal sealed partial class NativeWindows
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Placement
    {
        internal int Length,Flags,Show;
        internal EdgeBehavior.CursorPoint Minimum,Maximum;
        internal PixelRect Normal;
    }
    [DllImport("user32")] private static extern bool GetWindowPlacement(nint hwnd,ref Placement placement);
    [DllImport("user32")] private static extern bool SetWindowPlacement(nint hwnd,ref Placement placement);

    internal static WindowRef Preferred(WindowRef[] windows,nint monitor,nint from)
    {
        var local=monitor==0 ? windows : windows.Where(w=>w.Monitor==monitor).ToArray();
        var candidates=local.Length>0 ? local : windows;
        return candidates.FirstOrDefault(w=>w.Handle==from) ??
            candidates.FirstOrDefault(w=>!Minimized(w)) ?? candidates[0];
    }

    // Normal app restore rectangles are in workspace coordinates.
    internal static bool Place(LaunchTarget target,WindowRef window,Display destination)
    {
        var h=window.Handle;
        nint previous=MonitorFromWindow(h,2);
        if (!SameWindow(window,Inspect(target,h))) return false;
        if (previous==destination.Handle) return true;
        var monitors=Display.All();
        var source=monitors.FirstOrDefault(m=>m.Handle==previous);
        var screen=monitors.FirstOrDefault(m=>m.Handle==destination.Handle);
        if (source==null || screen==null ||
            !IsWindowEnabled(h) || EdgeBehavior.Covers(InspectFront(h),source)) return false;
        var placement=new Placement { Length=Marshal.SizeOf<Placement>() };
        if (!GetWindowPlacement(h,ref placement)) return false;
        var box=placement.Normal;
        if (box.Width<1 || box.Height<1) return false;
        // Per-monitor aware applications apply the DPI change themselves.
        // Center for their final size without scaling the request twice.
        double ratio=screen.Scale/source.Scale;
        int w=Math.Min((int)(screen.Work.Width/Math.Max(1,ratio)),box.Width);
        int height=Math.Min((int)(screen.Work.Height/Math.Max(1,ratio)),box.Height);
        int x=screen.Bounds.Left+(screen.Work.Width-(int)(w*ratio))/2;
        int y=screen.Bounds.Top+(screen.Work.Height-(int)(height*ratio))/2;
        if (IsZoomed(h)) { w=(int)Math.Round(w*ratio); height=(int)Math.Round(height*ratio); }
        placement.Normal=new(x,y,x+w,y+height);
        placement.Flags=(placement.Flags&2)|4; // retain restore-to-maximized, post asynchronously
        if (IsIconic(h)) placement.Show=7;
        else if (!IsZoomed(h)) placement.Show=4;
        if (!SetWindowPlacement(h,ref placement)) return false;
        if (placement.Show!=3) return true;
        var work=screen.Work;
        return Display.SetWindowPos(h,0,work.Left,work.Top,work.Width,work.Height,0x4214);
    }

    internal static async Task PlaceNew(LaunchTarget target,int pid,long born,Display screen)
    {
        for (int i=0;i<35;i++)
        {
            await Task.Delay(i<10 ? 70 : 250).ConfigureAwait(false);
            try
            {
                if (ProcessInfo(pid)?.Born!=born) return;
                WindowRef? window=null;
                EnumWindows((hwnd,_)=>
                {
                    if (GetWindowThreadProcessId(hwnd,out int current)!=0 && current==pid &&
                        !IsIconic(hwnd) && Inspect(target,hwnd) is { } found && found.Born==born)
                        window=found;
                    return window==null;
                },0);
                if (window==null) continue;
                Place(target,window,screen);
                return;
            }
            catch (Win32Exception) { return; }
        }
    }
}
