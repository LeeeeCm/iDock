using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;

namespace IDock;

internal static class AppearanceMotion
{
    private static DoubleAnimation Linear(double start,double end,int duration=210) =>
        new(start,end,TimeSpan.FromMilliseconds(duration)) { FillBehavior=FillBehavior.Stop };

    internal static void Shadow(UIElement element,DropShadowEffect? target,bool animate)
    {
        var old = element.Effect as DropShadowEffect;
        if (!animate || !element.IsVisible || old == target)
        {
            element.Effect = target;
            return;
        }
        var effect = (target ?? old)!.Clone();
        double from = old?.Opacity ?? 0;
        effect.Opacity = target?.Opacity ?? 0;
        element.Effect = effect;
        var fade = Linear(from,effect.Opacity);
        fade.Completed += (_,_) => { if (element.Effect == effect) element.Effect = target; };
        effect.BeginAnimation(DropShadowEffect.OpacityProperty,fade);
    }

    internal static void Select(Border mark, int index, bool animate)
    {
        int previous = Grid.GetColumn(mark);
        if (previous == index && animate) return;
        var old = (mark.RenderTransform as TranslateTransform)?.X ?? 0;
        Grid.SetColumn(mark,index);
        mark.RenderTransform = Transform.Identity;
        if (!animate || !mark.IsVisible || mark.ActualWidth <= 0) return;
        var move = new TranslateTransform();
        mark.RenderTransform = move;
        var delta = (previous-index)*(mark.ActualWidth+mark.Margin.Left+mark.Margin.Right);
        move.BeginAnimation(TranslateTransform.XProperty,Linear(old+delta,0,165));
    }

    internal static void ShowOption(FrameworkElement option,bool visible,bool animate)
    {
        double before = option.IsVisible ? option.Opacity : 0;
        double after = visible ? 1 : 0;
        option.IsHitTestVisible = visible;
        option.Visibility = visible || animate && before > 0 ? Visibility.Visible : Visibility.Collapsed;
        option.Opacity = after;
        option.BeginAnimation(UIElement.OpacityProperty,null);
        if (!animate || before == after) return;
        var fade = Linear(before,after,145);
        if (!visible) fade.Completed += (_,_) =>
        {
            if (!option.IsHitTestVisible) option.Visibility = Visibility.Collapsed;
        };
        option.BeginAnimation(UIElement.OpacityProperty,fade);
    }
}
