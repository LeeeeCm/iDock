using IDock;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using static SurfaceChecks;

internal static class GalleryChecks
{
    [DllImport("user32")] private static extern nint GetDC(nint hwnd);
    [DllImport("user32")] private static extern int ReleaseDC(nint hwnd,nint dc);
    [DllImport("gdi32")] private static extern uint GetPixel(nint dc,int x,int y);
    [DllImport("user32")] private static extern bool ShowWindowAsync(nint hwnd,int command);
    [DllImport("user32")] private static extern bool IsZoomed(nint hwnd);
    internal static void Fixture()
    {
        var app=new Application();
        var window=new Window { Title="iDock thumbnail sample",Width=380,Height=235,Left=70,Top=140,
            Background=Brushes.Turquoise,ShowActivated=false };
        var timer=new DispatcherTimer { Interval=TimeSpan.FromSeconds(35) };
        timer.Tick+=(_,_)=>window.Close();
        timer.Start();
        app.Run(window);
    }

    private static void Inspect(WindowGallery gallery)
    {
        Pump(250);
        var button=(Button)gallery.Cards.Children[0];
        var panel=(DockPanel)button.Content;
        var slot=(Border)panel.Children[1];
        var p=slot.PointToScreen(new(slot.ActualWidth*.5,slot.ActualHeight*.5));
        var dc=GetDC(0);
        uint color=GetPixel(dc,(int)p.X,(int)p.Y);
        ReleaseDC(0,dc);
        Console.WriteLine($"{gallery.Mode} {gallery.Attached} at {p} sample={color:X6}");
        if (gallery.Attached==0 || Math.Abs((color&255)-64d)>16 || Math.Abs(((color>>8)&255)-224d)>16 ||
            Math.Abs(((color>>16)&255)-208d)>16) throw new Exception("Missing live turquoise thumbnail");
    }

    internal static void Run()
    {
        _=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,true);
        var monitor=Display.All()[0];
        using var screen=new DesktopHost.ScreenDock(host,monitor,false);
        screen.Configure();
        screen.Arrange(monitor);
        var dock=screen.Dock;
        using var child=Process.Start(new ProcessStartInfo(Environment.ProcessPath!,"--gallery-fixture")
            { UseShellExecute=false,CreateNoWindow=true })!;
        try
        {
            var target=new LaunchTarget(Environment.ProcessPath!);
            var windows=new NativeWindows();
            WindowRef? window=null;
            for(int i=0;i<70 && window==null;i++)
            {
                Pump(40);
                window=windows.Find(target).FirstOrDefault(w=>w.Pid==child.Id);
            }
            if(window==null) throw new Exception("Missing thumbnail fixture");
            window=window with { Monitor=monitor.Handle };
            var app=new RunningApp(target.FileName,"Sample",target,[window],null);
            screen.Update(new([app],0));
            Pump(180);
            var item=new WindowItem(app,window,app.Id);
            var gallery=new WindowGallery(dock,monitor,GalleryMode.Preview,_=>{},()=>{},_=>{});
            gallery.Present(host.Preferences,"Sample",[item],anchor:new(1280,900,1280,900));
            Inspect(gallery);
            NativeWindows.ChangeWindow(target,window,false);
            Pump(400);
            if(!NativeWindows.Minimized(window)) throw new Exception("Fixture not minimized");
            Inspect(gallery);
            gallery.Close();
            Button? Find(DependencyObject root)
            {
                if (root is Button { DataContext:IDock.Controls.DockItemState { IsPinned:false } } found) return found;
                for(int i=0;i<VisualTreeHelper.GetChildrenCount(root);i++)
                    if (Find(VisualTreeHelper.GetChild(root,i)) is { } result) return result;
                return null;
            }
            var anchor=Find(dock.Dock) ?? throw new Exception("Missing Dock fixture button");
            dock.ShowPreview(anchor);
            Inspect(dock.PreviewGallery ?? throw new Exception("Hover preview missing"));
            dock.DismissPreview();
            host.Change(host.Preferences with { WindowPreviews=false });
            screen.Configure();
            dock.ShowPreview(anchor);
            if (dock.PreviewOpen) throw new Exception("Preview not disabled");
            foreach (var mode in new[]{GalleryMode.Switch,GalleryMode.Overview,GalleryMode.Stage})
            {
                WindowItem? chosen=null,removed=null;
                var view=new WindowGallery(dock,monitor,mode,i=>chosen=i,()=>{},i=>removed=i);
                var entries=Enumerable.Range(1,7).Select(i=>item with { Group="App "+i }).ToArray();
                if (mode==GalleryMode.Switch) view.AppRow(entries.Select(e=>new[]{e}).ToArray(),1);
                view.Present(host.Preferences,mode.ToString(),entries,edge:mode==GalleryMode.Stage ? DockEdge.Right : DockEdge.Bottom);
                if (mode==GalleryMode.Stage && !dock.Dock.ReducedMotion && !SystemParameters.HighContrast &&
                    view.Sheet.RenderTransform.Value.OffsetX<=0) throw new Exception("Stage did not enter from the right");
                Inspect(view);
                if (mode==GalleryMode.Switch)
                {
                    var panel=view.Sheet;
                    var bitmap=new RenderTargetBitmap((int)panel.ActualWidth,(int)panel.ActualHeight,96,96,PixelFormats.Pbgra32);
                    bitmap.Render(panel);
                    var png=new PngBitmapEncoder();
                    png.Frames.Add(BitmapFrame.Create(bitmap));
                    using var file=System.IO.File.Create(System.IO.Path.Combine(AppContext.BaseDirectory,"switch-layout.png"));
                    png.Save(file);
                }
                if (mode!=GalleryMode.Stage)
                {
                    var close=(Button)((DockPanel)((DockPanel)((Button)view.Cards.Children[0]).Content).Children[0]).Children[1];
                    close.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    if (removed!=entries[0] || chosen!=null) throw new Exception("Close selected the window");
                }
                ((Button)view.Cards.Children[0]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                if(chosen!=entries[0]) throw new Exception("Wrong window selected");
                view.Step(-1);
                if (view.Current!=entries[^1]) throw new Exception("Backwards paging");
                view.Close();
            }
            dock.Dock.ReducedMotion=true;
            var still=new WindowGallery(dock,monitor,GalleryMode.Stage,_=>{},()=>{},_=>{});
            still.Present(host.Preferences,"Stage",[item],edge:DockEdge.Left);
            if (!still.Sheet.RenderTransform.Value.IsIdentity || still.Sheet.Opacity!=1) throw new Exception("Stage moved in reduced motion");
            still.MoveStage(false,true);
            if (still.IsVisible) throw new Exception("Reduced motion delayed dismissal");
            if (WindowThumbnail.LiveCount!=0) throw new Exception("Thumbnail leak");
            Screens(window,target);
        }
        finally { if (!child.HasExited) child.CloseMainWindow(); }
    }

    private static void Screens(WindowRef window,LaunchTarget target)
    {
        var monitors=Display.All();
        if (monitors.Length<2) { Console.WriteLine("SKIP no secondary monitor");return; }
        var h=window.Handle;
        void Verify(Display display,bool maximized=false)
        {
            Pump(350);
            Display.GetWindowRect(h,out var rect);
            var current=WindowTarget.MonitorFromWindow(h,2);
            Console.WriteLine($"Move to {display.Handle}, actual={current} rect={rect} maximized={IsZoomed(h)}");
            if (current!=display.Handle || NativeWindows.Minimized(window) || IsZoomed(h)!=maximized ||
                (!maximized && !display.Work.Covers(rect))) throw new Exception("Cross-screen placement mismatch");
            if (!maximized && Math.Abs(rect.Width/display.Scale-380)>3) throw new Exception("Restored size changed");
        }
        if (NativeWindows.Place(target,window with { Born=window.Born+1 },monitors[1]))
            throw new Exception("Stale window moved");
        if (!NativeWindows.Place(target,window,monitors[1])) throw new Exception("Minimized move failed");
        ShowWindowAsync(h,9);
        Verify(monitors[1]);
        NativeWindows.Place(target,window,monitors[0]);
        Verify(monitors[0]);
        ShowWindowAsync(h,3);
        Pump(320);
        NativeWindows.Place(target,window,monitors[1]);
        Verify(monitors[1],true);
        ShowWindowAsync(h,9);
        Verify(monitors[1]);
        var directory=System.IO.Path.GetDirectoryName(target.FileName)!;
        var newTarget=target with { Argument="--gallery-fixture",WorkingDirectory=directory };
        var native=new NativeWindows();
        var known=native.Find(target).Select(w=>w.Handle).ToHashSet();
        if (newTarget.LaunchAsync(monitors[1]).GetAwaiter().GetResult()!=null) throw new Exception("New launch failed");
        WindowRef? launched=null;
        try
        {
            for(int i=0;i<65;i++)
            {
                Pump(70);
                launched=native.Find(target).FirstOrDefault(w=>!known.Contains(w.Handle) && w.Title=="iDock thumbnail sample");
                if(launched!=null && WindowTarget.MonitorFromWindow(launched.Handle,2)==monitors[1].Handle) break;
            }
            if (launched==null || WindowTarget.MonitorFromWindow(launched.Handle,2)!=monitors[1].Handle)
                throw new Exception("New window was not placed on destination screen");
            Console.WriteLine("PASS newly launched fixture follows secondary Dock");
        }
        finally { if (launched!=null) NativeWindows.ChangeWindow(target,launched,true); }
        Console.WriteLine("PASS normal, minimized, maximized and restore placement");
    }
}
