using System.Windows;
using System.Windows.Media;

namespace IDock;

public sealed partial class GlassPanel
{
    // Evaluate contrast beneath each label or control. An average across
    // the entire menu bar loses a white window under just one end of it.
    public static readonly DependencyProperty LocalContrastProperty = DependencyProperty.RegisterAttached(
        "LocalContrast",typeof(bool),typeof(GlassPanel),new PropertyMetadata(false,ContrastChanged));

    public static bool GetLocalContrast(DependencyObject obj) => (bool)obj.GetValue(LocalContrastProperty);
    public static void SetLocalContrast(DependencyObject obj,bool value) => obj.SetValue(LocalContrastProperty,value);
    private readonly Dictionary<FrameworkElement,bool?> controls = [];
    private static readonly SolidColorBrush LocalDark = Brush("#111317");

    private static void ContrastChanged(DependencyObject sender,DependencyPropertyChangedEventArgs args)
    {
        var element = (FrameworkElement)sender;
        if ((bool)args.NewValue)
        {
            element.Loaded += Register;
            if (element.IsLoaded) Register(element,null!);
        }
        else element.Loaded -= Register;
    }

    private static void Register(object sender,RoutedEventArgs args)
    {
        var element = (FrameworkElement)sender;
        for (DependencyObject? parent = VisualTreeHelper.GetParent(element); parent is Visual;
             parent = VisualTreeHelper.GetParent(parent))
        {
            if (parent is not GlassPanel panel) continue;
            if (panel.controls.TryAdd(element,null))
            {
                element.Unloaded += panel.RemoveControl;
                panel.refreshContrast = true;
            }
            break;
        }
    }

    private void RemoveControl(object sender,RoutedEventArgs args)
    {
        var element = (FrameworkElement)sender;
        element.Unloaded -= RemoveControl;
        if (controls.Remove(element,out var active) && active.HasValue)
        {
            element.Resources.Remove("Ink");
            element.Resources.Remove("Cutout");
        }
    }

    private bool refreshContrast;
    internal bool NeedsFrame => !HasFrame || refreshContrast;
    private long lastContrast;
    internal bool CheckPosition => finish==Finish.Liquid && controls.Count!=0 && Environment.TickCount64-lastContrast>=120;

    internal void CheckContrast(GlassRegion area,ReadOnlySpan<int> pixels)
    {
        if (image==null || area.Material!=finish || pixels.Length!=image.PixelWidth*image.PixelHeight) return;
        UpdateContrast(pixels,image.PixelWidth,image.PixelHeight);
    }

    private void ResetContrast()
    {
        foreach (var (element,previous) in controls)
        {
            if (!previous.HasValue) continue;
            element.Resources.Remove("Ink");
            element.Resources.Remove("Cutout");
            controls[element]=null;
        }
    }

    private void UpdateContrast(ReadOnlySpan<int> pixels,int width,int height)
    {
        lastContrast=Environment.TickCount64;
        refreshContrast = false;
        if (finish!=Finish.Liquid || SystemParameters.HighContrast || ActualWidth<=0 || ActualHeight<=0) return;
        double sx=width/ActualWidth, sy=height/ActualHeight;
        foreach (var (element,previous) in controls)
        {
            if (!element.IsVisible || element.ActualWidth<=0 || element.ActualHeight<=0 || !IsAncestorOf(element)) continue;
            var center = element.TranslatePoint(new(element.ActualWidth*.5,element.ActualHeight*.5),this);
            double radius = Math.Min(86,element.ActualWidth*.34);
            double dy = Math.Min(5,element.ActualHeight*.22);
            int light = 0;
            for(int row=-1;row<=1;row++)
            for(int col=-3;col<=3;col++)
            {
                int x=Math.Clamp((int)((center.X+radius*col/3)*sx),0,width-1);
                int y=Math.Clamp((int)((center.Y+dy*row)*sy),0,height-1);
                int rgb=pixels[y*width+x];
                light += (rgb>>16&255)*54+(rgb>>8&255)*183+(rgb&255)*19;
            }
            bool dark = light >= (previous==true ? 112 : 130)*256*21;
            if (previous==dark) continue;
            controls[element]=dark;
            SetColor(element,"Ink",dark ? LocalDark : Brushes.White,Changing);
            SetColor(element,"Cutout",dark ? Brushes.White : LocalDark,Changing);
        }
    }
}
