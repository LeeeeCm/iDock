using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;

namespace IDock;

public partial class DockWindow
{
    // In replacement mode the transparent strip can span an entire display.
    // Expanding it to the height of the settings page also expands every
    // composition buffer, including the empty space on both sides.
    private Window? settingsWindow;
    private System.Windows.Threading.DispatcherTimer? releaseSettings;
    private PixelRect settingsArea;
    private double settingsScale;
    private int settingsEdge;
    private BarPanel.PanelArea? settingsPlacement;

    private nint PlaceSettings(nint hwnd,int msg,nint w,nint l,ref bool handled)
    {
        // Keep the edge fixed in the same transaction as every SizeToContent resize.
        if (msg==0x46 && l!=0 && !closed) settingsPlacement?.AnchorResize(l);
        return 0;
    }

    internal void ArrangeSettings(PixelRect area, double scale, int edge)
    {
        settingsArea=area;
        settingsScale=scale;
        settingsEdge=edge;
        PositionSettings();
    }

    internal void PrepareSettings()
    {
        releaseSettings?.Stop();
        if (settingsWindow!=null || settingsScale<=0) return;
        Body.Children.Remove(Settings);
        Settings.SlidingRoot=null;
        var pane=settingsWindow=new Window
        {
            Owner=this, Title="iDock 控制中心", WindowStyle=WindowStyle.None,
            AllowsTransparency=true, ShowInTaskbar=false, Topmost=true,
            ResizeMode=ResizeMode.NoResize, Background=Brushes.Transparent,
            FontFamily=FontFamily, FontSize=FontSize, UseLayoutRounding=true,
            SizeToContent=SizeToContent.WidthAndHeight,
            Left=(settingsArea.Left+settingsArea.Width*.5)/settingsScale,
            Top=(settingsArea.Top+settingsArea.Height*.5)/settingsScale,
            Content=new Viewbox
            {
                StretchDirection=StretchDirection.DownOnly,
                Child=new Border { Padding=new Thickness(PanePadding),Child=Settings }
            }
        };
        Display.ExcludeFromSwitcher(pane);
        // Keep the same controls, bindings and live theme resources. An
        // owned window also keeps the controls in the Dock automation tree.
        pane.Resources.MergedDictionaries.Add(Resources);
        pane.SourceInitialized+=(_,_)=>((HwndSource)PresentationSource.FromVisual(pane)).AddHook(PlaceSettings);
        pane.DpiChanged+=(_,_)=>Dispatcher.BeginInvoke(PositionSettings);
        pane.SizeChanged+=(_,_)=>PositionSettings();
        pane.Deactivated+=(_,_)=>CheckDeactivation();
        pane.PreviewKeyDown+=(_,e)=>
        {
            if (e.Key!=Key.Escape) return;
            e.Handled=true;
            HideSettings();
        };
        pane.Closing+=(_,e)=>
        {
            if (closed || !pane.IsVisible || Application.Current?.Dispatcher.HasShutdownStarted==true) return;
            e.Cancel=true;
            Dispatcher.BeginInvoke(HideSettings);
        };
        pane.Closed+=(_,_)=>
        {
            releaseSettings?.Stop();
            settingsWindow=null;
            settingsPlacement=null;
        };
    }

    private void SettingsVisibilityChanged(object sender,DependencyPropertyChangedEventArgs e)
    {
        StabilizeLayout();
        if (Settings.Visibility!=Visibility.Collapsed || settingsWindow is not { IsVisible:true } pane) return;
        pane.Hide();
        // Retain the warm HWND for quick reversals, not for the whole
        // desktop session. Return the collapsed controls to their owner.
        if (releaseSettings==null)
        {
            releaseSettings=new(System.Windows.Threading.DispatcherPriority.Background)
                { Interval=TimeSpan.FromMilliseconds(720) };
            releaseSettings.Tick+=(_,_)=>ReleaseSettings();
        }
        releaseSettings.Start();
    }

    private void ReleaseSettings()
    {
        releaseSettings?.Stop();
        if (closed || Settings.Visibility!=Visibility.Collapsed ||
            settingsWindow is not { IsVisible:false, Content:Viewbox { Child:Border holder } } pane) return;
        LiquidPreview.ReleasePreview();
        FrostPreview.ReleasePreview();
        holder.Child=null;
        pane.Content=null;
        pane.Resources.MergedDictionaries.Remove(Resources);
        pane.Close();
        Settings.SlidingRoot=Body;
        Body.Children.Insert(Body.Children[0]==StripSlot ? 1 : 0,Settings);
        Timing.Mark("settings-released");
    }

    private void CheckDeactivation()
    {
        // Activation passes between the two HWNDs during a mouse click.
        if (host==null) return;
        Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.ContextIdle,()=>
        {
            if (closed || IsActive || settingsWindow?.IsActive==true || desktopPanel?.IsActive==true ||
                menu?.IsOpen==true || Dock.IsDraggingItem) return;
            // On a change of edge Windows may reactivate the same HWND
            // while WPF still reports both of its activation flags as false.
            var front=NativeWindows.Front();
            if (front.Own && (new WindowInteropHelper(this).Handle==front.Handle ||
                settingsWindow is { } pane && new WindowInteropHelper(pane).Handle==front.Handle)) return;
            CollapsePanels();
        });
    }

    private const int PanePadding=18;
    private void PositionSettings()
    {
        if (settingsWindow is not { } pane || settingsScale<=0) return;
        var edge=preferences.Edge;
        var area=settingsArea;
        // The strip has a 3 DIP desktop gap, 9 DIP outer margin and 22 DIP
        // icon padding. The transparent shadow overlaps the gap to the page.
        int inset=(int)Math.Round((3+9+22+Dock.IconSize-PanePadding)*settingsScale);
        switch (edge)
        {
            case DockEdge.Bottom: area=area with { Bottom=settingsEdge-inset }; break;
            case DockEdge.Top: area=area with { Top=settingsEdge+inset }; break;
            case DockEdge.Left: area=area with { Left=settingsEdge+inset }; break;
            case DockEdge.Right: area=area with { Right=settingsEdge-inset }; break;
        }
        int center=edge.IsSide() ? (settingsArea.Top+settingsArea.Bottom)/2 : (area.Left+area.Right)/2;
        var target=new BarPanel.PanelArea(area,edge,center);
        settingsPlacement=target;
        pane.MaxWidth=Math.Max(1,Math.Floor(area.Width/settingsScale));
        pane.MaxHeight=Math.Max(1,Math.Floor(area.Height/settingsScale));
        if (!pane.IsVisible || !Display.GetWindowRect(new WindowInteropHelper(pane).Handle,out var rect)) return;
        var (x,y)=target.Locate(rect.Width,rect.Height);
        if (rect.Left!=x || rect.Top!=y)
            Display.SetWindowPos(new WindowInteropHelper(pane).Handle,0,x,y,0,0,0x215); // preserve size, activation and owner z-order
    }
}
