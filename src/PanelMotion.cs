using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace IDock;

internal static class PanelMotion
{
    // Scale only the remaining travel. A nearly completed movement should
    // not restart a full animation when the pointer changes direction.
    internal static int DurationFor(int ms,double remaining) =>
        (int)Math.Round(ms*(.36+.64*Math.Sqrt(Math.Clamp(remaining,0,1))));

    internal static DoubleAnimation Fade(double from,double to,int ms,bool reversing) =>
        new(from,to,TimeSpan.FromMilliseconds(ms))
        {
            EasingFunction=new SineEase { EasingMode=reversing || to<from ? EasingMode.EaseInOut : EasingMode.EaseOut },
            FillBehavior=FillBehavior.HoldEnd
        };

    // Keep the transform independent of layout. When a gesture reverses,
    // use the currently displayed scale, translation and opacity.
    internal static void Play(FrameworkElement panel, DockEdge edge, bool open, bool resume,
        int duration, int fadeDuration, Action? complete = null, double? travel = null)
    {
        var (x,y) = edge.Direction();
        var current = panel.RenderTransform.Value;
        double scale = resume ? current.M11 : .957;
        double distance = resume ? (x == 0 ? current.OffsetY : current.OffsetX) : (travel??8) * (x + y);
        double opacity = resume ? panel.Opacity : .18;
        bool reversing=resume && panel.RenderTransform is TransformGroup;
        if (reversing)
        {
            double remaining=Math.Max(Math.Abs(scale-(open ? 1 : .962))/.043,Math.Abs(opacity-(open?1:0)));
            duration=DurationFor(duration,remaining);
            fadeDuration=Math.Min(duration,DurationFor(fadeDuration,remaining));
        }
        // The first tick of a new animation can be a composition frame
        // away. Its base transform must already be the displayed pose.
        var zoom = new ScaleTransform(scale,scale);
        var slide = new TranslateTransform(x==0?0:distance,x==0?distance:0);
        var group = new TransformGroup { Children = { zoom, slide } };
        panel.RenderTransform = group;
        // Composite the full-size panel for the short transform. Changes to
        // its live backdrop invalidate the cache even during a reversal.
        if (panel is GlassPanel && RenderOptions.ProcessRenderMode==System.Windows.Interop.RenderMode.Default)
            panel.CacheMode ??= new BitmapCache();
        DoubleAnimation Tween(double from, double to, int ms) => new(from, to, TimeSpan.FromMilliseconds(ms))
        {
            EasingFunction = reversing ? new SineEase { EasingMode=EasingMode.EaseInOut }
                : new CubicEase { EasingMode = open ? EasingMode.EaseOut : EasingMode.EaseInOut },
            FillBehavior = FillBehavior.HoldEnd
        };
        var size = Tween(scale, open ? 1 : .962, duration);
        zoom.BeginAnimation(ScaleTransform.ScaleXProperty,size);
        zoom.BeginAnimation(ScaleTransform.ScaleYProperty,size);
        var move = Tween(distance,open ? 0 : (travel??7)*(x+y),duration);
        move.Completed += (_,_) =>
        {
            if (panel.RenderTransform != group) return;
            if (panel is GlassPanel) panel.CacheMode=null;
            complete?.Invoke();
            if (panel.RenderTransform != group) return;
            panel.RenderTransform = Transform.Identity;
            panel.Opacity=1;
            panel.BeginAnimation(UIElement.OpacityProperty,null);
        };
        slide.BeginAnimation(x==0 ? TranslateTransform.YProperty : TranslateTransform.XProperty,move);
        panel.Opacity=opacity;
        panel.BeginAnimation(UIElement.OpacityProperty,Fade(opacity,open ? 1 : 0,fadeDuration,reversing));
    }
}
