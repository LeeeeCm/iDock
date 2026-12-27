using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using IDock.Controls;

namespace IDock;

public partial class DockWindow
{
    private Window? flight;

    internal void MinimizeWindow(LaunchTarget target,WindowRef window)
    {
        bool ok=NativeWindows.ChangeWindow(target,window,false);
        Report(ok);
        if (ok) WindowFlight(window,false);
    }

    // Animate only a small live thumbnail adjacent to the icon. Windows still
    // owns the real window position, restore bounds, animation and activation.
    internal static (double Scale,double Opacity) FlightPose(double t,bool restore)
    {
        t=Math.Clamp(t,0,1);
        double progress=restore ? 1-Math.Pow(1-t,3) : 1-t*t;
        return (.16+.84*progress,.85*Math.Sin(Math.PI*t));
    }

    private void WindowFlight(WindowRef window,bool restore)
    {
        flight?.Close();
        if (closed || !IsVisible || Dock.ReducedMotion || SystemParameters.HighContrast ||
            Screen is not { } display || window.Monitor!=display.Handle) return;
        var anchor=IconButtons(Dock).FirstOrDefault(b=>b.DataContext is DockItemState item &&
            running.TryGetValue(item.Id,out var group) && group.Main.Windows.Any(w=>NativeWindows.SameWindow(w,window)));
        if (anchor==null || !anchor.IsVisible) return;
        var p=anchor.PointToScreen(new Point(anchor.ActualWidth/2,anchor.ActualHeight/2));
        var (x,y)=preferences.Edge.Direction();
        int width=display.Px(216),height=display.Px(184);
        if (width>display.Bounds.Width || height>display.Bounds.Height) return;
        int left=Math.Clamp((int)p.X-width/2-x*display.Px(66),display.Bounds.Left,display.Bounds.Right-width);
        int top=Math.Clamp((int)p.Y-height/2-y*display.Px(64),display.Bounds.Top,display.Bounds.Bottom-height);
        var canvas=new Canvas();
        var tile=new Border {Width=152,Height=94};
        canvas.Children.Add(tile);
        var pane=flight=new Window
        {
            Owner=this,ShowActivated=false,ShowInTaskbar=false,Topmost=true,
            WindowStyle=WindowStyle.None,ResizeMode=ResizeMode.NoResize,AllowsTransparency=true,
            IsHitTestVisible=false,Background=Brushes.Transparent,Content=canvas,
            Left=left/display.Scale,Top=top/display.Scale,Width=216,Height=184
        };
        Display.ExcludeFromSwitcher(pane);
        pane.SourceInitialized+=(_,_)=>Display.IgnorePointer(pane);
        var clock=new Stopwatch();
        WindowThumbnail? thumbnail=null;
        void Pose(double t)
        {
            var (size,_)=FlightPose(t,restore);
            double u=(size-.16)/.84;
            double cx=(p.X-left)/display.Scale-x*(16+86*u);
            double cy=(p.Y-top)/display.Scale-y*(12+75*u);
            tile.RenderTransform=new MatrixTransform(size,0,0,size,cx-size*76,cy-size*47);
        }
        void Frame(object? sender,EventArgs args)
        {
            double t=clock.Elapsed.TotalMilliseconds/205;
            if (t>=1 || closed || !IsVisible) {pane.Close();return;}
            Pose(t);
            if (thumbnail?.Update(FlightPose(t,restore).Opacity)!=true) pane.Close();
        }
        pane.Closed+=(_,_)=>
        {
            CompositionTarget.Rendering-=Frame;
            thumbnail?.Dispose();
            if (flight==pane) flight=null;
        };
        pane.Show();
        Display.Move(pane,left,top,width,height);
        pane.UpdateLayout();
        Pose(0);
        thumbnail=WindowThumbnail.Attach(pane,tile,window,0);
        if (thumbnail==null) {pane.Close();return;}
        clock.Start();
        CompositionTarget.Rendering+=Frame;
    }
}
