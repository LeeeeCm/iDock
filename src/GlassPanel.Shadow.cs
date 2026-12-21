using System.Windows;
using System.Windows.Media;

namespace IDock;

public sealed partial class GlassPanel
{
    public double ShadowRadius { get; set; }
    private DrawingGroup? shadow;
    private (Rect Bounds,double Corner,double Radius) shadowKey;
    protected override HitTestResult? HitTestCore(PointHitTestParameters hit) =>
        ShadowRadius>0 && !new Rect(RenderSize).Contains(hit.HitPoint) ? null : base.HitTestCore(hit);

    private static readonly Brush[] ShadowInk=[
        Brush("#080B1120"), Brush("#070B1120"), Brush("#070B1120"), Brush("#060B1120"),
        Brush("#050B1120"), Brush("#050B1120"), Brush("#040B1120"), Brush("#030B1120"),
        Brush("#020B1120"), Brush("#020B1120"), Brush("#010B1120"), Brush("#010B1120")
    ];

    // A translucent silhouette needs only its outside contour. A shader effect
    // on the whole subtree also rasterizes every icon, text run and live frame.
    private void Shadow(DrawingContext context,Rect bounds,double corner)
    {
        var key=(bounds,corner,ShadowRadius);
        if (shadow==null || key!=shadowKey)
        {
            var drawing=new DrawingGroup();
            double r=Math.Clamp(corner,0,Math.Min(bounds.Width,bounds.Height)/2);
            using (var dc=drawing.Open())
            {
                for (int i=0;i<ShadowInk.Length;i++)
                {
                    double spread=(i+.5)*ShadowRadius/ShadowInk.Length;
                    var outer=bounds;
                    outer.Inflate(spread,spread);
                    outer.Offset(spread*.12,spread*.36);
                    // Store both contours as one frozen path. A GeometryGroup
                    // otherwise expands the two rounded rectangles on bounds
                    // and hit-test queries during every transformed frame.
                    var ring=new StreamGeometry { FillRule=FillRule.EvenOdd };
                    using (var path=ring.Open())
                    {
                        Contour(path,bounds,r);
                        Contour(path,outer,r+spread);
                    }
                    ring.Freeze();
                    dc.DrawGeometry(ShadowInk[i],null,ring);
                }
            }
            drawing.Freeze();
            shadowKey=key;
            shadow=drawing;
        }
        context.DrawDrawing(shadow);
    }

    private static void Contour(StreamGeometryContext path,Rect box,double radius)
    {
        var arc=new Size(radius,radius);
        double l=box.Left,t=box.Top,r=box.Right,b=box.Bottom;
        path.BeginFigure(new(l+radius,t),true,true);
        path.LineTo(new(r-radius,t),false,false);
        path.ArcTo(new(r,t+radius),arc,0,false,SweepDirection.Clockwise,false,false);
        path.LineTo(new(r,b-radius),false,false);
        path.ArcTo(new(r-radius,b),arc,0,false,SweepDirection.Clockwise,false,false);
        path.LineTo(new(l+radius,b),false,false);
        path.ArcTo(new(l,b-radius),arc,0,false,SweepDirection.Clockwise,false,false);
        path.LineTo(new(l,t+radius),false,false);
        path.ArcTo(new(l+radius,t),arc,0,false,SweepDirection.Clockwise,false,false);
    }
}
