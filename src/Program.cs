using System.Windows.Threading;

namespace IDock;

internal static class Program
{
    [STAThread]
    public static int Main(string[] args)
    {
        if (args is ["--restore-window", ..]) return NativeWindows.RestoreOnce(args);
        if (args is ["--taskbar-guard", var parent]) return RunGuard(parent);
        App.Main();
        return Environment.ExitCode;
    }

    // WinEvents need a message loop, but the guard never renders any UI.
    private static int RunGuard(string parent)
    {
        var dispatcher=Dispatcher.CurrentDispatcher;
        int result=5;
        dispatcher.BeginInvoke(new Action(async () =>
        {
            try { result=await TaskbarGuard.RunAsync(parent); }
            finally { dispatcher.BeginInvokeShutdown(DispatcherPriority.Normal); }
        }));
        Dispatcher.Run();
        Timing.Close();
        return result;
    }
}
