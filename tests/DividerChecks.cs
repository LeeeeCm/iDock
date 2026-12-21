using IDock;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using static SurfaceChecks;

internal static class DividerChecks
{
    internal static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        var window=new DockWindow(false,false);
        var list=(ListBox)window.Dock.FindName("ItemsView");
        Rect Bounds(FrameworkElement e) => e.TransformToAncestor(window.Surface)
            .TransformBounds(new Rect(0,0,e.ActualWidth,e.ActualHeight));
        static double X(Rect r) => r.Left+r.Width/2;
        try
        {
            window.Show();
            foreach (var edge in Enum.GetValues<DockEdge>())
            foreach (int size in new[]{24,48,96})
            {
                bool options=size==96;
                var prefs=new DesktopPreferences { Edge=edge,IconSize=size,Zoom=52,Spacing=options ? 24 : 10,
                    Search=options,TaskView=options,Pins=[new("Files"),new("Notes"),new("Calculator")] };
                window.Apply(prefs);
                Pump(110);
                var left=options ? window.TaskView : window.Launchpad;
                var right=(FrameworkElement)list.ItemContainerGenerator.ContainerFromIndex(0);
                Button? FirstButton(DependencyObject parent)
                {
                    if (parent is Button button) return button;
                    for(int i=0;i<VisualTreeHelper.GetChildrenCount(parent);i++)
                        if (FirstButton(VisualTreeHelper.GetChild(parent,i)) is { } b) return b;
                    return null;
                }
                var first=FirstButton(right) ?? throw new Exception("Missing first application");
                var rest=Bounds(window.Divider);
                var a=Bounds(left);
                var b=Bounds(first);
                var width=window.Surface.ActualWidth;
                double error=0;
                void Sample()
                {
                    var line=Bounds(window.Divider);
                    double mid=(Bounds(left).Right+Bounds(first).Left)/2;
                    error=Math.Max(error,Math.Abs(mid-X(line)));
                    if (error>1.1 || line.Width!=rest.Width || window.Surface.ActualWidth!=width ||
                        window.Dock.IconSize!=size || window.Divider.IsHitTestVisible || window.Divider.Focusable)
                        throw new Exception($"Bad {edge} {size} line={line} target={mid} error={error}");
                }
                Sample();
                window.Aim(X(a));
                Pump(70);
                Sample();
                Pump(170);
                Sample();
                var onLeft=Bounds(window.Divider);
                window.Aim(X(b));
                Pump(40);
                Sample();
                Pump(230);
                Sample();
                var onRight=Bounds(window.Divider);
                if (X(onLeft)<=X(rest)+1 || X(onRight)>=X(rest)-1 || Math.Min(onLeft.Height,onRight.Height)<=rest.Height)
                    throw new Exception($"No tracking {edge} size={size} {rest} {onLeft} {onRight}");
                window.Apply(prefs with { Magnify=false });
                window.Aim(X(a));
                Pump(45);
                if (Bounds(window.Divider)!=rest) throw new Exception("Divider did not reset");
                Console.WriteLine($"PASS {edge} size={size} gapError={error:F2} height={rest.Height:F1}->{onLeft.Height:F1} shifts={X(onLeft)-X(rest):F1}/{X(onRight)-X(rest):F1}");
            }
            var state=new DesktopPreferences { RecycleBin=true,RecentApps=true,Pins=[new("Files")] };
            window.Apply(state);
            var sample=new RunningApp("x","recent",new LaunchTarget(@"C:\Example\Demo.exe"),
                [new WindowRef(5,50,1,"recent")],null);
            window.UpdateApps(new([sample],5));
            window.UpdateApps(DesktopState.Empty);
            Pump(260);
            foreach(var edge in Enum.GetValues<DockEdge>())
            {
                window.Apply(state with { Edge=edge });
                Pump(170);
                if (window.Divider.Width!=1 || window.Divider.Opacity>=.5 || !window.RecentRule.IsVisible ||
                    !window.BinRule.IsVisible || window.BinRule.IsHitTestVisible || window.RecentRule.Focusable)
                    throw new Exception("Missing or interactive section rule");
                var files=(FrameworkElement)list.ItemContainerGenerator.ContainerFromIndex(0);
                var recent=(FrameworkElement)list.ItemContainerGenerator.ContainerFromIndex(1);
                var first=FindButton(files);
                var second=FindButton(recent);
                void CheckRule(FrameworkElement left,FrameworkElement right,FrameworkElement rule)
                {
                    var r=Bounds(rule);
                    var target=(Bounds(left).Right+Bounds(right).Left)/2;
                    if(Math.Abs(X(r)-target)>1.1 || Math.Abs(r.Width-1)>.01)
                        throw new Exception($"{edge} {rule.Name} gap={target} centre={X(r)} width={r.Width} visible={rule.IsVisible}");
                }
                CheckRule(first,second,window.RecentRule);
                window.Aim(X(Bounds(second)));
                Pump(90);
                CheckRule(first,second,window.RecentRule);
                CheckRule(second,window.RecycleBin,window.BinRule);
                Console.WriteLine($"PASS {edge} recent and bin follow section gaps");
            }
            window.Apply(state with { RecentApps=false,RecycleBin=false });
            Pump(160);
            if(window.RecentRule.IsVisible || window.BinRule.IsVisible)
                throw new Exception("Empty sections retained a rule");
            Console.WriteLine("PASS empty sections disappear");
        }
        finally { window.Close(); }
    }

    private static Button FindButton(DependencyObject item)
    {
        var queue=new Queue<DependencyObject>();
        queue.Enqueue(item);
        while(queue.TryDequeue(out var node))
        {
            if (node is Button button) return button;
            for(int i=0;i<VisualTreeHelper.GetChildrenCount(node);i++)
                queue.Enqueue(VisualTreeHelper.GetChild(node,i));
        }
        throw new Exception("Missing icon");
    }
}
