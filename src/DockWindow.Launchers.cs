using System.IO;
using System.Windows.Controls;

namespace IDock;

public partial class DockWindow
{
    // Group only the Dock presentation. Each window keeps its original target,
    // PID and creation time for activation, minimize and close validation.
    internal sealed record DockGroup(RunningApp Main, RunningApp? Launcher=null)
    {
        public bool IsActive(nint hwnd) => Main.IsActive(hwnd) || Launcher?.IsActive(hwnd)==true;
        public bool Contains(nint hwnd,int pid) =>
            Main.Windows.Any(w=>w.Handle==hwnd && w.Pid==pid) ||
            Launcher?.Windows.Any(w=>w.Handle==hwnd && w.Pid==pid)==true;
    }

    private static string RunningId(RunningApp app) => $"Running-{app.Windows[0].Pid}-{app.Windows[0].Handle}";

    internal Dictionary<string,DockGroup> GroupApplications()
    {
        var groups=new Dictionary<string,DockGroup>();
        var pinned=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var pin in pins)
        {
            var app=desktop.Apps.FirstOrDefault(pin.Matches);
            if (app==null) continue;
            pinned.Add(app.Id);
            groups[pin.Item.Id]=new(app);
        }

        // A manually chosen executable takes priority over automatic inference.
        // Never combine two different products just because they share a parent.
        var bodies=new Dictionary<string,RunningApp?>();
        foreach (var app in desktop.Apps)
        {
            if (pinned.Contains(app.Id)) continue;
            groups[RunningId(app)]=new(app);
            if (!app.CanPin) continue;
            var explicitPin=pins.FirstOrDefault(p=>p.LinkedApp!=null && p.Links(app));
            string? slot=explicitPin?.Item.Id;
            if (slot==null && app.LauncherPath!=null)
            {
                var candidates=pins.Where(p=>string.Equals(p.Target?.FileName,app.LauncherPath,
                    StringComparison.OrdinalIgnoreCase)).ToArray();
                if (candidates.Length==1 && candidates[0].Links(app)) slot=candidates[0].Item.Id;
                else if (candidates.Length==0 && !pinned.Contains(app.LauncherPath) &&
                    desktop.Apps.FirstOrDefault(a=>a.Id.Equals(app.LauncherPath,StringComparison.OrdinalIgnoreCase)) is { } launcher)
                    slot=RunningId(launcher);
            }
            if (slot!=null && !bodies.TryAdd(slot,app)) bodies[slot]=null;
        }
        foreach (var (slot,body) in bodies)
        {
            if (body==null || bodies.ContainsKey(RunningId(body))) continue;
            var launcher=groups.GetValueOrDefault(slot)?.Main;
            groups[slot]=new(body,launcher);
            groups.Remove(RunningId(body));
        }
        return groups;
    }

    private void AddLinkChoices(ContextMenu menu,RunningApp app)
    {
        if (!LauncherLinks.LocalExecutable(app.Id)) return;
        var choices=new MenuItem { Header="关联到固定的启动器" };
        foreach (var pin in pins)
        {
            if (!pin.CanLink || pin.LinkedApp!=null || pin.Matches(app)) continue;
            var entry=new MenuItem { Header=pin.Item.DisplayName, ToolTip=pin.Path ?? pin.Imported?.Source };
            entry.Click+=(_,_)=>SetLink(pin.Item.Id,app.Id,false);
            choices.Items.Add(entry);
        }
        if (choices.HasItems) menu.Items.Add(choices);
    }

    private void AddUnlinkChoice(ContextMenu menu,string id,DockGroup? group)
    {
        var pin=pins.Find(p=>p.Item.Id==id);
        if (pin?.CanLink!=true) return;
        if (pin.Separate)
            MenuAction(menu,"恢复自动关联",()=>SetLink(id,null,false));
        else if (pin.LinkedApp!=null || group!=null && !pin.Matches(group.Main))
        {
            var name=Path.GetFileNameWithoutExtension(pin.LinkedApp ?? group!.Main.Id);
            MenuAction(menu,$"取消关联 · {name}",()=>SetLink(id,null,true));
        }
    }

    private void SetLink(string id,string? path,bool separate)
    {
        int index=pins.FindIndex(p=>p.Item.Id==id);
        if (index<0 || !pins[index].CanLink) return;
        pins[index]=pins[index] with { LinkedApp=path, Separate=separate };
        Publish(null,true);
    }
}
