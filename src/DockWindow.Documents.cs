using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Input;
using IDock.Controls;

namespace IDock;

public partial class DockWindow
{
    private DocumentActions? Documents(DockItemState item)
    {
        var pin=pins.Find(p=>p.Item.Id==item.Id);
        var app=running.GetValueOrDefault(item.Id)?.Main ?? recentItems.GetValueOrDefault(item.Id);
        if (item.Kind==DockItemKind.Stack) return null;
        var id=pin?.PackageId ?? pin?.Imported?.AppId ?? app?.AppId;
        if (item.Id=="Calculator") return null;
        if (RegisteredApps.Valid(id)) return new(new(RegisteredApps.Source(id!)),id);
        var target=pin?.Target ?? app?.Target;
        if (target==null || !DocumentActions.AcceptsFiles(target) || target==LaunchTarget.Files || target==LaunchTarget.Calculator ||
            target==LaunchTarget.Sample || app is { CanPin:false } || RegisteredApps.Family(target.FileName)!=null) return null;
        return new(target,null);
    }

    private void AddRecentDocuments(ContextMenu popup,DockItemState item)
    {
        if (Documents(item) is not { } action) return;
        var recent=new MenuItem { Header="最近文档" };
        popup.Items.Add(recent);
        void Message(string message)=>recent.Items.Add(new MenuItem {Header=message,IsEnabled=false});
        Message("正在读取…");
        CancellationTokenSource? scan=null;
        recent.SubmenuClosed+=(_,_)=>{scan?.Cancel();scan=null;};
        recent.SubmenuOpened+=async (_,e)=>
        {
            if (e.OriginalSource!=recent) return;
            scan?.Cancel();
            using var current=scan=new CancellationTokenSource();
            try
            {
                var files=await Task.Run(()=>action.Recent(current.Token),current.Token);
                if (scan!=current || !popup.IsOpen || closed) return;
                recent.Items.Clear();
                if (files.Length==0) Message("暂无最近文档");
                foreach (var file in files)
                {
                    var option=new MenuItem {Header=new TextBlock {Text=Path.GetFileName(file),MaxWidth=290,
                        TextTrimming=TextTrimming.CharacterEllipsis},ToolTip=file};
                    option.Click+=async (_,_)=>Report(await Task.Run(()=>action.Open([file])));
                    recent.Items.Add(option);
                }
            }
            catch (OperationCanceledException) { }
            finally { if (scan==current) scan=null; }
        };
    }

    private void DocumentLeave(object sender,DragEventArgs e) =>
        ((Button)sender).ClearValue(BackgroundProperty);

    internal static bool OverDocumentTarget(double x,double width) => width>0 && x>=width*.18 && x<=width*.82;

    private void DocumentOver(object sender,DragEventArgs e)
    {
        var button=(Button)sender;
        var point=e.GetPosition(button);
        if (button.DataContext is not DockItemState item || Documents(item)==null ||
            !OverDocumentTarget(point.X,button.ActualWidth) ||
            Keyboard.Modifiers.HasFlag(ModifierKeys.Shift) || e.Data.GetData(DataFormats.FileDrop) is not string[] files ||
            files.Length==0 || !files.All(DocumentActions.IsDocument))
        { DocumentLeave(sender,e); return; }
        Dock.HideExternalInsertion();
        DismissPreview();
        button.Background=Selection;
        e.Effects=e.AllowedEffects & DragDropEffects.Copy;
        e.Handled=true;
    }

    private async void DocumentDrop(object sender,DragEventArgs e)
    {
        DocumentOver(sender,e);
        DocumentLeave(sender,e);
        if (!e.Handled || e.Effects==DragDropEffects.None || sender is not Button {DataContext:DockItemState item} button ||
            Documents(item) is not { } action || e.Data.GetData(DataFormats.FileDrop) is not string[] files) return;
        PulseIcon(item.Id,button);
        bool ok=await Task.Run(()=>action.Open(files));
        if (!closed) Report(ok);
    }
}
