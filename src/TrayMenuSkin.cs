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
    [DllImport("user32")] private static extern nint SetWinEventHook(uint first,uint last,nint mod,Notify callback,uint pid,uint thread,uint flags);
    [DllImport("user32")] private static extern bool UnhookWinEvent(nint hook);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern int GetClassName(nint h,StringBuilder name,int size);
    [DllImport("user32")] private static extern nint SendMessageTimeout(nint h,uint msg,nint w,nint l,uint flags,uint timeout,out nint result);
    [DllImport("user32")] private static extern int GetMenuItemCount(nint menu);
    [DllImport("user32")] private static extern bool GetMenuItemRect(nint hwnd,nint menu,uint index,out PixelRect rect);
    [DllImport("user32")] private static extern uint GetMenuState(nint menu,uint item,uint flags);
    [DllImport("user32")] private static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32",EntryPoint="GetWindowLongW")] private static extern int Style(nint hwnd,int index);
    [DllImport("user32",EntryPoint="SetWindowLongW")] private static extern int SetStyle(nint hwnd,int index,int value);

    private readonly DesktopPreferences prefs;
    private readonly bool motion;
    private readonly GlassPanel.Scene? scene;
    private readonly Notify events;
    private nint hook;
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
        hook=SetWinEventHook(6,7,0,events,0,0,2);
    }
    private int ownerPid;
    internal void Follow(PixelRect rect,int pid=0) { tray=rect; ownerPid=pid; }
    internal void Finish()
    {
        // Some applications dismiss overflow before creating the menu.
        until=Environment.TickCount64+900;
        pulse.Start();
    }
    private void OnEvent(nint id,uint kind,nint hwnd,int obj,int child,uint thread,uint time)
    {
        if (hook==0 || hwnd==0) return;
        if (kind==7) { Remove(hwnd); return; }
        if (menus.Count==0 && Environment.TickCount64>until) return;
        if (!EdgeBehavior.GetCursorPos(out var pos)) return;
        bool Inside(PixelRect r)=>pos.X>=r.Left && pos.X<r.Right && pos.Y>=r.Top && pos.Y<r.Bottom;
        if (ownerPid!=0)
        {
            if (WindowTarget.GetWindowThreadProcessId(hwnd,out var pid)==0 || pid!=ownerPid) return;
        }
        else if (!Inside(tray) && !menus.Values.Any(m=>Inside(m.Bounds))) return;
        Observed=true;
        Application.Current.Dispatcher.BeginInvoke(DispatcherPriority.Loaded,()=>TryShow(hwnd));
    }

    internal bool TryShow(nint hwnd)
    {
        if (hook==0 || menus.ContainsKey(hwnd) || !IsWindowVisible(hwnd) || SystemParameters.HighContrast) return false;
        var name=new StringBuilder(64);
        if (GetClassName(hwnd,name,64)==0 || name.ToString()!="#32768" ||
            !Display.GetWindowRect(hwnd,out var rect) || rect.Width<=0 || rect.Height<=0 ||
            SendMessageTimeout(hwnd,0x01E1,0,0,0x22,30,out nint menu)==0 || menu==0) return false;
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
        else if (until==long.MaxValue) pulse.Stop();
    }
    private void Remove(nint hwnd)
    {
        if (menus.Remove(hwnd,out var menu)) menu.View.Close();
    }
    public void Dispose()
    {
        pulse.Stop();
        if (hook!=0) { UnhookWinEvent(hook); hook=0; }
        foreach (var key in menus.Keys.ToArray()) Remove(key);
    }
}
