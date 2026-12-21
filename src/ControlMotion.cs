using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace IDock;

// Change only composited values, not the input or layout bounds. Starting at
// the rendered value also handles rapid hover reversal and press cancellation.
public static class ControlMotion
{
    public static readonly DependencyProperty FadeProperty=DependencyProperty.RegisterAttached(
        "Fade",typeof(double),typeof(ControlMotion),new PropertyMetadata(1d,FadeChanged));
    public static double GetFade(DependencyObject d)=>(double)d.GetValue(FadeProperty);
    public static void SetFade(DependencyObject d,double value)=>d.SetValue(FadeProperty,value);
    public static readonly DependencyProperty SizeProperty=DependencyProperty.RegisterAttached(
        "Size",typeof(double),typeof(ControlMotion),new PropertyMetadata(1d,ScaleChanged));
    public static double GetSize(DependencyObject d)=>(double)d.GetValue(SizeProperty);
    public static void SetSize(DependencyObject d,double value)=>d.SetValue(SizeProperty,value);

    internal static bool Enabled(FrameworkElement element)=>element.IsVisible &&
        SystemParameters.ClientAreaAnimation && !SystemParameters.HighContrast &&
        element.TryFindResource("GlassScene") is not GlassPanel.Scene { Motion:false };

    private static DoubleAnimation Ease(double from,double to,int ms)=>new(from,to,TimeSpan.FromMilliseconds(ms))
    {
        EasingFunction=new CubicEase { EasingMode=EasingMode.EaseOut },
        FillBehavior=FillBehavior.Stop
    };

    private static void FadeChanged(DependencyObject sender,DependencyPropertyChangedEventArgs args)
    {
        var element=(FrameworkElement)sender;
        double from=element.Opacity,to=(double)args.NewValue;
        element.Opacity=to;
        element.BeginAnimation(UIElement.OpacityProperty,Enabled(element) && from!=to ?
            Ease(from,to,to>from ? 105 : 125) : null);
    }

    private static void ScaleChanged(DependencyObject sender,DependencyPropertyChangedEventArgs args)
    {
        var element=(FrameworkElement)sender;
        double from=element.RenderTransform.Value.M11,to=(double)args.NewValue;
        bool horizontal=element.Name=="Pill";
        var scale=new ScaleTransform(to,horizontal ? 1 : to);
        element.RenderTransformOrigin=new(.5,.5);
        element.RenderTransform=scale;
        if (!Enabled(element) || from==to) return;
        var animation=Ease(from,to,to<1 ? 72 : 145);
        scale.BeginAnimation(ScaleTransform.ScaleXProperty,animation);
        if (!horizontal) scale.BeginAnimation(ScaleTransform.ScaleYProperty,animation);
    }

    public static readonly DependencyProperty SmoothWheelProperty=DependencyProperty.RegisterAttached(
        "SmoothWheel",typeof(bool),typeof(ControlMotion),new PropertyMetadata(false,WheelChanged));
    public static bool GetSmoothWheel(DependencyObject d)=>(bool)d.GetValue(SmoothWheelProperty);
    public static void SetSmoothWheel(DependencyObject d,bool value)=>d.SetValue(SmoothWheelProperty,value);
    private static readonly DependencyProperty OffsetProperty=DependencyProperty.RegisterAttached(
        "Offset",typeof(double),typeof(ControlMotion),new PropertyMetadata(0d,(d,e)=>
        {
            if (d.GetValue(TargetProperty) is double) ((ScrollViewer)d).ScrollToVerticalOffset((double)e.NewValue);
        }));
    private static readonly DependencyProperty TargetProperty=DependencyProperty.RegisterAttached(
        "Target",typeof(double?),typeof(ControlMotion));

    private static void WheelChanged(DependencyObject d,DependencyPropertyChangedEventArgs e)
    {
        var viewer=(ScrollViewer)d;
        if ((bool)e.NewValue)
        {
            viewer.PreviewMouseWheel+=Wheel;
            viewer.PreviewMouseDown+=Stop;
            viewer.PreviewKeyDown+=Stop;
            viewer.Unloaded+=Stop;
        }
        else
        {
            Cancel(viewer);
            viewer.PreviewMouseWheel-=Wheel;
            viewer.PreviewMouseDown-=Stop;
            viewer.PreviewKeyDown-=Stop;
            viewer.Unloaded-=Stop;
        }
    }

    private static void Stop(object sender,RoutedEventArgs e)=>Cancel((ScrollViewer)sender);
    internal static void Cancel(ScrollViewer viewer)
    {
        if (viewer.GetValue(TargetProperty)==null) return;
        viewer.ClearValue(TargetProperty);
        viewer.BeginAnimation(OffsetProperty,null);
    }

    private static void Wheel(object sender,MouseWheelEventArgs e)
    {
        var viewer=(ScrollViewer)sender;
        if (e.Handled || Keyboard.Modifiers!=ModifierKeys.None || !Enabled(viewer) ||
            viewer.ScrollableHeight<=0 || viewer.CanContentScroll || SystemParameters.WheelScrollLines==0) return;
        double lines=SystemParameters.WheelScrollLines;
        double step=lines<0 ? viewer.ViewportHeight : lines*16;
        double current=viewer.VerticalOffset;
        double previous=viewer.GetValue(TargetProperty) is double old ? old : current;
        double delta=-e.Delta/120d*step;
        if ((previous-current)*delta<0) previous=current;
        double next=Math.Clamp(previous+delta,0,viewer.ScrollableHeight);
        Cancel(viewer);
        if (next==current) return;
        e.Handled=true;
        viewer.SetValue(OffsetProperty,current);
        viewer.SetValue(TargetProperty,next);
        var motion=Ease(current,next,130);
        motion.FillBehavior=FillBehavior.HoldEnd;
        motion.Completed+=(_,_)=>
        {
            if (viewer.GetValue(TargetProperty) is not double target || target!=next) return;
            viewer.ScrollToVerticalOffset(next);
            Cancel(viewer);
        };
        viewer.BeginAnimation(OffsetProperty,motion);
    }
}
