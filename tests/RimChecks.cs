using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using IDock;

internal static class RimChecks
{
    internal static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        var window=new DockWindow(false,true);
        window.Show();
        try
        {
            window.UpdateLayout();
            var root=window.Frame;
            int w=(int)Math.Ceiling(root.ActualWidth),h=(int)Math.Ceiling(root.ActualHeight);
            var result=new RenderTargetBitmap(w*2,h*6,192,192,PixelFormats.Pbgra32);
            for(int row=0;row<3;row++)
            {
                int Tone(double x)=>row==0 ? 35 : row==1 ? 238 : (x<w*.52 ? 35 : 238);
                foreach(var glass in new[]{window.Surface,window.Dot})
                {
                    var origin=glass.TranslatePoint(new Point(),root);
                    int gw=(int)glass.ActualWidth,gh=(int)glass.ActualHeight;
                    int[] source=new int[gw*gh];
                    for(int i=0;i<source.Length;i++) source[i]=Tone(origin.X+i%gw)*0x10101;
                    var area=new GlassRegion(new(0,0,gw,gh),false,(int)glass.CornerRadius.TopLeft,4,50,Finish.Liquid);
                    var lens=new LiveLens(area);
                    lens.Render(source);
                    glass.PresentFrame(area,lens);
                }
                root.UpdateLayout();
                var background=new DrawingVisual();
                using(var dc=background.RenderOpen())
                {
                    for(int x=0;x<w;x++)
                    {
                        byte c=(byte)Tone(x);
                        dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(c,c,c)),null,new Rect(x,row*h,1,h));
                    }
                    dc.DrawRectangle(new VisualBrush(root){ ViewboxUnits=BrushMappingMode.Absolute,
                        Viewbox=new Rect(0,0,w,h), Stretch=Stretch.Fill },null,new Rect(0,row*h,w,h));
                }
                result.Render(background);
            }
            Directory.CreateDirectory(".artifacts");
            var path=Path.GetFullPath(".artifacts/dock-rim.png");
            var png=new PngBitmapEncoder();
            png.Frames.Add(BitmapFrame.Create(result));
            using(var file=File.Create(path)) png.Save(file);
            int[] pixels=new int[result.PixelWidth*result.PixelHeight];
            result.CopyPixels(pixels,result.PixelWidth*4,0);
            foreach(var glass in new[]{window.Surface,window.Dot})
            {
                var origin=glass.TranslatePoint(new Point(),root);
                int x=(int)(2*origin.X+glass.ActualWidth);
                for(int row=0;row<2;row++)
                {
                    int y=(int)Math.Round((origin.Y+row*h)*2);
                    int[] edge=Enumerable.Range(y,4).Select(at=>pixels[at*result.PixelWidth+x]&255).ToArray();
                    if (row==0 ? edge.Max()<50 : edge.Min()>226)
                        throw new Exception("No contrasting rim "+glass.Name+" "+string.Join(',',edge));
                    Console.WriteLine($"PASS {glass.Name} backdrop={(row==0?35:238)} rim={string.Join(',',edge)}");
                }
            }
        }
        finally {window.Close();}
    }
}
