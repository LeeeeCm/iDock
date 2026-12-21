using IDock.Controls;
using System.Diagnostics;
using System.Windows.Controls;

namespace IDock;

public partial class DockWindow
{
    private string? feedbackId;
    private Slot? bouncing;
    private long feedbackStart;
    private double startZoom,startX,startY,extra,lift;
    private double? releasedAt;
    private const int RiseMs=94, FeedbackMs=296;

    internal void PulseIcon(string id,Button? button=null)
    {
        if (Dock.ReducedMotion || Dock.IsDraggingItem || closed) return;
        feedbackId=id;
        feedbackStart=Stopwatch.GetTimestamp();
        releasedAt=pointer??releasedAt;
        pointer=null;
        Surface.Illuminate(null);
        ShowFeedback(button,true);
    }

    // A change of foreground can recreate the item container while the
    // gesture is in progress. Keep the original clock and visual pose.
    private void ShowFeedback(Button? button=null,bool begin=false)
    {
        if (feedbackId==null || closed || Dock.ReducedMotion) return;
        double elapsed=Stopwatch.GetElapsedTime(feedbackStart).TotalMilliseconds;
        if (elapsed>=FeedbackMs) { feedbackId=null; return; }
        PrepareSlots();
        if (OverflowItems.Any(i=>i.Id==feedbackId)) button=Overflow;
        else if (button?.DataContext is not DockItemState item || item.Id!=feedbackId)
            button=animated.FirstOrDefault(s=>s.Button.DataContext is DockItemState app && app.Id==feedbackId)?.Button;
        bouncing=animated.FirstOrDefault(s=>s.Button==button);
        if (bouncing is not { } slot)
        {
            feedbackId=null;
            if (pointer==null) StopLens();
            return;
        }
        if (begin)
        {
            startZoom=slot.Zoom.ScaleX-1;
            startX=slot.Shift.X;
            startY=slot.Shift.Y;
            // Start at the displayed size. Leave headroom at maximum zoom
            // and bound the amplitude of successive quick clicks.
            extra=Math.Min(Math.Max(0,PeakZoom-startZoom),startZoom>.02 ? .045 : .105);
            double sign=preferences.Edge is DockEdge.Top or DockEdge.Right ? 1 : -1;
            double room=Math.Max(0,LensLift*startZoom+BounceLift-Math.Abs(startY));
            lift=sign*Math.Min(room,Math.Clamp(slot.Button.ActualHeight*.14,3,BounceLift));
        }
        AnimateFeedback(slot,elapsed);
        Track();
    }

    private void AnimateFeedback(Slot slot,double elapsed)
    {
        double up=Math.Min(1,elapsed/RiseMs);
        double progress=Math.Clamp((elapsed-RiseMs)/(FeedbackMs-RiseMs),0,1);
        double rise=1-Math.Pow(1-up,3);
        double settle=1-progress*progress*(3-2*progress);
        double zoom=(startZoom+extra*rise)*settle;
        slot.Size=new Spring { Position=zoom };
        slot.Distance=new Spring { Position=startX*settle };
        slot.Zoom.ScaleX=slot.Zoom.ScaleY=1+zoom;
        slot.Shift.X=slot.Distance.Position;
        slot.Shift.Y=(startY+lift*rise)*settle;
    }
}
