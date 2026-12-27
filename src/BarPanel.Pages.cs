using System.Globalization;
using System.Net.NetworkInformation;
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
    private void SystemCenter()
    {
        var clock = Label("", 19);
        var lunar = Label("", 12, .82);
        var dateInfo = new StackPanel();
        dateInfo.Children.Add(clock);
        dateInfo.Children.Add(lunar);
        var power = Label("", 14);
        var network = Label("Wi-Fi", 14);
        var group = new StackPanel();
        void Add(string icon, string name, FrameworkElement status, PanelPage next)
        {
            var line = new DockPanel { Width = 278 };
            var arrow = Glyph("\uE76C", 11);
            DockPanel.SetDock(arrow, Dock.Right);
            line.Children.Add(arrow);
            line.Children.Add(Glyph(icon));
            status.Margin = new Thickness(9,0,0,0);
            line.Children.Add(status);
            group.Children.Add(ActionButton(name, line, () => Navigate(next)));
        }
        Add("\uE787", "日期和时间", dateInfo, PanelPage.Calendar);
        Add("\uE701", "Wi-Fi", network, PanelPage.Network);
        if (GetSystemPowerStatus(out var battery) && battery.Flags < 128)
            Add("\uE83F", "电池", power, PanelPage.Power);
        var tray=Row("\uE70E", "系统托盘", () => Navigate(PanelPage.Tray));
        AutomationProperties.SetAutomationId(tray,"DockTray");
        group.Children.Add(tray);
        Rows.Children.Add(Block(group));
        AudioPage();
        var settings=Row("\uE713", "iDock 设置", () => Run(dock.OpenSettings));
        AutomationProperties.SetAutomationId(settings,"DockSettings");
        Rows.Children.Add(settings);

        bool reading = false;
        var token = lifetime.Token;
        async void ReadNetwork()
        {
            if (reading) return;
            reading = true;
            string label = "Wi-Fi";
            try
            {
                // Opening the center must not scan nearby networks or request location.
                bool connected = await Task.Run(() => NetworkInterface.GetAllNetworkInterfaces()
                    .Any(n => n.NetworkInterfaceType == NetworkInterfaceType.Wireless80211 &&
                              n.OperationalStatus == OperationalStatus.Up));
                label = connected ? "Wi-Fi · 已连接" : "Wi-Fi · 未连接";
            }
            catch (NetworkInformationException) { }
            if (token.IsCancellationRequested || Dispatcher.HasShutdownStarted) return;
            _ = Dispatcher.BeginInvoke(new Action(() =>
            {
                reading = false;
                if (!token.IsCancellationRequested) network.Text = label;
            }));
        }
        int ticks = 0;
        void RefreshStatus()
        {
            var now=DateTime.Now;
            clock.Text = now.ToString("HH:mm   M月d日 ddd", CultureInfo.GetCultureInfo("zh-CN"));
            lunar.Text = ChineseDates.For(now).Summary;
            dateInfo.ToolTip = lunar.Text;
            power.Text = GetSystemPowerStatus(out var p) && p.Flags < 128 && p.Charge <= 100
                ? $"电量 {p.Charge}%" + ((p.Flags & 8) != 0 ? " · 充电中" : p.AC == 1 ? " · 已接通电源" : "")
                : "电量未知";
            if (ticks++ % 5 == 0) ReadNetwork();
        }
        RefreshStatus();
        pulse += RefreshStatus;
    }

    private void CenterPage()
    {
        if (bar == null) { SystemCenter(); return; }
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
        var culture=CultureInfo.GetCultureInfo("zh-CN");
        var today=DateTime.Today;
        var first=new DateTime(selected.Year,selected.Month,1);
        var title=new DockPanel { Margin=new Thickness(4,0,4,5) };
        void Navigation(string name,TextBlock content,Action click,bool enabled=true)
        {
            var button=ActionButton(name,content,click);
            button.IsEnabled=enabled;
            DockPanel.SetDock(button,Dock.Right);
            title.Children.Add(button);
        }
        Navigation("下个月",Glyph("\uE76C",11),()=>Month(selected.AddMonths(1)),first.Year<9999 || first.Month<12);
        Navigation("上个月",Glyph("\uE76B",11),()=>Month(selected.AddMonths(-1)),first.Year>1 || first.Month>1);
        Navigation("今天",Label("今天"),()=>Month(DateTime.Today));
        var month=Label(first.ToString("yyyy年 M月",culture),16);
        month.FontWeight=FontWeights.SemiBold;
        title.Children.Add(month);
        Rows.Children.Add(title);

        var days=new UniformGrid { Columns=7,Margin=new Thickness(0,3,0,0) };
        foreach (char day in "一二三四五六日")
        {
            var text=Label(day.ToString(),12,.68);
            text.TextAlignment=TextAlignment.Center;
            text.Margin=new Thickness(0,0,0,5);
            days.Children.Add(text);
        }
        int offset=((int)first.DayOfWeek+6)%7;
        for(int i=0;i<42;i++)
        {
            long ticks=first.Ticks+(i-offset)*TimeSpan.TicksPerDay;
            if (ticks<0 || ticks>DateTime.MaxValue.Ticks) { days.Children.Add(new Border()); continue; }
            var date=new DateTime(ticks);
            var info=ChineseDates.For(date);
            var content=new StackPanel();
            var number=Label(date.Day.ToString(),14);
            number.TextAlignment=TextAlignment.Center;
            if (date==today || date==selected) number.FontWeight=FontWeights.Bold;
            content.Children.Add(number);
            var subtitle=Label(info.Short,10.5,info.Events.Length>0 ? 1 : .72);
            subtitle.TextAlignment=TextAlignment.Center;
            if (info.Events.Length>0) subtitle.FontWeight=FontWeights.SemiBold;
            content.Children.Add(subtitle);
            var cell=new Grid { Width=39,Height=43 };
            cell.Children.Add(new Border { Child=content,VerticalAlignment=VerticalAlignment.Center });
            if (date==today)
            {
                var ring=new Border { BorderThickness=new Thickness(1.5),CornerRadius=new CornerRadius(9) };
                ring.SetResourceReference(BorderBrushProperty,"Accent");
                cell.Children.Add(ring);
            }
            if (info.Shift.Length>0)
            {
                var mark=Label(info.Shift,9);
                mark.FontWeight=FontWeights.Bold;
                mark.HorizontalAlignment=HorizontalAlignment.Right;
                mark.VerticalAlignment=VerticalAlignment.Top;
                mark.Margin=new Thickness(0,2,1,0);
                cell.Children.Add(mark);
            }
            var description=date.ToString("yyyy年M月d日 dddd",culture)+"  "+info.Summary;
            var button=ActionButton(description,cell,()=>Month(date));
            AutomationProperties.SetAutomationId(button,"Day-"+date.ToString("yyyyMMdd",CultureInfo.InvariantCulture));
            button.ToolTip=description;
            button.Padding=new Thickness(0);
            button.Height=45;
            if (date.Month!=first.Month) button.Opacity=.48;
            if (date==selected) button.SetResourceReference(BackgroundProperty,"Selection");
            days.Children.Add(button);
        }
        Rows.Children.Add(Block(days));

        var detail=ChineseDates.For(selected);
        var dateLine=Label((selected==today ? "今天  " : "")+selected.ToString("M月d日 dddd",culture),15);
        dateLine.FontWeight=FontWeights.SemiBold;
        dateLine.Margin=new Thickness(8,7,8,0);
        Rows.Children.Add(dateLine);
        var notes=Caption(detail.Summary);
        notes.FontSize=13;
        notes.Opacity=1;
        notes.MinHeight=36;
        Rows.Children.Add(notes);
        pulse=()=>
        {
            if (DateTime.Today!=today) Month(selected==today ? DateTime.Today : selected);
        };
    }

    private async void Catalog(PanelPage kind, CancellationToken token)
    {
        bool apps = kind != PanelPage.Desktop;
        bool start = kind == PanelPage.Start;
        var search = new SearchInput(apps ? "搜索应用" : "搜索桌面项目")
        {
            MaxLength=128, Margin=new Thickness(0,2,0,5)
        };
        SearchHost.Child=search;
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
                string term=search.Text.Trim();
                quick.Visibility = term.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
                var rows = result.Where(r => r.Label.Contains(term, StringComparison.CurrentCultureIgnoreCase)).ToArray();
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
                if (search.Editing(e) || list.Children.Count == 0 || list.Children[0] is not Button first) return;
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
