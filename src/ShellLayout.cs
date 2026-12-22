using System.Windows.Interop;
using System.Windows.Threading;
using Microsoft.Win32;
using System.Runtime.InteropServices;

namespace IDock;

internal static class AppBars
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct Data
    {
        public int Size;
        public nint Window;
        public uint Callback,Edge;
        public PixelRect Box;
        public nint State;
        public Data(nint window)
        {
            Size=Marshal.SizeOf<Data>();
            Window=window;
        }
    }

    [DllImport("shell32",EntryPoint="SHAppBarMessage")]
    internal static extern nuint Message(uint code,ref Data data);
    internal static int MenuHeight(Display screen)=>screen.Px(31);
}

// This lease lives in the guardian. Its snapshot survives a crashed UI process.
internal sealed class NativeTaskbarMode
{
    private const string Advanced=@"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    private const string Location="TaskbarLocation";
    private readonly Tray tray;
    private readonly ExplorerTrays explorer=new();
    private readonly int originalState;
    private readonly int? originalLocation;
    private bool changedLocation,changedState;

    [DllImport("user32",CharSet=CharSet.Unicode)]
    private static extern nint SendMessageTimeout(nint window,uint msg,nint w,string setting,uint flags,uint timeout,out nint result);

    internal NativeTaskbarMode(Tray primary)
    {
        tray=primary;
        originalState=ReadState();
        try
        {
            using var key=Registry.CurrentUser.OpenSubKey(Advanced);
            if (key?.GetValue(Location) is int edge and >=0 and <=3) originalLocation=edge;
        }
        catch(Exception e) when (Unavailable(e)) { }
    }

    private static bool Unavailable(Exception e)=>e is UnauthorizedAccessException or System.IO.IOException or System.Security.SecurityException;
    private int ReadState()
    {
        var data=new AppBars.Data(tray.Handle);
        return (int)AppBars.Message(4,ref data);
    }
    private void SetState(int state)
    {
        var data=new AppBars.Data(tray.Handle) { State=state };
        AppBars.Message(10,ref data); // ABM_SETSTATE
    }
    private void SetLocation(int value,bool restoring)
    {
        // Only Windows builds which already expose the four-edge setting.
        // Never rewrite StuckRects, restart Explorer or move another shell.
        if (originalLocation==null) return;
        try
        {
            using var key=Registry.CurrentUser.OpenSubKey(Advanced,true);
            if (key?.GetValue(Location) is not int current || current==value || restoring && current!=3) return;
            key.SetValue(Location,value,RegistryValueKind.DWord);
            changedLocation=true;
            SendMessageTimeout(tray.Handle,0x1a,0,"TraySettings",0x22,250,out _);
        }
        catch(Exception e) when (Unavailable(e)) { }
    }
    internal bool Apply()
    {
        if (!explorer.Exists(tray)) return false;
        var data=new AppBars.Data(tray.Handle);
        if (AppBars.Message(5,ref data)!=0 && data.Edge!=3) SetLocation(3,false);
        int state=ReadState();
        Timing.Mark("taskbar-state",state);
        if ((state&1)==0)
        {
            changedState=true;
            SetState(state|1);
        }
        return explorer.Exists(tray) && (ReadState()&1)!=0;
    }
    internal void Restore(bool fallback=false)
    {
        if (!explorer.Exists(tray)) return;
        if ((changedLocation || fallback) && originalLocation is int edge) SetLocation(edge,true);
        if ((changedState || fallback) && ReadState()!=originalState) SetState(originalState);
    }
}

// Recreating an AppBar wakes Explorer's primary and secondary auto-hide bars.
// Change only the top inset of each work area, for this session only. Keep
// the other three edges intact, including reservations made by other apps.
internal sealed class MenuReservations : IDisposable
{
    [DllImport("user32")] private static extern nint GetShellWindow();
    [DllImport("user32",CharSet=CharSet.Unicode)]
    private static extern nint SendMessageTimeout(nint hwnd,uint msg,nint w,nint l,uint flags,uint timeout,out nint result);
    [DllImport("user32",CharSet=CharSet.Unicode)]
    private static extern bool PostMessage(nint hwnd,uint msg,nint w,nint l);
    [DllImport("user32",EntryPoint="SystemParametersInfoW",SetLastError=true)]
    private static extern bool SetWorkArea(uint code,uint param,ref PixelRect area,uint flags);

    internal readonly record struct Claim(int Before,int Applied);
    private readonly Dictionary<string,Claim> active=[];

    private static bool Set(Display screen,PixelRect work)
    {
        if (work.Width<=0 || work.Height<=0) return false;
        if (SetWorkArea(0x2f,0,ref work,0))
        {
            NativeWindows.FitMaximized(screen,work);
            return true;
        }
        Timing.Mark("workarea-error",Marshal.GetLastWin32Error());
        return false;
    }

    // Explorer computes a single desktop grid spanning all monitors. Publish
    // the complete set of work areas together, without waking the taskbars.
    private static void RefreshDesktop()
    {
        var desktop=GetShellWindow();
        const uint settingChange=0x1a;
        const int workArea=0x2f;
        if (desktop!=0 && SendMessageTimeout(desktop,settingChange,workArea,0,0x22,200,out _)==0)
        {
            // A busy desktop can handle the update once its queue drains.
            if (desktop==GetShellWindow()) PostMessage(desktop,settingChange,workArea,0);
            Timing.Mark("desktop-refresh-timeout");
        }
    }

    // Insets are monitor-relative. Resizing or moving a display must not
    // discard ownership of an unchanged strip. A foreign top always wins
    // on release, and the other three edges come from the live work area.
    internal static (int Top,Claim? Next) Plan(Display screen,Claim? previous,bool enabled)
    {
        int current=screen.Work.Top-screen.Bounds.Top;
        int before=previous is { } claim && current==claim.Applied ? claim.Before : current;
        int target=enabled ? Math.Max(before,AppBars.MenuHeight(screen)) : before;
        return (screen.Bounds.Top+target,target>before ? new Claim(before,target) : null);
    }

    private bool enabled,updating,disposed;
    private readonly Func<bool> trayShown;
    private readonly DispatcherTimer settle=new() { Interval=TimeSpan.FromMilliseconds(80) };
    private long? deferredSince;
    private readonly HwndSource listener=new(new HwndSourceParameters("iDock work area")
    {
        WindowStyle=unchecked((int)0x80000000),ExtendedWindowStyle=0x08000080,Width=1,Height=1
    });

    internal MenuReservations(Func<bool> trayShown)
    {
        this.trayShown=trayShown;
        listener.AddHook(Receive);
        settle.Tick+=(_,_) =>
        {
            settle.Stop();
            if (enabled && !disposed) Update(true);
        };
    }

    internal void CheckAfterTrayChange()
    {
        if (!enabled || disposed) return;
        settle.Stop();
        settle.Start();
    }

    // A top-level, hidden guard window receives broadcasts even if the UI
    // is busy. Repair immediately unless Explorer is still moving the trays.
    private nint Receive(nint hwnd,int message,nint w,nint l,ref bool handled)
    {
        if (enabled && !updating && !disposed &&
            (message is 0x007e or 0x02e0 || message==0x001a && (w==0 || w==0x2f) ||
             message==0x0218 && w is 6 or 7 or 18)) Update(true);
        return 0;
    }

    internal bool Update(bool reserve)
    {
        if (disposed || updating) return true;
        enabled=reserve;
        if (!enabled)
        {
            settle.Stop();
            deferredSince=null;
        }
        if (!enabled && active.Count==0) return true;
        updating=true;
        try
        {
            var screens=Display.All();
            if (screens.Length==0) return false;
            bool changed=false,ok=true,deferred=false;
            long now=Environment.TickCount64;
            // Even a constant stream of events must allow a bounded retry.
            bool canDefer=deferredSince==null || now-deferredSince.Value<4000;
            foreach (var screen in screens)
            {
                bool owned=active.TryGetValue(screen.Device,out var claim);
                var (top,next)=Plan(screen,owned ? claim : null,enabled);
                if (top!=screen.Work.Top)
                {
                    // Writing SPI_SETWORKAREA inside an Explorer show animation
                    // can restart it on both displays. Only defer reassertions,
                    // never the user's enable/disable or DPI changes.
                    if (canDefer && owned && enabled && next?.Applied==claim.Applied && (settle.IsEnabled || trayShown()))
                    {
                        deferred=true;
                        if (!settle.IsEnabled) settle.Start();
                        continue;
                    }
                    if (!Set(screen,screen.Work with { Top=top })) { ok=false; continue; }
                    changed=true;
                }
                if (next is { } entry) active[screen.Device]=entry;
                else active.Remove(screen.Device);
            }
            deferredSince=deferred ? deferredSince??now : null;
            if (changed) RefreshDesktop();
            return ok;
        }
        finally { updating=false; }
    }

    internal static void RestoreAfterGuardFailure(Display[] baseline)
    {
        bool changed=false;
        foreach(var screen in Display.All())
        {
            var previous=baseline.FirstOrDefault(d=>d.Device==screen.Device);
            if (previous==null || screen.Work.Top-screen.Bounds.Top!=AppBars.MenuHeight(screen)) continue;
            int top=screen.Bounds.Top+(previous.Work.Top-previous.Bounds.Top);
            if (top<screen.Work.Top) changed |= Set(screen,screen.Work with { Top=top });
        }
        if (changed) RefreshDesktop();
    }

    public void Dispose()
    {
        if (disposed) return;
        Update(false);
        disposed=true;
        listener.Dispose();
    }
}

internal sealed partial class NativeWindows
{
    [DllImport("dwmapi",EntryPoint="DwmGetWindowAttribute")]
    private static extern int Frame(nint hwnd,int attr,out PixelRect box,int bytes);

    // Allow non-client shadows and DPI rounding. A maximized window can
    // already have been moved by Windows when the shell operation returns.
    internal static bool NeedsFit(Display screen,PixelRect work,PixelRect frame)
    {
        var old=screen.Work;
        int tolerance=screen.Px(8);
        return old.Top!=work.Top && Math.Abs(frame.Top-work.Top)>1 &&
            Math.Abs(frame.Top-old.Top)<=tolerance && Math.Abs(frame.Bottom-old.Bottom)<=tolerance &&
            Math.Abs(frame.Left-old.Left)<=tolerance && Math.Abs(frame.Right-old.Right)<=tolerance;
    }

    internal static void FitMaximized(Display screen,PixelRect work)
    {
        EnumWindows((h,state)=>
        {
            if (!IsZoomed(h) || !IsWindowVisible(h) || IsIconic(h) || !IsApp(h) ||
                (GetStyle(h,-16)&0x00c00000)==0 || MonitorFromWindow(h,0)!=screen.Handle ||
                DwmGetWindowAttribute(h,14,out int cloaked,4)!=0 || cloaked!=0 ||
                Frame(h,9,out var frame,16)!=0 || !Display.GetWindowRect(h,out var box)) return true;
            if (!NeedsFit(screen,work,frame)) return true;
            int dy=work.Top-frame.Top;
            if (dy!=0 && IsZoomed(h) && box.Height>dy)
                Display.SetWindowPos(h,0,box.Left,box.Top+dy,box.Width,box.Height-dy,0x4214);
            return true;
        },0);
    }
}
