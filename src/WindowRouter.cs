namespace IDock;

internal sealed record WindowRef(nint Handle, int Pid, long Born, string Title, nint Monitor = default);
internal enum ActionKind { Started, Pending, Choose, Active, Stale, Denied, RestoreDenied, Error }
internal record Route(ActionKind Kind, string? Error = null, WindowRef[]? Choices = null, WindowRef? Retry = null);

internal interface IWindows
{
    WindowRef[] Find(LaunchTarget target);
    Task<ActionKind> Activate(LaunchTarget target, WindowRef selected);
}

internal sealed class WindowRouter(IWindows windows)
{
    private readonly Dictionary<LaunchTarget, long> pending = new();

    public async Task<Route> Open(LaunchTarget target, WindowRef? selected = null, Display? screen=null)
    {
        if (selected == null)
        {
            // Different profiles or tools may share a host executable.
            var found = target.Argument != null && target != LaunchTarget.Sample
                ? Array.Empty<WindowRef>() : windows.Find(target);
            if (found.Length == 0)
            {
                if (pending.GetValueOrDefault(target) > Environment.TickCount64)
                    return new(ActionKind.Pending);
                pending[target] = long.MaxValue;
                string? error;
                try { error = await target.LaunchAsync(screen); }
                finally { pending.Remove(target); }
                if (error != null) return new(ActionKind.Error, error);
                pending[target] = Environment.TickCount64 + 5000;
                return new(ActionKind.Started);
            }
            pending.Remove(target);
            if (found.Length > 1) return new(ActionKind.Choose, Choices: found);
            selected = found[0];
        }

        if (screen!=null && windows is NativeWindows && selected.Monitor!=screen.Handle)
            NativeWindows.Place(target,selected,screen);
        var result = await windows.Activate(target, selected);
        return result switch
        {
            ActionKind.Active => new(result),
            ActionKind.Stale => new(result, "窗口已变化，请重新选择"),
            ActionKind.RestoreDenied => new(result, "Windows 拒绝恢复此窗口",Retry:selected),
            _ => new(result, "窗口暂时无法切到前台", Retry:selected)
        };
    }
}
