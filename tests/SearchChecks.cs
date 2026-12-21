using IDock;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using static SurfaceChecks;

internal static class SearchChecks
{
    // Render the editor over the worst possible backdrop (same color as the text).
    // Assert the glyphs, not just TextChanged or the search result count.
    private static void VerifyInk(TextBox box,string name,bool save=false)
    {
        var start=box.GetRectFromCharacterIndex(0);
        var end=box.GetRectFromCharacterIndex(box.Text.Length);
        var bitmap=new RenderTargetBitmap((int)Math.Ceiling(box.ActualWidth),(int)Math.Ceiling(box.ActualHeight),
            96,96,PixelFormats.Pbgra32);
        var visual=new DrawingVisual();
        using(var dc=visual.RenderOpen())
        {
            var area=new Rect(0,0,box.ActualWidth,box.ActualHeight);
            dc.DrawRectangle(box.Foreground,null,area);
            dc.DrawRectangle(new VisualBrush((Visual)VisualTreeHelper.GetChild(box,0))
                { ViewboxUnits=BrushMappingMode.Absolute, Viewbox=area },null,area);
        }
        bitmap.Render(visual);
        var pixels=new int[bitmap.PixelWidth*bitmap.PixelHeight];
        bitmap.CopyPixels(pixels,bitmap.PixelWidth*4,0);
        int ink=0;
        for (int y=6;y<bitmap.PixelHeight-6;y++)
        for (int x=Math.Max(0,(int)start.Left);x<Math.Min(end.X,bitmap.PixelWidth);x++)
            if (Math.Abs((pixels[y*bitmap.PixelWidth+x]&255)-(pixels[y*bitmap.PixelWidth+bitmap.PixelWidth-24]&255))>90) ink++;
        if (save)
        {
            var png=new PngBitmapEncoder();
            png.Frames.Add(BitmapFrame.Create(bitmap));
            Directory.CreateDirectory(".artifacts");
            using var file=File.Create($".artifacts/search-{name}.png");
            png.Save(file);
        }
        if (start.IsEmpty || end.X<=start.X || end.Height<10 || ink<Math.Min(70,box.Text.Length*10) ||
            !Equals(box.Foreground,box.CaretBrush) || !box.IsKeyboardFocused)
            throw new Exception($"Invisible {name} length={box.Text.Length} ink={ink} caret={end}");
    }

    internal static void Check(SearchInput box,string name)
    {
        box.Focus();
        Pump(155);
        var hint=(TextBlock)box.Template.FindName("Hint",box);
        if (!hint.IsVisible || hint.Text.Length==0) throw new Exception("Missing placeholder "+name);
        var expected="";
        foreach(string text in new[]{"A","bc","搜","索"})
        {
            TextCompositionManager.StartComposition(new TextComposition(InputManager.Current,box,text));
            box.UpdateLayout();
            Pump(25);
            expected+=text;
            if(box.Text!=expected || hint.IsVisible || box.Composing) throw new Exception("Stale composition "+name);
            VerifyInk(box,name,text=="索");
        }
        box.SelectAll();
        box.SelectedText="中文";
        box.CaretIndex=box.Text.Length;
        Pump(45);
        VerifyInk(box,name);
        box.Text=new string('字',60);
        box.CaretIndex=box.Text.Length;
        Pump(90);
        var caret=box.GetRectFromCharacterIndex(box.Text.Length);
        if(caret.IsEmpty || caret.X<20 || caret.X>box.ActualWidth || box.HorizontalOffset<=0)
            throw new Exception($"End of query clipped {name} {caret} offset={box.HorizontalOffset}");
        box.Clear();
        Pump(70);
        if (!hint.IsVisible || !box.IsKeyboardFocused) throw new Exception("Lost focus or hint "+name);
        Console.WriteLine($"PASS {name} incremental text, visible ink, selection, long query and clear");
    }

    internal static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(true,true);
        var dock=new DockWindow(false,true,_=>Task.FromResult(new ProgramList([])),host);
        dock.Show();
        var display=Display.All().First(d=>d.Primary);
        Display.Move(dock,display.Work.Left+display.Px(80),display.Work.Bottom-display.Px(135));
        dock.Activate();
        Pump(180);
        try
        {
            foreach(var page in new[]{PanelPage.Start,PanelPage.Search,PanelPage.Desktop})
            {
                var panel=new BarPanel(null,dock.Start,dock,host);
                panel.Open(page);
                Pump(160);
                var input=(SearchInput)panel.SearchHost.Child;
                Check(input,page.ToString());
                panel.Rows.Children.Add(new Border { Height=900 });
                Pump(70);
                var origin=input.PointToScreen(new());
                panel.Scroll.ScrollToEnd();
                Pump(110);
                if (panel.Scroll.VerticalOffset<=0 || (input.PointToScreen(new())-origin).Length>1)
                    throw new Exception("Search field scrolled away");
                panel.Close();
            }
            dock.SetPicker(true);
            Pump(200);
            Check(dock.SearchBox,"Picker");
            dock.SetPicker(true,false);
            Pump(200);
            foreach(var finish in Enum.GetValues<Finish>())
            {
                dock.Apply(host.Preferences with { Finish=finish });
                Pump(120);
                Check(dock.SearchBox,"Applications"+finish);
            }
        }
        finally { dock.Close(); }
    }
}
