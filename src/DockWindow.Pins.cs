using System.IO;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using IDock.Controls;

namespace IDock;

public partial class DockWindow
{
    private sealed record Pin(DockItemState Item, LaunchTarget? App, string? Path = null, WindowsPin? Imported = null,
        string? LinkedApp = null, bool Separate = false, string? PackageId = null)
    {
        public LaunchTarget? Target => App ?? (Path?.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) == true ? new(Path) : null);
        public bool Matches(RunningApp app) => PackageId!=null ? PackageId.Equals(app.AppId,StringComparison.OrdinalIgnoreCase) : Imported?.Matches(app) ??
            string.Equals(Target?.FileName,app.Id,StringComparison.OrdinalIgnoreCase);
        public bool CanLink => Item.Kind!=DockItemKind.Stack && (Imported!=null ||
            Path!=null && (LauncherLinks.LocalExecutable(Path) || Path.EndsWith(".lnk",StringComparison.OrdinalIgnoreCase)));
        public bool Links(RunningApp app) => CanLink && !Separate && (LinkedApp!=null
            ? LinkedApp.Equals(app.Id,StringComparison.OrdinalIgnoreCase)
            : app.LauncherPath!=null && Target is { Argument:null } target &&
                target.FileName.Equals(app.LauncherPath,StringComparison.OrdinalIgnoreCase));
    }

    private readonly List<Pin> pins = [];
    private Row[] InitializeDock(bool probe, bool reduced)
    {
        void Builtin(string id, string label, LaunchTarget app) =>
            pins.Add(new(new(id, label, DockItemKind.Application, true), app));
        Builtin("Files", "文件资源管理器", LaunchTarget.Files);
        if (probe) Builtin("Sample", "测试窗口", LaunchTarget.Sample);
        Dock.ReducedMotion = reduced;
        Dock.PreviewMouseLeftButtonDown+=(_,_)=>
        {
            DismissPreview();
            // WM_MOUSEACTIVATE precedes the button event. By the time
            // Click runs, the foreground window can already be this Dock.
            pressedFrom=mouseActivation ?? NativeWindows.ForegroundHandle;
            mouseActivation=null;
            // Preserve the displayed pose through mouse-up. Only a real
            // drag should release the lens before the button click.
        };
        Dock.AddHandler(MouseMoveEvent,new MouseEventHandler((_,_)=>
        {
            if (Dock.IsDraggingItem && animated.Count!=0) StopLens();
        }),true);
        Dock.PreviewMouseLeftButtonUp+=(_,_)=>Dispatcher.BeginInvoke(()=>pressedFrom=null);
        Dock.PinIntent += (_, e) => Insert(e.Paths, e.InsertionIndex, false);
        Dock.StackIntent += (_, e) => Insert([e.FolderPath], e.InsertionIndex, true);
        Dock.ReorderIntent += (_, e) =>
        {
            if (e.SourceIndex < 0 || e.SourceIndex >= pins.Count || pins[e.SourceIndex].Item.Id != e.ItemId) return;
            var pin = pins[e.SourceIndex];
            pins.RemoveAt(e.SourceIndex);
            pins.Insert(Math.Clamp(e.TargetIndex, 0, pins.Count), pin);
            Publish(pin.Item.Id, true);
        };
        Dock.UnpinIntent += (_, e) => Unpin(e.ItemId);
        Dock.InteractionCancelled += (_, _) => { pressedFrom=null; Timing.Mark("cancel"); };
        Dock.PreviewKeyDown += (_, e) =>
        {
            if (Keyboard.FocusedElement is not ListBoxItem { DataContext: DockItemState item }) return;
            if (e.Key == Key.Apps || e.Key == Key.F10 && Keyboard.Modifiers.HasFlag(ModifierKeys.Shift))
            {
                e.Handled = true;
                OpenPinMenu(item, Launchpad);
            }
            if (e.Key is not (Key.Space or Key.Enter)) return;
            e.Handled = true;
            if (!e.IsRepeat) ActivatePin(item, Launchpad);
        };
        Publish(null);
        return [..pins.Select(p => new Row("Pick" + p.Item.Id, p.Item.DisplayName, p.App!, Launchpad)),
            new("PickNotes","记事本",LaunchTarget.Notes,Launchpad),
            new("PickCalculator","计算器",LaunchTarget.Calculator,Launchpad)];
    }

    private DesktopState desktop = DesktopState.Empty;
    private Dictionary<string, DockGroup> running = [];
    private readonly List<RunningApp> recent = [];
    private readonly Dictionary<string, RunningApp> recentItems = [];
    private PlacementMode PopupSide => preferences.Edge switch
    {
        DockEdge.Left => PlacementMode.Right, DockEdge.Right => PlacementMode.Left,
        DockEdge.Top => PlacementMode.Bottom, _ => PlacementMode.Top
    };

    internal void ImportPins(DesktopPreferences updated)
    {
        preferences = updated;
        RestorePins(updated.Pins!);
    }

    private void RestorePins(SavedPin[] saved)
    {
        pins.Clear();
        foreach (var entry in saved)
        {
            int count=pins.Count;
            if (entry.Path != null) AddPath(entry.Id, entry.Path, pins.Count, entry.Folder,entry.PackageId);
            else if (host?.Imports.FirstOrDefault(pin=>pin.Id==entry.Id) is { } win)
                pins.Add(new(new(entry.Id,win.Name,DockItemKind.Application,true,win.Icon),win.Target,Imported:win));
            else if (shortcuts.FirstOrDefault(s => s.Id == "Pick" + entry.Id) is { } row)
                pins.Add(new(new(entry.Id, row.Label, DockItemKind.Application, true), row.Target));
            if (pins.Count>count && (entry.LinkedApp!=null || entry.Separate))
                pins[^1]=pins[^1] with { LinkedApp=entry.LinkedApp, Separate=entry.Separate };
        }
        Publish(null);
    }

    private void Unpin(string id)
    {
        int i = pins.FindIndex(p => p.Item.Id == id);
        if (i < 0) return;
        pins.RemoveAt(i);
        if (pins.Count == 0) Launchpad.Focus();
        Publish(pins.Count == 0 ? null : pins[Math.Min(i, pins.Count - 1)].Item.Id, true);
    }

    private void Insert(IReadOnlyList<string> paths, int at, bool stack)
    {
        at = Math.Clamp(at, 0, pins.Count);
        foreach (var path in paths)
        {
            if (!Path.IsPathFullyQualified(path) || pins.Any(p => string.Equals(p.Path ?? p.App?.FileName,
                path, StringComparison.OrdinalIgnoreCase))) continue;
            AddPath(Guid.NewGuid().ToString("N"), path, at++, stack);
        }
        Publish(null, true);
    }

    private void AddPath(string id, string path, int at, bool stack,string? packageId=null)
    {
        string label = Path.GetFileName(Path.TrimEndingDirectorySeparator(path));
        var item = new DockItemState(id, label.Length == 0 ? path : label, stack ? DockItemKind.Stack : DockItemKind.File, true);
        string? family=RegisteredApps.Family(path);
        if (family==null || !RegisteredApps.Valid(packageId) || !packageId!.StartsWith(family,StringComparison.OrdinalIgnoreCase))
            packageId=null;
        pins.Insert(at, new(item, null, path,PackageId:packageId));
        // Never resolve a user shortcut or open a network share on session startup.
        if (!stack && path.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) LoadIcon(id, path);
    }

    private async void LoadIcon(string id, string path)
    {
        string? packageId=pins.FirstOrDefault(p=>p.Item.Id==id)?.PackageId;
        if (RegisteredApps.Family(path) is string family)
        {
            var apps=await RegisteredApps.Catalog();
            var hits=apps.Items.Where(e=>e.Path.StartsWith(@"shell:AppsFolder\"+family,StringComparison.OrdinalIgnoreCase)).ToArray();
            if (packageId==null && hits.Length==1) packageId=hits[0].Path.Split('\\').Last();
            if (packageId!=null)
            {
                string source=RegisteredApps.Source(packageId);
                var match=hits.FirstOrDefault(e=>e.Path.Equals(source,StringComparison.OrdinalIgnoreCase));
                var art=await Task.Run(()=>ShellArtwork.Load(source));
                int at=pins.FindIndex(p=>p.Item.Id==id && p.Path==path);
                if (closed || at<0) return;
                var original=pins[at];
                pins[at]=original with { PackageId=packageId,Item=original.Item with {
                    DisplayName=match?.Name ?? original.Item.DisplayName,Icon=art ?? original.Item.Icon } };
                if (!Dock.IsDraggingItem) Publish(null);
                return;
            }
        }
        var icon = await Task.Run(() => NativeWindows.IconFor(path));
        int index = pins.FindIndex(p => p.Item.Id == id && p.Path == path);
        if (closed || icon == null || index < 0) return;
        var pin = pins[index];
        pins[index] = pin with { Item = pin.Item with { Icon = icon } };
        if (!Dock.IsDraggingItem) Publish(null);
    }

    internal void UpdateApps(DesktopState snapshot)
    {
        if (Dock.IsDraggingItem || Dock.IsMouseCaptureWithin || menu?.IsOpen == true) return;
        desktop = snapshot;
        var active=snapshot.Active;
        if (active?.LauncherPath is { } launcher && !pins.Any(p=>p.Matches(active) || p.Links(active)) &&
            snapshot.Apps.FirstOrDefault(a=>a.Id.Equals(launcher,StringComparison.OrdinalIgnoreCase)) is { } parent &&
            !pins.Any(p=>p.Matches(parent))) active=parent;
        if (preferences.RecentApps && active is { CanPin: true } &&
            active.Target.FileName.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) &&
            Path.IsPathFullyQualified(active.Target.FileName) &&
            !pins.Any(p => p.Matches(active) || p.Links(active)))
        {
            recent.RemoveAll(x => x.Id.Equals(active.Id, StringComparison.OrdinalIgnoreCase));
            recent.Insert(0, active with { Windows = [] });
            if (recent.Count > 3) recent.RemoveAt(3);
        }
        Publish(null);
    }

    private void Publish(string? focus, bool save = false)
    {
        var items = new List<DockItemState>();
        var groups = GroupApplications();
        foreach (var pin in pins)
        {
            groups.TryGetValue(pin.Item.Id,out var app);
            items.Add(pin.Item with { Running = preferences.Indicators && app != null, Active = app?.IsActive(desktop.Foreground) == true,
                Icon = pin.Item.Icon ?? app?.Main.Icon });
        }
        foreach (var app in desktop.Apps)
        {
            var id = RunningId(app);
            if (groups.TryGetValue(id,out var group))
                items.Add(new(id, app.Name, DockItemKind.Application, false, app.Icon, preferences.Indicators, group.IsActive(desktop.Foreground)));
        }
        recentItems.Clear();
        foreach (var app in recent)
        {
            if (desktop.Apps.Any(a => a.Id.Equals(app.Id, StringComparison.OrdinalIgnoreCase)) ||
                desktop.Apps.Any(a=>app.Id.Equals(a.LauncherPath,StringComparison.OrdinalIgnoreCase)) ||
                pins.Any(p => p.Matches(app) || p.Links(app))) continue;
            var id = $"Recent-{recentItems.Count}";
            recentItems[id] = app;
            items.Add(new(id, app.Name + " · 最近使用", DockItemKind.Application, false, app.Icon));
        }
        running = groups;
        RefreshActivity();
        if (PreviewGallery!=null && (previewAnchor?.DataContext is not DockItemState shown ||
            !PreviewGallery.Matches(WindowsFor(shown.Id)))) DismissPreview();
        if (!allItems.SequenceEqual(items))
        {
            allItems=items;
            FitItems(focus,true);
        }
        if (save && host != null)
        {
            var saved = pins.Select(p => new SavedPin(p.Item.Id, p.Path, p.Item.Kind == DockItemKind.Stack,
                p.LinkedApp,p.Separate,p.PackageId)).ToArray();
            preferences = preferences with { Pins = saved };
            host.Change(preferences);
        }
    }

    private nint? mouseActivation,pressedFrom;

    internal void BeforeMouseActivation(nint previous)
    {
        mouseActivation=previous;
        Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.ContextIdle,()=>mouseActivation=null);
    }

    internal static bool ShouldMinimize(bool windowsClick,WindowRef selected,nint from,bool minimized) =>
        windowsClick && !minimized && from==selected.Handle;

    private void Launch(object sender, RoutedEventArgs e)
    {
        if (sender is Button { DataContext: DockItemState item } button) ActivatePin(item, button);
    }

    private void ActivatePin(DockItemState item, Button anchor)
    {
        if (Dock.IsDraggingItem || busy || closed) return;
        if (item.Kind==DockItemKind.Stack) DismissPreview();
        PulseIcon(item.Id, anchor);
        CollapsePanels();
        if (Keyboard.Modifiers == ModifierKeys.Control && PathOf(item.Id) is { } location)
        { ShowLocation(location); return; }
        if (running.TryGetValue(item.Id, out var entry))
        {
            var group=entry.Main;
            var from=anchor==Launchpad ? NativeWindows.ForegroundHandle : pressedFrom ?? NativeWindows.ForegroundHandle;
            pressedFrom=null;
            var selected = NativeWindows.Preferred(group.Windows,Screen?.Handle??0,from);
            if (Keyboard.Modifiers.HasFlag(ModifierKeys.Alt) && !NativeWindows.Minimized(selected))
                MinimizeWindow(group.Target,selected);
            else if (group.Windows.Length > 1 && (preferences.WindowsClick || selected.Handle==from))
                Choose(anchor, group.Target, group.Windows.OrderByDescending(w=>w.Monitor==Screen?.Handle).ToArray());
            else if ((Screen==null || Screen.Handle==selected.Monitor) &&
                ShouldMinimize(preferences.WindowsClick,selected,from,NativeWindows.Minimized(selected)))
                MinimizeWindow(group.Target,selected);
            else Open(anchor, group.Target, selected);
            return;
        }
        if (recentItems.TryGetValue(item.Id, out var last)) { OpenRecent(anchor,last); return; }
        OpenPin(anchor,pins.Find(p => p.Item.Id == item.Id));
    }

    private void OpenRecent(Button anchor,RunningApp app)
    {
        if (RegisteredApps.Valid(app.AppId)) Report(ShellCommands.Open(RegisteredApps.Source(app.AppId!)));
        else Open(anchor,app.Target);
    }

    private void OpenPin(Button anchor,Pin? pin)
    {
        if (pin?.Item.Kind==DockItemKind.Stack && pin.Path!=null && host!=null)
            OpenDockPanel(anchor,PanelPage.Folder,pin.Path);
        else if (pin?.PackageId is string id) Report(ShellCommands.Open(RegisteredApps.Source(id)));
        else if (pin?.Imported is { } imported)
        {
            if (imported.Target != null)
            {
                if (!ProgramsCatalog.Current(new(imported.Name,imported.Source,imported.Target))) { Report(false); return; }
                Open(anchor,imported.Target);
            }
            else Report(ShellCommands.Open(imported.Source));
        }
        else if (pin?.Path is string path && RegisteredApps.Family(path) is string family)
            OpenLegacyPackage(pin,family);
        else if (pin?.Target != null) Open(anchor, pin.Target);
        else if (pin?.Path != null) Report(ShellCommands.Open(pin.Path));
    }

    private async void OpenLegacyPackage(Pin pin,string family)
    {
        var catalog=await RegisteredApps.Catalog();
        if (closed || !pins.Any(p=>p.Item.Id==pin.Item.Id && p.Path==pin.Path)) return;
        var hits=catalog.Items.Where(e=>e.Path.StartsWith(@"shell:AppsFolder\"+family,StringComparison.OrdinalIgnoreCase)).ToArray();
        if (hits.Length==1) Report(ShellCommands.Open(hits[0].Path));
        else if (hits.Length>1)
        {
            var choices=ThemedMenu(Launchpad,PopupSide);
            foreach (var hit in hits) MenuAction(choices,hit.Name,()=>Report(ShellCommands.Open(hit.Path)),iconPath:hit.Path);
            menu=choices;
            menu.IsOpen=true;
        }
        else Report(false);
    }

    internal void SelectWindow(RunningApp app, WindowRef entry) => OpenFromMenu(Launchpad, app.Target, entry,false);
    internal void SwitchTo(WindowItem item) => Open(Launchpad,item.App.Target,item.Window,false);

    private string? PathOf(string id)
    {
        var pin = pins.Find(p => p.Item.Id == id);
        return pin?.Path ?? pin?.App?.FileName ?? running.GetValueOrDefault(id)?.Main.Target.FileName ??
            recentItems.GetValueOrDefault(id)?.Target.FileName;
    }

    internal async void ShowLocation(string path)
    {
        if (!Path.IsPathFullyQualified(path) || (!File.Exists(path) && !Directory.Exists(path))) { Report(false); return; }
        Report(await new LaunchTarget(LaunchTarget.Files.FileName, "/select,\"" + path + "\"").LaunchAsync() == null);
    }

    private void PinMenu(object sender, MouseButtonEventArgs e)
    {
        if (sender is not Button { DataContext: DockItemState item } button) return;
        e.Handled = true;
        OpenPinMenu(item, button);
    }

    private void OpenPinMenu(DockItemState item, Button anchor)
    {
        DismissPreview();
        if (!IsActive) Activate();
        menu = ThemedMenu(anchor, PopupSide);
        if (anchor==Overflow && item.IsPinned)
            MenuAction(menu,"移到 Dock 前面",()=>
            {
                int index=pins.FindIndex(p=>p.Item.Id==item.Id);
                if (index<1) return;
                var pin=pins[index];
                pins.RemoveAt(index);
                pins.Insert(0,pin);
                Publish(item.Id,true);
            });
        if (recentItems.TryGetValue(item.Id, out var last))
        {
            MenuAction(menu, "打开", () => OpenRecent(anchor,last));
            MenuAction(menu, "固定到 Dock", () => PinRunning(last));
            MenuAction(menu, "从最近使用移除", () => { recent.Remove(last); Publish(null); });
        }
        if (running.TryGetValue(item.Id, out var group))
        {
            void Windows(RunningApp owner)
            {
                var displays=Display.All();
                foreach (var window in owner.Windows.OrderByDescending(w=>w.Monitor==Screen?.Handle))
                {
                    int index=Array.FindIndex(displays,d=>d.Handle==window.Monitor);
                    string caption=displays.Length<=1 || index<0 ? window.Title :
                        (window.Monitor==Screen?.Handle ? "本屏" : $"屏幕 {index+1}")+"  ·  "+window.Title;
                    var entry = MenuAction(menu,caption,()=>OpenFromMenu(anchor,owner.Target,window,Keyboard.Modifiers.HasFlag(ModifierKeys.Shift)),owner.Icon);
                    entry.IsChecked=window.Handle==desktop.Foreground;
                    AutomationProperties.SetName(entry,caption);
                    if (Screen!=null && index>=0 && window.Monitor!=Screen.Handle)
                    {
                        entry.ToolTip="在原屏幕显示 · 按住 Shift 点击移到本屏";
                    }
                }
            }
            var app=group.Main;
            Windows(app);
            if (group.Launcher!=null) Windows(group.Launcher);
            menu.Items.Add(new Separator());
            var pin=pins.Find(p=>p.Item.Id==item.Id);
            if (group.Launcher==null && pin!=null && !pin.Matches(app))
                MenuAction(menu,"打开启动器",()=>OpenPin(anchor,pin));
            else if (group.Launcher==null && app.LauncherPath==null && app.CanPin &&
                app.AppId==null && LauncherLinks.LocalExecutable(app.Id) && pin?.Imported==null)
                MenuAction(menu,"新开窗口",async ()=>Report(await app.Target.LaunchAsync(Screen)==null))
                    .ToolTip="请求应用打开新窗口，单实例应用可能复用已有窗口";
            var selected = NativeWindows.Preferred(app.Windows,Screen?.Handle??0,desktop.Foreground);
            if (Screen is { } current && selected.Monitor!=0 && selected.Monitor!=current.Handle)
                MenuAction(menu,"移到本屏",()=>OpenFromMenu(anchor,app.Target,selected,true));
            if (NativeWindows.Minimized(selected))
                MenuAction(menu, "恢复窗口", () => OpenFromMenu(anchor, app.Target, selected,false));
            else MenuAction(menu, "最小化窗口", () => MinimizeWindow(app.Target,selected));
            if (app.Windows.Length==1 && group.Launcher==null)
                MenuAction(menu, "关闭窗口", () => Report(NativeWindows.ChangeWindow(app.Target, selected, true)));
            else
            {
                var close=new MenuItem { Header="关闭指定窗口" };
                void AddClose(RunningApp owner)
                {
                    foreach (var window in owner.Windows)
                    {
                        var choice=new MenuItem { Header=new TextBlock { Text=window.Title, MaxWidth=320,
                            TextTrimming=TextTrimming.CharacterEllipsis }, ToolTip=owner.Name };
                        AutomationProperties.SetName(choice,"关闭 "+window.Title);
                        choice.Click+=(_,_)=>Report(NativeWindows.ChangeWindow(owner.Target,window,true));
                        close.Items.Add(choice);
                    }
                }
                AddClose(app);
                if (group.Launcher!=null) AddClose(group.Launcher);
                menu.Items.Add(close);
            }
            if (!item.IsPinned && app.CanPin)
            {
                MenuAction(menu, "固定到 Dock", () => PinRunning(group.Launcher ?? app));
                AddLinkChoices(menu,app);
            }
        }
        if (item.Kind==DockItemKind.Stack && PathOf(item.Id) is string directory)
            MenuAction(menu,"打开文件夹",()=>Report(ShellCommands.Open(directory)));
        AddRecentDocuments(menu,item);
        if (item.IsPinned) AddUnlinkChoice(menu,item.Id,group);
        if (PathOf(item.Id) is { } path) MenuAction(menu, "在资源管理器中显示", () => ShowLocation(path));
        if (item.IsPinned) MenuAction(menu, "取消固定", () => Unpin(item.Id));
        if (menu.Items.Count > 0) menu.IsOpen = true;
    }

    private void PinRunning(RunningApp app)
    {
        recent.RemoveAll(x => x.Id.Equals(app.Id, StringComparison.OrdinalIgnoreCase));
        if (shortcuts.FirstOrDefault(row => row.Target == app.Target) is { } row)
        {
            pins.Add(new(new(row.Id[4..], row.Label, DockItemKind.Application, true), app.Target));
            Publish(null, true);
        }
        else if (RegisteredApps.Valid(app.AppId) && RegisteredApps.Family(app.Target.FileName)!=null)
        {
            AddPath(Guid.NewGuid().ToString("N"),app.Target.FileName,pins.Count,false,app.AppId);
            Publish(null,true);
        }
        else Insert([app.Target.FileName], pins.Count, false);
    }

    internal static MenuItem MenuAction(ContextMenu menu, string label, Action action,System.Windows.Media.ImageSource? image=null,string? iconPath=null)
    {
        var item = new MenuItem { Header = new TextBlock { Text = label, MaxWidth = 390,
            TextTrimming = TextTrimming.CharacterEllipsis } };
        if (image!=null || iconPath!=null)
        {
            var row=new DockPanel();
            FrameworkElement icon=image==null ? new MenuArtwork { Path=iconPath } : new Image { Source=image };
            icon.Width=icon.Height=18;
            icon.Margin=new Thickness(0,0,8,0);
            row.Children.Add(icon);
            var text=(TextBlock)item.Header;
            item.Header=row;
            text.VerticalAlignment=VerticalAlignment.Center;
            row.Children.Add(text);
            AutomationProperties.SetName(item,label);
        }
        item.Click += (_, _) => action();
        menu.Items.Add(item);
        return item;
    }
}
