using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;

namespace IDock;

public sealed class DockSlider : Slider
{
    private double originX, unitsPerPixel, originValue;
    internal bool Scrubbing { get; private set; }

    // The panel itself moves while the Dock changes size. Use the original
    // rail in physical screen coordinates for the whole gesture.
    protected override void OnPreviewMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        if (!e.Handled && Template?.FindName("PART_Track",this) is Track { Thumb: { } thumb } track)
        {
            var point = e.GetPosition(track);
            double half = thumb.ActualWidth * .5;
            double start = track.PointToScreen(new(half,0)).X;
            double pointer = track.PointToScreen(point).X;
            bool grab = thumb.IsMouseOver;
            double length = track.PointToScreen(new(track.ActualWidth-half,0)).X - start;
            if (Math.Abs(length) > 1 && CaptureMouse())
            {
                BeginGesture(start,length,pointer,grab);
                Scrubbing = true;
                e.Handled = true;
                Focus();
                SetCurrentValue(ValueProperty,originValue);
                return;
            }
        }
        base.OnPreviewMouseLeftButtonDown(e);
    }

    internal void BeginGesture(double start, double length, double pointer, bool grab)
    {
        originX = pointer;
        unitsPerPixel = (Maximum-Minimum) / length;
        originValue = grab ? Value : Math.Clamp(Minimum + (pointer-start)*unitsPerPixel,Minimum,Maximum);
    }

    internal double GestureValue(double pointer) =>
        Math.Clamp(originValue + (pointer-originX)*unitsPerPixel,Minimum,Maximum);

    private void Scrub(MouseEventArgs e)
    {
        if (Scrubbing) SetCurrentValue(ValueProperty, GestureValue(PointToScreen(e.GetPosition(this)).X));
        e.Handled = true;
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        if (IsMouseCaptured && e.LeftButton == MouseButtonState.Pressed) Scrub(e);
        else base.OnMouseMove(e);
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        if (IsMouseCaptured)
        {
            Scrub(e);
            ReleaseMouseCapture();
        }
        else base.OnMouseLeftButtonUp(e);
    }

    protected override void OnLostMouseCapture(MouseEventArgs e)
    {
        Scrubbing = false;
        base.OnLostMouseCapture(e);
    }
}
