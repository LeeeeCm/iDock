using IDock.Controls;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace IDock;

internal partial class BarPanel
{
    private const int PageSize=12;
    private int stackIndex;
    private UniformGrid stackCells=null!;
    private TextBox stackQuery=null!;
    private TextBlock pageNumber=null!;
    private Button? older,newer;
    private FrameworkElement? pager,search;

    private void OverflowPage()
    {
        stackCells=new() { Columns=4 };
        stackQuery=new() { Background=Brushes.Transparent,BorderThickness=new Thickness(0),Padding=new Thickness(6),FontSize=14 };
        pageNumber=Label("",12,.85);
        stackQuery.SetResourceReference(ForegroundProperty,"Ink");
        stackQuery.SetResourceReference(TextBox.CaretBrushProperty,"Ink");
        GlassPanel.SetLocalContrast(stackQuery,true);
        AutomationProperties.SetName(stackQuery,"搜索叠放应用");
        var line=new DockPanel();
        line.Children.Add(Glyph("\uE721",14));
        var field=new Grid();
        var hint=Label("搜索应用",13,.7);
        hint.Margin=new Thickness(7,0,0,0);
        hint.IsHitTestVisible=false;
        field.Children.Add(stackQuery);
        field.Children.Add(hint);
        line.Children.Add(field);
        search=Block(line);
        Rows.Children.Add(search);
        Rows.Children.Add(stackCells);
        var nav=new DockPanel { Margin=new Thickness(0,7,0,0) };
        older=ActionButton("上一页",Glyph("\uE76B",13),()=>{stackIndex--; RefreshOverflow();});
        newer=ActionButton("下一页",Glyph("\uE76C",13),()=>{stackIndex++; RefreshOverflow();});
        DockPanel.SetDock(newer,Dock.Right);
        nav.Children.Add(older);
        nav.Children.Add(newer);
        pageNumber.TextAlignment=TextAlignment.Center;
        nav.Children.Add(pageNumber);
        pager=nav;
        Rows.Children.Add(nav);
        stackQuery.TextChanged+=(_,_)=>{
            hint.Visibility=stackQuery.Text.Length==0?Visibility.Visible:Visibility.Collapsed;
            stackIndex=0;
            RefreshOverflow();
        };
        stackQuery.PreviewKeyDown+=(_,e)=>{
            if (stackCells.Children.Count==0 || stackCells.Children[0] is not Button first) return;
            if (e.Key==Key.Down) first.Focus();
            else if (e.Key==Key.Enter) first.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            else return;
            e.Handled=true;
        };
        RefreshOverflow();
    }

    internal void RefreshOverflow()
    {
        if (closing || page!=PanelPage.Overflow || older==null || newer==null || pager==null || search==null) return;
        string? focused=(Keyboard.FocusedElement as Button)?.Tag as string;
        var items=dock.OverflowItems;
        var hits=items.Where(i=>i.DisplayName.Contains(stackQuery.Text.Trim(),StringComparison.CurrentCultureIgnoreCase)).ToArray();
        int pages=Math.Max(1,(hits.Length+PageSize-1)/PageSize);
        stackIndex=Math.Clamp(stackIndex,0,pages-1);
        Heading.Text=$"更多应用  ·  {items.Count}";
        search.Visibility=items.Count>PageSize || stackQuery.Text.Length>0 ? Visibility.Visible : Visibility.Collapsed;
        pager.Visibility=pages>1 || hits.Length==0 ? Visibility.Visible : Visibility.Collapsed;
        pageNumber.Text=hits.Length==0 ? "没有匹配的应用" : $"{stackIndex+1} / {pages}";
        older.IsEnabled=stackIndex>0;
        newer.IsEnabled=stackIndex+1<pages;
        stackCells.Children.Clear();
        foreach (var item in hits.Skip(stackIndex*PageSize).Take(PageSize))
        {
            var cell=Cell(item);
            stackCells.Children.Add(cell);
            if (focused==item.Id) cell.Focus();
            if (!Motion) continue;
            var (x,y)=OriginEdge.Direction();
            var move=new TranslateTransform();
            cell.RenderTransform=move;
            var shift=Ease((x+y)*9,0,140+stackCells.Children.Count*5);
            var axis=x==0?TranslateTransform.YProperty:TranslateTransform.XProperty;
            move.BeginAnimation(axis,shift);
            cell.BeginAnimation(OpacityProperty,Ease(.22,1,155));
        }
        Scroll.ScrollToHome();
    }

    private Button Cell(DockItemState item)
    {
        var content=new StackPanel { Width=65 };
        content.Children.Add(new ContentPresenter { Content=item,ContentTemplate=(DataTemplate)dock.FindResource("AppGlyph"),
            Width=38,Height=38,HorizontalAlignment=HorizontalAlignment.Center });
        var name=Label(item.DisplayName,11.5);
        name.TextAlignment=TextAlignment.Center;
        name.Margin=new Thickness(0,4,0,3);
        content.Children.Add(name);
        var indicator=new Border { Height=3,Width=item.Active?13:4,CornerRadius=new(2),Opacity=item.Running?1:0 };
        indicator.SetResourceReference(BackgroundProperty,"Ink");
        content.Children.Add(indicator);
        void Choose(bool context)
        {
            ExitPanel();
            dock.ChooseOverflow(item.Id,context);
        }
        var button=ActionButton(item.DisplayName,content,()=>Choose(false));
        button.Tag=item.Id;
        button.ToolTip=item.DisplayName;
        button.Padding=new Thickness(2,8,2,5);
        AutomationProperties.SetAutomationId(button,"Stack-"+item.Id);
        AutomationProperties.SetItemStatus(button,item.Active?"当前窗口":item.Running?"运行中":item.IsPinned?"已固定":"最近使用");
        button.PreviewMouseRightButtonUp+=(_,e)=>{e.Handled=true;Choose(true);};
        button.PreviewKeyDown+=(_,e)=>{
            if (e.Key==Key.Apps || e.Key==Key.F10 && Keyboard.Modifiers.HasFlag(ModifierKeys.Shift))
            { e.Handled=true; Choose(true); }
            else if (e.Key is Key.Left or Key.Right)
                e.Handled=button.MoveFocus(new TraversalRequest(e.Key==Key.Left? FocusNavigationDirection.Left:FocusNavigationDirection.Right));
        };
        return button;
    }
}
