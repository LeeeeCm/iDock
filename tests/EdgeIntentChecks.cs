using IDock;

internal static class EdgeIntentChecks
{
    private static void Check(bool ok, string message)
    {
        if (!ok) throw new Exception(message);
    }

    internal static void Run()
    {
        foreach (double scale in new[]{1,1.25,1.5,2})
        foreach (var edge in Enum.GetValues<DockEdge>())
        {
            var bounds=new PixelRect(-2560,-80,0,1520);
            var screen=new Display(1,bounds,bounds,true,scale);
            var (nx,ny)=edge.Direction();
            int x=nx<0 ? bounds.Left : nx>0 ? bounds.Right-1 : -1280;
            int y=ny<0 ? bounds.Top : ny>0 ? bounds.Bottom-1 : 720;
            var neighborBounds=new PixelRect(bounds.Left+nx*bounds.Width,bounds.Top+ny*bounds.Height,
                bounds.Right+nx*bounds.Width,bounds.Bottom+ny*bounds.Height);
            var neighbor=new Display(2,neighborBounds,neighborBounds,false,1);
            Display[] monitors=[screen];
            var intent=new EdgeIntent();
            bool Sample(int distance,long now,int along=0,bool pressed=false,bool open=false,bool maximized=true) =>
                intent.Reveal(edge,screen,bounds,monitors,x-nx*distance+ny*along,y-ny*distance+nx*along,
                              now,maximized,pressed,open);

            Check(!Sample(100,0) && Sample(0,22), $"Delayed first outer-edge sample {edge} {scale}");
            Check(Sample(screen.Px(5),44,open:true),"Open surface lost its wider band");
            Check(!Sample(60,66) && !Sample(2,88) && Sample(0,110),"Slow approach should reveal immediately on contact");
            intent=default;
            Check(!Sample(1,0) && !Sample(1,22) && Sample(1,44),"Short inner-edge dwell");
            Check(!Sample(screen.Px(4),66) && !Sample(screen.Px(4),500),"Resting on progress bar");
            for (int i=1; i<=20; i++) Check(!Sample(0,500+22*i,i*10),"Parallel sweep");
            Check(!Sample(0,1000,pressed:true) && !Sample(0,1200,pressed:true) &&
                !Sample(0,1450) && !Sample(60,1472) && Sample(0,1494),"Drag, release and deliberate return");
            Check(Sample(screen.Px(5),1600,maximized:false),"Desktop auto-hide changed");

            monitors=[screen,neighbor];
            intent=default;
            Check(!Sample(30,0) && !Sample(0,22) && !Sample(-1,44),"Quick crossing");
            for (int d=0;d<=screen.Px(6);d++)
                Check(!Sample(d,100+d*22,maximized:false),"Reverse crossing through shared edge");
            Check(!Sample(1,600) && !Sample(0,622) && !Sample(0,644) && Sample(0,666),"Deliberate stop on seam");
            neighborBounds=edge.IsSide() ? neighborBounds with { Top=y+1 } : neighborBounds with { Left=x+1 };
            monitors=[screen,neighbor with { Bounds=neighborBounds }];
            intent=default;
            Check(Sample(0,700),"Unshared part of staggered display must remain immediate");
        }
        Console.WriteLine("PASS 4 edges x 4 DPI scales: first-tick contact, inner dwell, scroll, drag and exit");
        Console.WriteLine("PASS shared, reverse and staggered crossings; stable seam opens after two 22 ms intervals");
    }
}
