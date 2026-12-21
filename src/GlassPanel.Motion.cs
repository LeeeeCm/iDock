using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace IDock;

public sealed partial class GlassPanel
{
    private const int FadeMs = 210;
    private readonly List<DrawingGroup> layers = [];
    private DrawingGroup? entering;
    private DispatcherTimer? firstFrame;
    internal bool Changing => entering != null;
    internal double Mix => entering?.Opacity ?? 1;

    // Only retain the painted material. Icons, text, controls and their input
    // stay on their original visual throughout the blend.
    private void CaptureLook()
    {
        StopWaiting();
        foreach (var layer in layers)
        {
            double alpha = layer.Opacity;
            layer.BeginAnimation(DrawingGroup.OpacityProperty,null);
            layer.Opacity = alpha;
        }
        layers.RemoveAll(layer => layer.Opacity < .005);
        if (Mix > .005 && (finish != Finish.Clear || panel))
        {
            var outgoing = new DrawingGroup { Opacity = Mix };
            using (var dc = outgoing.Open()) Paint(dc);
            layers.Add(outgoing);
        }
        // Bound the retained textures when a user sweeps across all choices.
        if (layers.Count > 5) layers.RemoveAt(0);
        entering = new DrawingGroup { Opacity = 0 };
    }

    private void StopWaiting()
    {
        firstFrame?.Stop();
        firstFrame = null;
    }

    private void EndBlend()
    {
        StopWaiting();
        entering = null;
        layers.Clear();
        InvalidateVisual();
    }

    private void BlendWhenReady()
    {
        if (live == null || image != null) { Blend(); return; }
        // Hold the previous material until its replacement has real pixels.
        // A failed capture must never leave the appearance stuck.
        firstFrame = new DispatcherTimer(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(135) };
        firstFrame.Tick += (_,_) => Blend();
        firstFrame.Start();
        live.RequestFrame();
    }

    private void Blend()
    {
        StopWaiting();
        if (entering is not { } target) return;
        bool covers = imageBrush != null || Background is SolidColorBrush { Color.A: >= 240 };
        foreach (var layer in layers)
        {
            // Leave the old image under an opaque incoming image until the
            // final frames. Fading both at once would expose the sharp desktop.
            var fade = new DoubleAnimation(layer.Opacity,0,TimeSpan.FromMilliseconds(covers ? 42 : FadeMs))
            {
                BeginTime = TimeSpan.FromMilliseconds(covers ? FadeMs-42 : 0)
            };
            layer.BeginAnimation(DrawingGroup.OpacityProperty,fade);
        }
        var blend = new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(FadeMs));
        blend.Completed += (_,_) => { if (entering == target) EndBlend(); };
        target.BeginAnimation(DrawingGroup.OpacityProperty,blend);
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        if (entering == null) { Paint(dc); return; }
        foreach (var layer in layers) dc.DrawDrawing(layer);
        using (var next = entering.Open()) Paint(next);
        dc.DrawDrawing(entering);
    }

    internal static void SetColor(FrameworkElement owner,string key,SolidColorBrush target,bool animate)
    {
        if (animate && owner.TryFindResource(key) is SolidColorBrush prior)
        {
            if (owner.Resources.Contains(key) && prior.GetAnimationBaseValue(SolidColorBrush.ColorProperty).Equals(target.Color)) return;
            if (prior.Color != target.Color)
            {
                var tween = target.Clone();
                tween.BeginAnimation(SolidColorBrush.ColorProperty,new ColorAnimation(prior.Color,target.Color,
                    TimeSpan.FromMilliseconds(FadeMs)) { FillBehavior=FillBehavior.Stop });
                target = tween;
            }
        }
        owner.Resources[key] = target;
    }

    private void InkColors(bool dark,bool animate,bool adaptive)
    {
        if (SystemParameters.HighContrast)
        {
            foreach (string key in new[] { "Ink","Cutout","Selection","Hover" }) Resources.Remove(key);
            return;
        }
        SetColor(this,"Ink",dark ? Brush(adaptive ? "#121419" : "#252831") : Brushes.White,animate);
        SetColor(this,"Cutout",dark ? Brushes.White : Brush("#14151A"),animate);
        SetColor(this,"Selection",Brush(dark ? "#24121620" : "#34FFFFFF"),animate);
        SetColor(this,"Hover",Brush(dark ? "#17121620" : "#20FFFFFF"),animate);
    }
}
