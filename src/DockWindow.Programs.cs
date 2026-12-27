using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;

namespace IDock;

public partial class DockWindow
{
    internal sealed record Row(string Id, string Label, LaunchTarget? Target, Button? Shortcut, ProgramEntry? Entry = null,
        string? DesktopPath = null, string Symbol = "\uECAA")
    {
        // The catalog has already resolved the shortcut. Do not reopen and
        // lock a .lnk while Explorer may be updating it.
        public string? IconPath => Target?.FileName ?? DesktopPath;
    }
    private bool desktopTab;
    private readonly Func<CancellationToken, Task<ProgramList>> loadPrograms;
    private readonly Row[] shortcuts;
    private Row[] rows = [];
    private CancellationTokenSource? session;
    private string status = "";
    private bool confirming;
    private (ProgramList List, Row[] Rows, long Expires)? cache;

    private void ShowDesktopItems(object sender, RoutedEventArgs e) { if (!desktopTab) SetPicker(true); }
    private void ShowPrograms(object sender, RoutedEventArgs e) { if (desktopTab) SetPicker(true, false); }

    internal static (Row[], bool) DesktopRows(string[] directories, CancellationToken token)
    {
        var items = new List<Row>();
        bool partial = false;
        foreach (string root in directories.Distinct(StringComparer.OrdinalIgnoreCase))
        {
            try
            {
                if (!Path.IsPathFullyQualified(root) || !Directory.Exists(root)) continue;
                if (items.Count == 0) items.Add(new("OpenDesktop", "打开桌面文件夹", null, null, null, root, "\uE8B7"));
                foreach (string path in Directory.EnumerateFileSystemEntries(root))
                {
                    token.ThrowIfCancellationRequested();
                    var attr = File.GetAttributes(path);
                    if ((attr & (FileAttributes.Hidden | FileAttributes.System)) != 0) continue;
                    bool folder = attr.HasFlag(FileAttributes.Directory);
                    bool link = !folder && path.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase);
                    items.Add(new("Desktop" + items.Count, link ? Path.GetFileNameWithoutExtension(path) : Path.GetFileName(path),
                        null, null, null, path, folder ? "\uE8B7" : link ? "\uE8A7" : "\uE8A5"));
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { partial = true; }
        }
        return (items.OrderBy(x => x.Id != "OpenDesktop").ThenBy(x => x.Label, StringComparer.CurrentCultureIgnoreCase).ToArray(), partial);
    }

    private void StopLoading()
    {
        session?.Cancel();
        session?.Dispose();
        session = null;
        confirming = false;
        rows = [];
    }

    private void Reload(object sender, RoutedEventArgs e)
    {
        cache = null;
        StopLoading();
        BeginLoad();
    }

    private async void BeginLoad()
    {
        var current = session = new CancellationTokenSource();
        var token = current.Token;
        DesktopTab.Background = desktopTab ? Selection : System.Windows.Media.Brushes.Transparent;
        AppsTab.Background = desktopTab ? System.Windows.Media.Brushes.Transparent : Selection;
        status = desktopTab ? "正在读取桌面…" : "正在加载应用…";
        rows = desktopTab ? [] : shortcuts;
        if (!desktopTab && host is { Preview: false } && cache is { } saved && saved.Expires > Environment.TickCount64)
        {
            rows = saved.Rows;
            status = ProgramStatus(saved.List);
            Filter();
            SearchBox.Focus();
            return;
        }
        try
        {
            if (desktopTab)
            {
                Filter();
                SearchBox.Focus();
                string[] roots = host == null || host.Preview ? [] :
                    [Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                     Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory)];
                var (items, partial) = await Task.Run(() => DesktopRows(roots, token), token);
                if (session != current) return;
                rows = items;
                status = partial ? "部分桌面项目不可用" : "↑↓ 选择 · Enter 打开";
                Filter();
                return;
            }
            var pending = loadPrograms(token);
            if (!pending.IsCompletedSuccessfully) Filter();
            SearchBox.Focus();
            var list = await pending;
            if (session != current) return;
            rows = ProgramRows(list);
            if (host != null) cache = (list, rows, Environment.TickCount64 + 30000);
            status = ProgramStatus(list);
        }
        catch (OperationCanceledException) when (token.IsCancellationRequested) { return; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            if (session != current) return;
            status = desktopTab ? "无法读取桌面，请刷新重试" : "无法读取应用目录，请刷新重试";
        }
        Filter();
    }

    private Row[] ProgramRows(ProgramList list)
    {
            var entries = list.Items.Where(x =>
                !x.Path.Equals(@"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",StringComparison.OrdinalIgnoreCase) &&
                !x.Path.Equals(@"shell:AppsFolder\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",StringComparison.OrdinalIgnoreCase) &&
                !shortcuts.Any(s => s.Target == x.Target &&
                s.Label.Equals(x.Name, StringComparison.OrdinalIgnoreCase))).ToArray();
            var repeated = entries.Select(x => x.Name).Concat(shortcuts.Select(s => s.Label))
                .GroupBy(name => name, StringComparer.OrdinalIgnoreCase).Where(g => g.Count() > 1)
                .Select(g => g.Key).ToHashSet(StringComparer.OrdinalIgnoreCase);
            return shortcuts.Concat(entries.Select((entry, i) =>
            {
                string label = repeated.Contains(entry.Name) && !RegisteredApps.IsEntry(entry.Path)
                    ? $"{i + 1} · {entry.Name} · {Path.GetFileName(Path.GetDirectoryName(entry.Path))} · {Path.GetFileNameWithoutExtension(entry.Target.FileName)}"
                    : entry.Name;
                return new Row($"Program{i}", label, entry.Target, null, entry);
            })).ToArray();
    }

    internal async Task<Row[]> PanelCatalog(bool apps, CancellationToken token)
    {
        if (apps) return ProgramRows(await loadPrograms(token));
        string[] roots = host is { Preview: false } ?
            [Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
             Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory)] : [];
        var (items, _) = await Task.Run(() => DesktopRows(roots, token), token);
        return [new("ShowDesktop", "显示桌面", null, null, Symbol: "\uE7F4"), ..items];
    }

    private static string ProgramStatus(ProgramList list) => list.Incomplete
        ? "部分入口不可用，可刷新重试" : "输入名称搜索 · ↑↓ 选择 · Enter 打开";

    private void FilterChanged(object sender, TextChangedEventArgs e)
    {
        if (session != null) Filter();
    }

    private void Filter()
    {
        var previous = Results.SelectedItem as Row;
        var term = SearchBox.Text.Trim();
        SearchBox.Tag = desktopTab ? "搜索桌面项目" : "搜索应用";
        var visible = term.Length == 0 ? rows :
            rows.Where(x => x.Label.Contains(term, StringComparison.CurrentCultureIgnoreCase)).ToArray();
        int index = previous == null ? -1 : Array.IndexOf(visible, previous);
        if (desktopPanel!=null)
        {
            filtered=visible;
            int selected=Math.Max(0,index);
            TurnPage(selected/PageSize,selected%PageSize,true);
            Notice.Text=visible.Length==0 ? (status.StartsWith("正在") ? status :
                term.Length!=0 ? "没有匹配的项目" : host?.Preview==true ? "预览模式不读取桌面，请切换到应用" : "桌面上没有可显示的项目") :
                $"{visible.Length} 项  ·  {(visible.Length>PageSize ? "滚轮翻页  ·  " : "")}Enter 打开";
            return;
        }
        Results.ItemsSource = visible;
        Results.SelectedIndex = visible.Length == 0 ? -1 : Math.Max(0, index);
        if (Results.SelectedIndex > 0) Results.ScrollIntoView(Results.SelectedItem);
        Notice.Text = visible.Length == 0 ? (desktopTab ? "没有匹配的桌面项目" : "没有匹配的应用") + " · " + status : status;
    }

    private void Navigate(Key key)
    {
        if (Results.Items.Count == 0) return;
        if (key == Key.Enter) Confirm(Results.SelectedItem as Row);
        else
        {
            Results.SelectedIndex = Math.Clamp(Results.SelectedIndex + (key == Key.Down ? 1 : -1),
                0, Results.Items.Count - 1);
            Results.ScrollIntoView(Results.SelectedItem);
        }
    }

    private void ConfirmRow(object sender, RoutedEventArgs e) => Confirm(((Button)sender).DataContext as Row);

    private async void Confirm(Row? row)
    {
        var current = session;
        if (current == null || row == null || confirming || busy) return;
        if (row.Entry != null)
        {
            confirming = true;
            bool valid = await Task.Run(() => ProgramsCatalog.Current(row.Entry));
            if (session != current) return;
            confirming = false;
            if (!valid)
            {
                Notice.Text = "入口已失效或变更，请刷新重试";
                SearchBox.Focus();
                return;
            }
        }
        SetPicker(false);
        OpenRow(row);
    }

    internal void OpenRow(Row row)
    {
        if (row.Id == "ShowDesktop") SystemAction(ShellKey.Desktop);
        else if (row.DesktopPath != null) Report(ShellCommands.Open(row.DesktopPath));
        else if (row.Target is { } target && RegisteredApps.IsEntry(target.FileName)) Report(ShellCommands.Open(target.FileName));
        else if (row.Target != null) Open(row.Shortcut ?? Launchpad, row.Target);
    }
}
