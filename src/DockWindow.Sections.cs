using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;
using IDock.Controls;

namespace IDock;

public partial class DockWindow
{
    // Supplemental rules occupy the existing gaps. They never change the
    // number of visible items or become hit, drop or keyboard targets.
    private sealed class Section(Border rule,Button left,Button right)
    {
        private readonly MatrixTransform position=new();
        internal void Follow(Canvas plane)
        {
            if (!left.IsVisible || !right.IsVisible || plane.Parent is not Visual root ||
                !left.IsDescendantOf(root) || !right.IsDescendantOf(root))
            {
                rule.Visibility=Visibility.Collapsed;
                return;
            }
            var a=left.TranslatePoint(new(left.ActualWidth,left.ActualHeight/2),plane);
            var b=right.TranslatePoint(new(0,right.ActualHeight/2),plane);
            double zoom=(IconUnit(left).RenderTransform.Value.M22+IconUnit(right).RenderTransform.Value.M22)*.5;
            var next=new Matrix(1,0,0,zoom,(a.X+b.X-rule.Width)/2,(a.Y+b.Y-rule.Height)/2);
            if (next!=position.Matrix) position.Matrix=next;
            if (rule.RenderTransform!=position) rule.RenderTransform=position;
            // Icon hit rectangles can meet as they grow. The artwork is
            // inset, so keep the rule underneath instead of blinking it off.
            rule.Visibility=Visibility.Visible;
        }
    }

    private Section? recentSection,binSection;
    private DispatcherOperation? pendingSections;
    private void ScheduleSections()
    {
        if (!IsLoaded || pendingSections?.Status==DispatcherOperationStatus.Pending) return;
        pendingSections=Dispatcher.BeginInvoke(DispatcherPriority.Loaded,RefreshSections);
    }

    private void RefreshSections()
    {
        if (closed || !IsLoaded) return;
        recentSection=binSection=null;
        if (RecycleBin.IsVisible || Dock.Items.Any(item=>item.Id.StartsWith("Recent-",StringComparison.Ordinal)))
        {
            Button? prior=null;
            foreach(var button in IconButtons(Dock))
            {
                if (recentSection==null && prior?.DataContext is DockItemState before &&
                    !before.Id.StartsWith("Recent-",StringComparison.Ordinal) &&
                    button.DataContext is DockItemState item && item.Id.StartsWith("Recent-",StringComparison.Ordinal))
                    recentSection=new(RecentRule,prior,button);
                prior=button;
            }
            if (Overflow.IsVisible) prior=Overflow;
            if (RecycleBin.IsVisible && prior!=null) binSection=new(BinRule,prior,RecycleBin);
        }
        if (recentSection==null) RecentRule.Visibility=Visibility.Collapsed;
        if (binSection==null) BinRule.Visibility=Visibility.Collapsed;
        FollowSections();
    }

    private void FollowSections()
    {
        recentSection?.Follow(Sections);
        binSection?.Follow(Sections);
    }
}
