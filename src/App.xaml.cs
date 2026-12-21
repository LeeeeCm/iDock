using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Threading;

namespace IDock;

public partial class App : Application
{
    private Mutex? instance;
    private DesktopHost? desktop;

    [DllImport("user32", CharSet=CharSet.Unicode)]
    private static extern nint FindWindow(string className,string? title);

    protected override async void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        bool sample = e.Args is [var arg] && arg.StartsWith("--sample=", StringComparison.Ordinal);
        bool probe = e.Args.Contains("--probe");
        if (e.Args.Contains("--timing")) Timing.Enable();
        if (!probe && !sample)
        {
            bool preview = e.Args.Contains("--preview");
            ShutdownMode = ShutdownMode.OnExplicitShutdown;
            if (!preview)
            {
                instance = new Mutex(true, @"Local\iDock.Desktop.v1", out bool created);
                if (!created) { instance.Dispose(); instance = null; Shutdown(); return; }
            }
            desktop = new(e.Args.Contains("--reduce-motion"), preview);
            // Choose the compositor before creating either monitor's HWND.
            // Do not recreate a live hardware surface mid-animation.
            if (desktop.Preferences.LowMemory || e.Args.Contains("--low-memory"))
                System.Windows.Media.RenderOptions.ProcessRenderMode=System.Windows.Interop.RenderMode.SoftwareOnly;
            Timing.Mark("software-composition",(long)System.Windows.Media.RenderOptions.ProcessRenderMode);
            // A login shortcut may run while Explorer is still creating its taskbar.
            // Normal launches pay no delay. Keep the existing fail-safe if the shell never arrives.
            if (!preview && FindWindow("Shell_TrayWnd",null)==0)
            {
                var end=Environment.TickCount64+10000;
                var trays=new ExplorerTrays();
                while (Environment.TickCount64<end && !trays.Visible().Any(bar=>bar.Primary))
                    await Task.Delay(200);
                if (Dispatcher.HasShutdownStarted) return;
            }
            desktop.Start(!preview);
            desktop.RegisterIcon();
            return;
        }
        Window window = sample
            ? new Window { Title = "iDock " + e.Args[0], Width = 260, Height = 100,
                ShowActivated = false, ShowInTaskbar = false, Content = "iDock launch test" }
            : new DockWindow(probe, e.Args.Contains("--reduce-motion") || !SystemParameters.ClientAreaAnimation);
        if (probe || sample)
        {
            var timeout = new DispatcherTimer { Interval = TimeSpan.FromSeconds(30) };
            timeout.Tick += (_, _) => { timeout.Stop(); window.Close(); };
            window.Closed += (_, _) => timeout.Stop();
            timeout.Start();
        }
        window.Show();
    }

    protected override void OnExit(ExitEventArgs e)
    {
        desktop?.Dispose();
        instance?.ReleaseMutex();
        instance?.Dispose();
        base.OnExit(e);
    }
}
