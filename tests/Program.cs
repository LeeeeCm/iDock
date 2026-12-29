using IDock;
using System.IO;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

class Checks
{
    static void Check(bool ok, string label)
    {
        if (!ok) throw new Exception(label);
        Console.WriteLine("PASS " + label);
    }

    static void KeyEvent(UIElement target, Key key, RoutedEvent type)
    {
        target.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice, PresentationSource.FromVisual(target),
            Environment.TickCount, key) { RoutedEvent = type });
    }

    internal static RenderTargetBitmap Capture(FrameworkElement element, string name, FrameworkElement? crop = null)
    {
        var image = new RenderTargetBitmap((int)element.ActualWidth, (int)element.ActualHeight,
            96, 96, PixelFormats.Pbgra32);
        image.Render(element);
        var png = new PngBitmapEncoder();
        BitmapSource output = image;
        if (crop != null)
        {
            var origin = crop.TranslatePoint(new Point(), element);
            output = new CroppedBitmap(image, new Int32Rect((int)origin.X, (int)origin.Y,
                (int)crop.ActualWidth, (int)crop.ActualHeight));
        }
        png.Frames.Add(BitmapFrame.Create(output));
        Directory.CreateDirectory("docs/evidence/desktop");
        using var file = File.Create($"docs/evidence/desktop/{name}.png");
        png.Save(file);
        Console.WriteLine($"{name} {output.PixelWidth}x{output.PixelHeight}");
        return image;
    }

    static void VerifyGrid(DockWindow dock, bool light, int size)
    {
        dock.Glyph.Width = dock.Glyph.Height = size;
        dock.UpdateLayout();
        var image = Capture(dock.Glyph, $"grid-{(light ? "light" : "dark")}-{size}");
        var pixels = new byte[size * size * 4];
        image.CopyPixels(pixels, size * 4, 0);
        int samples = 0;
        for (int y = 0; y < size; y++)
        for (int x = 0; x < size; x++)
        {
            int i = 4 * (y * size + x);
            double u = (x + .5) * 36 / size % 13, v = (y + .5) * 36 / size % 13;
            if (u >= 11 || v >= 11) CheckEmpty(pixels[i + 3]);
            if (u is > 2 and < 8 && v is > 2 and < 8)
            {
                if (pixels[i+3] != 255 || pixels[i] != (light ? 0 : 255)) throw new Exception("Wrong tile color");
                samples++;
            }
        }
        Check(samples >= 36, "3x3 ink and gaps");
    }
    static void CheckEmpty(byte alpha) { if (alpha > 4) throw new Exception("Filled gap"); }

    [STAThread]
    static void Main(string[] args)
    {
        try { Run(args); }
        catch (Exception e) { Console.Error.WriteLine(e); Environment.ExitCode = 1; }
    }
    static void Run(string[] args)
    {
        if (args is ["--dock-live"]) { DockLiveChecks.Run(); return; }
        if (args is [var document] && Path.IsPathFullyQualified(document) &&
            Path.GetFileName(document).StartsWith("iDock fixture ",StringComparison.Ordinal))
        {
            DockLiveChecks.Document(document);
            return;
        }
        if (args is ["--taskbar-guard",var parent])
        {
            var guardApp=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
            guardApp.Startup+=async (_,_)=>guardApp.Shutdown(await TaskbarGuard.RunAsync(parent));
            Environment.ExitCode=guardApp.Run();
            return;
        }
        if (args is ["--dock-offline"]) { DockOfflineChecks.Run(); return; }
        if (args is ["--login-startup"]) { LoginStartupChecks.Run(); return; }
        if (args is ["--update-signature"]) { UpdateChecks.Run(); return; }
        if (args is ["--verify-update",var version,var notes,var file])
        { UpdateChecks.Release(version,notes,file).GetAwaiter().GetResult(); return; }
        if (args is ["--verify-online",var expectedVersion])
        { UpdateChecks.Online(expectedVersion).GetAwaiter().GetResult(); return; }
        if (args is ["--tray-panels"]) { TrayInteractionChecks.Panels(); return; }
        if (args is ["--tray-events"]) { TrayInteractionChecks.Run(true); return; }
        if (args is ["--tray-first"]) { TrayInteractionChecks.Run(true,first:true); return; }
        if (args is ["--owner-first"]) { TrayInteractionChecks.Run(true,late:true,messageOnly:true); return; }
        if (args is ["--tray-owner-message"]) { TrayInteractionChecks.Owner(true,true); return; }
        if (args is ["--tray-late"]) { TrayInteractionChecks.Run(true,true); return; }
        if (args is ["--tray-owner-late"]) { TrayInteractionChecks.Owner(true); return; }
        if (args is ["--tray-audit"]) { TrayInteractionChecks.Audit(); return; }
        if (args is ["--workarea-burst"]) { ShellLayoutChecks.Run(burst:true); return; }
        if (args is ["--workarea"]) { ShellLayoutChecks.Run(); return; }
        if (args is ["--workarea-stability"]) { ShellLayoutChecks.Run(stability:true); return; }
        if (args is ["--workarea-stress"]) { ShellLayoutChecks.Run(true); return; }
        if (args is ["--tray-show-stress"]) { ShellLayoutChecks.Run(force:true); return; }
        if (args is ["--transitions"]) { ShellLayoutChecks.Motion(); return; }
        if (args is ["--live"]) { LiveChecks.Run(); return; }
        if (args is ["--lens-buffers"]) { LiveChecks.Buffers(); return; }
        if (args is ["--rays"]) { RayChecks.Run(); return; }
        if (args is ["--panel-memory"]) { PanelFrameChecks.Memory(); return; }
        if (args is ["--panel-lab"]) { PanelFrameChecks.Memory(true); return; }
        if (args is ["--frame-lab"]) { PanelFrameChecks.Run(false,true); return; }
        if (args is ["--borderless-fixture"]) { DockReturnChecks.Fixture(); return; }
        if (args is ["--return-check"]) { DockReturnChecks.Run(); return; }
        if (args is ["--cover-return"]) { DockReturnChecks.Overlay(); return; }
        if (args is ["--edge-intent"]) { EdgeIntentChecks.Run(); return; }
        if (args is ["--launcher-live",var bodyPid,var launcher]) { LauncherChecks.Live(int.Parse(bodyPid),launcher); return; }
        if (args is ["--launcher-links"]) { LauncherChecks.Run(); return; }
        if (args is ["--window-actions"]) { WindowActionChecks.Run(); return; }
        if (args is ["--gallery-fixture"]) { GalleryChecks.Fixture(); return; }
        if (args is ["--gallery"]) { GalleryChecks.Run(); return; }
        if (args is ["--switching"]) { SwitchingChecks.Run(); return; }
        if (args is ["--shortcut-input"]) { ShortcutChecks.Run(); return; }
        if (args is ["--window-pair",var token]) { WindowActionChecks.Fixture(token); return; }
        if (args is ["--shell-artwork"]) { ShellArtworkChecks.Run(); return; }
        if (args is ["--dock-rim"]) { RimChecks.Run(); return; }
        if (args is ["--icon-motion"]) { IconMotionChecks.Run(); return; }
        if (args is ["--search-input"]) { SearchChecks.Run(); return; }
        if (args is ["--start-art"]) { SurfaceChecks.StartArt(); return; }
        if (args is ["--glass-flow"]) { GlassFlowChecks.Run(); return; }
        if (args is ["--continuity"]) { PanelFrameChecks.Continuity(); return; }
        if (args is ["--settings-lab-no-menu"]) { PanelFrameChecks.Bounds(true,false); return; }
        if (args is ["--settings-lab"]) { PanelFrameChecks.Bounds(true); return; }
        if (args is ["--settings-bounds"]) { PanelFrameChecks.Bounds(); return; }
        if (args is ["--panel-frames"] or ["--panel-frames-cpu"])
        {
            PanelFrameChecks.Run(args[0].EndsWith("-cpu",StringComparison.Ordinal));
            return;
        }
        if (args is ["--switches"]) { SwitchChecks.Run(false); return; }
        if (args is ["--switches-replace"]) { SwitchChecks.Run(true); return; }
        if (args is ["--target"]) { TargetChecks.Run(); return; }
        if (args is ["--reorder"]) { ReorderChecks.Run(); return; }
        if (args is ["--divider"]) { DividerChecks.Run(); return; }
        if (args is ["--overflow"]) { OverflowChecks.Run(); return; }
        if (args is ["--surfaces"]) { SurfaceChecks.Run(); return; }
        if (args is ["--tray-session"]) { MotionChecks.TraySession(); return; }
        if (args is ["--tray-owner"]) { TrayInteractionChecks.Owner(); return; }
        if (args is ["--tray-actions"]) { TrayInteractionChecks.Run(); return; }
        if (args is ["--tray"])
        {
            var icons = Task.Run(()=>TrayItems.Read(WindowsPins.Read())).GetAwaiter().GetResult();
            Console.WriteLine($"Active tray={icons.Count} images={icons.Count(x=>x.Icon!=null)}");
            Check(icons.Count>0 && icons.All(i=>i.Icon is { IsFrozen:true }),"live accessibility icons and frozen artwork");
            return;
        }
        if (args is ["--pins"])
        {
            var pins = WindowsPins.Read();
            Console.WriteLine($"Windows apps excluding Explorer={pins.Length}, packaged={pins.Count(p=>p.AppId!=null)}, linked={pins.Count(p=>p.Target!=null)}");
            foreach (var pin in pins)
            {
                if (pin.Icon is not BitmapSource img) { Console.WriteLine("No shell icon"); continue; }
                int[] pixels = new int[img.PixelWidth*img.PixelHeight];
                img.CopyPixels(pixels,img.PixelWidth*4,0);
                Console.WriteLine($"source {img.PixelWidth}x{img.PixelHeight} coverage={pixels.Count(p=>(p>>24)!=0)*100/pixels.Length}%");
            }
            var merged = WindowsPins.Merge([new("Files"),new("Notes"),new("Calculator")],null,pins);
            Check(merged.Length==pins.Length+1 && merged[0].Id=="Files" && merged.Skip(1).Select(p=>p.Id).SequenceEqual(pins.Select(p=>p.Id)), "ordered pins and legacy migration");
            Check(WindowsPins.Merge([new("Files")],pins.Select(p=>p.Id).ToArray(),pins).Length==1,"local unpin survives restart");
            Check(!WindowsPins.Entries([0,12,0,0,0,1,0]).Any(),"malformed pins rejected");
            Check(pins.All(p=>p.Icon?.IsFrozen == true),"icons decoded on worker");
            return;
        }
        if (args is ["--paint-pin"]) { MotionChecks.PaintPin(); return; }
        if (args is ["--desktop-panel"]) { MotionChecks.DesktopPanel(); return; }
        if (args is ["--calendar-window"]) { MotionChecks.CalendarWindow(); return; }
        if (args is ["--calendar"])
        {
            void Date(int y,int m,int d,string expected,string shift="")
            {
                var item=ChineseDates.For(new DateTime(y,m,d));
                Check(item.Summary.Contains(expected) && item.Shift==shift,$"{y}-{m}-{d} {item.Summary}");
            }
            Date(2026,2,16,"除夕","休");
            Date(2026,2,17,"丙午马年 正月初一 · 春节","休");
            Date(2026,2,28,"调休上班","班");
            Date(2026,4,5,"清明节","休");
            Date(2026,9,25,"中秋节","休");
            Date(2026,12,22,"冬至");
            Date(2027,2,6,"春节","休");
            Date(2027,2,14,"情人节","班");
            Date(2025,7,25,"闰六月初一");
            Date(2020,10,1,"中秋节 · 国庆节");
            Date(2026,5,10,"母亲节");
            Date(2026,6,21,"夏至 · 父亲节","休");
            Date(1,1,1,"元旦");
            Date(9999,12,31,"");
            Console.WriteLine(ChineseDates.For(DateTime.Today).Summary);
            return;
        }
        if (args is ["--sliders"]) { MotionChecks.Run(); return; }
        if (args is ["--devices"])
        {
            try
            {
                using var wifi = new NetworkAccess();
                var networks = wifi.List();
                Console.WriteLine($"Wi-Fi read-only count={networks.Length} connected={networks.Count(n => n.Connected)}");
            }
            catch (System.ComponentModel.Win32Exception e) { Console.WriteLine($"Wi-Fi read-only error={e.NativeErrorCode}"); }
            Console.WriteLine("Audio read-only endpoint available=" + (SystemSound.Access() != null));
            return;
        }
        if (args is ["--menu-fixture"]) { MenuChecks.Fixture(); return; }
        if (args is ["--latency-window"])
        {
            var trial = new Application { ShutdownMode=ShutdownMode.OnMainWindowClose };
            Window? peer = null;
            var window = new Window { Title = "iDockLatencyFixture", Width = 320, Height = 180, ShowInTaskbar = true,
                Content = "iDock · 窗口切换测量", WindowStartupLocation = WindowStartupLocation.CenterScreen };
            window.SourceInitialized += (_, _) =>
            {
                var source = (System.Windows.Interop.HwndSource)PresentationSource.FromVisual(window);
                source.AddHook((nint hwnd, int msg, nint w, nint l, ref bool handled) =>
                {
                    if (msg==0x804E)
                    {
                        handled=true;
                        window.Dispatcher.BeginInvoke(() =>
                        {
                            if (l==1)
                            {
                                var work = Display.All().Single(m=>m.Handle==w).Work;
                                peer = new Window { Title="iDockPeerFixture",Width=350,Height=195,Background=Brushes.White };
                                peer.Show();
                                Display.Move(peer,work.Left+100,work.Top+110);
                                peer.WindowState = WindowState.Maximized;
                            }
                            else if (l==2) window.Activate();
                            else if (l==3) peer?.Activate();
                            else if (l==4 && peer!=null) peer.WindowState=WindowState.Normal;
                            else { peer?.Close(); window.Activate(); }
                        });
                        return 0;
                    }
                    if (msg != 0x804D) return 0;
                    handled = true;
                    window.Dispatcher.BeginInvoke(() =>
                    {
                        window.WindowStyle = WindowStyle.None;
                        window.ResizeMode = ResizeMode.NoResize;
                        window.Background = Brushes.SlateGray;
                        var area = Display.All().Single(m => m.Handle == w).Bounds;
                        Display.Move(window, area.Left, area.Top, area.Width, area.Height);
                    });
                    return 0;
                });
            };
            var timeout = new DispatcherTimer { Interval = TimeSpan.FromSeconds(90) };
            timeout.Tick += (_, _) => { timeout.Stop(); window.Close(); };
            timeout.Start();
            trial.Run(window);
            return;
        }
        EdgeIntentChecks.Run();
        SwitchingChecks.Logic();
        LauncherChecks.Ancestry();
        ShellArtworkChecks.Run();
        Check(DockPlacement.Bottom(-2560, -80, 0, 1360, 600, 120, 2) == (-1580, 1234), "negative origin 200%");
        Check(DockPlacement.Bottom(0, 40, 1920, 1080, 500, 120, 1.5) == (710, 956), "new primary 150%");
        Check(DockPlacement.Bottom(0, 0, 240, 70, 340, 86, 1) == (0, 0), "small work area clamp");
        var fake = new Fake();
        Check(!NativeWindows.SameWindow(fake.Item, fake.Item with { Pid = 2 }) &&
              !NativeWindows.SameWindow(fake.Item, fake.Item with { Born = 42 }) &&
              !NativeWindows.SameWindow(fake.Item, fake.Item with { Handle = 2 }) &&
              NativeWindows.SameWindow(fake.Item, fake.Item with { Title = "changed" }), "handle, PID and creation time");
        var route = new WindowRouter(fake);
        var target = new LaunchTarget("missing-fixture.exe");
        var denied=route.Open(target).Result;
        Check(denied.Kind == ActionKind.Denied && denied.Retry==fake.Item, "denied retries exact window without relaunch");
        Check(route.Open(target, fake.Item with { Pid = 2 }).Result.Kind == ActionKind.Stale, "stale no relaunch");
        var app = new Application();
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var fixtures = new CatalogChecks();
        var dock = new DockWindow(false, true, fixtures.Load);
        dock.Show();
        try
        {
            if (dock.FindName("Dock") == null)
            {
                Console.Error.WriteLine("FAIL missing DockControl host");
                Environment.ExitCode = 1;
                return;
            }
            dock.Dispatcher.Invoke(() => {}, DispatcherPriority.ApplicationIdle);
            Capture(dock.Frame, "dock");
            HostChecks.Run(dock, name => Capture(dock.Frame, name));
            KeyEvent(dock.Launchpad, Key.Space, Keyboard.KeyDownEvent);
            KeyEvent(dock.Launchpad, Key.Space, Keyboard.KeyUpEvent);
            dock.Dispatcher.Invoke(() => {}, DispatcherPriority.ApplicationIdle);
            Check(dock.Picker.IsVisible && dock.SearchBox.Template.FindName("Hint",dock.SearchBox) is System.Windows.Controls.TextBlock {Text:"搜索桌面项目",IsVisible:true}, "routed Space opens desktop menu");
            dock.AppsTab.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Button.ClickEvent));
            fixtures.Exercise(dock);
            Capture(dock.Frame, "programs-picker");
            KeyEvent(dock, Key.Escape, Keyboard.PreviewKeyDownEvent);
            dock.UpdateLayout();
            Check(!dock.Picker.IsVisible && dock.IsVisible, "routed Escape cancels");
            Check(FocusManager.GetFocusedElement(dock) == dock.Launchpad, "focus returned to Launchpad");
            DesktopChecks.Run(dock, (element, name) => Capture(element, name));
            foreach (bool light in new[] { false, true })
            {
                if (light) dock.Surface.Background = Brushes.WhiteSmoke;
                foreach (int size in new[] { 36, 18 })
                {
                    VerifyGrid(dock, light, size);
                    Capture(dock.Frame, $"button-{(light ? "light" : "dark")}-{size}", dock.Launchpad);
                }
            }
        }
        finally { dock.Close(); }
    }

    class Fake : IWindows
    {
        public WindowRef Item = new(1, 1, 1, "fixture");
        public WindowRef[] Find(LaunchTarget target) => [Item];
        public Task<ActionKind> Activate(LaunchTarget target, WindowRef item) =>
            Task.FromResult(item == Item ? ActionKind.Denied : ActionKind.Stale);
    }
}
