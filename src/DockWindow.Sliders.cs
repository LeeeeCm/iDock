using System.Diagnostics;
using System.Windows;
using System.Windows.Media;

namespace IDock;

public partial class DockWindow
{
    internal bool Adjusting { get; private set; }
    internal double VisibleRefraction { get; private set; }
    internal event Action<double>? OpticsChanged;
    private double visibleRoundness, visibleGap;
    private long lastAdjustment;
    private double fromSize, fromGap, fromRoundness, fromRefraction;
    internal bool DraggingSlider => grip!=null || SizeSlider.Scrubbing || LensSlider.Scrubbing ||
        GapSlider.Scrubbing || RoundSlider.Scrubbing || ZoomSlider.Scrubbing || SpeedSlider.Scrubbing;

    // Opening the panel only needs its natural size. Reserve the maximum
    // strip once per edit session, just before a size/spacing gesture.
    // During the gesture only the visual tree moves, never the native host.
    private bool sizingStrip;
    private void PrepareStripEdit()
    {
        if (sizingStrip || !Settings.IsVisible) return;
        sizingStrip=true;
        StabilizeLayout();
    }

    internal void StabilizeLayout()
    {
        if (host == null || !double.IsFinite(MaxWidth) || !double.IsFinite(MaxHeight)) return;
        var edge = preferences.Edge;
        Frame.HorizontalAlignment = edge == DockEdge.Left ? HorizontalAlignment.Left :
            edge == DockEdge.Right ? HorizontalAlignment.Right : HorizontalAlignment.Center;
        Frame.VerticalAlignment = edge == DockEdge.Top ? VerticalAlignment.Top :
            edge == DockEdge.Bottom ? VerticalAlignment.Bottom : VerticalAlignment.Center;
        StripFit.HorizontalAlignment = Frame.HorizontalAlignment;
        StripFit.VerticalAlignment = Frame.VerticalAlignment;
        StripFit.MaxWidth = edge.IsSide() ? double.PositiveInfinity : Math.Max(1,MaxWidth-34);
        StripFit.MaxHeight = edge.IsSide() ? Math.Max(1,MaxHeight-34) : double.PositiveInfinity;
        if (!Settings.IsVisible) sizingStrip=false;
        if (!sizingStrip)
        {
            Stage.Width=Stage.Height=double.NaN;
            return;
        }
        double length = (allItems.Count + 2 + (preferences.Search ? 1 : 0) +
            (preferences.TaskView ? 1 : 0) + (preferences.RecycleBin ? 1 : 0)) * 124 + 240;
        double depth = settingsWindow!=null ? 200 : edge.IsSide() ? Settings.Width + 223 : 810;
        Stage.Width = Math.Min(MaxWidth,edge.IsSide() ? depth : length);
        Stage.Height = Math.Min(MaxHeight,edge.IsSide() ? length : depth);
    }

    private void SliderValues(DesktopPreferences p)
    {
        SizeSlider.Value = p.IconSize;
        RoundSlider.Value = p.Roundness;
        LensSlider.Value = p.Refraction;
        GapSlider.Value = p.Spacing;
        ZoomSlider.Value = p.Zoom;
        SpeedSlider.Value = p.Response;
        SizeValue.Text = $"{p.IconSize:0}";
        RoundValue.Text = $"{p.Roundness:0}%";
        LensValue.Text = $"{p.Refraction:0}%";
        GapValue.Text = $"{p.Spacing:0}";
        ZoomValue.Text = $"{p.Zoom:0}%";
        SpeedValue.Text = $"{p.Response:0}";
    }

    internal void AdjustSliders(DesktopPreferences target, bool dragging)
    {
        if (target.IconSize!=preferences.IconSize || target.Spacing!=preferences.Spacing)
            PrepareStripEdit();
        preferences = target;
        applying = true;
        try { SliderValues(target); }
        finally { applying = false; }
        if (dragging || !IsVisible || Dock.ReducedMotion)
        {
            EndAdjustment();
            RenderGeometry(target.IconSize,target.Spacing,target.Roundness,target.Refraction);
            return;
        }
        fromSize = Dock.IconSize;
        fromGap = visibleGap;
        fromRoundness = visibleRoundness;
        fromRefraction = VisibleRefraction;
        lastAdjustment = Stopwatch.GetTimestamp();
        if (Adjusting) return;
        ResetLens();
        Adjusting = true;
        CompositionTarget.Rendering += AdjustFrame;
    }

    private void EndAdjustment()
    {
        if (Adjusting) CompositionTarget.Rendering -= AdjustFrame;
        Adjusting = false;
    }

    // Discrete track clicks and keyboard steps use the same linear clock.
    private void AdjustFrame(object? sender, EventArgs e)
    {
        double t = Math.Min(1,Stopwatch.GetElapsedTime(lastAdjustment).TotalMilliseconds / 160);
        double Step(double start, double target) => t == 1 ? target : start + (target-start)*t;
        RenderGeometry(Step(fromSize,preferences.IconSize),Step(fromGap,preferences.Spacing),
            Step(fromRoundness,preferences.Roundness),Step(fromRefraction,preferences.Refraction));
        if (t == 1) EndAdjustment();
    }

    private void RenderGeometry(double size, double gap, double round, double refraction, bool reset = false)
    {
        if (reset || visibleRoundness!=round || VisibleRefraction!=refraction)
        {
            LiquidPreview.Configure(Finish.Liquid,round,refraction);
            FrostPreview.Configure(Finish.Frost,round,refraction);
            BlackPreview.Configure(Finish.Black,round,refraction);
            ClearLookPreview.Configure(Finish.Clear,round,refraction);
        }
        bool resize = reset || Dock.IconSize != size;
        if (resize)
        {
            Dock.IconSize = size;
            Divider.Height = RecentRule.Height = BinRule.Height = size * .82;
            Start.Height = Start.Width = Launchpad.Width = Launchpad.Height = size;
            Dot.Width = Dot.Height = Surface.Height = size + 22;
            // A long strip may hit the screen limit. Fit the strip alone,
            // keeping the panel and slider at their original display scale.
            StripSlot.Width = preferences.Edge.IsSide() ? size + 22 : double.NaN;
            StripSlot.Height = preferences.Edge.IsSide() ? double.NaN : size + 22;
            SystemSearch.Height = SystemSearch.Width = TaskView.Height = TaskView.Width =
                RecycleBin.Height = RecycleBin.Width = size;
            if (reset) { Orient(preferences.Edge, size); StabilizeLayout(); }
            else UpdateMargin(preferences.Edge,size);
            if (!reset) PositionSettings();
        }
        if (reset || visibleGap != gap)
        {
            visibleGap = gap;
            Dock.SlotMargin = new Thickness((gap - 6) / 2, 2, (gap - 6) / 2, 2);
            // Centre the line between the last system button and the first app.
            DividerRest.X = (gap / 2 - (preferences.Search || preferences.TaskView ? gap / 4 : 1)) / 2;
            Launchpad.Margin = new Thickness(gap * .6,0,1,0);
            SystemSearch.Margin = TaskView.Margin = new Thickness(gap * .25,0,gap * .25,0);
            RecycleBin.Margin=new Thickness(gap*.25+6,0,gap*.25,0);
        }
        if (resize || visibleRoundness != round)
        {
            visibleRoundness = round;
            Dot.CornerRadius = Surface.CornerRadius = new CornerRadius((size + 22) * round / 200);
            Picker.CornerRadius = Settings.CornerRadius = new CornerRadius(9 + round * .165);
        }
        double old = VisibleRefraction;
        VisibleRefraction = refraction;
        if (!reset && old != refraction) OpticsChanged?.Invoke(refraction);
        FitItems();
        ScheduleSections();
    }
}
