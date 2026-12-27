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

// One persistent shell registration per display. Explorer can now include
// the menu in its own work-area recalculations, even when no window moves.
// Keep the visual menu separate so hiding it for fullscreen never reallocates.
internal sealed class MenuAppBar : IDisposable
{
    private const int Callback=0x8000+201;
    private readonly HwndSource source;
    private readonly Action changed;
    private bool registered;
    internal PixelRect Bounds { get; }
    internal int Height { get; }

    internal MenuAppBar(Display screen,Action changed)
    {
        this.changed=changed;
        Bounds=screen.Bounds;
        Height=AppBars.MenuHeight(screen);
        source=new HwndSource(new HwndSourceParameters("iDock menu space")
        {
            WindowStyle=unchecked((int)0x80000000),ExtendedWindowStyle=0x08000080,
            PositionX=Bounds.Left,PositionY=Bounds.Top,Width=Bounds.Width,Height=Height
        });
        source.AddHook(Receive);
    }

    private nint Receive(nint hwnd,int msg,nint w,nint l,ref bool handled)
    {
        if (registered && msg==Callback && w==1) changed(); // ABN_POSCHANGED
        return 0;
    }

    internal bool Register()
    {
        var data=new AppBars.Data(source.Handle) { Callback=Callback,Edge=1 };
        registered=AppBars.Message(0,ref data)!=0;
        if (!registered) return false;
        data.Box=Bounds with { Bottom=Bounds.Top+Height };
        if (AppBars.Message(2,ref data)==0 || data.Box.Top!=Bounds.Top) return false;
        data.Box.Bottom=Bounds.Top+Height;
        if (AppBars.Message(3,ref data)==0 || data.Box.Top!=Bounds.Top || data.Box.Height!=Height) return false;
        return Display.SetWindowPos(source.Handle,0,data.Box.Left,data.Box.Top,data.Box.Width,data.Box.Height,0x14);
    }

    public void Dispose()
    {
        if (registered)
        {
            registered=false;
            var data=new AppBars.Data(source.Handle);
            AppBars.Message(1,ref data);
        }
        source.Dispose();
    }
}

// Keep a guarded fallback for shells which do not honor appbar registration
// and explicit work-area resets by third-party applications.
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
    private readonly Dictionary<string,MenuAppBar> bars=[];
    private readonly Dictionary<string,(PixelRect,int)> declined=[];
    // A quick off/on reversal changes the work area immediately but must
    // not repeatedly remove/recreate the shell registrations. Each such
    // operation starts Explorer's taskbar show animation on all displays.
    private readonly DispatcherTimer releaseBars=new() { Interval=TimeSpan.FromSeconds(2) };


    private void RegisterBars(Display[] screens)
    {
        foreach (var (device,bar) in bars.ToArray())
        {
            if ((enabled || releaseBars.IsEnabled) && screens.Any(d=>d.Device==device && d.Bounds==bar.Bounds && AppBars.MenuHeight(d)==bar.Height)) continue;
            bars.Remove(device);
            bar.Dispose();
        }
        if (!enabled) { declined.Clear(); return; }
        foreach (var screen in screens)
        {
            if (bars.ContainsKey(screen.Device) || declined.TryGetValue(screen.Device,out var failure) && failure==(screen.Bounds,AppBars.MenuHeight(screen)) ||
                screen.Work.Top!=screen.Bounds.Top) continue;
            var bar=new MenuAppBar(screen,CheckAfterTrayChange);
            if (bar.Register()) bars.Add(screen.Device,bar);
            else
            {
                bar.Dispose();
                declined[screen.Device]=(screen.Bounds,AppBars.MenuHeight(screen));
            }
        }
    }

    // Some shell clients undo SPI_SETWORKAREA from their settings callback.
    // Keep the first repair synchronous, then wait for a quiet interval on
    // only the affected monitor. Heartbeats must not extend that interval.
    private readonly Dictionary<string,long> lastRepair=[];
    private readonly Dictionary<string,long> pending=[];
    private readonly DispatcherTimer retry=new() { Interval=TimeSpan.FromMilliseconds(100) };

    private bool WaitForQuiet(string device,long now,bool broadcast)
    {
        if (!lastRepair.TryGetValue(device,out var last) || now-last>=4000) return false;
        if (!pending.TryGetValue(device,out long due) || broadcast)
            pending[device]=due=now+600;
        if (now>=due) return false;
        if (!retry.IsEnabled) retry.Start();
        return true;
    }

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
        releaseBars.Tick+=(_,_) =>
        {
            releaseBars.Stop();
            if (!disposed && !enabled) Update(false);
        };
        retry.Tick+=(_,_) =>
        {
            retry.Stop();
            if (enabled && !disposed) Update(true);
        };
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
             message==0x0218 && w is 6 or 7 or 18)) Update(true,message==0x001a);
        return 0;
    }

    internal bool Update(bool reserve,bool broadcast=false)
    {
        if (disposed || updating) return true;
        bool wasEnabled=enabled;
        if (reserve) releaseBars.Stop();
        else if (enabled && bars.Count!=0) releaseBars.Start();
        enabled=reserve;
        if (!enabled)
        {
            settle.Stop();
            retry.Stop();
            lastRepair.Clear();
            pending.Clear();
            deferredSince=null;
        }
        if (!enabled && active.Count==0 && bars.Count==0) return true;
        updating=true;
        try
        {
            var screens=Display.All();
            if (screens.Length==0) return false;
            foreach (var device in active.Keys.Where(key=>!screens.Any(d=>d.Device==key)).ToArray())
            {
                active.Remove(device);
                pending.Remove(device);
                lastRepair.Remove(device);
                declined.Remove(device);
            }
            if (!enabled || bars.Count!=screens.Length || screens.Any(d=>!bars.TryGetValue(d.Device,out var bar) ||
                bar.Bounds!=d.Bounds || bar.Height!=AppBars.MenuHeight(d)))
            {
                RegisterBars(screens);
                screens=Display.All();
            }
            bool changed=false,ok=true,deferred=false;
            long now=Environment.TickCount64;
            // Even a constant stream of events must allow a bounded retry.
            bool canDefer=deferredSince==null || now-deferredSince.Value<4000;
            foreach (var screen in screens)
            {
                bool owned=active.TryGetValue(screen.Device,out var claim);
                if (bars.ContainsKey(screen.Device) && screen.Work.Top<=screen.Bounds.Top+AppBars.MenuHeight(screen))
                {
                    owned=true;
                    claim=new Claim(0,AppBars.MenuHeight(screen));
                }
                var (top,next)=Plan(screen,owned ? claim : null,enabled);
                if (top!=screen.Work.Top)
                {
                    // Writing SPI_SETWORKAREA inside an Explorer show animation
                    // can restart it on both displays. Only defer reassertions,
                    // never the user's enable/disable or DPI changes.
                    bool repair=wasEnabled && owned && enabled && next?.Applied==claim.Applied;
                    if (canDefer && repair && (settle.IsEnabled || trayShown()))
                    {
                        deferred=true;
                        if (!settle.IsEnabled) settle.Start();
                        continue;
                    }
                    if (repair && WaitForQuiet(screen.Device,now,broadcast)) continue;
                    if (!Set(screen,screen.Work with { Top=top })) { ok=false; continue; }
                    if (repair) lastRepair[screen.Device]=now;
                    else lastRepair.Remove(screen.Device);
                    changed=true;
                }
                pending.Remove(screen.Device);
                if (next is { } entry) active[screen.Device]=entry;
                else { active.Remove(screen.Device); lastRepair.Remove(screen.Device); }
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
        enabled=false;
        releaseBars.Stop();
        Update(false);
        disposed=true;
        foreach (var bar in bars.Values) bar.Dispose();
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

    // DWM may still report the old frame after USER32 has already moved
    // the window. Applying the old delta to the new rectangle doubles it.
    internal static bool FrameCurrent(Display screen,PixelRect frame,PixelRect box)
    {
        int shadow=screen.Px(16);
        return Math.Abs(frame.Top-box.Top)<=shadow && Math.Abs(frame.Bottom-box.Bottom)<=shadow;
    }

    internal static void FitMaximized(Display screen,PixelRect work)
    {
        EnumWindows((h,state)=>
        {
            if (!IsZoomed(h) || !IsWindowVisible(h) || IsIconic(h) || !IsApp(h) ||
                (GetStyle(h,-16)&0x00c00000)==0 || MonitorFromWindow(h,0)!=screen.Handle ||
                DwmGetWindowAttribute(h,14,out int cloaked,4)!=0 || cloaked!=0 ||
                Frame(h,9,out var frame,16)!=0 || !Display.GetWindowRect(h,out var box)) return true;
            if (!NeedsFit(screen,work,frame) || !FrameCurrent(screen,frame,box)) return true;
            int dy=work.Top-frame.Top;
            if (dy!=0 && IsZoomed(h) && box.Height>dy)
                Display.SetWindowPos(h,0,box.Left,box.Top+dy,box.Width,box.Height-dy,0x4214);
            return true;
        },0);
    }
}
