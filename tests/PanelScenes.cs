using IDock;
using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

internal static class PanelScenes
{
    // Feed the production blur/displacement pipeline a deterministic pattern.
    // The normal runtime obtains its input from DesktopPixels.
    public static void Feed(GlassPanel panel, DesktopPreferences prefs, int[] picture, int stride, int x, int y)
    {
        if (prefs.Finish is not (Finish.Frost or Finish.Liquid)) { panel.DropFrame(); return; }
        int width = (int)panel.ActualWidth, height = (int)panel.ActualHeight;
        var bounds = new PixelRect(x,y,x+width,y+height);
        var region = new GlassRegion(bounds,false,(int)Math.Round(panel.CornerRadius.TopLeft),
            prefs.Finish == Finish.Frost ? 19 : height > 90 ? 10 : 4,prefs.Refraction,prefs.Finish);
        if (prefs.Finish==Finish.Liquid)
            region=region with { Insets=new(Math.Min(5,x),Math.Min(5,y),Math.Min(5,stride-x-width),Math.Min(5,picture.Length/stride-y-height)) };
        var capture=region.Capture;
        var data = new int[capture.Width*capture.Height];
        for (int i=0;i<capture.Height;i++)
            Array.Copy(picture,(capture.Top+i)*stride+capture.Left,data,i*capture.Width,capture.Width);
        var lens = new LiveLens(region);
        lens.Render(data);
        if (prefs.Finish == Finish.Liquid && prefs.Refraction>0 && panel.Name == "Surface")
        {
            var control = new LiveLens(region with { Strength=0 });
            control.Render(data);
            if (lens.Pixels.AsSpan().SequenceEqual(control.Pixels)) throw new Exception("No displacement");
        }
        panel.PresentFrame(region,lens);
    }

    private const int Width = 1100, Height = 730;
    // Put a high-contrast edge under both actual Dock parts. The wider
    // control-centre scene normally lands over a nearly flat area.
    private static void Detail(DockWindow dock,DesktopPreferences prefs,BitmapSource picture,int[] pixels)
    {
        var strip=dock.Strip;
        const int padding=36;
        int width=(int)strip.ActualWidth+2*padding,height=(int)strip.ActualHeight+2*padding;
        int left=423-width/2,top=274-height/2;
        RenderTargetBitmap Snapshot(double level)
        {
            foreach(var sheet in new[]{dock.Surface,dock.Dot})
            {
                var origin=sheet.TranslatePoint(new(),strip);
                Feed(sheet,prefs with {Refraction=level},pixels,Width,left+padding+(int)origin.X,top+padding+(int)origin.Y);
            }
            dock.UpdateLayout();
            var visual=new DrawingVisual();
            using (var dc=visual.RenderOpen())
            {
                dc.DrawImage(picture,new Rect(-left,-top,Width,Height));
                var brush=new VisualBrush(strip) { ViewboxUnits=BrushMappingMode.Absolute,
                    Viewbox=new Rect(-padding,-padding,width,height),Stretch=Stretch.Fill };
                dc.DrawRectangle(brush,null,new Rect(0,0,width,height));
            }
            var result=new RenderTargetBitmap(width*3,height*3,288,288,PixelFormats.Pbgra32);
            result.Render(visual);
            return result;
        }
        static void Save(BitmapSource image,string name)
        {
            var png=new PngBitmapEncoder();
            png.Frames.Add(BitmapFrame.Create(image));
            using var file=File.Create($"docs/evidence/desktop/{name}.png");
            png.Save(file);
        }
        var comparison=new DrawingVisual();
        using (var dc=comparison.RenderOpen())
        {
            for(int i=0;i<3;i++)
            {
                dc.DrawImage(Snapshot(50*i),new Rect(0,i*height,width,height));
                var text=new FormattedText($"{50*i}%",System.Globalization.CultureInfo.InvariantCulture,
                    FlowDirection.LeftToRight,new Typeface("Segoe UI Semibold"),12,Brushes.White,2);
                dc.DrawText(text,new Point(12,i*height+8));
            }
        }
        var levels=new RenderTargetBitmap(width*2,height*6,192,192,PixelFormats.Pbgra32);
        levels.Render(comparison);
        Save(levels,"refraction");
        Save(Snapshot(prefs.Refraction),"liquid-detail");
    }

    private static RenderTargetBitmap Picture()
    {
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            static Color ColorOf(string hex) => (Color)ColorConverter.ConvertFromString(hex);
            void Ribbon(string path, string a, string b, string c, double degrees)
            {
                var brush = new LinearGradientBrush(ColorOf(a), ColorOf(c), degrees);
                brush.GradientStops.Add(new(ColorOf(b), .52));
                dc.DrawGeometry(brush, null, Geometry.Parse(path));
            }
            Ribbon("M0,0 H1100 V730 H0Z", "#194D88", "#8177BE", "#F39CA5", 29);
            Ribbon("M0,0 H650 C365,78 350,540 0,530Z","#0D488C","#558FD7","#45C2C5",65);
            Ribbon("M0,433 C310,392 368,36 790,0 H920 C605,93 441,623 0,585Z","#9BE9EE","#778BE5","#F2A9CD",22);
            Ribbon("M0,519 C509,475 454,-54 1120,12 L1120,730 H0Z","#5675AB","#243964","#3C2C77",75);
            Ribbon("M0,537 C651,506 390,131 1100,102 V730 H0Z","#0E528B","#4864C5","#8A63C2",9);
            Ribbon("M156,730 C471,479 866,646 1100,150 V730Z","#FB9F91","#AF5DB8","#332154",128);
            Ribbon("M354,730 C660,539 900,710 1100,373 V730Z","#FFA797","#BD527C","#5932A0",40);
            Ribbon("M0,668 C371,524 495,531 810,730 H0Z","#54BECC","#2757AB","#211A58",21);
        }
        var picture = new RenderTargetBitmap(Width, Height, 96, 96, PixelFormats.Pbgra32);
        picture.Render(visual);
        return picture;
    }

    public static void Run(DockWindow dock, MenuBar bar, DesktopHost host, WirelessNetwork[] networks)
    {
        var picture = Picture();
        int[] pixels = new int[Width * Height];
        picture.CopyPixels(pixels, Width * 4, 0);
        static BitmapSource Frame(FrameworkElement element)
        {
            var frame = new RenderTargetBitmap((int)element.ActualWidth, (int)element.ActualHeight,96,96,PixelFormats.Pbgra32);
            frame.Render(element);
            return frame;
        }
        foreach (var finish in Enum.GetValues<Finish>())
        {
            var prefs = new DesktopPreferences { Finish = finish, Tone = PanelTone.Mist };
            host.Change(prefs);
            bar.Apply(finish);
            dock.Apply(prefs);
            dock.OpenSettings();
            dock.UpdateLayout();
            bar.UpdateLayout();
            dock.Dispatcher.Invoke(() => {}, DispatcherPriority.ApplicationIdle);
            int x = (int)((Width-dock.Frame.ActualWidth) / 2) - 164, y = Height - (int)dock.Frame.ActualHeight;
            void Apply(GlassPanel sheet, FrameworkElement parent, int x0, int y0)
            {
                var offset = sheet.TranslatePoint(new(),parent);
                Feed(sheet, prefs, pixels, Width, x0+(int)offset.X, y0+(int)offset.Y);
            }
            Apply(dock.Surface,dock.Frame,x,y);
            Apply(dock.Dot,dock.Frame,x,y);
            Apply(dock.Settings,dock.Frame,x,y);
            Apply(bar.Bar,bar.Bar,0,0);
            dock.Dispatcher.Invoke(() => {}, DispatcherPriority.ApplicationIdle);
            var dockFrame = Frame(dock.Frame);
            if (finish==Finish.Liquid) Detail(dock,prefs,picture,pixels);
            dock.CollapsePanels();
            var panel = new BarPanel(bar,bar.Network,dock,host) { DemoNetworks = networks };
            try
            {
                panel.Open(PanelPage.Network);
                panel.UpdateLayout();
                panel.Position();
                int x2 = Math.Min(Width - (int)panel.Scene.ActualWidth,
                    (int)bar.Network.TranslatePoint(new(bar.Network.ActualWidth/2,0),bar.Bar).X - (int)panel.Scene.ActualWidth/2);
                int y2 = (int)bar.Bar.ActualHeight;
                Apply(panel.Sheet,panel.Scene,x2,y2);
                panel.Dispatcher.Invoke(() => {}, DispatcherPriority.ApplicationIdle);
                var panelFrame = Frame(panel.Scene);
                var visual = new DrawingVisual();
                using (var dc = visual.RenderOpen())
                {
                    dc.DrawImage(picture, new Rect(0,0,Width,Height));
                    dc.DrawImage(Frame(bar.Bar), new Rect(0,0,bar.Bar.ActualWidth,bar.Bar.ActualHeight));
                    dc.DrawImage(dockFrame, new Rect(x,y,dockFrame.Width,dockFrame.Height));
                    dc.DrawImage(panelFrame, new Rect(x2,y2,panelFrame.Width,panelFrame.Height));
                }
                var png = new PngBitmapEncoder();
                var result = new RenderTargetBitmap(Width,Height,96,96,PixelFormats.Pbgra32);
                result.Render(visual);
                png.Frames.Add(BitmapFrame.Create(result));
                using var file = File.Create($"docs/evidence/desktop/scene-{finish}.png");
                png.Save(file);
                Console.WriteLine($"PASS rendered matched panels {finish}");
            }
            finally { panel.Close(); }
        }
        host.Change(new());
        dock.Apply(new());
        bar.Apply(Finish.Liquid);
    }
}
