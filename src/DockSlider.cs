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
            bool grab = thumb.IsMouseOver;
            double half = thumb.ActualWidth * .5;
            double length = track.PointToScreen(new(track.ActualWidth-half,0)).X - track.PointToScreen(new(half,0)).X;
            if (Math.Abs(length) > 1 && CaptureMouse())
            {
                originX = track.PointToScreen(point).X;
                unitsPerPixel = (Maximum-Minimum) / length;
                originValue = grab ? Value : Math.Clamp(track.ValueFromPoint(point),Minimum,Maximum);
                e.Handled = true;
                Focus();
                SetCurrentValue(ValueProperty,originValue);
                return;
            }
        }
        base.OnPreviewMouseLeftButtonDown(e);
    }

    private void Scrub(MouseEventArgs e)
    {
        double delta = PointToScreen(e.GetPosition(this)).X - originX;
        if (Math.Abs(delta) >= .5) Scrubbing = true;
        if (Scrubbing) SetCurrentValue(ValueProperty, Math.Clamp(originValue + delta * unitsPerPixel,Minimum,Maximum));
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
