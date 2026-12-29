using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace IDock;

internal partial class BarPanel
{
    [DllImport("user32")] private static extern uint GetDoubleClickTime();
    private readonly Dictionary<string,Button> trayTiles=[];
    internal IEnumerable<Button> TrayButtons => trayTiles.Values;
    private Button? lastTrayClick;
    private long clickedAt;
    private Button? recentlyUpdated;
    private Action? stopTray;
    private Button? pressedTray;
    private bool secondPress;
    private long showUntil;
    private int contextGeneration;
    internal bool TrayContextOpen { get; private set; }
    private TrayMenuSkin? contextSkin;

    private void EndTrayContext()
    {
        contextGeneration++;
        TrayContextOpen=false;
        contextSkin?.Dispose();
        contextSkin=null;
    }

    private void DetachTray()
    {
        EndTrayContext();
        stopTray?.Invoke();
        stopTray=null;
        pressedTray=lastTrayClick=null;
        recentlyUpdated=null;
        trayTiles.Clear();
    }

    private async void TrayPage(CancellationToken token)
    {
        var source=new TrayItems(host.Imports);
        var grid=new UniformGrid { Columns=5,Margin=new Thickness(1,0,1,4) };
        var status=Label("正在读取托盘…",12,.84);
        status.TextAlignment=TextAlignment.Center;
        status.Margin=new Thickness(8,4,8,3);
        Rows.Children.Add(grid);
        Rows.Children.Add(status);
        var service=host.Notifications;
        if (service==null && TrayItems.NeedsOverflow)
        {
            var show=Row("\uE70E","显示 Windows 隐藏图标",async () =>
            {
                bool opened=await Task.Run(TrayItems.OpenOverflow);
                if (token.IsCancellationRequested) return;
                if (opened) ExitPanel();
                else status.Text="请从 Windows 任务栏展开隐藏图标，再重新打开托盘。";
            },"首次展开后，iDock 可读取隐藏的图标");
            Rows.Children.Add(show);
        }
        List<TrayItems.Entry> fallback=[];
        var changes=new TrayItems.Changes();
        HashSet<string>? covered=null;
        void Redraw()
        {
            if (token.IsCancellationRequested) return;
            var entries=service==null ? fallback : source.Merge(fallback,service.Snapshot());
            UpdateTray(grid,status,entries);
        }
        if (service!=null)
        {
            service.Changed+=Redraw;
            stopTray=()=>service.Changed-=Redraw;
            if (service.Snapshot().Length>0) Redraw();
        }
        try
        {
            while (!token.IsCancellationRequested)
            {
                var entries=await Task.Run(()=>source.Read(covered),token).ConfigureAwait(false);
                var unresolved=await Dispatcher.InvokeAsync(()=>
                {
                    if (token.IsCancellationRequested) return Array.Empty<TrayItems.Entry>();
                    if (entries!=null) { fallback=entries; Redraw(); }
                    else if (trayTiles.Count==0) status.Text="暂时无法读取托盘";
                    var current=TrayButtons.Select(b=>(TrayItems.Entry)b.Tag).ToArray();
                    covered=current.Where(t=>t.Live?.Image!=null && t.PreviousKey!=null).Select(t=>t.PreviousKey!).ToHashSet();
                    return current.Where(t=>t.Live==null).ToArray();
                },DispatcherPriority.Background,token);
                if (service!=null && entries is { Count:>0 } && !token.IsCancellationRequested)
                    service.CheckMessageOnly(entries);
                await changes.Wait(unresolved,token).ConfigureAwait(false);
            }
        }
        catch (OperationCanceledException) { }
        finally { await Task.Run(changes.Dispose).ConfigureAwait(false); }
    }

    private void UpdateTray(UniformGrid grid,TextBlock status,List<TrayItems.Entry> entries)
    {
        var live=entries.Select(e=>e.Key).ToHashSet();
        foreach (var entry in entries)
        {
            if (entry.PreviousKey is not string previous || trayTiles.ContainsKey(entry.Key) ||
                live.Contains(previous) || !trayTiles.Remove(previous,out var button)) continue;
            trayTiles[entry.Key]=button;
            AutomationProperties.SetAutomationId(button,"TrayItem-"+entry.Key);
        }
        foreach (var key in trayTiles.Keys.Where(k=>!live.Contains(k)).ToArray())
        {
            grid.Children.Remove(trayTiles[key]);
            trayTiles.Remove(key);
        }
        for(int index=0;index<entries.Count;index++)
        {
            var entry=entries[index];
            if (!trayTiles.TryGetValue(entry.Key,out var tile))
            {
                trayTiles[entry.Key]=tile=TrayTile(status);
                AutomationProperties.SetAutomationId(tile,"TrayItem-"+entry.Key);
                if (Motion) tile.BeginAnimation(OpacityProperty,Ease(.15,1,145));
            }
            var old=tile.Tag as TrayItems.Entry;
            // Keep the current verified callback even when only the set of
            // matching Explorer entries changed, leaving the artwork intact.
            tile.Tag=entry;
            if (old==null || entry.Icon!=old.Icon || entry.Name!=old.Name || entry.Path!=old.Path ||
                old.Live?.Target!=entry.Live?.Target || old.PreviousKey!=entry.PreviousKey)
            {
                if (old!=null && (old.Icon!=entry.Icon || old.Name!=entry.Name))
                {
                    recentlyUpdated=tile;
                    showUntil=Environment.TickCount64+2000;
                    if (Motion && old.Name!=entry.Name) tile.BeginAnimation(OpacityProperty,Ease(.68,1,180));
                }
                tile.ToolTip=entry.Name;
                AutomationProperties.SetName(tile,entry.Name);
                AutomationProperties.SetItemStatus(tile,entry.Live!=null ? "应用直接回调" : "Windows 兼容入口");
                tile.Content=TrayArtwork(entry);
            }
            if (grid.Children.IndexOf(tile)==index) continue;
            grid.Children.Remove(tile);
            grid.Children.Insert(index,tile);
        }
        string heading=entries.Count==0 ? "系统托盘" : $"系统托盘  ·  {entries.Count}";
        if (Heading.Text!=heading) Heading.Text=heading;
        TrayStatus(status);
    }

    private static readonly Lazy<ImageSource> brand=new(()=>
    {
        using var stream=typeof(AppTray).Assembly.GetManifestResourceStream("iDock.Brand")!;
        var decoder=new System.Windows.Media.Imaging.IconBitmapDecoder(stream,
            System.Windows.Media.Imaging.BitmapCreateOptions.None,System.Windows.Media.Imaging.BitmapCacheOption.OnLoad);
        var frame=decoder.Frames.OrderBy(f=>Math.Abs(f.PixelWidth-24)).First();
        frame.Freeze();
        return frame;
    });

    internal static FrameworkElement TrayArtwork(TrayItems.Entry entry)
    {
        if (entry.Name.Trim().Equals("iDock",StringComparison.OrdinalIgnoreCase) &&
            (entry.Live==null || entry.Live.Target.Pid==Environment.ProcessId))
            return new Image { Source=brand.Value,Width=24,Height=24,Stretch=Stretch.Uniform };
        if (entry.Icon==null) return Label(System.Globalization.StringInfo.GetNextTextElement(entry.Name.Trim()),16);
        // Respect brand colours. Only recolour transparent, single-ink glyphs
        // using the same local glass contrast resource as their button.
        if (entry.Icon is System.Windows.Media.Imaging.BitmapSource bitmap && IsStencil(bitmap))
        {
            var stencil=new Border { Width=24,Height=24,OpacityMask=new ImageBrush(bitmap) { Stretch=Stretch.Uniform } };
            stencil.SetResourceReference(BackgroundProperty,"Ink");
            return stencil;
        }
        return new Image { Source=entry.Icon,Width=24,Height=24,Stretch=Stretch.Uniform };
    }

    internal static bool IsStencil(System.Windows.Media.Imaging.BitmapSource source,double maxFill=.9)
    {
        if (source.PixelWidth>128 || source.PixelHeight>128) return false;
        var bitmap=new System.Windows.Media.Imaging.FormatConvertedBitmap(source,PixelFormats.Bgra32,null,0);
        var pixels=new uint[bitmap.PixelWidth*bitmap.PixelHeight];
        bitmap.CopyPixels(pixels,bitmap.PixelWidth*4,0);
        int dark=0,light=0,visible=0;
        foreach (uint p in pixels)
        {
            if (p>>24<80) continue;
            visible++;
            uint r=(p>>16)&255,g=(p>>8)&255,b=p&255;
            if (Math.Max(r,Math.Max(g,b))<72) dark++;
            if (Math.Min(r,Math.Min(g,b))>183) light++;
        }
        return visible>0 && visible<pixels.Length*maxFill && Math.Max(dark,light)>=visible*.96;
    }

    private void TrayStatus(TextBlock status)
    {
        var target=trayTiles.Values.FirstOrDefault(b=>b.IsMouseOver) ??
            trayTiles.Values.FirstOrDefault(b=>b.IsKeyboardFocused);
        if (target==null && Environment.TickCount64<showUntil && recentlyUpdated?.Parent!=null)
            target=recentlyUpdated;
        status.Text=target?.Tag is TrayItems.Entry entry ? entry.Name.ReplaceLineEndings("  ") :
            trayTiles.Count==0 ? "Windows 暂未提供托盘图标" : "右键打开应用菜单";
    }

    private Button TrayTile(TextBlock status)
    {
        var button=new Button { Height=51,Padding=new Thickness(3),Margin=new Thickness(2,1,2,1),
            RenderTransformOrigin=new Point(.5,.5), RenderTransform=new ScaleTransform() };
        RenderOptions.SetBitmapScalingMode(button,BitmapScalingMode.HighQuality);
        void Highlight()
        {
            TrayStatus(status);
            if (!Motion) return;
            var scale=(ScaleTransform)button.RenderTransform;
            double end=button.IsMouseOver || button.IsKeyboardFocused ? 1.1 : 1;
            double start=scale.ScaleX;
            scale.ScaleX=scale.ScaleY=end;
            scale.BeginAnimation(ScaleTransform.ScaleXProperty,Ease(start,end,125));
            scale.BeginAnimation(ScaleTransform.ScaleYProperty,Ease(start,end,125));
        }
        button.MouseEnter+=(_,_)=>Highlight();
        button.MouseLeave+=(_,_)=>Highlight();
        // A transparent corner can leave the tile hovered under the flyout.
        button.ToolTipOpening+=(_,e)=>{ if (TrayContextOpen) e.Handled=true; };
        button.IsKeyboardFocusedChanged+=(_,_)=>Highlight();
        button.PreviewMouseLeftButtonDown+=(_,e)=>
        {
            if (button.Tag is not TrayItems.Entry { Live:{ } item } || closing) return;
            // Use WPF's system click count, plus the identity of the tile.
            secondPress=e.ClickCount%2==0 && lastTrayClick==button;
            pressedTray=SendTray(button,item,secondPress ? 0x203 : 0x201) ? button : null;
        };
        button.Click+=(_,_)=>InvokeTray(button,false);
        button.PreviewMouseRightButtonUp+=(_,e)=>{ e.Handled=true; InvokeTray(button,true); };
        button.PreviewKeyDown+=(_,e)=>
        {
            if (e.Key==Key.Apps || e.Key==Key.F10 && Keyboard.Modifiers.HasFlag(ModifierKeys.Shift))
            { e.Handled=true; InvokeTray(button,true); }
        };
        return button;
    }

    private bool SendTray(Button tile,TrayService.Item item,int code)
    {
        var pos=tile.PointToScreen(new Point(tile.ActualWidth/2,tile.ActualHeight/2));
        if (tile.IsMouseOver && EdgeBehavior.GetCursorPos(out var mouse)) pos=new Point(mouse.X,mouse.Y);
        return host.Notifications?.Send(item,code,(int)pos.X,(int)pos.Y)==true;
    }

    private async void InvokeTray(Button button,bool context)
    {
        if (closing || button.Tag is not TrayItems.Entry entry) return;
        var token=lifetime.Token;
        long now=Environment.TickCount64;
        bool pressed=!context && pressedTray==button;
        bool twice=!context && (entry.Live!=null ? pressed && secondPress :
            button==lastTrayClick && now-clickedAt<=GetDoubleClickTime());
        pressedTray=null;
        lastTrayClick=context || twice ? null : button;
        clickedAt=now;
        EndTrayContext();
        int generation=contextGeneration;
        TrayContextOpen=context;
        try
        {
            if (context)
            {
                await OpenTrayContext(button,entry,generation,token);
                return;
            }
            bool ok;
            if (entry.Live is { } item)
            {
                if (pressed) ok=SendTray(button,item,0x202);
                else if (item.Target.Version>=3) ok=SendTray(button,item,0x401); // NIN_KEYSELECT
                else ok=SendTray(button,item,0x201) && SendTray(button,item,0x202);
            }
            else ok=twice ? await entry.Restore() : await Task.Run(entry.Invoke);
            if (token.IsCancellationRequested || generation!=contextGeneration) return;
            if (!ok)
            {
                if (twice) ExitPanel();
                else dock.Report(false);
                return;
            }
            if (!twice)
            {
                await Task.Delay((int)GetDoubleClickTime(),token);
                if (lastTrayClick!=button || clickedAt!=now) return;
            }
            ExitPanel();
        }
        catch (OperationCanceledException) { }
        finally { if (generation==contextGeneration) TrayContextOpen=false; }
    }

    private async Task OpenTrayContext(Button button,TrayItems.Entry entry,int generation,CancellationToken token)
    {
        bool Current()=>!closing && !token.IsCancellationRequested && generation==contextGeneration;
        var center=button.PointToScreen(new(button.ActualWidth/2,button.ActualHeight/2));
        if (button.IsMouseOver && EdgeBehavior.GetCursorPos(out var point)) center=new(point.X,point.Y);
        int x=(int)center.X,y=(int)center.Y;
        var skin=contextSkin=new TrayMenuSkin(host.Preferences,Motion,Resources["GlassScene"] as GlassPanel.Scene);
        int radius=(int)Math.Round(12*VisualTreeHelper.GetDpi(button).DpiScaleX);
        var rect=new PixelRect(x-radius,y-radius,x+radius,y+radius);
        host.Notifications?.PrepareContext(entry.Live,rect);
        skin.Follow(rect,entry.Live?.Target.Pid??0,entry.PanelPath);
        try
        {
            var foreground=NativeWindows.ForegroundHandle;
            bool sent=entry.Live is { } item && host.Notifications is { } service &&
                service.Send(item,0x204,x,y) && service.Send(item,0x205,x,y);
            if (sent && entry.PreviousKey!=null)
            {
                // PostMessage only acknowledges delivery. Some owners ignore the
                // callback. Never send again after a popup or a focus handoff.
                await Task.Delay(500,token);
                if (!Current()) return;
                if (!skin.Observed && IsActive && NativeWindows.ForegroundHandle==foreground &&
                    button.IsMouseOver && button.Tag is TrayItems.Entry current && current.Key==entry.Key &&
                    current.Live?.Target==entry.Live?.Target && current.PreviousKey==entry.PreviousKey)
                    await Task.Run(current.Context,token).WaitAsync(token);
            }
            else if (!sent && !await Task.Run(entry.Context,token).WaitAsync(token) && Current())
            {
                dock.Report(false);
                if (Rows.Children.Count>1 && Rows.Children[1] is TextBlock status)
                    status.Text="应用未提供可用菜单，可刷新托盘后重试";
            }
            if (!Current()) return;
            await Task.Delay(220,token);
        }
        finally { if (skin==contextSkin) skin.Finish(); }

        // A foreign menu can own focus without returning it when dismissed.
        // Keep the panel usable, then dismiss on a later outside interaction.
        var owner=NativeWindows.ForegroundHandle;
        while (Current() && !IsActive)
        {
            await Task.Delay(55,token);
            if (!Current() || IsActive) return;
            var foreground=NativeWindows.ForegroundHandle;
            if (skin.Count>0) { owner=foreground; continue; }
            if ((foreground!=0 && foreground!=owner) || (!IsMouseOver && EdgeBehavior.PointerPressed()))
            {
                ExitPanel();
                return;
            }
        }
    }
}
