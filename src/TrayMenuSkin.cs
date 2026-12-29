using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace IDock;

// The native popup keeps capture, keyboard focus, command IDs and selection.
// Paint only when all its text rows and hit rectangles are available.
internal sealed class TrayMenuSkin : IDisposable
{
    private delegate void Notify(nint hook,uint kind,nint hwnd,int obj,int child,uint thread,uint time);
    private delegate bool Visit(nint hwnd,nint data);
    [DllImport("user32")] private static extern bool EnumWindows(Visit callback,nint data);
    [DllImport("user32")] private static extern nint SetWinEventHook(uint first,uint last,nint mod,Notify callback,uint pid,uint thread,uint flags);
    [DllImport("user32")] private static extern bool UnhookWinEvent(nint hook);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern int GetClassName(nint h,StringBuilder name,int size);
    [DllImport("user32")] private static extern nint SendMessageTimeout(nint h,uint msg,nint w,nint l,uint flags,uint timeout,out nint result);
    [DllImport("user32")] private static extern int GetMenuItemCount(nint menu);
    [DllImport("user32")] private static extern bool GetMenuItemRect(nint hwnd,nint menu,uint index,out PixelRect rect);
    [DllImport("user32")] private static extern uint GetMenuState(nint menu,uint item,uint flags);
    [DllImport("user32")] private static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32")] private static extern int GetWindowRgnBox(nint hwnd,out PixelRect rect);
    [DllImport("user32")] private static extern bool SetWindowPos(nint hwnd,nint after,int x,int y,int w,int h,uint flags);
    [DllImport("user32",EntryPoint="GetWindowLongW")] private static extern int Style(nint hwnd,int index);
    [DllImport("user32",EntryPoint="SetWindowLongW")] private static extern int SetStyle(nint hwnd,int index,int value);

    private readonly DesktopPreferences prefs;
    private readonly bool motion;
    private readonly GlassPanel.Scene? scene;
    private readonly Notify events;
    private nint hook,showHook;
    private const uint ObjectShow=0x8002;
    private PixelRect tray;
    private readonly DispatcherTimer pulse = new(DispatcherPriority.Input) { Interval=TimeSpan.FromMilliseconds(32) };
    private readonly Dictionary<nint,Popup> menus=[];
    private long until=long.MaxValue;
    private sealed record Popup(Window View,nint Menu,PixelRect Bounds,Border[] Rows,MenuEntry[] Commands);
    internal int Count => menus.Count;
    internal bool Observed { get; private set; }
    internal static int Attached { get; private set; }

    internal TrayMenuSkin(DesktopPreferences prefs,bool motion,GlassPanel.Scene? scene)
    {
        this.prefs=prefs;
        this.motion=motion;
        this.scene=scene;
        events=OnEvent;
        pulse.Tick+=(_,_)=>Refresh();
        // Observe native menus even when high contrast disables the skin.
        hook=SetWinEventHook(3,7,0,events,0,0,2);
    }
    private int ownerPid;
    private string? panelPath;
    private readonly HashSet<nint> existing=[];
    private long panelDeadline;
    private nint panel;
    private long nextMove;
    private int panelPid;
    private PixelRect? work;
    internal void Follow(PixelRect rect,int pid=0,string? path=null)
    {
        tray=rect;
        int x=tray.Left+tray.Width/2,y=tray.Top+tray.Height/2;
        work=Display.All().FirstOrDefault(d=>d.Bounds.Covers(new(x,y,x+1,y+1)))?.Work;
        ownerPid=pid;
        panelPath=path;
        if (pid==0 && path==null) return;
        // Some apps use independent top-level windows for their tray menus.
        // Never relocate a window that was already visible before this click.
        EnumWindows((h,_)=>{ if (IsWindowVisible(h)) existing.Add(h); return true; },0);
        panelDeadline=Environment.TickCount64+1100;
        // A popup can be painted before it takes focus. Listen only during
        // this right-click, and scope to the callback owner when known.
        showHook=SetWinEventHook(ObjectShow,ObjectShow,0,events,(uint)pid,0,2);
        pulse.Start();
    }

    private void StopWatchingShow()
    {
        if (showHook==0) return;
        UnhookWinEvent(showHook);
        showHook=0;
    }

    internal static bool PanelStyle(string cls,uint style,uint extended,bool clipped=false)
    {
        const uint popup=0x80000000, caption=0xc00000, child=0x40000000, resizable=0x40000;
        const uint minimized=0x20000000, disabled=0x8000000, minMaxButtons=0x30000;
        const uint topmost=8, tool=0x80, dialog=1, noActivate=0x08000000;
        if (cls is "#32768" or "#32770" or "tooltips_class32" || (extended&(dialog|noActivate))!=0 ||
            (style&(child|resizable|disabled|minimized|minMaxButtons))!=0) return false;
        if ((style&caption)==caption) return clipped && (extended&topmost)!=0;
        return (style&popup)!=0 && (extended&(topmost|tool))!=0;
    }

    private void CheckPanel(nint shown=0)
    {
        long now=Environment.TickCount64;
        if (now>=panelDeadline || now<nextMove) return;
        nint h=panel!=0 ? panel : shown!=0 ? shown : NativeWindows.ForegroundHandle;
        if (h==0 || existing.Contains(h) || !IsWindowVisible(h)) return;
        if (WindowTarget.GetWindowThreadProcessId(h,out int pid)==0 || pid==Environment.ProcessId) return;
        if (panel!=0 && (pid!=panelPid || EdgeBehavior.PointerPressed())) { panelDeadline=0; return; }
        if (!Display.GetWindowRect(h,out var bounds) || bounds.Width<48 || bounds.Height<24) return;
        // The window region excludes transparent margins, which can be much
        // larger than the visible flyout. It is relative to the window origin.
        PixelRect? region=GetWindowRgnBox(h,out var r)>1 && r.Width>=48 && r.Height>=24 &&
            r.Left>=0 && r.Top>=0 && r.Right<=bounds.Width && r.Bottom<=bounds.Height ? r : null;
        if (panel==0)
        {
            var cls=new StringBuilder(64);
            bool clipped=region is { } box && (bounds.Width-box.Width>16 || bounds.Height-box.Height>16);
            if (GetClassName(h,cls,64)==0 ||
                !PanelStyle(cls.ToString(),(uint)Style(h,-16),(uint)Style(h,-20),clipped)) return;
            if (ownerPid!=0 ? pid!=ownerPid : panelPath==null ||
                !panelPath.Equals(NativeWindows.ProcessInfo(pid)?.Path,StringComparison.OrdinalIgnoreCase)) return;
            panel=h;
            panelPid=pid;
            Observed=true;
            StopWatchingShow();
            // A DPI change can resize the host and update its region in
            // separate turns. Recheck the same popup until it settles.
            panelDeadline=now+650;
        }
        if (MoveToTray(h,bounds,region)) nextMove=now+60;
    }
    internal void Finish()
    {
        // Some applications dismiss overflow before creating the menu.
        until=Environment.TickCount64+900;
        pulse.Start();
    }
    private void OnEvent(nint id,uint kind,nint hwnd,int obj,int child,uint thread,uint time)
    {
        if (hook==0 || hwnd==0) return;
        if (kind==ObjectShow)
        {
            if (id==showHook && obj==0 && child==0 && panel==0) CheckPanel(hwnd);
            return;
        }
        if (kind==3) { CheckPanel(); return; } // EVENT_SYSTEM_FOREGROUND
        if (kind is 4 or 5) return;
        if (kind==7) { Remove(hwnd); return; }
        if (menus.Count==0 && Environment.TickCount64>until) return;
        if (!EdgeBehavior.GetCursorPos(out var pos)) return;
        bool Inside(PixelRect r)=>pos.X>=r.Left && pos.X<r.Right && pos.Y>=r.Top && pos.Y<r.Bottom;
        if (ownerPid!=0)
        {
            if (WindowTarget.GetWindowThreadProcessId(hwnd,out var pid)==0 || pid!=ownerPid) return;
        }
        else if (!Inside(tray) && !menus.Values.Any(m=>Inside(m.Bounds))) return;
        var cls=new StringBuilder(64);
        if (GetClassName(hwnd,cls,64)==0 || cls.ToString()!="#32768") { CheckPanel(); return; }
        bool root=!Observed;
        panelDeadline=0;
        StopWatchingShow();
        Observed=true;
        Application.Current.Dispatcher.BeginInvoke(DispatcherPriority.Loaded,()=>TryShow(hwnd,root));
    }

    internal static PixelRect Anchor(PixelRect menu,PixelRect target,PixelRect work,PixelRect? region=null)
    {
        if (region is { } box)
        {
            var visible=new PixelRect(menu.Left+box.Left,menu.Top+box.Top,menu.Left+box.Right,menu.Top+box.Bottom);
            var placed=Anchor(visible,target,work);
            int dx=placed.Left-visible.Left,dy=placed.Top-visible.Top;
            return new(menu.Left+dx,menu.Top+dy,menu.Right+dx,menu.Bottom+dy);
        }
        int x=target.Left+target.Width/2, y=target.Top+target.Height/2;
        // Preserve the application's own alignment, including a small gap
        // and a panel centered above or below the clicked icon.
        int gap=target.Height;
        if (menu.Width>work.Width || menu.Height>work.Height ||
            work.Covers(menu) && menu.Left<=x+gap && menu.Right>=x-gap &&
            (Math.Abs(menu.Top-y)<=gap || Math.Abs(menu.Bottom-y)<=gap))
            return menu;
        int left=Math.Clamp(x+menu.Width<=work.Right ? x : x-menu.Width,work.Left,work.Right-menu.Width);
        int top=Math.Clamp(y+menu.Height<=work.Bottom ? y : y-menu.Height,work.Top,work.Bottom-menu.Height);
        return new(left,top,left+menu.Width,top+menu.Height);
    }

    private bool MoveToTray(nint hwnd,PixelRect bounds,PixelRect? region=null)
    {
        if (work is not { } area) return false;
        var dest=Anchor(bounds,tray,area,region);
        // Asynchronous position only. Preserve size, focus and z-order.
        return dest!=bounds && SetWindowPos(hwnd,0,dest.Left,dest.Top,0,0,0x4015);
    }

    internal bool TryShow(nint hwnd,bool root=false)
    {
        if (hook==0 || menus.ContainsKey(hwnd) || !IsWindowVisible(hwnd)) return false;
        var name=new StringBuilder(64);
        if (GetClassName(hwnd,name,64)==0 || name.ToString()!="#32768" ||
            !Display.GetWindowRect(hwnd,out var rect) || rect.Width<=0 || rect.Height<=0 ||
            SendMessageTimeout(hwnd,0x01E1,0,0,0x22,30,out nint menu)==0 || menu==0) return false;
        // Move the actual root menu before sampling its hit rectangles. Leave
        // submenus, custom windows and unrelated foreground processes alone.
        if (root && WindowTarget.GetWindowThreadProcessId(hwnd,out int pid)!=0 &&
            (ownerPid!=0 ? pid==ownerPid :
                WindowTarget.GetWindowThreadProcessId(NativeWindows.ForegroundHandle,out int active)!=0 && active==pid))
        {
            if (MoveToTray(hwnd,rect))
            {
                var retry=new DispatcherTimer { Interval=TimeSpan.FromMilliseconds(32) };
                retry.Tick+=(_,_)=>{
                    retry.Stop();
                    if (hook!=0 && IsWindowVisible(hwnd) &&
                        SendMessageTimeout(hwnd,0x01E1,0,0,0x22,30,out var current)!=0 && current==menu)
                        TryShow(hwnd);
                };
                retry.Start();
                return false;
            }
        }
        if (SystemParameters.HighContrast) return false;
        var items=AppMenus.Read(menu);
        if (items.Length==0 || items.Length!=GetMenuItemCount(menu)) return false;
        var display=Display.All().FirstOrDefault(d=>d.Bounds.Covers(rect));
        if (display==null) return false;
        double dpi=display.Scale;
        var canvas=new Canvas();
        var rows=new Border[items.Length];
        for (int i=0;i<items.Length;i++)
        {
            var entry=items[i];
            if (!GetMenuItemRect(0,menu,(uint)i,out var hit) || !rect.Covers(hit) || hit.Height<=0 ||
                hit.Width<rect.Width*.8 || hit.Width/dpi<76 || !entry.Separator && hit.Height/dpi<15) return false;
            var row=new Border { Width=hit.Width/dpi, Height=hit.Height/dpi, CornerRadius=new(6) };
            if (entry.Separator)
            {
                var rule=new Border { Height=1,Margin=new Thickness(9,0,9,0),Opacity=.18 };
                rule.SetResourceReference(Border.BackgroundProperty,"Ink");
                row.Child=rule;
            }
            else
            {
                var line=new DockPanel { Margin=new Thickness(5,0,5,0),VerticalAlignment=VerticalAlignment.Center };
                var parts=entry.Label.Split('\t',2);
                var suffix=new TextBlock { Text=entry.SubMenu!=0 ? "›" : parts.Length>1 ? parts[1] : "",Opacity=.78 };
                DockPanel.SetDock(suffix,Dock.Right);
                line.Children.Add(suffix);
                line.Children.Add(new TextBlock { Text=entry.Checked?"✓":"",Width=19 });
                line.Children.Add(new TextBlock { Text=parts[0],Margin=new Thickness(0,0,5,0) });
                foreach (TextBlock text in line.Children) text.SetResourceReference(TextBlock.ForegroundProperty,"Ink");
                line.Measure(new Size(double.PositiveInfinity,double.PositiveInfinity));
                if (line.DesiredSize.Width>row.Width || line.DesiredSize.Height>row.Height+1) return false;
                row.Child=line;
                GlassPanel.SetLocalContrast(row,true);
            }
            Canvas.SetLeft(row,(hit.Left-rect.Left)/dpi);
            Canvas.SetTop(row,(hit.Top-rect.Top)/dpi);
            canvas.Children.Add(row);
            rows[i]=row;
        }
        var glass=new GlassPanel { Child=canvas };
        var overlay=new Window
        {
            WindowStyle=WindowStyle.None, ResizeMode=ResizeMode.NoResize, ShowInTaskbar=false, ShowActivated=false,
            Topmost=true, AllowsTransparency=true, IsHitTestVisible=false, Focusable=false,
            Width=rect.Width/dpi, Height=rect.Height/dpi, Left=rect.Left/dpi,Top=rect.Top/dpi,
            Background=GlassPanel.Brush(GlassPanel.Light(prefs)?"#F7F8FA":"#25262A"),
            FontFamily=new FontFamily("Segoe UI Variable Text, Microsoft YaHei UI"),FontSize=13, Content=glass,Opacity=0
        };
        DockWindow.Palette(overlay,prefs);
        if (scene!=null) overlay.Resources["GlassScene"]=scene;
        glass.ApplyPanel(prefs);
        glass.CornerRadius=new(8);
        nint handle=new WindowInteropHelper(overlay).EnsureHandle();
        const int passthrough=0x080000a0;
        SetStyle(handle,-20,Style(handle,-20)|passthrough);
        if ((Style(handle,-20)&passthrough)!=passthrough) { overlay.Close(); return false; }
        overlay.Show();
        Display.Move(overlay,rect.Left,rect.Top,rect.Width,rect.Height);
        menus[hwnd]=new(overlay,menu,rect,rows,items);
        Attached++;
        overlay.Opacity=1;
        if (motion) overlay.BeginAnimation(Window.OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(95))
            { FillBehavior=FillBehavior.Stop });
        pulse.Start();
        Refresh();
        return menus.ContainsKey(hwnd);
    }

    private void Refresh()
    {
        CheckPanel();
        if (Environment.TickCount64>=panelDeadline) StopWatchingShow();
        foreach (var (hwnd,popup) in menus.ToArray())
        {
            if (!IsWindowVisible(hwnd) || !Display.GetWindowRect(hwnd,out var bounds) || bounds!=popup.Bounds ||
                !popup.Commands.SequenceEqual(AppMenus.Read(popup.Menu)) || SystemParameters.HighContrast)
            { Remove(hwnd); continue; }
            for (int i=0;i<popup.Rows.Length;i++)
            {
                uint state=GetMenuState(popup.Menu,(uint)i,0x400);
                var row=popup.Rows[i];
                if (state==uint.MaxValue) { Remove(hwnd); break; }
                row.Opacity=(state&3)==0 ? 1 : .46;
                bool selected=(state&0x80)!=0;
                if (selected && row.Background==null) row.SetResourceReference(Border.BackgroundProperty,"Selection");
                else if (!selected && row.Background!=null) row.ClearValue(Border.BackgroundProperty);
            }
        }
        if (menus.Count!=0) return;
        if (Environment.TickCount64>until) Dispose();
        else if (until==long.MaxValue && Environment.TickCount64>=panelDeadline) pulse.Stop();
    }
    private void Remove(nint hwnd)
    {
        if (menus.Remove(hwnd,out var menu)) menu.View.Close();
    }
    public void Dispose()
    {
        pulse.Stop();
        StopWatchingShow();
        if (hook!=0) { UnhookWinEvent(hook); hook=0; }
        foreach (var key in menus.Keys.ToArray()) Remove(key);
    }
}
