using IDock;
using IDock.Controls;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using static SurfaceChecks;

internal static class IconMotionChecks
{
    public static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        var window=new DockWindow(false,false);
        var list=(ListBox)window.Dock.FindName("ItemsView");
        Rect Bounds(FrameworkElement e)=>e.TransformToAncestor(window.Surface)
            .TransformBounds(new Rect(e.RenderSize));
        static double X(Rect r)=>r.Left+r.Width/2;
        try
        {
            window.Show();
            foreach (var edge in Enum.GetValues<DockEdge>())
            foreach (bool active in new[]{false,true})
            {
                var prefs=new DesktopPreferences { Edge=edge,IconSize=48,Zoom=42,Pins=[new("Files")] };
                window.Apply(prefs);
                var item=new RunningApp(LaunchTarget.Files.FileName,"Files",LaunchTarget.Files,
                    [new WindowRef(5,55,105,"Files")],null);
                window.UpdateApps(new([item],active ? 5 : 0));
                Pump(150);
                var container=(ListBoxItem)list.ItemContainerGenerator.ContainerFromIndex(0);
                var content=FindContent(container);
                var icon=(Button)content.ContentTemplate.FindName("Pin",content);
                var dot=(Border)content.ContentTemplate.FindName("Indicator",content);
                if (!dot.IsVisible || dot.Width!=(active?14:4)) throw new Exception("Missing running marker");
                var rest=Bounds(icon);
                var mark=Bounds(dot);
                void Aligned()
                {
                    var r=Bounds(icon);
                    var d=Bounds(dot);
                    if (Math.Abs(d.Width/mark.Width-r.Width/rest.Width)>.002 ||
                        Math.Abs(d.Height/mark.Height-r.Height/rest.Height)>.002 ||
                        Math.Abs(X(r)-X(d))>.5)
                        throw new Exception($"Detached marker {edge} {r} {d}");
                }
                window.Aim(X(rest)+3);
                Pump(240);
                var hover=Bounds(icon);
                Aligned();
                if (hover.Width<rest.Width*1.28) throw new Exception("No hover");
                window.PulseIcon("Files",icon);
                if (Bounds(icon).Width<hover.Width-.1) throw new Exception("Pressed icon shrank before bounce");
                Pump(83);
                var peak=Bounds(icon);
                Aligned();
                int inward=edge is DockEdge.Bottom or DockEdge.Left ? -1 : 1;
                if (peak.Width<=hover.Width || (peak.Y+peak.Height/2-hover.Y-hover.Height/2)*inward<1)
                    throw new Exception($"No inward bounce {edge} {hover} -> {peak}");
                window.Aim(X(rest)+3);
                Pump(125);
                Aligned();
                if (Bounds(icon).Width>=peak.Width) throw new Exception("Not returning");
                Pump(230);
                Aligned();
                if (Bounds(icon)!=rest || Bounds(dot)!=mark) throw new Exception("Did not settle at rest");
                window.Aim(X(rest)-7);
                Pump(160);
                if (Bounds(icon).Width<=rest.Width) throw new Exception("Hover failed to resume");
                window.Apply(prefs with {Magnify=false});
                window.PulseIcon("Files",icon);
                Pump(45);
                if (Bounds(icon)!=rest || Bounds(dot)!=mark) throw new Exception("Reduced motion moved an item");
                Console.WriteLine($"PASS edge={edge} active={active} width={rest.Width:F1}/{hover.Width:F1}/{peak.Width:F1}/{Bounds(icon).Width:F1}");
            }
        }
        finally {window.Close();}
        CheckSideClearance();
    }

    private static void CheckSideClearance()
    {
        using var host=new DesktopHost(false,true);
        foreach (var display in Display.All())
        using (var screen=new DesktopHost.ScreenDock(host,display,false))
        foreach (var edge in new[]{DockEdge.Left,DockEdge.Right})
        foreach (var (size,crowded) in new[]{(50.25,false),(96d,false),(96d,true)})
        {
            host.Change(new DesktopPreferences { Edge=edge,IconSize=size,Zoom=52,TopBar=false,
                WindowPreviews=true,Pins=[new("Files")] });
            screen.Configure();
            screen.Arrange(display);
            var item=new RunningApp(LaunchTarget.Files.FileName,"Files",LaunchTarget.Files,
                [new WindowRef(5,55,105,"Files")],null);
            var apps=crowded ? Enumerable.Range(1,40).Select(i=>new RunningApp($"test{i}",$"Test {i}",
                new($"test{i}"),[new WindowRef(20+i,100+i,i,$"Test {i}",display.Handle)],null)).Prepend(item).ToArray() : [item];
            screen.Update(new(apps,0));
            Pump(180);
            var dock=screen.Dock;
            if (crowded && !dock.Overflow.IsVisible) throw new Exception("Expected a crowded Dock");
            var content=FindContent(dock.Dock);
            var icon=(Button)content.ContentTemplate.FindName("Pin",content);
            var center=icon.TranslatePoint(new(icon.ActualWidth/2,icon.ActualHeight/2),dock.Surface);
            double rest=icon.TransformToAncestor(dock).TransformBounds(new Rect(icon.RenderSize)).Width;
            dock.Aim(center.X);
            Pump(260);
            dock.ShowPreview(icon);
            Pump(70);
            var preview=dock.PreviewGallery ?? throw new Exception("Side preview missing");
            Display.GetWindowRect(new WindowInteropHelper(preview).Handle,out var panel);
            Display.GetWindowRect(new WindowInteropHelper(dock).Handle,out var outer);
            var a=icon.PointToScreen(new());
            var b=icon.PointToScreen(new(icon.ActualWidth,icon.ActualHeight));
            var bounds=new Rect(a,b);
            double gap=edge==DockEdge.Left ? panel.Left-bounds.Right : bounds.Left-panel.Right;
            Console.WriteLine($"{edge} size={size} dpi={display.Scale} crowded={crowded} hover={bounds} gap={gap:F1}");
            if (bounds.Width<rest*display.Scale*1.48) throw new Exception("Magnification was reduced");
            if (bounds.Left<outer.Left || bounds.Right>outer.Right || bounds.Top<outer.Top || bounds.Bottom>outer.Bottom)
                throw new Exception("Magnified icon extends outside the window");
            for (Visual? v=icon;v!=null && v!=dock;v=VisualTreeHelper.GetParent(v) as Visual)
                if (VisualTreeHelper.GetClip(v) is { } clip)
                {
                    var box=clip.Bounds;
                    box.Inflate(1,1);
                    if (!box.Contains(icon.TransformToAncestor(v).TransformBounds(new Rect(icon.RenderSize))))
                        throw new Exception($"Magnified icon clipped by {v} {(v as FrameworkElement)?.Name} {box}");
                }
            if (gap<display.Px(3)) throw new Exception("Preview overlaps magnified icon");
            dock.DismissPreview();
        }
    }

    private static ContentPresenter FindContent(DependencyObject parent)
    {
        var queue=new Queue<DependencyObject>();
        queue.Enqueue(parent);
        while(queue.TryDequeue(out var node))
        {
            if (node is ContentPresenter { Content:DockItemState, ContentTemplate:not null } presenter) return presenter;
            for(int i=0;i<VisualTreeHelper.GetChildrenCount(node);i++)
                queue.Enqueue(VisualTreeHelper.GetChild(node,i));
        }
        throw new Exception("No icon presenter");
    }
}
