using System.ComponentModel;
using Microsoft.Win32.SafeHandles;
using System.Runtime.InteropServices;
using System.Text;

namespace IDock;

internal sealed partial class NativeWindows : IWindows
{
    private delegate bool Visit(nint window, nint data);
    [DllImport("user32")] private static extern bool EnumWindows(Visit callback, nint data);
    [DllImport("user32")] private static extern bool IsWindowVisible(nint window);
    [DllImport("user32")] private static extern nint GetWindow(nint window, int command);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint window, out int pid);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetWindowText(nint window, StringBuilder text, int capacity);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetClassName(nint window, StringBuilder text, int capacity);
    [DllImport("user32")] private static extern bool IsIconic(nint window);
    [DllImport("user32",SetLastError=true)] private static extern bool ShowWindowAsync(nint window, int command);
    [DllImport("user32")] private static extern bool SetForegroundWindow(nint window);
    [DllImport("user32")] private static extern bool IsWindowEnabled(nint window);
    [DllImport("user32")] private static extern nint GetLastActivePopup(nint window);
    [DllImport("user32")] private static extern nint GetForegroundWindow();
    [DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(nint window, int attribute, out int value, int size);
    [DllImport("kernel32", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int GetPackageFamilyName(SafeProcessHandle process, ref int length, StringBuilder family);
    [DllImport("kernel32")] private static extern SafeProcessHandle OpenProcess(int access, bool inherit, int pid);
    [DllImport("kernel32", CharSet = CharSet.Unicode)]
    private static extern bool QueryFullProcessImageName(SafeProcessHandle process, int flags, StringBuilder path, ref int size);
    [DllImport("kernel32")]
    private static extern bool GetProcessTimes(SafeProcessHandle process, out long born, out long end, out long kernel, out long user);

    private static bool Matches(LaunchTarget target, SafeProcessHandle process, nint window, string title)
    {
        if (target == LaunchTarget.Files)
        {
            var cls = new StringBuilder(128);
            GetClassName(window, cls, cls.Capacity);
            if (cls.ToString() is not ("CabinetWClass" or "ExploreWClass")) return false;
        }
        if (target == LaunchTarget.Sample && title != "iDock " + target.Argument) return false;
        int length = 1024;
        var path = new StringBuilder(length);
        if (QueryFullProcessImageName(process, 0, path, ref length) &&
            string.Equals(path.ToString(), target.FileName, StringComparison.OrdinalIgnoreCase)) return true;
        string? expected = target == LaunchTarget.Notes ? "Microsoft.WindowsNotepad_8wekyb3d8bbwe"
            : target == LaunchTarget.Calculator ? "Microsoft.WindowsCalculator_8wekyb3d8bbwe" : null;
        if (expected == null) return false;
        int size = 128;
        var family = new StringBuilder(size);
        return GetPackageFamilyName(process, ref size, family) == 0 && family.ToString() == expected;
    }

    private static WindowRef? Inspect(LaunchTarget target, nint handle)
    {
        if (!IsWindowVisible(handle) || (target != LaunchTarget.Sample && !IsApp(handle)) ||
            GetWindowThreadProcessId(handle, out int pid) == 0 || pid == Environment.ProcessId) return null;
        if (DwmGetWindowAttribute(handle, 14, out int cloaked, sizeof(int)) == 0 && cloaked != 0) return null;
        var text = new StringBuilder(512);
        if (GetWindowText(handle, text, text.Capacity) == 0) return null;
        var title = text.ToString();
        using var process = OpenProcess(0x1000, false, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        if (process.IsInvalid || !Matches(target, process, handle, title) ||
            !GetProcessTimes(process, out long born, out _, out _, out _)) return null;
        return new(handle, pid, born, title);
    }

    public WindowRef[] Find(LaunchTarget target)
    {
        var matches = new List<WindowRef>();
        if (!EnumWindows((handle, _) =>
        {
            if (Inspect(target, handle) is { } item) matches.Add(item);
            return true;
        }, 0)) throw new Win32Exception();
        return matches.ToArray();
    }

    internal static bool SameWindow(WindowRef selected, WindowRef? current) =>
        current != null && current.Handle == selected.Handle && current.Pid == selected.Pid &&
        current.Born == selected.Born;

    internal static nint ForegroundHandle => GetForegroundWindow();

    internal static WindowRef? StartOrigin(nint handle) => IsIconic(handle) ? null : WindowIdentity(handle);

    internal static WindowRef? WindowIdentity(nint handle)
    {
        if (handle==0 || GetWindowThreadProcessId(handle,out int pid)==0 || pid==Environment.ProcessId ||
            !IsWindowVisible(handle) || DwmGetWindowAttribute(handle,14,out int cloaked,sizeof(int))==0 && cloaked!=0)
            return null;
        using var process=OpenProcess(0x1000,false,pid);
        if (process.IsInvalid || !GetProcessTimes(process,out long born,out _,out _,out _)) return null;
        return new(handle,pid,born,string.Empty);
    }

    internal static void ReturnFromStart(WindowRef? origin,nint panel)
    {
        if (origin!=null && SameWindow(origin,StartOrigin(origin.Handle)) && ForegroundHandle==panel)
            SetForegroundWindow(origin.Handle);
    }

    // A disabled owner cannot accept input. Follow only its own visible,
    // enabled modal dialog, never an unrelated window of the same process.
    private static nint FocusTarget(WindowRef selected)
    {
        var root=selected.Handle;
        if (IsWindowEnabled(root)) return root;
        bool Valid(nint popup)
        {
            if (popup==0 || popup==root || !IsWindowVisible(popup) || !IsWindowEnabled(popup) ||
                GetWindowThreadProcessId(popup,out int pid)==0 || pid!=selected.Pid ||
                (GetStyle(popup,-20)&0x08000000)!=0 ||
                DwmGetWindowAttribute(popup,14,out int cloaked,sizeof(int))==0 && cloaked!=0) return false;
            for (int depth=0;depth<8 && popup!=0;depth++)
            {
                popup=GetWindow(popup,4); // GW_OWNER
                if (popup==root) return true;
            }
            return false;
        }
        var dialog=GetLastActivePopup(root);
        if (Valid(dialog)) return dialog;
        dialog=GetWindow(root,6); // GW_ENABLEDPOPUP
        return Valid(dialog) ? dialog : 0;
    }

    public Task<ActionKind> Activate(LaunchTarget target, WindowRef selected)
    {
        var handle=selected.Handle;
        if (!SameWindow(selected,Inspect(target,handle))) return Task.FromResult(ActionKind.Stale);
        var origin=GetForegroundWindow();
        bool restoring=IsIconic(handle);
        var focus=FocusTarget(selected);
        if (!restoring && focus!=0 && origin==focus && !IsIconic(focus)) return Task.FromResult(ActionKind.Active);
        // Make the first request in the user's input turn. Do not wait for
        // a remote window to finish restoring on the dispatcher.
        bool restoreDenied=restoring && !ShowWindowAsync(handle,9) && Marshal.GetLastWin32Error()==5;
        if (restoreDenied)
        {
            // Windows can allow a window's own Restore command across integrity
            // levels even when it denies changing the show state directly.
            if (!SameWindow(selected,Inspect(target,handle))) return Task.FromResult(ActionKind.Stale);
            const uint WM_SYSCOMMAND=0x0112;
            const int SC_RESTORE=0xF120;
            if (IsIconic(handle)) PostMessage(handle,WM_SYSCOMMAND,SC_RESTORE,0);
        }
        if (focus!=0 && focus!=handle && IsIconic(focus)) ShowWindowAsync(focus,9);
        Timing.Mark("focus-request",handle);
        if (focus!=0) SetForegroundWindow(focus);
        return Task.Run(()=>FinishActivation(target,selected,origin,restoreDenied));
    }

    private static async Task<ActionKind> FinishActivation(LaunchTarget target,WindowRef selected,nint origin,bool restoreDenied)
    {
        nint handle=selected.Handle;
        bool Valid()=>SameWindow(selected,Inspect(target,handle));
        int attempts=0;
        for (int i=0;i<40;i++)
        {
            nint foreground=GetForegroundWindow();
            nint focus=FocusTarget(selected);
            if (focus!=0 && foreground==focus && !IsIconic(focus) && !IsIconic(handle))
                return Valid() ? ActionKind.Active : ActionKind.Stale;
            // Never chase focus after the user switches to a third window.
            if (foreground!=0 && foreground!=origin && foreground!=handle && foreground!=focus &&
                GetWindowThreadProcessId(foreground,out int owner)!=0 && owner!=Environment.ProcessId) break;
            if (attempts<2 && i>=(attempts==0 ? 2 : 9) && focus!=0 && !IsIconic(handle))
            {
                if (!Valid()) return ActionKind.Stale;
                // SW_SHOW preserves the current placement, including maximized windows.
                if (++attempts==2 && !IsIconic(focus)) ShowWindowAsync(focus,5);
                SetForegroundWindow(focus);
            }
            await Task.Delay(10).ConfigureAwait(false);
        }
        if (!Valid()) return ActionKind.Stale;
        return restoreDenied && IsIconic(handle) ? ActionKind.RestoreDenied : ActionKind.Denied;
    }
}
