using IDock.Controls;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace IDock;

public partial class DockWindow
{
    private IReadOnlyList<DockItemState> allItems=[];
    internal IReadOnlyList<DockItemState> OverflowItems { get; private set; }=[];
    private double extent=double.PositiveInfinity;

    internal void LimitStrip(double length)
    {
        if (extent==length) return;
        extent=length;
        FitItems();
    }

    internal static int VisibleCount(int total,double length,double size,double gap,int options)
    {
        if (double.IsPositiveInfinity(length)) return total;
        // Reserve the two launchers, divider, padding, dot, optional buttons,
        // window margins and enough room for the end icons to magnify.
        double chrome = 74+size*3+gap*.6+options*(size+gap*.5);
        double usable = length-34-Math.Max(24,size*.8)-chrome;
        int slots = Math.Max(0,(int)Math.Floor(usable/(size+gap)));
        return total<=slots ? total : Math.Max(0,slots-1);
    }

    private void FitItems(string? focus=null,bool changed=false)
    {
        int options=(preferences.Search?1:0)+(preferences.TaskView?1:0)+(preferences.RecycleBin?1:0);
        double size=Dock.IconSize,gap=Math.Max(6,visibleGap);
        int count=VisibleCount(allItems.Count,extent-(preferences.RecycleBin ? 6 : 0),size,gap,options);
        bool stacked=count<allItems.Count;
        if (stacked)
        {
            Overflow.Width=Overflow.Height=size;
            Overflow.Margin=new Thickness(gap/2,0,gap/2,0);
        }
        if (!changed && count==Dock.Items.Count) return;
        StopLens(preserveFeedback:true);
        if (focus==null && Dock.IsKeyboardFocusWithin) focus=Dock.FocusedItemId;
        var visible=stacked ? allItems.Take(count).ToArray() : allItems;
        if (!Dock.Items.SequenceEqual(visible)) Dock.Items=visible;
        OverflowItems=stacked ? allItems.Skip(count).ToArray() : [];
        Overflow.Visibility=stacked ? Visibility.Visible : Visibility.Collapsed;
        ScheduleSections();
        var current=OverflowItems.FirstOrDefault(i=>i.Active);
        CoverApp.Content=current ?? OverflowItems.FirstOrDefault();
        OverflowActive.Visibility=current!=null ? Visibility.Visible : Visibility.Collapsed;
        OverflowCount.Text=OverflowItems.Count>999?"999+":OverflowItems.Count.ToString();
        string title=$"更多应用 · {OverflowItems.Count} 项";
        Overflow.ToolTip=title;
        AutomationProperties.SetName(Overflow,title);
        if (trayPanel?.Anchor==Overflow)
        {
            if (stacked) trayPanel.RefreshOverflow();
            else trayPanel.Close();
        }
        if (feedbackId!=null) Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Loaded,()=>ShowFeedback());
        if (focus!=null && !Dock.FocusItem(focus) && stacked) Overflow.Focus();
    }

    private void ExpandOverflow(object sender,RoutedEventArgs e)
    {
        if (OverflowItems.Count>0) OpenDockPanel(Overflow,PanelPage.Overflow);
    }

    internal void ChooseOverflow(string id,bool context)
    {
        var item=OverflowItems.FirstOrDefault(i=>i.Id==id);
        if (item==null) return;
        if (context) OpenPinMenu(item,Overflow);
        else ActivatePin(item,Overflow);
    }
}
