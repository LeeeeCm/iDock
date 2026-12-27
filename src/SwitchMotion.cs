using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace IDock;

public static class SwitchMotion
{
    public static readonly DependencyProperty EnabledProperty = DependencyProperty.RegisterAttached(
        "Enabled",typeof(bool),typeof(SwitchMotion),new PropertyMetadata(false,Changed));
    public static void SetEnabled(DependencyObject item,bool value) => item.SetValue(EnabledProperty,value);
    public static bool GetEnabled(DependencyObject item) => (bool)item.GetValue(EnabledProperty);

    // Hold state on the CheckBox. Collapsed pages have no template children
    // when preferences are loaded, and can create a new template on first use.
    public static readonly DependencyProperty ThumbProperty=DependencyProperty.RegisterAttached(
        "Thumb",typeof(TranslateTransform),typeof(SwitchMotion));
    public static TranslateTransform? GetThumb(DependencyObject item) => (TranslateTransform?)item.GetValue(ThumbProperty);
    public static readonly DependencyProperty ProgressProperty=DependencyProperty.RegisterAttached(
        "Progress",typeof(double),typeof(SwitchMotion),new PropertyMetadata(0d,(item,e)=>
        {
            if (GetThumb(item) is { } thumb) thumb.X=16*(double)e.NewValue;
        }));
    public static double GetProgress(DependencyObject item) => (double)item.GetValue(ProgressProperty);

    private static void Changed(DependencyObject sender,DependencyPropertyChangedEventArgs args)
    {
        var box=(CheckBox)sender;
        if ((bool)args.NewValue)
        {
            double value=box.IsChecked==true ? 1d : 0d;
            box.SetValue(ThumbProperty,new TranslateTransform(16*value,0));
            box.SetValue(ProgressProperty,value);
            box.Checked+=Update;
            box.Unchecked+=Update;
            box.Indeterminate+=Update;
            box.IsVisibleChanged+=VisibilityChanged;
        }
        else
        {
            box.Checked-=Update;
            box.Unchecked-=Update;
            box.Indeterminate-=Update;
            box.IsVisibleChanged-=VisibilityChanged;
            box.BeginAnimation(ProgressProperty,null);
            box.ClearValue(ThumbProperty);
            box.ClearValue(ProgressProperty);
        }
    }

    private static void VisibilityChanged(object sender,DependencyPropertyChangedEventArgs args)
    {
        if (!(bool)args.NewValue) ((CheckBox)sender).BeginAnimation(ProgressProperty,null);
    }

    private static void Update(object sender,RoutedEventArgs e)
    {
        var box=(CheckBox)sender;
        if (e.OriginalSource!=box) return;
        double to=box.IsChecked==true ? 1d : 0d;
        double from=GetProgress(box);
        if (from==to || !box.IsVisible || !box.IsLoaded || !SystemParameters.ClientAreaAnimation ||
            SystemParameters.HighContrast || box.TryFindResource("GlassScene") is GlassPanel.Scene { Motion:false })
        {
            box.SetValue(ProgressProperty,to);
            box.BeginAnimation(ProgressProperty,null);
            return;
        }
        var glide=new DoubleAnimation(from,to,TimeSpan.FromMilliseconds(95+65*Math.Abs(to-from)))
        {
            EasingFunction=new SineEase { EasingMode=EasingMode.EaseOut }, FillBehavior=FillBehavior.Stop
        };
        // Set the destination only after the clock owns the visible value.
        // Otherwise a quick reversal briefly publishes the opposite endpoint.
        var clock=glide.CreateClock();
        box.ApplyAnimationClock(ProgressProperty,clock);
        clock.Controller!.SeekAlignedToLastTick(TimeSpan.Zero,TimeSeekOrigin.BeginTime);
        box.SetValue(ProgressProperty,to);
    }
}
