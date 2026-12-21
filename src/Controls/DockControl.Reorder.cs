using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Diagnostics;
using System.Windows.Threading;

namespace IDock.Controls;

public partial class DockControl
{
    private int dragSource=-1, previewIndex=-1;
    private IReadOnlyList<double> originalCenters=Array.Empty<double>();
    private readonly Dictionary<string,Point> beforeMove=new();

    private FrameworkElement? Container(int index) =>
        ItemsView.ItemContainerGenerator.ContainerFromIndex(index) as FrameworkElement;

    private sealed record Slide(TranslateTransform Shift,double FromX,double FromY,double ToX,double ToY,long Start,int Duration);
    private readonly Dictionary<FrameworkElement,Slide> moves=[];
    private bool trackingMoves;
    private readonly DispatcherTimer settleDeadline=new(DispatcherPriority.Input)
        { Interval=TimeSpan.FromMilliseconds(165) };

    private void FinishMoves()
    {
        settleDeadline.Stop();
        foreach (var (item,slide) in moves)
        {
            if (item.RenderTransform!=slide.Shift) continue;
            slide.Shift.X=slide.ToX;
            slide.Shift.Y=slide.ToY;
        }
        moves.Clear();
        if (trackingMoves) CompositionTarget.Rendering-=MoveFrame;
        trackingMoves=false;
    }

    private void Offset(FrameworkElement item,double x,double y,int ms)
    {
        var before=item.RenderTransform.Value;
        if (item.RenderTransform is not TranslateTransform { IsFrozen:false } shift)
            item.RenderTransform=shift=new TranslateTransform(before.OffsetX,before.OffsetY);
        moves.Remove(item);
        if (ReducedMotion || ms==0 || Math.Abs(before.OffsetX-x)+Math.Abs(before.OffsetY-y)<.01)
        {
            shift.X=x;
            shift.Y=y;
            return;
        }
        moves[item]=new(shift,shift.X,shift.Y,x,y,Stopwatch.GetTimestamp(),ms);
        // Occluded windows may stop receiving CompositionTarget.Rendering.
        // Snap only any outstanding final fractions at the common deadline.
        settleDeadline.Stop();
        settleDeadline.Start();
        if (trackingMoves) return;
        trackingMoves=true;
        CompositionTarget.Rendering+=MoveFrame;
    }

    // Elapsed time starts on the gesture, not on the first WPF composition
    // tick. A delayed render must not restart a completed placement.
    private void MoveFrame(object? sender,EventArgs args)
    {
        long now=Stopwatch.GetTimestamp();
        foreach (var (item,slide) in moves)
        {
            if (item.RenderTransform!=slide.Shift) { moves.Remove(item); continue; }
            double remaining=Math.Max(0,1-Stopwatch.GetElapsedTime(slide.Start,now).TotalMilliseconds/slide.Duration);
            if (!IsLoaded || ReducedMotion) remaining=0;
            remaining=remaining*remaining*remaining;
            slide.Shift.X=slide.ToX+(slide.FromX-slide.ToX)*remaining;
            slide.Shift.Y=slide.ToY+(slide.FromY-slide.ToY)*remaining;
            if (remaining==0) moves.Remove(item);
        }
        if (moves.Count==0 && trackingMoves) FinishMoves();
    }

    private void Lift(int source,IReadOnlyList<double> centers)
    {
        dragSource=source;
        originalCenters=centers;
        previewIndex=-1;
        DropSlot.Width=DropSlot.Height=IconSize+4;
        DropSlot.CornerRadius=new CornerRadius(Math.Max(7,IconSize*.25));
        DropSlot.Background=UseHighContrast ? SystemColors.HighlightBrush : new SolidColorBrush(Color.FromArgb(54,174,208,250));
        Offset(DropSlot,centers[source]-DropSlot.Width*.5,0,0);
        if (Container(source) is { } lifted)
        {
            Panel.SetZIndex(lifted,2);
            lifted.Opacity=.84;
        }
    }

    private void PreviewSlot(DockDragUpdate update)
    {
        if (dragSource<0 || dragSource>=originalCenters.Count) return;
        int target=Math.Clamp(update.TargetIndex,0,originalCenters.Count-1);
        DropSlot.Visibility=update.IsOutside ? Visibility.Collapsed : Visibility.Visible;
        if (target!=previewIndex)
        {
            previewIndex=target;
            Offset(DropSlot,originalCenters[target]-DropSlot.Width*.5,0,125);
            for (int i=0;i<originalCenters.Count;i++)
            {
                if (i==dragSource || Container(i) is not { } item) continue;
                int slot=i;
                if (i>dragSource && i<=target) slot--;
                if (i<dragSource && i>=target) slot++;
                Offset(item,originalCenters[slot]-originalCenters[i],0,145);
            }
        }
        if (Container(dragSource) is not { } source) return;
        double dx=pressedItem==null ? originalCenters[target]-originalCenters[dragSource] : lastPointerPoint.X-pressedPoint.X;
        double destination=Math.Clamp(originalCenters[dragSource]+dx,originalCenters[0],originalCenters[^1]);
        double dy=Math.Clamp(lastPointerPoint.Y-pressedPoint.Y,-12,12);
        Offset(source,destination-originalCenters[dragSource],dy-(ReducedMotion?0:6),0);
    }

    private void CapturePositions()
    {
        beforeMove.Clear();
        if (ReducedMotion) return;
        for(int i=0;i<Items.Count;i++)
        {
            if (Container(i) is not { } item) continue;
            beforeMove[Items[i].Id]=item.TranslatePoint(new(item.ActualWidth/2,item.ActualHeight/2),Surface);
        }
    }

    private void ClearPreview()
    {
        for(int i=0;i<originalCenters.Count;i++)
        {
            if (Container(i) is not { } item) continue;
            item.RenderTransform=Transform.Identity;
            item.Opacity=1;
            Panel.SetZIndex(item,0);
        }
        DropSlot.Visibility=Visibility.Collapsed;
        DropSlot.RenderTransform=Transform.Identity;
        originalCenters=Array.Empty<double>();
        dragSource=previewIndex=-1;
    }

    // Match old and new containers by stable id, even if the host replaces
    // the whole list in response to the reorder intent.
    private void SettlePositions()
    {
        if (beforeMove.Count==0) return;
        ItemsView.UpdateLayout();
        for(int i=0;i<Items.Count;i++)
        {
            if (!beforeMove.TryGetValue(Items[i].Id,out var before) || Container(i) is not { } item) continue;
            item.RenderTransform=Transform.Identity;
            var after=item.TranslatePoint(new(item.ActualWidth/2,item.ActualHeight/2),Surface);
            var delta=before-after;
            if (delta.LengthSquared<.01) continue;
            item.RenderTransform=new TranslateTransform(delta.X,delta.Y);
            Offset(item,0,0,155);
        }
        beforeMove.Clear();
    }
}
