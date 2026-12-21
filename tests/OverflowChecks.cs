using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Threading;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using IDock;
using static SurfaceChecks;

internal static class OverflowChecks
{
    private static void Capture(FrameworkElement element,string name)
    {
        var bitmap=new RenderTargetBitmap((int)Math.Ceiling(element.ActualWidth),(int)Math.Ceiling(element.ActualHeight),96,96,PixelFormats.Pbgra32);
        bitmap.Render(element);
        var encoder=new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        Directory.CreateDirectory("docs/evidence/desktop");
        using var stream=File.Create("docs/evidence/desktop/"+name+".png");
        encoder.Save(stream);
    }
    internal static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,true);
        var primary=Display.All().First();
        var display=primary with { Work=new(80,110,1104,878),Bounds=new(80,110,1104,878),Scale=1 };
        using var screen=new DesktopHost.ScreenDock(host,display,false);
        var dock=screen.Dock;
        var names=new[] {"记事本","计算器","命令提示符","任务管理器","注册表编辑器","画图","放大镜","控制面板","磁盘清理","字符映射表",
            "系统信息","远程桌面","事件查看器","资源监视器","屏幕键盘","截图工具","系统配置","打印管理","文件资源管理器","终端"};
        var icons=new[]{"notepad","calc","cmd","taskmgr","regedt32","mspaint","magnify","control","cleanmgr","charmap",
            "msinfo32","mstsc","eventvwr","resmon","osk","SnippingTool","msconfig","printui","explorer","WindowsPowerShell/v1.0/powershell"}
            .Select(s=>ShellArtwork.Load(s=="explorer"?LaunchTarget.Files.FileName:Path.Combine(Environment.SystemDirectory,s+".exe"),64)).ToArray();
        var apps=Enumerable.Range(1,120).Select(n=>new RunningApp($"sample{n}",n<=names.Length?names[n-1]:$"应用 {n:D3}",new LaunchTarget($"sample{n}"),
            [new WindowRef(n,200+n,n,$"项目 {n}",display.Handle)],icons[(n-1)%icons.Length])).ToArray();
        foreach(var edge in Enum.GetValues<DockEdge>())
        {
            host.Change(new() { Edge=edge,TopBar=true,Finish=Finish.Black,RecentApps=false,Search=true,RecycleBin=true });
            screen.Configure();
            screen.Arrange(display);
            screen.Update(new(apps,120));
            Pump(200);
            screen.Arrange(display);
            dock.UpdateLayout();
            var all=dock.Dock.Items.Concat(dock.OverflowItems).ToArray();
            if (all.Length!=121 || all.DistinctBy(i=>i.Id).Count()!=121 ||
                !dock.Overflow.IsVisible || dock.OverflowItems.Count<99 || dock.OverflowActive.Visibility!=Visibility.Visible ||
                dock.Dock.Items[0].Id!="Files" || dock.Dock.IconSize!=48)
                throw new Exception("Lost or duplicated app");
            var limit=edge.IsSide()?display.Work.Height:display.Work.Width;
            var start=dock.Strip.PointToScreen(new());
            var end=dock.Strip.PointToScreen(new(dock.Strip.ActualWidth,dock.Strip.ActualHeight));
            var extent=edge.IsSide()?Math.Abs(end.Y-start.Y):Math.Abs(end.X-start.X);
            var thickness=edge.IsSide()?Math.Abs(end.X-start.X):Math.Abs(end.Y-start.Y);
            if (extent>limit-34 || extent<4*48 || Math.Abs(thickness-70)>1 ||
                Math.Min(start.X,end.X)<display.Work.Left || Math.Max(start.X,end.X)>display.Work.Right ||
                Math.Min(start.Y,end.Y)<display.Work.Top || Math.Max(start.Y,end.Y)>display.Work.Bottom)
                throw new Exception($"Unbounded {edge} extent={extent}");
            dock.Overflow.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Pump(280);
            var panel=app.Windows.OfType<BarPanel>().Single(p=>p.Title=="更多应用");
            var grid=(UniformGrid)panel.Rows.Children[1];
            if (grid.Children.Count!=12) throw new Exception("Expected one bounded page");
            if (edge==DockEdge.Bottom)
            {
                Capture(dock.Frame,"stack-dock");
                Capture(panel.Scene,"stack-panel");
            }
            var before=((Button)grid.Children[0]).Tag;
            var nav=(DockPanel)panel.Rows.Children[2];
            ((Button)nav.Children[1]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (Equals(((Button)grid.Children[0]).Tag,before)) throw new Exception("Page did not change");
            var search=(TextBox)((Grid)((DockPanel)((Border)panel.Rows.Children[0]).Child).Children[1]).Children[0];
            search.Text="120";
            if (grid.Children.Count!=1 || !Equals(((Button)grid.Children[0]).Tag,dock.OverflowItems[^1].Id))
                throw new Exception("Search lost last app");
            search.Text="";
            screen.Update(new(apps[..2],1));
            Pump(180);
            if (dock.Overflow.IsVisible || dock.OverflowItems.Count!=0 || dock.Dock.Items.Count!=3 || panel.IsVisible)
                throw new Exception("Stack failed to collapse");
            Console.WriteLine($"PASS {edge} 121 apps extent={extent}/{limit}, paging, search, automatic collapse");
        }
        for(int n=0;n<200;n++)
        foreach (int size in new[]{24,48,96})
        foreach (int length in new[]{360,640,900,1024,1440,2560,3840})
        {
            int shown=DockWindow.VisibleCount(n,length,size,24,3);
            if (shown<0 || shown>n || n>0 && shown==n-1 && shown>0)
                throw new Exception("Invalid capacity");
        }
        Console.WriteLine("PASS 4200 capacity cases");
    }
}
