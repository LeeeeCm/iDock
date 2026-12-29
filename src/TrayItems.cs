using System.Runtime.InteropServices;
using System.Windows.Automation;
using System.Windows.Media;

namespace IDock;

// Only borrow the accessibility data. Explorer's windows keep their original
// position, visibility and ownership throughout the lifetime of this panel.
internal sealed class TrayItems(WindowsPin[] pins)
{
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern nint FindWindow(string cls,string? title);
    [DllImport("user32",CharSet=CharSet.Unicode)] private static extern nint FindWindowEx(nint parent,nint after,string cls,string? title);
    [DllImport("user32")] private static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32")] private static extern nint GetShellWindow();
    private static nint Overflow => FindWindow("TopLevelWindowForOverflowXamlIsland",null);
    // Explorer creates its overflow tree lazily. In preview mode offer an
    // explicit handoff only when the real, visible taskbar owns the chevron.
    internal static bool NeedsOverflow => Overflow==0 && IsWindowVisible(FindWindow("Shell_TrayWnd",null));

    internal static bool OpenOverflow()
    {
        try
        {
            var shell=FindWindow("Shell_TrayWnd",null);
            if (!OwnedByShell(shell) || !IsWindowVisible(shell) || NativeVisible) return false;
            var bridge=Bridge(shell);
            if (!OwnedByShell(bridge)) return false;
            foreach (AutomationElement button in Buttons(bridge))
            {
                if (button.Current.AutomationId!="SystemTrayIcon" || !button.Current.IsEnabled ||
                    button.Current.Name is not ("显示隐藏的图标" or "显示隐藏图标" or "Show hidden icons") ||
                    !button.TryGetCurrentPattern(InvokePattern.Pattern,out var command)) continue;
                ((InvokePattern)command).Invoke();
                return true;
            }
        }
        catch (Exception e) when (Unavailable(e)) { }
        return false;
    }

    internal static bool NativeVisible => IsWindowVisible(Overflow);
    private static bool OwnedByShell(nint hwnd) => hwnd!=0 &&
        WindowTarget.GetWindowThreadProcessId(GetShellWindow(),out int pid)!=0 &&
        WindowTarget.GetWindowThreadProcessId(hwnd,out int owner)!=0 && owner==pid;
    private static nint Bridge(nint root)
    {
        nint child=FindWindowEx(root,0,"Windows.UI.Composition.DesktopWindowContentBridge",null);
        return child==0 ? root : child;
    }
    private static AutomationElementCollection Buttons(nint bridge) =>
        AutomationElement.FromHandle(bridge).FindAll(TreeScope.Descendants,
            new PropertyCondition(AutomationElement.ClassNameProperty,"SystemTray.NormalButton"));

    internal record Entry(string Key,string Name,ImageSource? Icon,Func<bool> Invoke,Func<bool> Context,string? Path,TrayService.Item? Live=null)
    {
        internal string? PreviousKey { get; init; }
        internal string? PanelPath { get; init; }
        internal AutomationElement? Element { get; init; }
        internal async Task<bool> Restore()
        {
            if (Path==null) return false;
            try
            {
                var windows=new NativeWindows();
                var target=new LaunchTarget(Path);
                var matches=await Task.Run(()=>windows.Find(target));
                return matches.Length==1 && await windows.Activate(target,matches[0])==ActionKind.Active;
            }
            catch (System.ComponentModel.Win32Exception) { return false; }
        }
    }
    // Prefer the live endpoint. A partial label match is enough to merge
    // artwork, but never enough to route a command to another icon.
    private readonly Dictionary<string,string> linked=[];
    internal List<Entry> Merge(List<Entry> fallback,TrayService.Item[] live)
    {
        var remaining=new List<Entry>(fallback);
        var result=new List<Entry>();
        foreach (var item in live)
        {
            bool Matches(string value,string tip) => tip.Length!=0 &&
                (value==tip || value.StartsWith(tip+" ",StringComparison.Ordinal) ||
                 value.EndsWith(" "+tip,StringComparison.Ordinal));
            int index=linked.TryGetValue(item.Key,out var key) ? remaining.FindIndex(e=>e.Key==key) : -1;
            if (index<0) index=remaining.FindIndex(e=>Matches(e.Name.Trim(),item.Name) || Matches(e.Name.Trim(),item.Initial));
            var other=index<0 ? null : remaining[index];
            if (other!=null)
            {
                linked[item.Key]=other.Key;
                remaining.RemoveAt(index);
            }
            if (!item.Target.Callable)
            {
                if (other!=null) result.Add(other with { Icon=item.Image??other.Icon });
                continue;
            }
            var name=item.Name.Length>0 ? item.Name : other?.Name ?? item.Initial;
            if (name.Length==0) name="后台应用";
            // Retain a verified Explorer route for a failed direct invocation.
            // Do not dispatch a context request based only on a fuzzy label match.
            var label=item.Name.Trim();
            var fallbackContext=label.Length>0 && other!=null && other.Name.Trim()==label &&
                fallback.Count(e=>e.Name.Trim()==label)==1 && live.Count(i=>i.Name.Trim()==label)==1
                ? other.Context : null;
            result.Add(new(item.Key,name,item.Image ?? other?.Icon,()=>false,fallbackContext ?? (()=>false),null,item)
                { PreviousKey=other?.Key });
        }
        // A delete can arrive before the next accessibility snapshot.
        foreach(var (key,value) in linked.ToArray())
        {
            if (live.Any(i=>i.Key==key)) continue;
            if (remaining.RemoveAll(e=>e.Key==value)==0) linked.Remove(key);
        }
        result.AddRange(remaining);
        return result;
    }

    private TraySnapshot? artwork;
    private HashSet<string> keys=[];
    internal static List<Entry> Read(WindowsPin[] pins) => new TrayItems(pins).Read() ?? [];
    internal List<Entry>? Read()=>Read(backedByApp:null);
    internal List<Entry>? Read(HashSet<string>? backedByApp)
    {
        try
        {
            nint shell=0;
            do { shell=FindWindowEx(0,shell,"Shell_TrayWnd",null); } while (shell!=0 && !OwnedByShell(shell));
            if (!OwnedByShell(shell)) return null;
            List<(string Key,string Name,nint Root,nint Bridge,int[] Id,AutomationElement Element)> active=[];
            foreach (var root in new[]{Overflow,shell})
            {
                if (!OwnedByShell(root)) continue;
                var bridge=Bridge(root);
                if (!OwnedByShell(bridge)) continue;
                foreach (AutomationElement icon in Buttons(bridge))
                {
                    if (root==shell && icon.Current.AutomationId!="NotifyItemIcon") continue;
                    string label=icon.Current.Name;
                    if (string.IsNullOrWhiteSpace(label) || !icon.TryGetCurrentPattern(InvokePattern.Pattern,out _)) continue;
                    var id=icon.GetRuntimeId();
                    if (id is not { Length:>0 }) continue;
                    active.Add(($"{bridge}-{string.Join(".",id)}",label,root,bridge,id,icon));
                }
            }
            if (artwork==null || active.Any(a=>!keys.Contains(a.Key))) artwork=new(pins);
            keys=active.Select(a=>a.Key).ToHashSet();
            return active.Select(a=>
            {
                bool needArtwork=backedByApp?.Contains(a.Key)!=true;
                return new Entry(a.Key,a.Name,needArtwork ? artwork.Find(a.Name) : null,
                    ()=>Call(a.Root,a.Bridge,a.Id,a.Name,false),()=>Call(a.Root,a.Bridge,a.Id,a.Name,true),
                    needArtwork ? artwork.ExactPath(a.Name) : null)
                    { Element=a.Element, PanelPath=needArtwork ? artwork.PanelPath(a.Name) : null };
            }).ToList();
        }
        catch (Exception e) when (Unavailable(e)) { return null; }
    }

    // Subscribe only to UIA items without a direct callback and only for the
    // lifetime of their panel. Coalesce bursts before revalidating identities.
    internal sealed class Changes : IDisposable
    {
        private readonly SemaphoreSlim signal=new(0,1);
        private readonly Dictionary<string,AutomationElement> watched=[];
        private void Notify(object sender,AutomationPropertyChangedEventArgs args)
        {
            try { signal.Release(); } catch (SemaphoreFullException) { }
        }
        internal async Task Wait(Entry[] fallback,CancellationToken token)
        {
            foreach (var key in watched.Keys.Where(k=>!fallback.Any(e=>e.Key==k)).ToArray()) Remove(key);
            foreach(var entry in fallback)
            {
                if (entry.Element==null || watched.ContainsKey(entry.Key)) continue;
                try
                {
                    Automation.AddAutomationPropertyChangedEventHandler(entry.Element,TreeScope.Element,Notify,
                        AutomationElement.NameProperty,AutomationElement.ItemStatusProperty,AutomationElement.HelpTextProperty);
                    watched[entry.Key]=entry.Element;
                }
                catch(Exception e) when (Unavailable(e) || e is NotSupportedException) { }
            }
            // Some providers never raise property events. Periodically reconcile
            // these items and check for newly added/removed entries.
            if (await signal.WaitAsync(fallback.Length==0 ? 2000 : 650,token).ConfigureAwait(false))
                await Task.Delay(24,token).ConfigureAwait(false);
        }
        private void Remove(string key)
        {
            if (!watched.Remove(key,out var element)) return;
            try { Automation.RemoveAutomationPropertyChangedEventHandler(element,Notify); }
            catch(Exception e) when (Unavailable(e) || e is NotSupportedException) { }
        }
        public void Dispose()
        {
            foreach(var key in watched.Keys.ToArray()) Remove(key);
        }
    }

    private static bool Call(nint root,nint bridge,int[] id,string name,bool context)
    {
        try
        {
            if (!OwnedByShell(root) || Bridge(root)!=bridge || !OwnedByShell(bridge)) return false;
            foreach (AutomationElement icon in Buttons(bridge))
            {
                if (!icon.GetRuntimeId().SequenceEqual(id) || !icon.Current.IsEnabled || icon.Current.Name!=name) continue;
                if (context) return TrayContext.Open(bridge,id);
                if (!icon.TryGetCurrentPattern(InvokePattern.Pattern,out var command)) return false;
                ((InvokePattern)command).Invoke();
                return true;
            }
        }
        catch (Exception e) when (Unavailable(e)) { }
        return false;
    }
    private static bool Unavailable(Exception e) => e is InvalidOperationException or COMException or ArgumentException or
        ElementNotAvailableException or ElementNotEnabledException or UnauthorizedAccessException or TimeoutException;
}
