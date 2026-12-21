namespace IDock;

internal sealed partial class DesktopHost
{
    private WindowGallery? stage;
    private ScreenDock? stageScreen;
    private ScreenDock? trackingScreen;
    private EdgeIntent stageIntent;
    private long stageLeave;
    private string? expandedGroup;
    private bool stageWaitForExit;
    private DockEdge StageSide => Preferences.Edge==DockEdge.Left ? DockEdge.Right : DockEdge.Left;

    internal void StagePointer(EdgeBehavior.CursorPoint p,long now,bool pressed)
    {
        ScreenDock? target=null;
        foreach (var screen in screens)
        {
            var b=screen.Monitor.Bounds;
            if (p.X>=b.Left && p.X<b.Right && p.Y>=b.Top && p.Y<b.Bottom) { target=screen; break; }
        }
        if (target==null || target.Fullscreen || history.Entries.Length==0)
        {
            HideStage();
            return;
        }
        if (trackingScreen!=target)
        {
            HideStage();
            trackingScreen=target;
            stageIntent=default;
            stageWaitForExit=false;
        }
        var monitor=target.Monitor;
        // Keep the corners available to the menu and Dock.
        bool middle=p.Y>=monitor.Work.Top+monitor.Px(48) && p.Y<monitor.Work.Bottom-monitor.Px(48);
        bool near=stageIntent.Reveal(StageSide,monitor,monitor.Bounds,layoutDisplays,
            p.X,p.Y,now,true,pressed,stage!=null);
        if (!StageSide.Near(monitor.Bounds,p.X,p.Y,monitor.Px(6))) stageWaitForExit=false;
        if (stage==null)
        {
            if (!near || !middle || pressed || stageWaitForExit || target.Dock.Interacting ||
                target.TopBar?.Interacting==true) return;
            stageScreen=target;
            stageLeave=now+280;
            DrawStage();
            return;
        }
        if ((near && middle) || stage.IsMouseOver)
        {
            stageLeave=now+240;
            if (stage.StageExiting && stage.IsHitTestVisible && !pressed) stage.MoveStage(true,true);
        }
        else if (now>=stageLeave && !stage.StageExiting) stage.MoveStage(false,true);
    }

    private void DismissStage()
    {
        if (stage==null) return;
        stage.IsHitTestVisible=false;
        if (!stage.StageExiting) stage.MoveStage(false,true);
    }

    private void DrawStage()
    {
        if (stageScreen==null || stage?.StageExiting==true) return;
        var screen=stageScreen;
        var groups=history.Groups(screen.Monitor.Handle);
        if (groups.Length>1 && groups[0].Any(i=>i.Window.Handle==NativeWindows.ForegroundHandle)) groups=groups[1..];
        if (groups.Length==0) { HideStage(); return; }
        var group=groups.FirstOrDefault(g=>g[0].Group==expandedGroup);
        if (group==null) expandedGroup=null;
        var entries=group ?? groups.Select(g=>g[0]).ToArray();
        var heading=group==null ? "台前调度" : group[0].App.Name;
        if (stage==null)
        {
            stage=new WindowGallery(screen.Dock,screen.Monitor,GalleryMode.Stage,SelectEntry,DismissStage,CloseEntry);
            stage.Closed+=(sender,_)=>{if (sender==stage) { stage=null; HideStage(); }};
            stage.Expand+=item=>
            {
                expandedGroup=expandedGroup==null ? item.Group : null;
                DrawStage();
            };
        }
        else if (stage.Expanded==(group!=null) && stage.Heading.Text==heading && stage.Matches(entries)) return;
        stage.Expanded=group!=null;
        stage.Present(Preferences,heading,entries,edge:StageSide);
    }

    private void HideStage()
    {
        if (stageScreen!=null) stageWaitForExit=true;
        stageScreen=null;
        var previous=stage;
        stage=null;
        previous?.Close();
        expandedGroup=null;
    }
}
