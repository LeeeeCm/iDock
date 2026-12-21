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

    private readonly record struct Claim(PixelRect Bounds,int Before,int Applied);
    private readonly Dictionary<nint,Claim> active=[];

    internal static PixelRect Reserve(Display screen) => screen.Work with
    {
        Top=Math.Max(screen.Work.Top,screen.Bounds.Top+AppBars.MenuHeight(screen))
    };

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

    internal bool Update(bool enabled)
    {
        if (!enabled && active.Count==0) return false;
        var screens=Display.All();
        bool changed=false;
        foreach (var screen in screens)
        {
            var work=screen.Work;
            if (active.TryGetValue(screen.Handle,out var claim))
            {
                if (claim.Bounds==screen.Bounds && work.Top==claim.Applied)
                {
                    int top=enabled ? Math.Max(claim.Before,screen.Bounds.Top+AppBars.MenuHeight(screen)) : claim.Before;
                    if (top!=work.Top)
                    {
                        if (!Set(screen,work with { Top=top })) continue;
                        changed=true;
                    }
                    if (enabled) active[screen.Handle]=claim with { Applied=top };
                    else active.Remove(screen.Handle);
                    continue;
                }
                // The display was replaced or another component moved the top.
                active.Remove(screen.Handle);
            }
            if (!enabled) continue;
            var desired=Reserve(screen);
            if (desired!=work && Set(screen,desired))
            {
                active[screen.Handle]=new(screen.Bounds,work.Top,desired.Top);
                changed=true;
            }
        }
        if (changed) RefreshDesktop();
        return changed;
    }

    internal static void RestoreAfterGuardFailure(Display[] baseline)
    {
        bool changed=false;
        foreach(var screen in Display.All())
        {
            var previous=baseline.FirstOrDefault(d=>d.Handle==screen.Handle && d.Bounds==screen.Bounds);
            if (previous==null || screen.Work.Top!=Reserve(previous).Top || screen.Work.Top<=previous.Work.Top) continue;
            changed |= Set(screen,screen.Work with { Top=previous.Work.Top });
        }
        if (changed) RefreshDesktop();
    }

    public void Dispose()=>Update(false);
}

internal sealed partial class NativeWindows
{
    [DllImport("dwmapi",EntryPoint="DwmGetWindowAttribute")]
    private static extern int Frame(nint hwnd,int attr,out PixelRect box,int bytes);

    // SPI without a broadcast is respected on the next maximize. Also fit
    // windows already maximized to the previous work area, retaining their
    // invisible resize borders, activation, z-order and restore placement.
    internal static void FitMaximized(Display screen,PixelRect work)
    {
        EnumWindows((h,state)=>
        {
            if (!IsZoomed(h) || !IsWindowVisible(h) || IsIconic(h) || !IsApp(h) ||
                (GetStyle(h,-16)&0x00c00000)==0 || MonitorFromWindow(h,0)!=screen.Handle ||
                DwmGetWindowAttribute(h,14,out int cloaked,4)!=0 || cloaked!=0 ||
                Frame(h,9,out var frame,16)!=0 || !Display.GetWindowRect(h,out var box)) return true;
            var old=screen.Work;
            if (Math.Abs(frame.Top-old.Top)>1 || Math.Abs(frame.Bottom-old.Bottom)>1 ||
                Math.Abs(frame.Left-old.Left)>1 || Math.Abs(frame.Right-old.Right)>1) return true;
            int dy=work.Top-frame.Top;
            if (dy!=0 && IsZoomed(h) && box.Height>dy)
                Display.SetWindowPos(h,0,box.Left,box.Top+dy,box.Width,box.Height-dy,0x4214);
            return true;
        },0);
    }
}
