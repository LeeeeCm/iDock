using System.Windows;
using System.Windows.Media;

namespace IDock;

public sealed partial class GlassPanel
{
    // The two arcs meet at the side tangents. Their end stops sample the
    // same pixels, but the crown and underside have different light angles.
    private sealed class Rim
    {
        private const int Steps=12;
        private readonly LinearGradientBrush crown=new(), underside=new();
        private readonly Pen top,bottom;
        private StreamGeometry? upper,lower;
        private (Rect Box,double Radius) shape;
        private static readonly Pen Lip=LightPen();

        private static Pen LightPen()
        {
            var pen=new Pen(Gradient(new(0,0),new(.97,1),
                (0,"#57FFFFFF"),(.18,"#10E9F6FF"),(.37,"#00FFFFFF"),
                (.76,"#00FFFFFF"),(1,"#3BEDF9FF")),.72);
            pen.Freeze();
            return pen;
        }

        internal Rim()
        {
            crown.StartPoint=underside.StartPoint=new(0,.5);
            crown.EndPoint=underside.EndPoint=new(1,.5);
            for (int i=0;i<=Steps;i++)
            {
                double u=(double)i/Steps;
                crown.GradientStops.Add(new(Tint(84,u,true),u));
                underside.GradientStops.Add(new(Tint(84,u,false),u));
            }
            top=new Pen(crown,.94);
            bottom=new Pen(underside,.9);
        }

        private static Color Tint(double luminance,double u,bool above)
        {
            // Reflect cool skylight on the upper-left and a weaker catch
            // at the opposite corner. A bright background reveals the foot
            // of the bevel instead of washing out the whole outline.
            double v=above ? u : 1-u;
            double angle=Math.Min(1,Math.Min(u,1-u)*Steps);
            double light=angle*(above ? 1 : .56)*(.48+.52*Math.Exp(-14*v*v));
            double dark=angle*(above ? .56 : 1)*(.72+.28*v);
            double t=Math.Clamp((luminance-97)/86,0,1);
            t=t*t*(3-2*t);
            static byte Mix(double a,double b,double t)=>(byte)Math.Round(a+(b-a)*t);
            return Color.FromArgb(Mix(29+82*light,28+62*dark,t),Mix(231,26,t),Mix(246,43,t),Mix(255,68,t));
        }

        internal void Update(ReadOnlySpan<int> pixels,int w,int h)
        {
            if (w<1 || h<1) return;
            for (int i=0;i<=Steps;i++)
            {
                double u=(double)i/Steps;
                int x=(int)Math.Round(u*(w-1));
                bool end=i==0 || i==Steps;
                int y=end ? h/2 : Math.Min(h/2,Math.Max(1,h/16));
                Set(crown.GradientStops[i],Tint(Light(pixels,w,x,y),u,true));
                Set(underside.GradientStops[i],Tint(Light(pixels,w,x,end ? y : h-1-y),u,false));
            }
            static void Set(GradientStop stop,Color next)
            {
                if (stop.Color!=next) stop.Color=next;
            }
        }

        private static double Light(ReadOnlySpan<int> pixels,int w,int x,int y)
        {
            int sum=0;
            int step=Math.Clamp(w/(Steps*6),1,12);
            for(int j=-2;j<=2;j++)
            {
                int rgb=pixels[y*w+Math.Clamp(x+j*step,0,w-1)];
                sum+=(rgb>>16&255)*54+(rgb>>8&255)*183+(rgb&255)*19;
            }
            return sum/(256d*5);
        }

        private static StreamGeometry Half(Rect b,double r,bool above)
        {
            var path=new StreamGeometry();
            var direction=above ? SweepDirection.Clockwise : SweepDirection.Counterclockwise;
            double y=above ? b.Top : b.Bottom;
            double tangent=y+(above ? r : -r);
            double mid=b.Top+b.Height/2;
            using (var g=path.Open())
            {
                g.BeginFigure(new(b.Left,mid),false,false);
                g.LineTo(new(b.Left,tangent),true,false);
                if (r>0) g.ArcTo(new(b.Left+r,y),new(r,r),0,false,direction,true,true);
                g.LineTo(new(b.Right-r,y),true,true);
                if (r>0) g.ArcTo(new(b.Right,tangent),new(r,r),0,false,direction,true,true);
                g.LineTo(new(b.Right,mid),true,false);
            }
            path.Freeze();
            return path;
        }

        internal void Paint(DrawingContext dc,Rect bounds,double radius)
        {
            double r=Math.Clamp(radius,0,Math.Min(bounds.Width,bounds.Height)/2);
            if (upper==null || shape!=(bounds,r))
            {
                upper=Half(bounds,r,true);
                lower=Half(bounds,r,false);
                shape=(bounds,r);
            }
            dc.DrawGeometry(null,top,upper);
            dc.DrawGeometry(null,bottom,lower);
            if (bounds.Width<=4 || bounds.Height<=4) return;
            bounds.Inflate(-.79,-.79);
            double inner=Math.Max(0,r-.79);
            dc.DrawRoundedRectangle(null,Lip,bounds,inner,inner);
        }
    }

    private Rim? rim;
    private void FollowBackdrop(ReadOnlySpan<int> pixels,int w,int h)
    {
        if (finish==Finish.Liquid && !panel && !flat)
            (rim??=new()).Update(pixels,w,h);
    }
}
