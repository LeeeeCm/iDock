using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace IDock;

internal readonly record struct Tray(nint Handle, int Process, bool Primary);

internal interface ITrayWindows
{
    Tray[] Visible();
    bool Exists(Tray bar);
    bool Shown(Tray bar);
    bool SetVisible(Tray bar, bool visible);
}

// Only the Explorer shell in this session can supply a taskbar.
internal sealed class ExplorerTrays : ITrayWindows
{
    [DllImport("user32")] private static extern nint GetShellWindow();
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint hwnd, out int pid);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern nint FindWindowEx(nint parent, nint after, string cls, string? title);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetClassName(nint hwnd, StringBuilder name, int length);
    [DllImport("user32")] private static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32")] private static extern bool ShowWindowAsync(nint hwnd, int command);
    private static string Class(bool primary) => primary ? "Shell_TrayWnd" : "Shell_SecondaryTrayWnd";

    public Tray[] Visible()
    {
        var result = new List<Tray>();
        if (GetWindowThreadProcessId(GetShellWindow(), out int shell) == 0) return [];
        try
        {
            using var process = Process.GetProcessById(shell);
            if (!string.Equals(process.MainModule?.FileName, LaunchTarget.Files.FileName, StringComparison.OrdinalIgnoreCase))
                return [];
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException or ArgumentException)
        { return []; }
        foreach (bool primary in new[] { true, false })
        {
            nint hwnd = 0;
            while ((hwnd = FindWindowEx(0, hwnd, Class(primary), null)) != 0)
            {
                var bar = new Tray(hwnd, shell, primary);
                if (Exists(bar) && Shown(bar)) result.Add(bar);
            }
        }
        return result.OrderBy(x => x.Handle).ToArray();
    }

    public bool Exists(Tray bar)
    {
        var name = new StringBuilder(64);
        return GetWindowThreadProcessId(GetShellWindow(), out var shell) != 0 && shell == bar.Process &&
               GetWindowThreadProcessId(bar.Handle, out var pid) != 0 && pid == shell &&
               GetClassName(bar.Handle, name, name.Capacity) > 0 && name.ToString() == Class(bar.Primary);
    }

    public bool Shown(Tray bar) => IsWindowVisible(bar.Handle);

    public void HideAgain(Tray bar)
    {
        if (!Shown(bar) || !Exists(bar)) return;
        // A full ShowWindow transition can cause another auto-hide animation.
        // Make only the visibility change, without moving or activating it.
        if (!Display.SetWindowPos(bar.Handle,0,0,0,0,0,0x4297)) ShowWindowAsync(bar.Handle,0);
    }

    public bool SetVisible(Tray bar, bool visible)
    {
        if (!Exists(bar)) return false;
        if (Shown(bar) == visible) return true;
        ShowWindowAsync(bar.Handle, visible ? 8 : 0); // SW_SHOWNA / SW_HIDE
        for (int i = 0; i < 25 && Exists(bar); i++)
        {
            if (Shown(bar) == visible) return true;
            if (i%4==3) ShowWindowAsync(bar.Handle,visible ? 8 : 0);
            Thread.Sleep(12);
        }
        return false;
    }
}

internal sealed class TaskbarLease(ITrayWindows windows, Tray[] snapshot)
{
    public bool Acquire()
    {
        if (snapshot.Count(t => t.Primary) != 1 || !snapshot.SequenceEqual(windows.Visible())) return false;
        if (Maintain()) return true;
        Restore();
        return false;
    }

    public bool Maintain() => snapshot.All(t => windows.Exists(t) && (!windows.Shown(t) || windows.SetVisible(t, false)));

    public bool Restore()
    {
        bool ok = true;
        foreach (var bar in snapshot)
            if (windows.Exists(bar) && !windows.Shown(bar)) ok &= windows.SetVisible(bar, true);
        return ok;
    }
}

// The guard owns the hide operation. EOF covers abrupt parent death. The
// heartbeat also covers a hung UI thread even if the process is still alive.
internal sealed class TaskbarGuard : IDisposable
{
    private readonly ExplorerTrays windows = new();
    private Process? guard;
    private TaskbarLease? fallback;
    private TaskbarOpacity? fallbackOpacity;
    private NativeTaskbarMode? fallbackMode;
    private Display[] baseline=[];
    private bool reserveMenu;
    private bool stopping;
    internal event Action? Exited;
    public Tray[] Bars { get; private set; } = [];
    private static string Key(Tray[] list) => string.Join(",", list.Select(x => $"{x.Process}/{x.Handle}/{x.Primary}"));

    public bool Start(bool topBar)
    {
        if (guard != null || Environment.ProcessPath is not { } exe) return false;
        Bars = windows.Visible();
        if (Bars.Count(t => t.Primary) != 1) return false;
        reserveMenu=topBar;
        baseline=Display.All();
        fallbackMode=new(Bars.Single(b=>b.Primary));
        try
        {
            guard = Process.Start(new ProcessStartInfo(exe)
            {
                UseShellExecute = false, CreateNoWindow = true,
                RedirectStandardInput = true, RedirectStandardOutput = true,
                ArgumentList = { "--taskbar-guard", Environment.ProcessId.ToString() }
            });
            if (guard == null) return false;
            guard.Exited+=(_,_)=>Exited?.Invoke();
            guard.EnableRaisingEvents=true;
            fallbackOpacity=new TaskbarOpacity(windows,Bars);
            fallback = new(windows, Bars);
            guard.StandardInput.WriteLine(Key(Bars)+(topBar ? "|menu" : "|dock"));
            guard.StandardInput.Flush();
            var ready = guard.StandardOutput.ReadLineAsync();
            if (ready.Wait(TimeSpan.FromSeconds(5)) && ready.Result == "ready" && Pulse()) return true;
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or IOException or InvalidOperationException or AggregateException) { }
        Dispose();
        return false;
    }

    public bool Pulse(bool? topBar=null)
    {
        try
        {
            if (guard == null || guard.HasExited)
            {
                Timing.Mark("guard-exit",guard?.ExitCode??-1);
                return false;
            }
            reserveMenu=topBar??reserveMenu;
            guard.StandardInput.WriteLine(reserveMenu ? "live-menu" : "live-dock");
            guard.StandardInput.Flush();
            return true;
        }
        catch (Exception ex) when (ex is IOException or InvalidOperationException) { return false; }
    }

    public void OnShow(nint hwnd)
    {
        if (stopping || guard == null || guard.HasExited) return;
        foreach (var tray in Bars)
            if (tray.Handle == hwnd)
            {
                Timing.Mark("tray-show", hwnd);
                windows.HideAgain(tray);
            }
    }

    public void Dispose()
    {
        if (guard == null) return;
        stopping = true;
        try { guard.StandardInput.Close(); }
        catch (IOException) { }
        if (!guard.WaitForExit(3000) || guard.ExitCode!=0)
        {
            Timing.Mark("guard-release-exit",guard.HasExited ? guard.ExitCode : -1);
            fallbackOpacity?.Dispose();
            MenuReservations.RestoreAfterGuardFailure(baseline);
            fallbackMode?.Restore(true);
        }
        guard.Dispose();
        guard = null;
        fallbackOpacity?.Dispose();
        fallbackOpacity=null;
        fallback?.Restore();
        fallback = null;
    }

    public static async Task<int> RunAsync(string parentId)
    {
        if (!Console.IsInputRedirected || !Console.IsOutputRedirected || !int.TryParse(parentId, out int id)) return 2;
        try
        {
            using var parent = Process.GetProcessById(id);
            if (Environment.GetEnvironmentVariable("IDOCK_TEST_GUARD")=="1") Timing.Enable();
            if (!string.Equals(parent.MainModule?.FileName, Environment.ProcessPath, StringComparison.OrdinalIgnoreCase)) return 2;
            var windows = new ExplorerTrays();
            using var input = new StreamReader(Console.OpenStandardInput());
            Task<string?> Read() => input.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(6));
            var init=await Read();
            var snapshot=windows.Visible();
            // A recently released Explorer taskbar can still be animating.
            for (int i=0;i<12 && init!=Key(snapshot)+"|menu" && init!=Key(snapshot)+"|dock";i++)
            {
                await Task.Delay(40);
                snapshot=windows.Visible();
            }
            var key=Key(snapshot);
            if (parent.HasExited || snapshot.Count(t=>t.Primary)!=1 || (init!=key+"|menu" && init!=key+"|dock")) return 3;
            var lease = new TaskbarLease(windows, snapshot);
            var mode=new NativeTaskbarMode(snapshot.Single(t=>t.Primary));
            using var reservations=new MenuReservations(()=>snapshot.Any(windows.Shown));
            using var opacity=new TaskbarOpacity(windows,snapshot);
            try
            {
                if (!mode.Apply()) return 7;
                bool menu=init==key+"|menu";
                async Task<bool> Hide()
                {
                    for (int i=0;i<3;i++)
                    {
                        if (lease.Maintain()) return true;
                        if (parent.HasExited || snapshot.Any(t=>!windows.Exists(t))) return false;
                        await Task.Delay(60);
                    }
                    return false;
                }
                if (!await Hide()) return 4;
                opacity.Maintain();
                // Listen on the guard's own dispatcher. Explorer may raise its
                // secondary bar during an appbar resize while the host is busy.
                using var events = new DesktopEvents(() => { }, hwnd =>
                {
                    foreach (var bar in snapshot)
                        if (bar.Handle == hwnd)
                        {
                            if (!TaskbarOpacity.Transparent(bar)) opacity.Maintain();
                            windows.HideAgain(bar);
                            reservations.CheckAfterTrayChange();
                        }
                }, snapshot[0].Process);
                bool ApplyWorkArea(bool enabled)
                {
                    bool ok=reservations.Update(enabled);
                    opacity.Maintain();
                    foreach (var bar in snapshot) windows.HideAgain(bar);
                    return ok;
                }
                if (!ApplyWorkArea(menu)) return 8;
                Console.WriteLine("ready");
                Console.Out.Flush();
                while (!parent.HasExited && await Read() is string line && (line=="live-menu" || line=="live-dock"))
                {
                    // A transient show flag while alpha is zero must not tear
                    // down every display's reservation. Retry on the next pulse.
                    if (snapshot.Any(t=>!windows.Exists(t))) return 6;
                    if (!ApplyWorkArea(line=="live-menu")) return 8;
                    if (snapshot.Any(t=>windows.Shown(t) && !TaskbarOpacity.Transparent(t)) &&
                        !await Hide()) return 6;
                }
            }
            finally
            {
                try { reservations.Dispose(); }
                finally
                {
                    opacity.Dispose();
                    mode.Restore();
                    for (int i = 0; i < 3 && !lease.Restore(); i++) Thread.Sleep(100);
                }
            }
            return 0;
        }
        catch (Exception ex) when (ex is IOException or ArgumentException or InvalidOperationException or TimeoutException
                                        or System.ComponentModel.Win32Exception) { return 5; }
    }
}
