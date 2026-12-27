using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;

namespace IDock;

internal partial class BarPanel
{
    internal string? FolderPath { get; set; }
    internal sealed record FolderEntry(string Path,string Name,bool Folder,DateTime Modified);

    internal static FolderEntry[] ReadFolder(string path,CancellationToken token)
    {
        var result=new List<FolderEntry>();
        foreach (var file in new DirectoryInfo(path).EnumerateFileSystemInfos())
        {
            token.ThrowIfCancellationRequested();
            if ((file.Attributes & (FileAttributes.Hidden|FileAttributes.System))!=0) continue;
            result.Add(new(file.FullName,file.Name,file is DirectoryInfo,file.LastWriteTimeUtc));
        }
        return result.OrderByDescending(x=>x.Modified).ThenBy(x=>x.Name,StringComparer.CurrentCultureIgnoreCase).ToArray();
    }

    private async void FolderPage(CancellationToken token)
    {
        if (FolderPath is not string root) return;
        string title=Path.GetFileName(Path.TrimEndingDirectorySeparator(root));
        Heading.Text=Title=title.Length==0 ? root : title;
        Heading.TextTrimming=TextTrimming.CharacterEllipsis;
        Heading.ToolTip=root;
        var search=new SearchInput("搜索文件与文件夹","搜索文件夹内容");
        SearchHost.Child=search;
        var grid=new UniformGrid { Columns=4 };
        var status=Caption("正在读取…");
        var nav=new DockPanel();
        Rows.Children.Add(grid);
        Rows.Children.Add(status);
        Rows.Children.Add(nav);
        Rows.Children.Add(Row("\uE8B7","在文件资源管理器中打开",()=>Run(()=>dock.Report(ShellCommands.Open(root)))));
        FolderEntry[] entries;
        try { entries=await Task.Run(()=>ReadFolder(root,token),token); }
        catch (OperationCanceledException) { return; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            if (!token.IsCancellationRequested) status.Text="无法读取文件夹，请检查路径或访问权限。";
            return;
        }
        if (token.IsCancellationRequested) return;
        int index=0;
        bool alphabetical=false;
        var prev=new Button {Content=Glyph("\uE76B",12),ToolTip="上一页"};
        var next=new Button {Content=Glyph("\uE76C",12),ToolTip="下一页"};
        var sort=Label("最近修改",12);
        prev.Click+=(_,_)=>{index--;Show();};
        next.Click+=(_,_)=>{index++;Show();};
        var toggle=ActionButton("切换排序",sort,()=>{alphabetical=!alphabetical;index=0;Show();});
        DockPanel.SetDock(prev,Dock.Left);
        DockPanel.SetDock(next,Dock.Right);
        nav.Children.Add(prev);
        nav.Children.Add(next);
        nav.Children.Add(toggle);
        void Show()
        {
            string term=search.Text.Trim();
            var matches=entries.Where(x=>x.Name.Contains(term,StringComparison.CurrentCultureIgnoreCase));
            if (alphabetical) matches=matches.OrderBy(x=>x.Name,StringComparer.CurrentCultureIgnoreCase);
            var hits=matches.ToArray();
            int pages=Math.Max(1,(hits.Length+PageSize-1)/PageSize);
            index=Math.Clamp(index,0,pages-1);
            prev.IsEnabled=index>0;
            next.IsEnabled=index+1<pages;
            sort.Text=alphabetical ? "按名称" : "最近修改";
            status.Text=entries.Length==0 ? "空文件夹" : hits.Length==0 ? "没有匹配的项目" : $"{hits.Length} 项   ·   {index+1} / {pages}";
            grid.Children.Clear();
            foreach (var file in hits.Skip(index*PageSize).Take(PageSize))
            {
                var cell=new StackPanel {Width=65};
                cell.Children.Add(new MenuArtwork { Path=file.Path,Width=40,Height=40,Symbol=file.Folder ? "\uE8B7" : "\uE8A5" });
                var name=Label(file.Name,12);
                name.Margin=new Thickness(0,5,0,0);
                name.TextAlignment=TextAlignment.Center;
                cell.Children.Add(name);
                var button=ActionButton(file.Name,cell,()=>Run(()=>dock.Report(ShellCommands.Open(file.Path))));
                button.Padding=new Thickness(2,8,2,7);
                button.ToolTip=file.Name;
                grid.Children.Add(button);
            }
            Scroll.ScrollToHome();
        }
        search.TextChanged+=(_,_)=>{index=0;Show();};
        search.PreviewKeyDown+=(_,e)=>
        {
            if (search.Editing(e) || grid.Children.Count==0 || grid.Children[0] is not Button first) return;
            if (e.Key==Key.Enter) first.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            else if (e.Key==Key.Down) first.Focus();
            else return;
            e.Handled=true;
        };
        Show();
    }
}
