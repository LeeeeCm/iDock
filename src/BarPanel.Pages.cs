using System.Globalization;
using System.Runtime.InteropServices;
using System.IO;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace IDock;

internal partial class BarPanel
{
    private Border? finishMark;
    private readonly Dictionary<Finish,MaterialPreview> previews=[];
    private void CenterPage()
    {
        var group = new StackPanel();
        group.Children.Add(Row("\uE701", "Wi-Fi", () => Navigate(PanelPage.Network), "附近网络与连接"));
        group.Children.Add(Row("\uE767", "声音", () => Navigate(PanelPage.Volume), "音量与静音"));
        if (bar?.Battery.IsVisible == true) group.Children.Add(Row("\uE83F", "电池", () => Navigate(PanelPage.Power)));
        Rows.Children.Add(Block(group));
        Rows.Children.Add(Caption("外观"));
        var looks = new Grid();
        for (int i=0;i<4;i++) looks.ColumnDefinitions.Add(new ColumnDefinition());
        finishMark = new Border { CornerRadius=new(9),IsHitTestVisible=false };
        finishMark.SetResourceReference(BackgroundProperty,"Selection");
        Grid.SetColumn(finishMark,(int)host.Preferences.Finish);
        looks.Children.Add(finishMark);
        foreach (var (finish, name) in new[] { (Finish.Liquid, "液态玻璃"), (Finish.Frost, "磨砂玻璃"), (Finish.Black, "曜石黑"), (Finish.Clear, "无界") })
        {
            var preview=previews[finish]=new MaterialPreview();
            preview.Configure(finish,host.Preferences.Roundness,host.Preferences.Refraction);
            var choice=new StackPanel();
            choice.Children.Add(new Viewbox { Width=57,Height=36,Child=preview });
            var label=Label(name,12);
            label.HorizontalAlignment=HorizontalAlignment.Center;
            label.Margin=new Thickness(0,5,0,0);
            choice.Children.Add(label);
            var button = ActionButton(name, choice, () =>
            {
                host.Change(host.Preferences with { Finish = finish });
            });
            Grid.SetColumn(button,(int)finish);
            looks.Children.Add(button);
        }
        Rows.Children.Add(Block(looks));
        Rows.Children.Add(Row("\uE713", "iDock 设置", () => Run(dock.OpenSettings)));
    }

    private void Month(DateTime selected)
    {
        Rows.Children.Clear();
        var first = new DateTime(selected.Year, selected.Month, 1);
        var title = new DockPanel { Margin = new Thickness(4, 0, 4, 5) };
        void Nav(string help, string icon, int delta)
        {
            var button = ActionButton(help, Glyph(icon, 11), () => Month(first.AddMonths(delta)));
            button.IsEnabled = delta < 0 ? first.Year > 1 : first.Year < 9999;
            DockPanel.SetDock(button, Dock.Right);
            title.Children.Add(button);
        }
        Nav("下个月", "\uE76C", 1);
        Nav("上个月", "\uE76B", -1);
        var month = Label(first.ToString("yyyy年 M月"), 15);
        month.FontWeight = FontWeights.SemiBold;
        title.Children.Add(month);
        Rows.Children.Add(title);
        var days = new UniformGrid { Columns = 7, Margin = new Thickness(3) };
        foreach (char day in "一二三四五六日")
        {
            var text = Label(day.ToString(), 12, .63);
            text.TextAlignment = TextAlignment.Center;
            days.Children.Add(text);
        }
        int offset = ((int)first.DayOfWeek + 6) % 7;
        for (int i = 0; i < offset; i++) days.Children.Add(new Border());
        for (int day = 1; day <= DateTime.DaysInMonth(first.Year, first.Month); day++)
        {
            var date = first.AddDays(day - 1);
            var number = Label(day.ToString(), 13, date.DayOfWeek is DayOfWeek.Saturday or DayOfWeek.Sunday ? .68 : 1);
            if (date == DateTime.Today) { number.FontWeight = FontWeights.Bold; number.Opacity = 1; }
            var button = ActionButton(date.ToString("D"), number, () => Month(date));
            button.Height = 33;
            button.Padding = new Thickness(0);
            if (date == selected.Date) button.SetResourceReference(BackgroundProperty, "Selection");
            days.Children.Add(button);
        }
        Rows.Children.Add(Block(days));
        var footer = new DockPanel();
        var today = ActionButton("今天", Label("今天"), () => Month(DateTime.Today));
        DockPanel.SetDock(today, Dock.Right);
        footer.Children.Add(today);
        footer.Children.Add(Caption(selected.ToString("M月d日 dddd", CultureInfo.GetCultureInfo("zh-CN"))));
        Rows.Children.Add(footer);
    }

    private async void Catalog(PanelPage kind, CancellationToken token)
    {
        bool apps = kind != PanelPage.Desktop;
        bool start = kind == PanelPage.Start;
        var search = new TextBox { BorderThickness = new Thickness(0), Padding = new Thickness(7,6,7,6),
            Background = Brushes.Transparent, FontSize = 14, MaxLength = 128 };
        search.SetResourceReference(ForegroundProperty, "Ink");
        GlassPanel.SetLocalContrast(search,true);
        search.SetResourceReference(TextBox.CaretBrushProperty, "Ink");
        AutomationProperties.SetName(search, apps ? "搜索应用" : "搜索桌面项目");
        var field = new DockPanel();
        field.Children.Add(Glyph("\uE721",14));
        var input = new Grid();
        input.Children.Add(search);
        var placeholder = Label(apps ? "搜索应用" : "搜索桌面项目", 13, .7);
        placeholder.Margin = new Thickness(9,0,0,0);
        placeholder.IsHitTestVisible = false;
        input.Children.Add(placeholder);
        search.TextChanged += (_,_) => placeholder.Visibility = search.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        field.Children.Add(input);
        Rows.Children.Add(Block(field));
        var quick = new StackPanel();
        if (start)
        {
            var tiles = new UniformGrid { Columns=3 };
            void Tile(string icon,string title,string path,Action action)
            {
                var stack = new StackPanel { Margin = new Thickness(0,4,0,4) };
                stack.Children.Add(new MenuArtwork { Path=path,Symbol=icon,Width=26,Height=26 });
                var name = Label(title,12);
                name.Margin = new Thickness(0,6,0,0);
                stack.Children.Add(name);
                tiles.Children.Add(ActionButton(title,stack,()=>Run(action)));
            }
            Tile("\uE8B7","文件",LaunchTarget.Files.FileName,()=>dock.Report(ShellCommands.Open(LaunchTarget.Files.FileName)));
            Tile("\uE713","设置",MenuArtwork.SettingsPath,()=>dock.Report(ShellCommands.Open("ms-settings:")));
            Tile("\uE7F4","桌面",Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),()=>dock.SystemAction(ShellKey.Desktop));
            quick.Children.Add(Block(tiles));
            quick.Children.Add(Caption("所有应用"));
            Rows.Children.Add(quick);
        }
        var list = new StackPanel();
        Rows.Children.Add(list);
        var hint = Caption("正在读取…");
        Rows.Children.Add(hint);
        search.Focus();
        try
        {
            var result = await dock.PanelCatalog(apps, token);
            if (token.IsCancellationRequested) return;
            int count = 10;
            void Filter()
            {
                list.Children.Clear();
                quick.Visibility = search.Text.Trim().Length == 0 ? Visibility.Visible : Visibility.Collapsed;
                var rows = result.Where(r => r.Label.Contains(search.Text.Trim(), StringComparison.CurrentCultureIgnoreCase)).ToArray();
                foreach (var row in rows.Take(count))
                {
                    var action = Row(row.Symbol, row.Label, async () =>
                    {
                        if (row.Entry != null && !await Task.Run(() => ProgramsCatalog.Current(row.Entry)))
                        { if (!token.IsCancellationRequested) hint.Text = "入口已变化，请刷新。"; return; }
                        if (token.IsCancellationRequested) return;
                        Run(() => dock.OpenRow(row));
                    }, end: "",artwork:row.IconPath);
                    list.Children.Add(action);
                }
                if (rows.Length > count) list.Children.Add(ActionButton("更多结果", Label("显示更多"), () => { count += 15; Filter(); }));
                hint.Text = rows.Length == 0 ? "没有匹配的项目" : $"共 {rows.Length} 项";
            }
            search.TextChanged += (_, _) => { count = 10; Filter(); };
            search.PreviewKeyDown += (_, e) =>
            {
                if (list.Children.Count == 0 || list.Children[0] is not Button first) return;
                if (e.Key == Key.Enter) first.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                else if (e.Key == Key.Down) first.Focus();
                else return;
                e.Handled = true;
            };
            Filter();
        }
        catch (OperationCanceledException) { }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or COMException)
        { if (!token.IsCancellationRequested) hint.Text = "无法读取项目，请刷新重试。"; }
    }

}
