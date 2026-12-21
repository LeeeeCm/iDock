using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;

namespace IDock;

internal partial class BarPanel
{
    internal readonly record struct PanelArea(PixelRect Box,DockEdge Edge,int Center)
    {
        internal (int X,int Y) Locate(int width,int height)
        {
            int x = Edge switch
            {
                DockEdge.Left => Box.Left,
                DockEdge.Right => Box.Right-width,
                _ => Center-width/2
            };
            int y = Edge switch
            {
                DockEdge.Top => Box.Top,
                DockEdge.Bottom => Box.Bottom-height,
                _ => Center-height/2
            };
            return (Math.Clamp(x,Box.Left,Math.Max(Box.Left,Box.Right-width)),
                Math.Clamp(y,Box.Top,Math.Max(Box.Top,Box.Bottom-height)));
        }

        internal void AnchorResize(nint data)
        {
            var pos=Marshal.PtrToStructure<ProposedPosition>(data);
            if ((pos.Flags&1)!=0 || pos.Width<1 || pos.Height<1) return;
            (pos.X,pos.Y)=Locate(pos.Width,pos.Height);
            pos.Flags&=~2u;
            Marshal.StructureToPtr(pos,data,false);
        }
    }

    private PanelArea? placement;
    [StructLayout(LayoutKind.Sequential)]
    private struct ProposedPosition
    {
        public nint Window,After;
        public int X,Y,Width,Height;
        public uint Flags;
    }

    // WPF raises SizeChanged before GetWindowRect necessarily reflects the
    // new height. Anchor the final native size in that same transaction.
    private nint PlacePopup(nint window,int message,nint w,nint l,ref bool handled)
    {
        if (message!=0x46 || closing || l==0 || placement is not { } target) return 0;
        target.AnchorResize(l);
        return 0;
    }

    internal void Position()
    {
        if (!IsVisible || !Owner.IsVisible || closing || !Anchor.IsVisible) return;
        var p=Anchor.PointToScreen(new(Anchor.ActualWidth/2,Anchor.ActualHeight/2));
        FrameworkElement strip=bar?.Bar ?? (FrameworkElement)dock.Strip;
        var a=strip.PointToScreen(new());
        var b=strip.PointToScreen(new(strip.ActualWidth,strip.ActualHeight));
        FrameworkElement root=bar?.Bar ?? (FrameworkElement)dock.Body;
        if (root.RenderTransform is TranslateTransform slide)
        {
            var offset=root.PointToScreen(new())-root.PointToScreen(new(-slide.X,-slide.Y));
            p-=offset; a-=offset; b-=offset;
        }
        var monitor=Display.All().FirstOrDefault(d=>p.X>=d.Bounds.Left && p.X<d.Bounds.Right &&
            p.Y>=d.Bounds.Top && p.Y<d.Bounds.Bottom);
        if (monitor==null) return;
        var area = monitor.Bounds;
        int margin=monitor.Px(4);
        int left=area.Left+margin, right=area.Right-margin, bottom=area.Bottom-margin;
        int top=area.Top+(bar==null && host.Preferences.TopBar ? AppBars.MenuHeight(monitor)+margin : margin);
        switch (OriginEdge)
        {
            case DockEdge.Bottom: bottom=(int)Math.Floor(Math.Min(a.Y,b.Y)); break;
            case DockEdge.Top: top=(int)Math.Ceiling(Math.Max(a.Y,b.Y)); break;
            case DockEdge.Left: left=(int)Math.Ceiling(Math.Max(a.X,b.X)); break;
            case DockEdge.Right: right=(int)Math.Floor(Math.Min(a.X,b.X)); break;
        }
        if (right<=left || bottom<=top) return;
        var box=new PixelRect(left,top,right,bottom);
        var target=new PanelArea(box,OriginEdge,(int)Math.Round(OriginEdge.IsSide()?p.Y:p.X));
        placement=target;
        MaxWidth=Math.Max(1,Math.Floor(box.Width/monitor.Scale));
        MaxHeight=Math.Max(1,Math.Floor(box.Height/monitor.Scale));
        double queryHeight=SearchHost.Child is { Visibility: Visibility.Visible } ? SearchHost.ActualHeight : 0;
        Scroll.MaxHeight=Math.Max(1,Math.Min(MaxHeight-100-(page==PanelPage.Start ? 56 : 0),476)-queryHeight);
        // Keep the input and the power strip still while the catalog is loading
        // or the number of matches changes under the user's pointer.
        Scroll.Height=page==PanelPage.Start ? Scroll.MaxHeight : double.NaN;
        if (!Display.GetWindowRect(new WindowInteropHelper(this).Handle,out var rect)) return;
        var (x,y)=target.Locate(rect.Width,rect.Height);
        Display.Move(this,x,y);
        Sheet.QueueLens();
        Sheet.RenderTransformOrigin=new(Math.Clamp((p.X-x)/Math.Max(1,rect.Width),.05,.95),
            Math.Clamp((p.Y-y)/Math.Max(1,rect.Height),0,1));
    }
}
