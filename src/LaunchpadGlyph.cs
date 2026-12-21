using System.Windows;
using System.Windows.Media;

namespace IDock;

public sealed class LaunchpadGlyph : FrameworkElement
{
    private static readonly DependencyProperty InkProperty = DependencyProperty.Register(
        "Ink", typeof(Brush), typeof(LaunchpadGlyph),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public LaunchpadGlyph() => SetResourceReference(InkProperty,"Ink");
    public static readonly DependencyProperty SurfaceProperty = DependencyProperty.Register(
        nameof(Surface), typeof(Brush), typeof(LaunchpadGlyph),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public Brush? Surface
    {
        get => (Brush?)GetValue(SurfaceProperty);
        set => SetValue(SurfaceProperty, value);
    }

    private static readonly Geometry Tiles = Build();

    private static Geometry Build()
    {
        var grid = new StreamGeometry();
        using (var g = grid.Open())
        {
            for (int y = 0; y <= 26; y += 13)
            for (int x = 0; x <= 26; x += 13)
            {
                const double cut = 1.3;
                g.BeginFigure(new(x + cut, y), true, true);
                g.PolyLineTo(new Point[] { new(x + 10 - cut, y), new(x + 10, y + cut),
                    new(x + 10, y + 10 - cut), new(x + 10 - cut, y + 10),
                    new(x + cut, y + 10), new(x, y + 10 - cut), new(x, y + cut) }, false, false);
            }
        }
        grid.Freeze();
        return grid;
    }

    protected override void OnRender(DrawingContext dc)
    {
        var c = (Surface as SolidColorBrush)?.Color ?? Colors.Black;
        if (c.A == 0 && GetValue(InkProperty) is SolidColorBrush foreground)
            c = foreground.Color.ScG > .18 ? Colors.Black : Colors.White;
        var ink = GetValue(InkProperty) is SolidColorBrush { HasAnimatedProperties:true } tween
            ? tween : .2126 * c.ScR + .7152 * c.ScG + .0722 * c.ScB > .18 ? Brushes.Black : Brushes.White;
        double size = Math.Min(ActualWidth, ActualHeight);
        dc.PushTransform(new TranslateTransform((ActualWidth - size) / 2, (ActualHeight - size) / 2));
        dc.PushTransform(new ScaleTransform(size / 36, size / 36));
        dc.DrawGeometry(ink, null, Tiles);
        dc.Pop();
        dc.Pop();
    }
}
