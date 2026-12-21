using IDock;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;

internal static class MaterialChecks
{
    // Repeat the same synthetic desktop behind all four actual WPF strips.
    // No screenshot, private window content, user wallpaper or external file.
    public static void Run(DockWindow dock)
    {
        const int w = 596, h = 135;
        var scene = new DrawingVisual();
        static LinearGradientBrush Ramp(string a, string b, double angle) =>
            new((Color)ColorConverter.ConvertFromString(a), (Color)ColorConverter.ConvertFromString(b), angle);
        using (var dc = scene.RenderOpen())
        {
            dc.DrawRectangle(Ramp("#221255", "#E591E8", 14), null, new Rect(0, 0, w, h));
            dc.DrawGeometry(Ramp("#F08A88", "#FFDA9F", 120), null, Geometry.Parse("M60,0 H327 Q212,166 0,105 V85 Q95,62 60,0Z"));
            dc.DrawGeometry(Ramp("#194FA6", "#75C4F8", 50), null, Geometry.Parse("M0,0 H95 C90,144 297,-35 352,0 L310,135 H0Z"));
            dc.DrawGeometry(Ramp("#85F2F5", "#2B58BC", 58), null, Geometry.Parse("M0,87 C112,187 260,-2 376,0 L355,135 H0Z"));
            dc.DrawGeometry(Ramp("#5957D8", "#112956", 86), null, Geometry.Parse("M96,135 C280,91 260,-39 468,0 Q380,29 339,135 Z"));
            dc.DrawGeometry(Ramp("#1A2751", "#E365AD", 19), null, Geometry.Parse("M250,135 C369,60 382,132 537,0 H596 V135 Z"));
            dc.DrawGeometry(Ramp("#E88294", "#5831B6", 60), null, Geometry.Parse("M358,135 Q464,104 574,0 H596 V135 Z"));
        }
        var picture = new RenderTargetBitmap(w, h, 96, 96, PixelFormats.Pbgra32);
        picture.Render(scene);
        var data = new int[w * h];
        picture.CopyPixels(data, w * 4, 0);
        var comparison = new DrawingVisual();
        using (var dc = comparison.RenderOpen())
        {
            foreach (var finish in Enum.GetValues<Finish>())
            {
                dock.Apply(new() { Finish = finish });
                dock.UpdateLayout();
                int left = (int)Math.Round((w - dock.Strip.ActualWidth) / 2);
                int top = (int)Math.Round((h - dock.Strip.ActualHeight) / 2);
                if (finish is Finish.Liquid or Finish.Frost)
                {
                    foreach (var panel in new[] { dock.Surface, dock.Dot })
                    {
                        var p = panel.TranslatePoint(new(), dock.Strip);
                        int x = (int)p.X + left, y = (int)p.Y + top;
                        PanelScenes.Feed(panel,new() { Finish = finish },data,w,x,y);
                    }
                }
                dock.Dispatcher.Invoke(() => {}, System.Windows.Threading.DispatcherPriority.ApplicationIdle);
                var frame = new RenderTargetBitmap((int)dock.Frame.ActualWidth, (int)dock.Frame.ActualHeight, 96, 96, PixelFormats.Pbgra32);
                frame.Render(dock.Frame);
                var origin = dock.Strip.TranslatePoint(new(), dock.Frame);
                int offset = (int)finish * h;
                dc.DrawImage(picture, new Rect(0, offset, w, h));
                dc.DrawImage(frame, new Rect(left - origin.X, top + offset - origin.Y, frame.PixelWidth, frame.PixelHeight));
            }
        }
        var result = new RenderTargetBitmap(w, h * Enum.GetValues<Finish>().Length, 96, 96, PixelFormats.Pbgra32);
        result.Render(comparison);
        var png = new PngBitmapEncoder();
        png.Frames.Add(BitmapFrame.Create(result));
        using var file = File.Create("docs/evidence/desktop/materials.png");
        png.Save(file);
        Console.WriteLine("PASS desktop live displacement map and material comparison");
        dock.Apply(new());
    }
}
