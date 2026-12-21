using System.Windows.Threading;

namespace IDock;

internal sealed partial class DesktopHost
{
    private readonly WindowHistory history=new();
    private readonly Dictionary<ScreenDock,WindowGallery> overview=[];
    private AppCycle? cycle;
    private WindowGallery? switcher;
    private ScreenDock? switchScreen;
    private DispatcherTimer? hold;
    private bool foregroundFullscreen;
    private nint switchOrigin;
    internal bool Switching => cycle!=null || overview.Count!=0;

    private void UpdateBindings()
    {
        if (startKey==null) return;
        var options=SwitchBindings.None;
        if (!disposed && !foregroundFullscreen && history.Entries.Length>0)
        {
            if (Preferences.AppSwitcher && history.Entries.Length>1) options|=SwitchBindings.Apps;
            if (Preferences.WindowOverview) options|=SwitchBindings.Overview;
        }
        if (overview.Count!=0) options|=SwitchBindings.Viewing;
        startKey.Bindings=options;
    }

    private ScreenDock? PreferredScreen()
    {
        var dock=PointerDock();
        return screens.FirstOrDefault(s=>s.Dock==dock && !s.Fullscreen) ??
            screens.FirstOrDefault(s=>!s.Fullscreen);
    }

    internal bool ToggleOverview()
    {
        if (!Preferences.WindowOverview || foregroundFullscreen || history.Entries.Length==0) return false;
        Switch(SwitchCommand.Overview);
        return true;
    }

    internal void Switch(SwitchCommand command)
    {
        if (disposed || screens.Count==0) return;
        if (command==SwitchCommand.Cancel) { EndSwitch(); return; }
        if (foregroundFullscreen) return;
        if (command==SwitchCommand.Overview)
        {
            bool close=overview.Count!=0;
            EndSwitch();
            if (close || !Preferences.WindowOverview || !BeginSwitch()) return;
            foreach(var screen in screens.Where(s=>!s.Fullscreen))
            {
                var gallery=CreateGallery(screen,GalleryMode.Overview);
                overview[screen]=gallery;
                gallery.MouseMove+=(_,_)=>switchScreen=screen;
            }
            RefreshGalleries();
            UpdateBindings();
            if (switchScreen!=null && overview.TryGetValue(switchScreen,out var board)) board.Activate();
            return;
        }
        if (command is SwitchCommand.Next or SwitchCommand.Previous)
        {
            if (!Preferences.AppSwitcher) return;
            bool reverse=command==SwitchCommand.Previous;
            if (cycle==null)
            {
                EndSwitch();
                if (!BeginSwitch()) return;
                var groups=history.Groups();
                cycle=new AppCycle(groups,switchOrigin,reverse);
                // Release before the hold threshold commits without creating a window.
                hold??=new DispatcherTimer(TimeSpan.FromMilliseconds(105),DispatcherPriority.Background,
                    (_,_)=>{hold!.Stop(); DrawCycle();},Dispatcher.CurrentDispatcher);
                hold.Start();
            }
            else { cycle.Step(reverse ? -1 : 1); DrawCycle(); }
            return;
        }
        if (cycle!=null)
        {
            if (command==SwitchCommand.Commit) { SelectEntry(cycle.Selected); return; }
            if (command is SwitchCommand.Up or SwitchCommand.Down)
            {
                cycle.MoveWindow(command==SwitchCommand.Up ? -1 : 1);
                if (switcher!=null) { switcher.Select(cycle.WindowIndex); return; }
            }
            else if (command is SwitchCommand.Left or SwitchCommand.Right) cycle.Step(command==SwitchCommand.Left ? -1 : 1);
            DrawCycle();
            return;
        }
        if (switchScreen==null || !overview.TryGetValue(switchScreen,out var active)) return;
        switch(command)
        {
            case SwitchCommand.Commit: if (active.Current!=null) SelectEntry(active.Current); break;
            case SwitchCommand.Left: active.Step(-1); break;
            case SwitchCommand.Right: active.Step(1); break;
            case SwitchCommand.Up: active.Step(-active.Cards.Columns); break;
            case SwitchCommand.Down: active.Step(active.Cards.Columns); break;
        }
    }

    private bool BeginSwitch()
    {
        if (history.Entries.Length==0) return false;
        switchScreen=PreferredScreen();
        if (switchScreen==null) return false;
        switchOrigin=NativeWindows.ForegroundHandle;
        history.Touch(switchOrigin);
        HideStage();
        foreach (var screen in screens) screen.Dock.DismissPreview();
        return true;
    }

    private WindowGallery CreateGallery(ScreenDock screen,GalleryMode mode)
    {
        var view=new WindowGallery(screen.Dock,screen.Monitor,mode,SelectEntry,EndSwitch,CloseEntry);
        view.Closed+=(_,_) =>
        {
            if (switcher==view || overview.ContainsValue(view))
            {
                if (switcher==view) switcher=null;
                overview.Remove(screen);
                EndSwitch();
            }
        };
        return view;
    }

    private void DrawCycle()
    {
        hold?.Stop();
        if (cycle==null || switchScreen==null) return;
        if (switcher==null)
        {
            switcher=CreateGallery(switchScreen,GalleryMode.Switch);
            switcher.PickApp+=index=>
            {
                if(cycle==null) return;
                cycle.Pick(index);
                SelectEntry(cycle.Selected);
            };
            switcher.PickWindow+=index=>cycle?.Choose(index);
        }
        switcher.AppRow(cycle.Groups,cycle.AppIndex);
        switcher.Present(Preferences,$"{cycle.Selected.App.Name}    ·    {cycle.AppIndex+1} / {cycle.Groups.Length}",
            cycle.Current,cycle.WindowIndex);
    }

    private void RefreshGalleries()
    {
        if (history.Entries.Length==0) { EndSwitch(); HideStage(); return; }
        int number=0;
        foreach(var (screen,gallery) in overview)
        {
            number++;
            var entries=history.Entries.Where(i=>i.Window.Monitor==screen.Monitor.Handle).ToArray();
            if (gallery.IsVisible && gallery.Matches(entries)) continue;
            int index=gallery.Current is { } current ? Array.FindIndex(entries,current.Same) : 0;
            gallery.Present(Preferences,$"窗口总览    ·    显示器 {number}    ·    {entries.Length} 个窗口",entries,index);
        }
        if (stageScreen!=null) DrawStage();
    }

    private void SelectEntry(WindowItem item)
    {
        var dock=(switchScreen??stageScreen)?.Dock ?? PointerDock();
        EndSwitch();
        DismissStage();
        dock.SwitchTo(item);
    }

    private void CloseEntry(WindowItem item)
    {
        bool ok=NativeWindows.ChangeWindow(item.App.Target,item.Window,true);
        if (!ok) { SelectEntry(item); return; }
        if (cycle!=null) EndSwitch();
        RequestScan();
    }

    private void EndSwitch()
    {
        hold?.Stop();
        cycle=null;
        var previous=switcher;
        switcher=null;
        previous?.Close();
        if (overview.Count!=0)
        {
            var boards=overview.Values.ToArray();
            overview.Clear();
            foreach (var board in boards) board.Close();
        }
        switchScreen=null;
        UpdateBindings();
    }
}
