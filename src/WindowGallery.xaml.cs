using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace IDock;

internal enum GalleryMode { Preview, Switch, Overview, Stage }
internal sealed record WindowItem(RunningApp App, WindowRef Window, string Group)
{
    public bool Same(WindowItem other) => NativeWindows.SameWindow(Window,other.Window);
}

internal partial class WindowGallery : Window
{
    private readonly DockWindow dock;
    private readonly Display display;
    private readonly List<WindowThumbnail> thumbnails=[];
    private readonly List<(FrameworkElement Slot,WindowItem Item)> slots=[];
    private WindowItem[] items=[];
    private int capacity, page, generation;
    private WindowItem[][]? displayedGroups;
    private int firstApp;
    private double cycleWidth;
    internal bool Expanded { get; set; }
    private PixelRect anchor;
    private DockEdge edge;
    private readonly Action<WindowItem> select;
    private readonly Action cancel;
    private readonly Action<WindowItem> remove;
    internal GalleryMode Mode { get; }
    internal int Selected { get; private set; }
    internal int Count => items.Length;
    internal WindowItem? Current => Count==0 ? null : items[Selected];
    internal bool Matches(WindowItem[] other) => items.Length==other.Length &&
        items.Zip(other).All(pair=>pair.First.Same(pair.Second) && pair.First.Window.Title==pair.Second.Window.Title);
    internal int Attached => thumbnails.Count;
    internal event Action<int>? PickApp;
    internal event Action<WindowItem>? Expand;
    internal event Action<int>? PickWindow;

    internal WindowGallery(DockWindow dock, Display display, GalleryMode mode,
        Action<WindowItem> select,Action cancel,Action<WindowItem> remove)
    {
        this.dock=dock;
        this.display=display;
        this.select=select;
        this.cancel=cancel;
        this.remove=remove;
        Mode=mode;
        InitializeComponent();
        Display.ExcludeFromSwitcher(this);
        Owner=dock;
        if (dock.Resources["GlassScene"] is GlassPanel.Scene scene) Resources["GlassScene"]=scene;
        Closed+=(_,_)=>
        {
            CompositionTarget.Rendering-=SyncStageImages;
            Sheet.RenderTransform=Transform.Identity;
            Release();
        };
        DpiChanged+=(_,_)=>QueueImages();
        PreviewMouseWheel+=(_,e)=>{ Turn(e.Delta>0 ? -1 : 1); e.Handled=true; };
        Backdrop.MouseLeftButtonDown+=(_,e)=>{ if (e.OriginalSource==Backdrop) cancel(); };
        PreviewKeyDown+=(_,e)=>
        {
            switch(e.Key)
            {
                case Key.Escape: cancel(); break;
                case Key.Enter when Count>0: select(items[Selected]); break;
                case Key.Tab: Step(Keyboard.Modifiers.HasFlag(ModifierKeys.Shift) ? -1 : 1); break;
                case Key.Right: Step(1); break;
                case Key.Left: Step(-1); break;
                case Key.Down: Step(Cards.Columns); break;
                case Key.Up: Step(-Cards.Columns); break;
                default: return;
            }
            e.Handled=true;
        };
    }

    private void Release()
    {
        generation++;
        foreach (var thumbnail in thumbnails) thumbnail.Dispose();
        thumbnails.Clear();
    }

    private void QueueImages()
    {
        Release();
        int current=generation;
        Dispatcher.BeginInvoke(DispatcherPriority.Loaded,()=>
        {
            if (current!=generation || !IsVisible) return;
            foreach(var (slot,item) in slots)
                if (WindowThumbnail.Attach(this,slot,item.Window,Sheet.Opacity) is { } image) thumbnails.Add(image);
        });
    }

    internal bool StageExiting { get; private set; }

    private void SyncStageImages(object? sender,EventArgs args)
    {
        foreach (var image in thumbnails) image.Update(Sheet.Opacity);
    }

    internal void MoveStage(bool open,bool resume)
    {
        StageExiting=!open;
        if (dock.Dock.ReducedMotion || SystemParameters.HighContrast)
        {
            if (!open) Close();
            return;
        }
        Sheet.RenderTransformOrigin=new(edge==DockEdge.Left ? 0 : 1,.5);
        CompositionTarget.Rendering-=SyncStageImages;
        CompositionTarget.Rendering+=SyncStageImages;
        PanelMotion.Play(Sheet,edge,open,resume,open ? 180 : 130,130,()=>
        {
            CompositionTarget.Rendering-=SyncStageImages;
            if (!open) { Close(); return; }
            foreach (var image in thumbnails) image.Update(1);
            Sheet.QueueLens();
        },travel:22);
    }

    private FrameworkElement Artwork(RunningApp app,double side)
    {
        if (app.Icon!=null)
            return new Image { Source=app.Icon,Width=side,Height=side,Stretch=Stretch.Uniform };
        return new TextBlock { Text="\uE737",FontFamily=new FontFamily("Segoe MDL2 Assets"),
            FontSize=side*.75,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center };
    }

    private Button Tile(string label)
    {
        var button=new Button { Style=(Style)FindResource("Card"),Margin=new Thickness(2) };
        AutomationProperties.SetName(button,label);
        return button;
    }

    private static TextBlock Label(string text,double font=13) => new()
    {
        Text=text,TextTrimming=TextTrimming.CharacterEllipsis,VerticalAlignment=VerticalAlignment.Center,FontSize=font
    };

    internal void AppRow(WindowItem[][] groups,int index)
    {
        int size=Math.Min(groups.Length,Math.Clamp((int)((display.Work.Width/display.Scale-64)/86),1,12));
        // Keep the strip centered as the user tabs between single and
        // multiple-window applications.
        cycleWidth=Math.Max(size*86,Math.Min(display.Work.Width/display.Scale-54,Math.Min(5,groups.Max(g=>g.Length))*248));
        int first=index/size*size;
        if (displayedGroups==groups && first==firstApp)
        {
            for(int i=0;i<Apps.Children.Count;i++) Highlight((Button)Apps.Children[i],first+i==index);
            return;
        }
        displayedGroups=groups;
        firstApp=first;
        Apps.Children.Clear();
        size=Math.Min(size,groups.Length-first);
        for(int i=first;i<first+size;i++)
        {
            var app=groups[i][0].App;
            var icon=Tile(app.Name);
            icon.Width=82;
            icon.Height=82;
            icon.Content=Artwork(app,54);
            icon.ToolTip=app.Name;
            int choice=i;
            icon.Click+=(_,_)=>PickApp?.Invoke(choice);
            if(i==index) Highlight(icon,true);
            Apps.Children.Add(icon);
        }
        Apps.Margin=new Thickness(0,0,0,10);
    }

    private static void Highlight(Button button,bool on)
    {
        if (on)
        {
            button.SetResourceReference(BorderBrushProperty,"Accent");
            button.SetResourceReference(BackgroundProperty,"Selection");
        }
        else
        {
            button.ClearValue(BorderBrushProperty);
            button.ClearValue(BackgroundProperty);
        }
    }

    private Button Card(WindowItem item,int index,double width,double height)
    {
        bool stage=Mode==GalleryMode.Stage;
        var tile=Tile(item.Window.Title);
        tile.Width=width-4;
        tile.Height=height-4;
        tile.Click+=(_,_)=>select(item);
        if (Mode==GalleryMode.Overview)
            tile.MouseMove+=(_,_)=>{if (Selected!=index) Select(index);};
        tile.Tag=item;
        var panel=new DockPanel();
        var strip=new DockPanel { Height=30,Margin=new Thickness(0,4,0,0) };
        DockPanel.SetDock(strip,Dock.Bottom);
        strip.Children.Add(Artwork(item.App,stage?16:20));
        var label=Label(stage && !Expanded ? item.App.Name : item.Window.Title,stage ? 12 : 13);
        label.Margin=new Thickness(6,0,0,0);
        var action=new Button { Content=stage ? Expanded ? "‹" : "›" : "\uE711", FontSize=stage ? 18 : 10,
            Padding=new Thickness(7,4,7,4), VerticalAlignment=VerticalAlignment.Center };
        if (!stage) action.FontFamily=new FontFamily("Segoe MDL2 Assets");
        action.ToolTip=stage ? Expanded ? "返回应用组" : "展开应用组" : "关闭窗口";
        AutomationProperties.SetName(action,action.ToolTip+" "+item.Window.Title);
        action.Click+=(_,e)=>{e.Handled=true; if (stage) Expand?.Invoke(item); else remove(item);};
        DockPanel.SetDock(action,Dock.Right);
        strip.Children.Add(action);
        strip.Children.Add(label);
        panel.Children.Add(strip);
        var slot=new Border { Background=GlassPanel.Brush("#27101721"),CornerRadius=new CornerRadius(8),
            Child=Artwork(item.App,stage?31:44),IsHitTestVisible=false };
        panel.Children.Add(slot);
        slots.Add((slot,item));
        tile.Content=panel;
        if (index==Selected && Mode is GalleryMode.Overview or GalleryMode.Switch) Highlight(tile,true);
        return tile;
    }

    internal void Step(int delta)
    {
        if (Count==0) return;
        Select((Selected+delta%Count+Count)%Count);
    }

    internal void Select(int index)
    {
        if (index<0 || index>=Count) return;
        Selected=index;
        if (page!=index/capacity) Render();
        else for (int i=0;i<Cards.Children.Count;i++)
            Highlight((Button)Cards.Children[i],page*capacity+i==Selected);
        PickWindow?.Invoke(index);
    }

    private void Previous(object sender,RoutedEventArgs e)=>Turn(-1);
    private void Next(object sender,RoutedEventArgs e)=>Turn(1);
    private void DismissClick(object sender,RoutedEventArgs e)=>cancel();
    private void Turn(int delta)
    {
        if (Count<=capacity) { if (Mode is GalleryMode.Overview or GalleryMode.Switch) Step(delta); return; }
        int pages=(Count+capacity-1)/capacity;
        Select(((page+pages+delta)%pages)*capacity);
    }

    private double cellWidth,cellHeight;
    private int columns;
    internal void Present(DesktopPreferences prefs,string heading,WindowItem[] entries,int selected=0,
        PixelRect anchor=default,DockEdge edge=DockEdge.Bottom)
    {
        this.anchor=anchor;
        this.edge=edge;
        items=entries;
        Selected=Math.Clamp(selected,0,Math.Max(0,Count-1));
        Title="iDock · "+heading;
        Heading.Text=heading;
        if (!IsVisible)
        {
            DockWindow.Palette(this,prefs);
            Sheet.ApplyPanel(prefs);
            if (!SystemParameters.HighContrast && prefs.Finish==Finish.Liquid)
                Sheet.Background=GlassPanel.Brush("#DE1B2130");
        }
        Dismiss.Visibility=Mode==GalleryMode.Switch ? Visibility.Collapsed : Visibility.Visible;
        bool overview=Mode==GalleryMode.Overview, stage=Mode==GalleryMode.Stage;
        if (overview) Backdrop.Background=GlassPanel.Brush("#AD0D1422");
        double w=Math.Max(120,display.Work.Width/display.Scale-54);
        double h=Math.Max(100,display.Work.Height/display.Scale-(Mode==GalleryMode.Switch?216:126));
        columns=stage ? 1 : overview ? Math.Clamp(Math.Min(Math.Max(1,Count),(int)Math.Ceiling(Math.Sqrt(Math.Max(1,Count)*w/h*.65))),1,
            Math.Max(1,(int)(w/214))) : Math.Clamp(Count,1,Math.Max(1,Math.Min(5,(int)(w/210))));
        int rows=overview ? Math.Max(1,(int)(h/170)) : stage ? Math.Max(1,(int)(h/125)) : 1;
        columns=Math.Min(6,columns);
        rows=Math.Min(6,rows);
        capacity=columns*rows;
        cellWidth=Math.Min(stage?166:overview?510:248,w/columns);
        cellHeight=Math.Min(stage?134:cellWidth*.55+50,h/Math.Clamp((Count+columns-1)/columns,1,rows));
        Render();
    }

    private void Render()
    {
        Release();
        slots.Clear();
        Cards.Children.Clear();
        page=Selected/capacity;
        int first=page*capacity;
        Cards.Columns=columns;
        for(int i=first;i<Math.Min(Count,first+capacity);i++)
            Cards.Children.Add(Card(items[i],i,cellWidth,cellHeight));
        if (Count==0) Cards.Children.Add(new TextBlock { Text="此屏幕暂无窗口",Margin=new Thickness(34),TextAlignment=TextAlignment.Center });
        Pager.Visibility=Count>capacity?Visibility.Visible:Visibility.Collapsed;
        PageNumber.Text=$"{page+1} / {(Count+capacity-1)/capacity}";
        double contentWidth=Math.Max(columns*cellWidth,cycleWidth);
        Sheet.Width=contentWidth+26;
        Sheet.Measure(new Size(double.PositiveInfinity,double.PositiveInfinity));
        bool full=Mode==GalleryMode.Overview;
        var area=display.Work;
        Width=full ? display.Bounds.Width/display.Scale : Sheet.Width+4;
        Height=full ? display.Bounds.Height/display.Scale : Sheet.DesiredSize.Height+4;
        int w=display.Px(Width),h=display.Px(Height);
        int x=area.Left+(area.Width-w)/2,y=area.Top+(area.Height-h)/2;
        if (Mode==GalleryMode.Preview)
        {
            int gap=display.Px(6);
            x=edge==DockEdge.Left ? anchor.Right+gap : edge==DockEdge.Right ? anchor.Left-w-gap : (anchor.Left+anchor.Right-w)/2;
            y=edge==DockEdge.Top ? anchor.Bottom+gap : edge==DockEdge.Bottom ? anchor.Top-h-gap : (anchor.Top+anchor.Bottom-h)/2;
        }
        if (Mode==GalleryMode.Stage) x=edge==DockEdge.Left ? area.Left+display.Px(5) : area.Right-w-display.Px(5);
        x=full ? display.Bounds.Left : Math.Clamp(x,area.Left,Math.Max(area.Left,area.Right-w));
        y=full ? display.Bounds.Top : Math.Clamp(y,area.Top,Math.Max(area.Top,area.Bottom-h));
        bool opening=!IsVisible;
        if (opening)
        {
            Left=x/display.Scale;
            Top=y/display.Scale;
            Opacity=0;
            Show();
        }
        Display.Move(this,x,y,w,h);
        UpdateLayout();
        QueueImages();
        if (!opening) return;
        Opacity=1;
        if (Mode==GalleryMode.Stage) { MoveStage(true,false); return; }
        if (!dock.Dock.ReducedMotion && !SystemParameters.HighContrast)
            BeginAnimation(OpacityProperty,new DoubleAnimation(.65,1,TimeSpan.FromMilliseconds(85)) { FillBehavior=FillBehavior.Stop });
    }
}
