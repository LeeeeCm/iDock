using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;

namespace IDock;

// One silhouette for both parts of the horizontal "i". The film is painted
// independently of icons, so reduced motion never blurs their pixels.
public sealed partial class GlassPanel : Border
{
    private Finish finish;
    private bool flat;
    private bool panel;
    internal sealed record Scene(double Refraction, bool Motion, LiveGlass? Live);
    private static readonly DependencyProperty SceneProperty = DependencyProperty.Register("Backdrop", typeof(Scene),
        typeof(GlassPanel), new PropertyMetadata(null, (obj, args) =>
        {
            var panel=(GlassPanel)obj;
            panel.QueueLens();
            if (args.OldValue is Scene old && args.NewValue is Scene next && old.Refraction!=next.Refraction)
                panel.Prime();
        }));

    private LiveGlass? live;
    private WriteableBitmap? image;
    private Brush? imageBrush;
    private bool? darkInk;
    internal int FrameCount { get; private set; }
    internal long CaptureGeneration { get; private set; }
    internal bool HasFrame => image != null;
    internal FrameworkElement? SlidingRoot { get; set; }
    internal void Prime() => live?.RequestFrame();

    public GlassPanel()
    {
        SetResourceReference(SceneProperty, "GlassScene");
        Loaded += (_, _) => QueueLens();
        Unloaded += (_, _) => { live?.Watch(this,false); live = null; DropFrame(); EndBlend(); ResetGlint(); };
        SizeChanged += (_, _) => QueueLens();
        IsVisibleChanged += (_, _) =>
        {
            if (!IsVisible) { if (Changing) EndBlend(); ResetGlint(); }
            QueueLens();
        };
        MouseMove += (_, e) =>
        {
            if ((panel || flat) && GetValue(SceneProperty) is Scene { Motion: true })
                Illuminate(e.GetPosition(this).X);
        };
        MouseLeave += (_, _) => Illuminate(null);
    }

    // All surfaces, including popups with their own HWND, share one sampler.
    internal void QueueLens()
    {
        var next = IsLoaded && IsVisible && !SystemParameters.HighContrast && finish is Finish.Liquid or Finish.Frost
            ? (GetValue(SceneProperty) as Scene)?.Live : null;
        if (next != live)
        {
            CaptureGeneration++;
            live?.Watch(this,false);
            DropFrame();
            live = next;
            live?.Watch(this,true);
            live?.RequestFrame();
        }
    }

    internal GlassRegion? Region()
    {
        if (live == null || !IsVisible || !IsLoaded || ActualWidth <= 1 || ActualHeight <= 1 ||
            Window.GetWindow(this) is { Opacity: 0 } || GetValue(SceneProperty) is not Scene scene ||
            PresentationSource.FromVisual(this) == null) return null;
        // PanelMotion scales and translates the visual after layout. Sample
        // its final on-screen rectangle throughout the transition. WPF scales
        // the image with the content, without resizing the capture or bitmap.
        UIElement basis=this;
        Vector offsetInParent=default;
        if (panel && RenderTransform is TransformGroup && LayoutTransform.Value.IsIdentity &&
            VisualTreeHelper.GetParent(this) is UIElement parent)
        {
            basis=parent;
            offsetInParent=VisualTreeHelper.GetOffset(this);
        }
        var a = basis.PointToScreen(new(offsetInParent.X,offsetInParent.Y));
        var b = basis.PointToScreen(new(offsetInParent.X+ActualWidth, offsetInParent.Y+ActualHeight));
        // The translated visual can be outside the physical desktop, where
        // BitBlt would return a black strip. Sample the resting bounds only.
        if (SlidingRoot is { RenderTransform: TranslateTransform offset } root)
        {
            Vector shift = root.PointToScreen(new())-root.PointToScreen(new(-offset.X,-offset.Y));
            a -= shift;
            b -= shift;
        }
        var box = new PixelRect((int)Math.Round(Math.Min(a.X,b.X)), (int)Math.Round(a.Y),
            (int)Math.Round(Math.Max(a.X,b.X)), (int)Math.Round(b.Y));
        if (box.Width < 4 || box.Height < 4 || (long)box.Width*box.Height > 4000000) return null;
        bool side = b.X < a.X;
        double dpi = (side ? box.Width : box.Height) / ActualHeight;
        int blur = (int)Math.Round(dpi * (finish == Finish.Frost ? 19 : panel ? 10 : flat ? 6 : 4));
        return new(box, side, (int)Math.Round(CornerRadius.TopLeft * dpi), blur,
            finish == Finish.Liquid ? scene.Refraction : 0,finish,Math.Round(dpi,2));
    }

    internal void PresentFrame(GlassRegion region, LiveLens? frame)
    {
        if (frame == null) { DropFrame(); return; }
        PresentPixels(region,frame.Luminance,frame.Pixels);
    }

    internal unsafe void PresentPixels(GlassRegion region,double luminance,ReadOnlySpan<int> pixels)
    {
        int w = region.Side ? region.Box.Height : region.Box.Width;
        int h = region.Side ? region.Box.Width : region.Box.Height;
        if (image == null || image.PixelWidth != w || image.PixelHeight != h)
        {
            // LiveLens always sets alpha to 255, so these are already
            // premultiplied pixels in the compositor's native format.
            image = new WriteableBitmap(w,h,96,96,PixelFormats.Pbgra32,null);
            Timing.Mark("glass-bitmap",w*h);
            imageBrush = new ImageBrush(image) { Stretch = Stretch.Fill };
            InvalidateVisual();
        }
        fixed (int* source=pixels)
            image.WritePixels(new Int32Rect(0,0,w,h),(nint)source,checked(pixels.Length*4),w*4);
        if (firstFrame != null) Blend();
        if (++FrameCount == 1) Timing.Mark("live-frame",w*h);
        bool dark = region.Material == Finish.Frost || luminance > (darkInk == true ? 130 : 151);
        if (darkInk != dark)
        {
            darkInk = dark;
            InkColors(dark,Changing,true);
        }
        FollowBackdrop(pixels,w,h);
        UpdateContrast(pixels,w,h);
    }

    internal void DropFrame()
    {
        if (image == null) return;
        // Collapsed elements may retain their last drawing until the next
        // arrange. Disconnect the image unless a cross-fade still needs it.
        if (!Changing && imageBrush is ImageBrush { IsFrozen:false } old) old.ImageSource=null;
        image = null;
        imageBrush = null;
        darkInk = null;
        ResetContrast();
        if (!Changing) InkColors(finish == Finish.Frost,false,false);
        InvalidateVisual();
    }

    internal void ResetCapture()
    {
        CaptureGeneration++;
        DropFrame();
        Prime();
    }

    internal static bool Light(DesktopPreferences value)
    {
        if (value.Finish != Finish.Clear) return value.Finish == Finish.Frost;
        if (value.Tone != PanelTone.System) return value.Tone == PanelTone.Mist;
        try
        {
            return Microsoft.Win32.Registry.GetValue(
                @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "AppsUseLightTheme", 1) is not 0;
        }
        catch (Exception ex) when (ex is UnauthorizedAccessException or System.Security.SecurityException or System.IO.IOException) { return true; }
    }
    public static readonly DependencyProperty PanelStyleProperty = DependencyProperty.Register(nameof(PanelStyle), typeof(object),
        typeof(GlassPanel), new PropertyMetadata(null, (obj, e) =>
        {
            if (e.NewValue is DesktopPreferences prefs) ((GlassPanel)obj).ApplyPanel(prefs, obj.GetValue(SceneProperty) is Scene { Motion:true });
        }));
    public object? PanelStyle { get => GetValue(PanelStyleProperty); set => SetValue(PanelStyleProperty, value); }

    internal void ApplyPanel(DesktopPreferences prefs,bool animate = false)
    {
        panel = true;
        CornerRadius = new CornerRadius(9 + prefs.Roundness * .165);
        Apply(prefs.Finish,true,animate:animate,lightPanel:Light(prefs));
    }
    private static class PaletteCache
    {
        internal static readonly System.Collections.Concurrent.ConcurrentDictionary<string,SolidColorBrush> Colors=new();
    }
    internal static SolidColorBrush Brush(string hex) => PaletteCache.Colors.GetOrAdd(hex,static value =>
    {
        var brush = new SolidColorBrush((Color)ColorConverter.ConvertFromString(value));
        brush.Freeze();
        return brush;
    });

    internal void Apply(Finish style, bool dense = false, bool flat = false, bool animate = false, bool lightPanel = false)
    {
        var target = SystemParameters.HighContrast ? SystemColors.WindowBrush : Brush(style switch
        {
            Finish.Frost => dense ? "#D5EFF3F6" : "#BFE6EBF4",
            Finish.Black => dense ? "#FC1B1C1F" : "#FC101113",
            Finish.Clear when panel => lightPanel ? "#F7F6F7F9" : "#F72B2C30",
            _ => "#00000000"
        });
        bool changed = finish != style || (Background as SolidColorBrush)?.Color != target.Color || this.flat != flat;
        bool motion = animate && IsLoaded && IsVisible && ActualWidth > 2 && ActualHeight > 2 &&
            Window.GetWindow(this) is not { Opacity:0 } && !SystemParameters.HighContrast;
        if (!motion && Changing) EndBlend();
        if (changed && motion) CaptureLook();
        if (finish != style) { DropFrame(); ResetGlint(); }
        if (SystemParameters.HighContrast) ResetContrast();
        finish = style;
        this.flat = flat;
        Background = target;
        QueueLens();
        if (changed && motion) BlendWhenReady();
        if (!motion || changed)
        {
            bool dark = darkInk ?? (style == Finish.Frost || style == Finish.Clear && panel && lightPanel);
            if (firstFrame == null) InkColors(dark,motion,darkInk.HasValue);
        }
        InvalidateVisual();
    }

    private static LinearGradientBrush Gradient(Point from, Point to, params (double, string)[] stops)
    {
        var brush = new LinearGradientBrush { StartPoint = from, EndPoint = to };
        foreach (var (at, color) in stops) brush.GradientStops.Add(new((Color)ColorConverter.ConvertFromString(color), at));
        brush.Freeze();
        return brush;
    }

    private static readonly Brush FrostTint = Brush("#A6FFFFFF");
    private static readonly Brush Milk = Gradient(new(0, 0), new(0, 1),
        (0, "#87FFFFFF"), (.48, "#1FFFFFFF"), (1, "#30C4D9F2"));
    private static readonly Brush Ink = Gradient(new(0, 0), new(.12, 1),
        (0, "#1DFFFFFF"), (.42, "#08FFFFFF"), (1, "#04000000"));
    private readonly RadialGradientBrush glint = new(Color.FromArgb(62, 240, 252, 255), Color.FromArgb(0,240,252,255))
        { RadiusY = 1.2, RadiusX = .22, Center = new(.5, 0), GradientOrigin = new(.5, 0), Opacity=0 };
    private bool lit,followingLight;
    private DockWindow.Spring lightX;
    private double lightTarget;
    private long lightTick;

    private void StopLight()
    {
        if (!followingLight) return;
        CompositionTarget.Rendering-=MoveLight;
        followingLight=false;
    }

    private void MoveLight(object? sender,EventArgs args)
    {
        long now=System.Diagnostics.Stopwatch.GetTimestamp();
        double elapsed=System.Diagnostics.Stopwatch.GetElapsedTime(lightTick,now).TotalSeconds;
        lightTick=now;
        bool moving=lightX.Step(lightTarget,elapsed,83);
        glint.Center=glint.GradientOrigin=new Point(lightX.Position,.03);
        if (!moving) StopLight();
    }

    private void ResetGlint()
    {
        StopLight();
        lit=false;
        glint.BeginAnimation(System.Windows.Media.Brush.OpacityProperty,null);
        glint.Opacity=0;
    }
    internal void Illuminate(double? x)
    {
        if (finish != Finish.Liquid || SystemParameters.HighContrast || ActualWidth <= 0) return;
        if (x != null)
        {
            lightTarget=Math.Clamp(x.Value/ActualWidth,0,1);
            if (!lit && glint.Opacity<.02)
            {
                lightX=new() { Position=lightTarget };
                glint.Center=glint.GradientOrigin=new Point(lightTarget,.03);
            }
            else if (!followingLight && Math.Abs(lightTarget-lightX.Position)>.0005)
            {
                lightTick=System.Diagnostics.Stopwatch.GetTimestamp();
                followingLight=true;
                CompositionTarget.Rendering+=MoveLight;
            }
            glint.RadiusX = Math.Min(104 / ActualWidth,.94);
            glint.RadiusY = panel ? .21 : .88;
        }
        if (lit == (x != null)) return;
        lit = x != null;
        if (!lit) StopLight();
        double from=glint.Opacity;
        double target=lit ? 1 : 0;
        glint.Opacity=target;
        glint.BeginAnimation(System.Windows.Media.Brush.OpacityProperty,new DoubleAnimation(from,target,
            TimeSpan.FromMilliseconds(lit ? 115 : 180)) { FillBehavior=FillBehavior.Stop });
    }

    private void Paint(DrawingContext dc)
    {
        if (ActualWidth < 3 || ActualHeight < 3) return;
        var bounds = new Rect(.75, .75, ActualWidth - 1.5, ActualHeight - 1.5);
        double r = CornerRadius.TopLeft;
        if (ShadowRadius>0 && (finish!=Finish.Clear || panel) && !SystemParameters.HighContrast)
            Shadow(dc,bounds,r);
        if (imageBrush != null && !SystemParameters.HighContrast)
        {
            dc.DrawRoundedRectangle(imageBrush, null, bounds, r, r);
            if (finish == Finish.Frost) dc.DrawRoundedRectangle(FrostTint, null, bounds, r, r);
        }
        else dc.DrawRoundedRectangle(Background, null, bounds, r, r);
        if (SystemParameters.HighContrast)
        {
            dc.DrawRoundedRectangle(null, new Pen(SystemColors.WindowTextBrush, 1.5), bounds, r, r);
            return;
        }
        if (finish == Finish.Clear) return;
        if (finish==Finish.Liquid)
        {
            dc.DrawRoundedRectangle(glint,null,bounds,r,r);
            if (!panel && !flat) (rim??=new()).Paint(dc,bounds,r);
            return;
        }
        var line=Brush(finish==Finish.Frost ? "#D8FFFFFF" : "#4BFFFFFF");
        if (!flat)
        {
            dc.DrawRoundedRectangle(finish==Finish.Frost ? Milk : Ink,null,bounds,r,r);
            dc.DrawRoundedRectangle(null,new Pen(line,1.25),bounds,r,r);
        }
        else dc.DrawLine(new Pen(line,1),new(0,ActualHeight-.5),new(ActualWidth,ActualHeight-.5));
    }
}
