using System.Runtime.InteropServices;

namespace IDock;

// Out-of-context WinEvents run on the subscribing UI thread. Coalesce noisy
// window events in the host, except for an Explorer bar reappearing.
internal sealed class DesktopEvents : IDisposable
{
    private delegate void Observe(nint hook, uint kind, nint hwnd, int obj, int child, uint thread, uint time);
    [DllImport("user32")] private static extern nint SetWinEventHook(uint first, uint last, nint module,
        Observe callback, uint process, uint thread, uint flags);
    [DllImport("user32")] private static extern bool UnhookWinEvent(nint hook);
    private readonly Observe callback;
    private readonly nint[] hooks;

    public DesktopEvents(Action refresh, Action<nint> shown, int trayPid = 0, Action? resize = null, Action? move = null)
    {
        callback = (_, kind, hwnd, obj, child, _, _) =>
        {
            if (trayPid!=0)
            {
                // Explorer may slide a bar or change its visibility state
                // without raising a separate OBJID_WINDOW show notification.
                if (hwnd!=0 && child==0) shown(hwnd);
                return;
            }
            if (hwnd == 0 || obj != 0 || child != 0) return;
            if (kind is 0x000A or 0x000B) { move?.Invoke(); return; }
            if (kind == 0x800B) { resize?.Invoke(); return; }
            if (kind == 0x8002) shown(hwnd);
            refresh();
        };
        nint Hook(uint first, uint last) => SetWinEventHook(first, last, 0, callback, (uint)trayPid, 0, 2);
        hooks = trayPid == 0 ? [Hook(3, 3), Hook(0x000A,0x000B), Hook(0x16, 0x17), Hook(0x8001, 0x8003), Hook(0x800B,0x800B)] :
            [Hook(0x8002,0x8002),Hook(0x800A,0x800B)];
    }

    public void Dispose()
    {
        foreach (var hook in hooks) if (hook != 0) UnhookWinEvent(hook);
        GC.KeepAlive(callback);
    }
}
