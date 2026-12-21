using IDock;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;

internal static class MotionChecks
{
    private static void Wait(int ms)
    {
        var frame = new DispatcherFrame();
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(ms) };
        timer.Tick += (_,_) => { timer.Stop(); frame.Continue = false; };
        timer.Start();
        Dispatcher.PushFrame(frame);
    }

    internal static void TraySession()
    {
        var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        using var host = new DesktopHost(false,true);
        host.Start(false);
        host.Change(host.Preferences with { Finish=Finish.Black });
        Wait(600);
        var bar = app.Windows.OfType<MenuBar>().Single();
        bar.Reveal(true,false);
        bar.Tray.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Wait(920);
        var panel=bar.Panel ?? throw new Exception("Tray closed early");
        CheckTray(panel);
        if (Environment.GetEnvironmentVariable("IDOCK_TEST_CAPTURE_TRAY")=="1")
        {
            var view=panel.Scene;
            var frame=new System.Windows.Media.Imaging.RenderTargetBitmap((int)view.ActualWidth,(int)view.ActualHeight,96,96,PixelFormats.Pbgra32);
            frame.Render(view);
            var encoder=new System.Windows.Media.Imaging.PngBitmapEncoder();
            encoder.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(frame));
            using var file=System.IO.File.Create(".artifacts/custom-tray.png");
            encoder.Save(file);
        }
        panel.ExitPanel();
        Wait(450);
        if (TrayItems.NativeVisible || bar.Panel!=null) throw new Exception("Bad tray dismissal");
        Console.WriteLine("PASS custom tray opened and dismissed with Explorer hidden");
    }

    private static void CheckTray(BarPanel panel)
    {
        for(int i=0;i<50 && !panel.TrayButtons.Any();i++) Wait(50);
        var buttons=panel.TrayButtons.ToArray();
        int images=buttons.Count(b=>b.Content is Image { Source:not null } or Border { OpacityMask:ImageBrush { ImageSource:not null } });
        if (images==0 || TrayItems.NativeVisible ||
            buttons.Any(b=>Window.GetWindow(b)!=panel || !b.IsVisible || b.ActualWidth<=0))
            throw new Exception("Missing custom tray or unexpected Explorer popup");
        Console.WriteLine($"PASS custom tray WPF buttons={buttons.Length} images={images} nativeVisible=false");
    }

    public static void Run()
    {
        var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        using var host = new DesktopHost(false,true);
        host.Start(false);
        var window = (DockWindow)app.MainWindow;
        for (int i=0;i<80 && host.Preferences.KnownWindowsPins==null;i++) Wait(100);
        if (host.Preferences.KnownWindowsPins == null) throw new Exception("Pin loading timeout");
        Console.WriteLine($"PASS imported={host.Imports.Length}, displayed pinned={window.Dock.Items.Count(item=>item.IsPinned)}");
        if (window.Dock.Items.Count(item=>item.IsPinned) != 1 + host.Imports.Length)
            throw new Exception("Incomplete pin import");
        window.OpenSettings();
        Wait(540);
        if (!window.Surface.HasFrame || !window.Settings.HasFrame || !window.Dot.HasFrame)
            throw new Exception("Missing live Dock or settings frame");
        if (!double.IsNaN(window.Stage.Width) || !double.IsNaN(window.Stage.Height) || window.Settings.CacheMode!=null)
            throw new Exception("Opened settings retained a drag surface or animation cache");
        Console.WriteLine("PASS normal settings use natural bounds and release animation cache");
        Console.WriteLine("PASS live Dock, dot and settings");
        var origin = window.Surface.PointToScreen(new Point());
        var ink = window.Resources["Ink"];
        double maxDrift = 0;
        for (int i=1;i<=24;i++)
        {
            window.RoundSlider.Value = 58 + i*.75;
            window.LensSlider.Value = 78 - i;
            Wait(11);
            if (!ReferenceEquals(ink,window.Resources["Ink"])) throw new Exception("Rebuilt palette during drag");
            maxDrift = Math.Max(maxDrift,(window.Surface.PointToScreen(new Point())-origin).Length);
        }
        Wait(380);
        if (Math.Abs(window.Surface.CornerRadius.TopLeft - window.Surface.Height*.38) > .001 ||
            window.Resources["GlassScene"] is not GlassPanel.Scene { Refraction: 54 } || maxDrift > 1)
            throw new Exception($"Drag drift={maxDrift}, radius={window.Surface.CornerRadius.TopLeft}, optics={window.VisibleRefraction}");
        Console.WriteLine($"PASS radius and lens at rest, maximum drift={maxDrift:F2}px");
        double Bottom() => window.Surface.PointToScreen(new Point(0,window.Surface.ActualHeight)).Y;
        double baseline = Bottom(), last = 48, bounce = 0;
        int intermediate = 0;
        void Observe(object? sender, EventArgs e)
        {
            var size = window.Dock.IconSize;
            if (size < last || size > 72) throw new Exception("Unexpected size reversal");
            if (size > last && size < 72) intermediate++;
            last = size;
            bounce = Math.Max(bounce,Math.Abs(Bottom()-baseline));
        }
        CompositionTarget.Rendering += Observe;
        window.SizeSlider.Value = 72;
        Wait(660);
        CompositionTarget.Rendering -= Observe;
        Console.WriteLine($"48 to {last}, intermediate frames={intermediate}, bottom drift={bounce:F2}px");
        if (last != 72 || bounce > 1 || window.Adjusting || !window.Dock.ReducedMotion && intermediate < 2)
            throw new Exception("Preview did not settle");
        window.SizeSlider.Value = 90;
        Wait(38);
        window.SizeSlider.Value = 32;
        Wait(415);
        if (window.Dock.IconSize != 32 || window.Adjusting || host.Preferences.IconSize != 32)
            throw new Exception("Direction reversal lost final value");
        Console.WriteLine("PASS reverse drag settled and unsubscribed");
        CheckLinearDrag(window,host);
        CheckAppearance(window,host);
        window.CollapsePanels();
        Wait(200);
        var bar = app.Windows.OfType<MenuBar>().Single();
        bar.Reveal(true,false);
        bar.Center.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Wait(540);
        if (!bar.Bar.HasFrame || bar.Panel?.Sheet.HasFrame != true)
            throw new Exception("Missing live menu or center frame");
        var center = bar.Panel;
        var looks = (Grid)((Border)center.Rows.Children[2]).Child;
        var frost = (Button)looks.Children[2];
        frost.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Wait(105);
        if (bar.Panel != center || looks != ((Border)center.Rows.Children[2]).Child ||
            host.Preferences.Finish != Finish.Frost || !window.Dock.ReducedMotion && !center.Sheet.Changing)
            throw new Exception("Center rebuilt or did not blend");
        ((Button)looks.Children[1]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Wait(450);
        if (center.Sheet.Changing || !center.Sheet.HasFrame) throw new Exception("Center blend did not settle");
        Console.WriteLine("PASS switching appearance kept the open control center and its input controls");
        bar.Center.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Wait(250);
        if (bar.Panel != null) throw new Exception("Center did not dismiss");
        bar.Tray.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Wait(75);
        if (!window.Dock.ReducedMotion && bar.TrayArrow.Angle is not (>0 and <180))
            throw new Exception("No tray arrow animation");
        Wait(500);
        if (bar.TrayArrow.Angle != 180 || bar.Panel==null) throw new Exception("Tray did not expand");
        for(int i=0;i<30 && bar.Panel!=null && bar.Panel.Rows.Children.Count<2;i++) Wait(50);
        if (bar.Panel==null) throw new Exception("Tray closed early");
        CheckTray(bar.Panel);
        bar.Tray.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Wait(280);
        if (bar.TrayArrow.Angle != 0 || bar.Panel!=null) throw new Exception("Tray did not collapse");
        if (TrayItems.NativeVisible) throw new Exception("Native tray did not dismiss");
        Console.WriteLine("PASS tray open and dismiss animation");
        bar.Home.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Wait(480);
        if (bar.OpenMenu is not { IsOpen:true } popup ||
            VisualTreeHelper.GetChild(popup,0) is not GlassPanel { HasFrame:true })
            throw new Exception("Missing live menu popup frame");
        popup.IsOpen = false;
        Console.WriteLine("PASS live menu bar, separate center panel and context popup");
    }

    private static void CheckLinearDrag(DockWindow window, DesktopHost host)
    {
        var handle = new System.Windows.Interop.WindowInteropHelper(window).Handle;
        foreach (var edge in Enum.GetValues<DockEdge>())
        {
            host.Change(host.Preferences with { Edge=edge });
            Wait(230);
            if (!Display.GetWindowRect(handle,out var initial)) throw new Exception("Missing edit window");
            var origin = window.Settings.PointToScreen(new());
            var (dx,dy) = edge.Direction();
            double scale = VisualTreeHelper.GetDpi(window).DpiScaleX;
            double worst = 0;
            for(int i=1;i<=64;i++)
            {
                double delta = i<=32 ? i*2 : (64-i)*2;
                if (i==1) delta = -8;
                if (i==2) delta = -.5;
                window.AdjustSliders(host.Preferences with { IconSize=32+delta },true);
                window.UpdateLayout();
                if (!Display.GetWindowRect(handle,out var box) || box != initial || window.Adjusting ||
                    window.Dock.IconSize != 32+delta) throw new Exception($"Unexpected reflow {edge} at {i}: {initial} to {box}");
                var actual = window.Settings.PointToScreen(new())-origin;
                worst = Math.Max(worst,(actual + new Vector(dx,dy)*delta*scale).Length);
                Wait(8);
            }
            Console.WriteLine($"linear {edge}, max position error={worst:F3}px");
            if (worst > 1) throw new Exception($"Nonlinear settings motion on {edge}");
        }
        host.Change(host.Preferences with { Edge=DockEdge.Bottom });
        Wait(230);
        Console.WriteLine("PASS all four edges fixed window and direct drag");
    }

    private static void CheckAppearance(DockWindow window,DesktopHost host)
    {
        var bar = Application.Current.Windows.OfType<MenuBar>().Single();
        Console.WriteLine($"Appearance setup: bar opacity={bar.Opacity} active={window.IsActive} full={EdgeBehavior.Covers(NativeWindows.Front(),Display.All()[0])}");
        // This check exercises all visible materials. Do not let a fullscreen
        // application behind the preview suppress the menu animation.
        host.Change(host.Preferences with { MenuHide=MenuHiding.Never });
        Wait(220);
        if (bar.Opacity!=1 || !bar.Bar.IsVisible) throw new Exception("Cannot display menu for blend test");
        var sheets = new[] { window.Surface,window.Dot,window.Settings,bar.Bar };
        var origin = window.Settings.PointToScreen(new());
        int transitions = 0;
        foreach(var next in new[] { Finish.Black,Finish.Clear,Finish.Frost,Finish.Liquid,Finish.Clear,Finish.Black,
                                   Finish.Frost,Finish.Clear,Finish.Liquid,Finish.Frost,Finish.Black,Finish.Liquid })
        {
            bool started=false, blended=false;
            void Observe(object? sender,EventArgs args)
            {
                started|=sheets.All(p=>p.Changing);
                blended|=sheets.All(p=>p.Mix is >0 and <1);
            }
            CompositionTarget.Rendering+=Observe;
            try
            {
                host.Change(host.Preferences with { Finish=next });
                Wait(110);
                Observe(null,EventArgs.Empty);
            }
            finally { CompositionTarget.Rendering-=Observe; }
            if (!window.Dock.ReducedMotion && !started)
                throw new Exception($"Missing transition into {next} on {string.Join(",",sheets.Where(p=>!p.Changing).Select(p=>p.Name))}");
            if (blended) transitions++;
            Wait(320);
            if (sheets.Any(p=>p.Changing || p.HasFrame != (next is Finish.Liquid or Finish.Frost)) ||
                (window.Settings.PointToScreen(new())-origin).Length>1)
                throw new Exception($"Unexpected final state for {next} drift={window.Settings.PointToScreen(new())-origin} active={window.IsActive} " +
                    string.Join(", ",sheets.Select(p=>$"{p.Name} visible={p.IsVisible} changing={p.Changing} frame={p.HasFrame}")));
        }
        if (!window.Dock.ReducedMotion && transitions < 4) throw new Exception("No intermediate material frames");
        Console.WriteLine($"PASS all 12 directed material switches, mid-blend samples={transitions}");
        for (int i=0;i<24;i++)
        {
            host.Change(host.Preferences with { Finish=(Finish)(i%4) });
            Wait(36);
        }
        Wait(430);
        if (sheets.Any(p=>p.Changing || p.HasFrame) || window.Surface.Effect != null ||
            !window.ToneOptions.IsVisible || window.LensOptions.IsVisible)
            throw new Exception("Rapid switching left residual material");
        host.Change(host.Preferences with { Tone=PanelTone.Graphite });
        Wait(250);
        host.Change(host.Preferences with { Tone=PanelTone.Mist });
        Wait(60);
        if (!window.Dock.ReducedMotion && !window.Settings.Changing) throw new Exception("No clear palette fade");
        host.Change(host.Preferences with { Magnify=false, Finish=Finish.Black });
        if (sheets.Any(p=>p.Changing)) throw new Exception("Reduced motion did not cancel transition");
        host.Change(host.Preferences with { Magnify=true, Finish=Finish.Liquid });
        Wait(420);
        Console.WriteLine("PASS rapid switches, clear palette and reduced motion");
    }
}
