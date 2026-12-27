using System.Globalization;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Media;
using IDock.Controls;

namespace IDock;

// Only use counts and percentages explicitly exposed by the app. Never inspect
// documents, messages or browser contents to manufacture a notification.
internal readonly record struct Activity(int Unread,int? Percent)
{
    private static readonly Regex count=new(@"^(?:[\(（【\[](\d{1,5})\+?[\)）】\]]|(\d{1,5})\s*(?:条未读|封未读|unread\b))",
        RegexOptions.IgnoreCase|RegexOptions.CultureInvariant);
    private static readonly Regex progress=new(@"(?<![\d.])(\d{1,3})(?:\.\d+)?\s*[%％]");
    private static readonly Regex task=new(@"下载|传输|复制|安装|更新中|导出|上传|进度|渲染|完成|complete|download|upload|installing|copying|rendering|exporting|transferring",
        RegexOptions.IgnoreCase|RegexOptions.CultureInvariant);
    internal Activity Add(string text)
    {
        text=text.TrimStart();
        var match=count.Match(text);
        int unread=Unread;
        if (match.Success && int.TryParse(match.Groups[1].Success ? match.Groups[1].Value : match.Groups[2].Value,out int n))
            unread=Math.Max(unread,n);
        var pct=Percent;
        if (task.IsMatch(text) && int.TryParse(progress.Match(text).Groups[1].Value,out int value) && value<100)
            pct=Math.Min(pct??100,value);
        return new(unread,pct);
    }

    public override string ToString()=>string.Join(" · ",new[]{Unread>0?$"{Unread} 条未读":"",Percent is int n?$"进度 {n}%":""}.Where(s=>s!=""));
}

public sealed class DockActivity : FrameworkElement
{
    private Activity value;
    private DockWindow? dock;
    public DockActivity()
    {
        Loaded+=(_,_)=>{
            dock=Window.GetWindow(this) as DockWindow;
            if (dock==null) return;
            dock.ActivityChanged+=Refresh;
            Refresh();
        };
        Unloaded+=(_,_)=>{ if (dock!=null) dock.ActivityChanged-=Refresh; dock=null; };
        DataContextChanged+=(_,_)=>Refresh();
    }
    private void Refresh()
    {
        if (dock==null || DataContext is not DockItemState item) return;
        var next=dock.Status(item.Id);
        Show(next);
    }
    internal void Show(Activity next)
    {
        if (next==value) return;
        value=next;
        if (Parent is System.Windows.Controls.Grid grid && grid.Children[0] is System.Windows.Controls.Button button)
            AutomationProperties.SetItemStatus(button,value.ToString());
        InvalidateVisual();
    }
    protected override void OnRender(DrawingContext dc)
    {
        double size=Math.Min(ActualWidth,ActualHeight);
        if (size<=0 || value==default) return;
        if (value.Unread>0)
        {
            double h=Math.Clamp(size*.36,13,21);
            var label=new FormattedText(value.Unread>99 ? "99+" : value.Unread.ToString(),CultureInfo.InvariantCulture,
                FlowDirection.LeftToRight,new Typeface("Segoe UI Semibold"),h*.64,Brushes.White,VisualTreeHelper.GetDpi(this).PixelsPerDip);
            double w=Math.Max(h,label.Width+7);
            dc.DrawRoundedRectangle(GlassPanel.Brush("#CF2339"),new Pen(GlassPanel.Brush("#DDFFFFFF"),1),
                new Rect(size-w+1,-1,w,h),h/2,h/2);
            dc.DrawText(label,new Point(size+1-(w+label.Width)/2,(h-label.Height)/2-1));
        }
        if (value.Percent is int p)
        {
            double x=size*.12,y=size*.83,w=size*.76;
            dc.DrawRoundedRectangle(GlassPanel.Brush("#DB12171F"),null,new Rect(x-1,y-1,w+2,6),3,3);
            dc.DrawRoundedRectangle(GlassPanel.Brush("#77CEFF"),null,new Rect(x,y,Math.Max(2,w*p/100),4),2,2);
        }
    }
}

public partial class DockWindow
{
    private readonly Dictionary<string,Activity> activity=[];
    internal event Action? ActivityChanged;
    internal Activity Status(string id)=>activity.GetValueOrDefault(id);
    private void RefreshActivity()
    {
        if (activity.Count==0 && running.Count==0) return;
        activity.Clear();
        var tray=host?.Notifications?.Snapshot() ?? [];
        foreach(var (id,group) in running)
        {
            Activity state=default;
            foreach(var window in group.Main.Windows)
            {
                state=state.Add(window.Title);
                foreach(var icon in tray)
                    if (icon.Target.Pid==window.Pid) state=state.Add(icon.Name);
            }
            if (state!=default) activity[id]=state;
        }
        ActivityChanged?.Invoke();
    }
}
