using System.Windows;
using System.Windows.Input;
using System.Windows.Media;

namespace IDock;

public partial class DockWindow
{
    private sealed record Grip(Point Origin,double Initial,DockEdge Edge,double Scale);
    private Grip? grip;
    internal static double GripSize(double initial,DockEdge edge,Vector delta,double scale)
    {
        var (x,y)=edge.Direction();
        return Math.Clamp(Math.Round((initial-(delta.X*x+delta.Y*y)/scale)/2)*2,24,96);
    }

    private void GripEnter(object sender,MouseEventArgs e)
    {
        ResetLens();
        Divider.Opacity=1;
        Divider.SetResourceReference(BackgroundProperty,"Accent");
    }

    private void GripLeave(object sender,MouseEventArgs e)
    {
        if (grip!=null) return;
        Divider.ClearValue(OpacityProperty);
        Divider.ClearValue(BackgroundProperty);
    }

    private void StartGrip(object sender,MouseButtonEventArgs e)
    {
        e.Handled=true;
        if (e.ClickCount==2) { Change(preferences with {IconSize=new DesktopPreferences().IconSize}); return; }
        var start=PointToScreen(e.GetPosition(this));
        if (!SizeGrip.CaptureMouse()) return;
        grip=new(start,preferences.IconSize,preferences.Edge,VisualTreeHelper.GetDpi(this).DpiScaleX);
        ResetLens();
    }

    private void MoveGrip(object sender,MouseEventArgs e)
    {
        if (grip is not { } drag) return;
        e.Handled=true;
        if (drag.Edge!=preferences.Edge) { SizeGrip.ReleaseMouseCapture(); return; }
        double size=GripSize(drag.Initial,drag.Edge,PointToScreen(e.GetPosition(this))-drag.Origin,drag.Scale);
        if (size==preferences.IconSize) return;
        Change(preferences with {IconSize=size});
        System.Windows.Automation.AutomationProperties.SetItemStatus(SizeGrip,$"{size:0}");
    }

    private void EndGrip(object sender,MouseButtonEventArgs e)
    {
        if (grip==null) return;
        MoveGrip(sender,e);
        SizeGrip.ReleaseMouseCapture();
        e.Handled=true;
    }

    private void GripLost(object sender,MouseEventArgs e)
    {
        grip=null;
        System.Windows.Automation.AutomationProperties.SetItemStatus(SizeGrip,"");
        if (!SizeGrip.IsMouseOver) GripLeave(sender,e);
    }
}
