using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace IDock;

public partial class DockWindow
{
    private const int Columns=7, PageSize=Columns*4;
    private Window? desktopPanel;
    private Row[] filtered=[];
    private int pickerPage;

    private void ShowDesktopPanel(Display screen)
    {
        ResetLens();
        pickerPage=0;
        DismissPreview();
        trayPanel?.ExitPanel();
        if (desktopPanel!=null) CloseDesktopPanel(true);
        Body.Children.Remove(Picker);
        Picker.SlidingRoot=null;
        Picker.ApplyPanel(preferences);
        Picker.Width=900;
        Picker.Padding=new Thickness(28,22,28,16);
        Picker.Margin=new Thickness(0);
        Picker.CornerRadius=new CornerRadius(32);
        Picker.ShadowRadius=preferences.Finish==Finish.Clear ? 0 : 20;
        Picker.Visibility=Visibility.Visible;
        Picker.IsHitTestVisible=true;
        Picker.Opacity=1;
        DesktopTab.FontSize=AppsTab.FontSize=18;
        DesktopTab.Padding=AppsTab.Padding=new Thickness(18,7,18,7);
        Grid.SetRow(SearchBox,0);
        PickerHeader.Margin=new Thickness(4,0,4,16);
        SearchBox.Margin=new Thickness(0,0,0,16);
        SearchBox.Width=340;
        SearchBox.HorizontalAlignment=HorizontalAlignment.Center;
        Results.Height=504;
        Results.ItemContainerStyle=(Style)Results.Resources["DesktopCell"];
        Results.ItemsPanel=(ItemsPanelTemplate)Results.Resources["DesktopGrid"];
        Results.ItemTemplate=(DataTemplate)Results.Resources["DesktopTile"];
        ScrollViewer.SetVerticalScrollBarVisibility(Results,ScrollBarVisibility.Disabled);
        Notice.HorizontalAlignment=HorizontalAlignment.Center;
        Notice.Margin=new Thickness(0,3,0,-23);
        Notice.MaxWidth=470;
        var light=GlassPanel.Light(preferences);
        var shade=preferences.Finish switch
        {
            Finish.Frost=>"#99DCE4F0",
            Finish.Black=>"#B0090B11",
            Finish.Clear=>light ? "#EAF2F4F8" : "#E5161820",
            _=>"#80101826"
        };
        if (!SystemParameters.HighContrast)
        {
            if (preferences.Finish==Finish.Clear) Picker.Background=Brushes.Transparent;
            if (preferences.Finish==Finish.Liquid) Picker.Background=GlassPanel.Brush("#CF242B39");
        }
        var backdrop=new Grid { Background=SystemParameters.HighContrast ? SystemColors.WindowBrush : GlassPanel.Brush(shade) };
        var fit=new Viewbox { StretchDirection=StretchDirection.DownOnly, Margin=new Thickness(24),
            HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center,Child=Picker };
        backdrop.Children.Add(fit);
        var bounds=screen.Bounds;
        var pane=desktopPanel=new Window
        {
            Title="桌面菜单",Owner=this,WindowStyle=WindowStyle.None,AllowsTransparency=true,
            ShowInTaskbar=false,Topmost=true,ResizeMode=ResizeMode.NoResize,Background=Brushes.Transparent,
            Left=bounds.Left/screen.Scale,Top=bounds.Top/screen.Scale,
            Width=bounds.Width/screen.Scale,Height=bounds.Height/screen.Scale,
            FontFamily=FontFamily,FontSize=FontSize,UseLayoutRounding=true,Content=backdrop,Opacity=0
        };
        pane.Resources.MergedDictionaries.Add(Resources);
        Display.ExcludeFromSwitcher(pane);
        backdrop.MouseLeftButtonDown+=(_,e)=>{ if (e.OriginalSource==backdrop) SetPicker(false); };
        pane.PreviewKeyDown+=DesktopKey;
        pane.PreviewMouseWheel+=(_,e)=>
        {
            if (e.Delta==0) return;
            e.Handled=true;
            TurnPage(pickerPage-Math.Sign(e.Delta));
        };
        pane.Deactivated+=(_,_)=>CheckDeactivation();
        pane.Closed+=(_,_)=>
        {
            if (desktopPanel!=pane) return;
            desktopPanel=null;
            StopLoading();
            filtered=[];
            Results.ItemsSource=null;
            Picker.Visibility=Visibility.Collapsed;
            fit.Child=null;
            pane.Resources.MergedDictionaries.Remove(Resources);
            Picker.BeginAnimation(OpacityProperty,null);
            Picker.RenderTransform=Transform.Identity;
        };
        pane.Show();
        Display.Move(pane,bounds.Left,bounds.Top,bounds.Width,bounds.Height);
        pane.UpdateLayout();
        pane.Activate();
        pane.Opacity=1;
        if (!Dock.ReducedMotion)
        {
            backdrop.BeginAnimation(OpacityProperty,Motion(0,1,165));
            ScaleDesktop(.78,1,260);
        }
        Picker.QueueLens();
    }

    private void ScaleDesktop(double from,double to,int duration)
    {
        Picker.RenderTransformOrigin=new Point(.5,.5);
        var scale=new ScaleTransform(to,to);
        Picker.RenderTransform=new TransformGroup { Children={scale} };
        var motion=Motion(from,to,duration);
        scale.BeginAnimation(ScaleTransform.ScaleXProperty,motion);
        scale.BeginAnimation(ScaleTransform.ScaleYProperty,motion);
    }

    private void CloseDesktopPanel(bool immediate=false)
    {
        if (desktopPanel is not { } pane) return;
        if (immediate || Dock.ReducedMotion || !pane.IsVisible) { pane.Close(); return; }
        if (!pane.IsHitTestVisible) return;
        Picker.IsHitTestVisible=pane.IsHitTestVisible=false;
        ScaleDesktop(Picker.RenderTransform.Value.M11,.88,135);
        var backdrop=(Grid)pane.Content;
        var fade=Motion(backdrop.Opacity,0,135);
        fade.Completed+=(_,_)=>{ if (desktopPanel==pane) pane.Close(); };
        backdrop.BeginAnimation(OpacityProperty,fade);
    }

    private void DesktopKey(object sender,KeyEventArgs e)
    {
        if (SearchBox.IsKeyboardFocused && SearchBox.Editing(e)) return;
        if (e.Key==Key.Escape) SetPicker(false);
        else if (e.Key==Key.Tab && Keyboard.Modifiers.HasFlag(ModifierKeys.Control)) SetPicker(true,!desktopTab);
        else if (e.Key is Key.PageDown or Key.PageUp) TurnPage(pickerPage+(e.Key==Key.PageDown ? 1 : -1));
        else if (e.Key==Key.Enter && (SearchBox.IsKeyboardFocusWithin || Results.IsKeyboardFocusWithin)) Confirm(Results.SelectedItem as Row);
        else if (e.Key is Key.Up or Key.Down || (e.Key is Key.Left or Key.Right && !SearchBox.IsKeyboardFocusWithin))
        {
            int delta=e.Key switch { Key.Left=>-1,Key.Right=>1,Key.Up=>-Columns,_=>Columns };
            int index=Math.Clamp(pickerPage*PageSize+Results.SelectedIndex+delta,0,Math.Max(0,filtered.Length-1));
            TurnPage(index/PageSize,index%PageSize);
        }
        else return;
        e.Handled=true;
    }

    private void TurnPicker(object sender,RoutedEventArgs e) => TurnPage(pickerPage+(sender==NextPage ? 1 : -1));
    private void TurnPage(int page,int selection=0,bool refresh=false)
    {
        int count=(filtered.Length+PageSize-1)/PageSize;
        page=Math.Clamp(page,0,Math.Max(0,count-1));
        if (refresh || page!=pickerPage)
        {
            if (!refresh) AnimatePage(page<pickerPage);
            pickerPage=page;
            Results.ItemsSource=filtered.Skip(page*PageSize).Take(PageSize).ToArray();
            PreviousPage.IsEnabled=page>0;
            NextPage.IsEnabled=page+1<count;
            PickerPages.Visibility=count>1 ? Visibility.Visible : Visibility.Hidden;
            PageDots.Children.Clear();
            int first=Math.Clamp(page-4,0,Math.Max(0,count-9));
            for (int i=first;i<Math.Min(count,first+9);i++)
            {
                int target=i;
                var dot=new Border { Width=i==page ? 18 : 6,Height=6,CornerRadius=new CornerRadius(3),Opacity=i==page ? 1 : .38 };
                dot.SetResourceReference(BackgroundProperty,"Ink");
                var link=new Button { Content=dot,Padding=new Thickness(5,9,5,9),ToolTip=$"第 {i+1} 页" };
                link.Click+=(_,_)=>TurnPage(target);
                PageDots.Children.Add(link);
            }
        }
        Results.SelectedIndex=Results.Items.Count==0 ? -1 : Math.Min(selection,Results.Items.Count-1);
    }
}
