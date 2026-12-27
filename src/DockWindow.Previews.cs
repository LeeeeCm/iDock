using IDock.Controls;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;

namespace IDock;

public partial class DockWindow
{
    private Display? screen;
    internal Display? Screen
    {
        get=>screen;
        set
        {
            if (screen!=null && (screen.Bounds!=value?.Bounds || screen.Scale!=value?.Scale))
            {
                CloseDesktopPanel(true);
                DismissPreview();
                trayPanel?.ExitPanel();
                if (grip!=null) SizeGrip.ReleaseMouseCapture();
                flight?.Close();
            }
            screen=value;
        }
    }
    internal WindowGallery? PreviewGallery { get; private set; }
    private Button? hoverButton;
    private Button? previewAnchor;
    private DispatcherTimer? hoverDelay;
    internal bool PreviewOpen => PreviewGallery!=null;

    internal WindowItem[] WindowsFor(string id)
    {
        if (!running.TryGetValue(id,out var group)) return [];
        var owners=group.Launcher==null ? new[]{group.Main} : new[]{group.Main,group.Launcher};
        return owners.SelectMany(app=>app.Windows.Select(w=>new WindowItem(app,w,id)))
            .OrderByDescending(item=>item.Window.Monitor==Screen?.Handle).ToArray();
    }

    internal IEnumerable<WindowItem> WindowItems(DesktopState snapshot)
    {
        var identities=new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
        foreach(var (id,group) in running)
        {
            identities[group.Main.Id]=id;
            if (group.Launcher!=null) identities[group.Launcher.Id]=id;
        }
        foreach(var app in snapshot.Apps)
            foreach(var window in app.Windows)
                yield return new(app,window,identities.GetValueOrDefault(app.Id,app.Id));
    }

    private bool CanPreview(Button button) => host is { Switching:false } && Screen!=null && preferences.WindowPreviews &&
        IsEnabled && IsHitTestVisible && !Dock.IsDraggingItem && !Picker.IsVisible && !Settings.IsVisible &&
        trayPanel==null && menu?.IsOpen!=true && button.DataContext is DockItemState item && running.ContainsKey(item.Id);

    private void PreviewToolTip(object sender,ToolTipEventArgs e)
    {
        if (sender is Button button && CanPreview(button)) e.Handled=true;
    }

    private void PreviewEnter(object sender,MouseEventArgs e)
    {
        if (sender is not Button button || !CanPreview(button) || e.LeftButton==MouseButtonState.Pressed) return;
        hoverButton=button;
        ArmPreview(PreviewOpen ? 65 : 165);
    }

    private void PreviewLeave(object sender,MouseEventArgs e)
    {
        if (hoverButton!=sender) return;
        hoverButton=null;
        ArmPreview(160);
    }

    private void ArmPreview(int ms)
    {
        if (hoverDelay==null)
        {
            hoverDelay=new DispatcherTimer(DispatcherPriority.Input);
            hoverDelay.Tick+=(_,_) =>
            {
                hoverDelay.Stop();
                if (hoverButton is { IsMouseOver:true } button && CanPreview(button) && !EdgeBehavior.PointerPressed())
                    ShowPreview(button);
                else if (PreviewGallery?.IsMouseOver!=true) DismissPreview();
            };
        }
        hoverDelay.Stop();
        hoverDelay.Interval=TimeSpan.FromMilliseconds(ms);
        hoverDelay.Start();
    }

    internal void ShowPreview(Button button)
    {
        if (!CanPreview(button) || button.DataContext is not DockItemState item || !button.IsVisible) return;
        var entries=WindowsFor(item.Id);
        if(entries.Length==0) return;
        previewAnchor=button;
        var topLeft=Surface.PointToScreen(new());
        var bottomRight=Surface.PointToScreen(new(Surface.ActualWidth,Surface.ActualHeight));
        var center=button.PointToScreen(new(button.ActualWidth/2,button.ActualHeight/2));
        // Reserve the settled pose even when the delay expires mid-spring.
        // Use the actual strip scale for long Docks fitted to a short screen.
        bool side=preferences.Edge.IsSide();
        double depth=Math.Abs(side ? bottomRight.X-topLeft.X : bottomRight.Y-topLeft.Y);
        double overflow=Dock.ReducedMotion ? 0 : LensOverflow(preferences.IconSize,preferences.Zoom/100);
        int rise=Math.Max(Screen!.Px(6),(int)Math.Ceiling(depth/Surface.ActualHeight*overflow));
        var rect=side
            ? new PixelRect((int)Math.Min(topLeft.X,bottomRight.X)-rise,(int)center.Y,(int)Math.Max(topLeft.X,bottomRight.X)+rise,(int)center.Y)
            : new PixelRect((int)center.X,(int)topLeft.Y-rise,(int)center.X,(int)bottomRight.Y+rise);
        if (PreviewGallery==null)
        {
            var gallery=PreviewGallery=new WindowGallery(this,Screen,GalleryMode.Preview,
                chosen=>{var anchor=previewAnchor??Launchpad; DismissPreview(); Open(anchor,chosen.App.Target,chosen.Window,false);},
                DismissPreview,chosen=>{DismissPreview(); Report(NativeWindows.ChangeWindow(chosen.App.Target,chosen.Window,true));});
            gallery.MouseLeave+=(_,_)=>{if(PreviewGallery==gallery) ArmPreview(150);};
            gallery.Closed+=(_,_)=>{if (PreviewGallery==gallery) {PreviewGallery=null;previewAnchor=null;}};
        }
        PreviewGallery.Present(preferences,item.DisplayName,entries,anchor:rect,edge:preferences.Edge);
    }

    internal void DismissPreview()
    {
        hoverDelay?.Stop();
        hoverButton=null;
        previewAnchor=null;
        var previous=PreviewGallery;
        PreviewGallery=null;
        previous?.Close();
    }
}
