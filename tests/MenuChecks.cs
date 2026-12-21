using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;
using IDock;

internal static class MenuChecks
{
    [DllImport("user32")] private static extern nint GetForegroundWindow();
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint hwnd, out int pid);
    [DllImport("user32")] private static extern nint CreateMenu();
    [DllImport("user32")] private static extern nint CreatePopupMenu();
    [DllImport("user32")] private static extern bool SetMenu(nint hwnd, nint menu);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern bool AppendMenu(nint h, uint flags, nint id, string label);
    [DllImport("user32")] private static extern bool EnableMenuItem(nint menu, uint command, uint state);

    public static void Fixture()
    {
        var app = new Application();
        var window = new Window { Title = "Fixture menu", Width = 300, Height = 190, ShowInTaskbar = true };
        window.SourceInitialized += (_, _) =>
        {
            var source = (HwndSource)PresentationSource.FromVisual(window);
            var menu = CreateMenu();
            var sub = CreatePopupMenu();
            if (!AppendMenu(sub, 0, 31, "&Demo\tCtrl+1") || !AppendMenu(sub, 3, 32, "Unavailable") ||
                !AppendMenu(menu, 0x10, sub, "&Sample") || !SetMenu(source.Handle, menu)) throw new Exception("SetMenu");
            source.AddHook((nint hwnd, int msg, nint w, nint l, ref bool handled) =>
            {
                if (msg == 0x111 && w == 31 && l == 0)
                {
                    EnableMenuItem(sub, 31, 1);
                    window.Title = "Fixture invoked";
                    handled = true;
                }
                return 0;
            });
        };
        var timeout = new DispatcherTimer { Interval = TimeSpan.FromSeconds(20) };
        timeout.Tick += (_, _) => window.Close();
        timeout.Start();
        app.Run(window);
    }

    public static void Run(MenuBar bar, Action<FrameworkElement, string> capture)
    {
        using var process = Process.Start(new ProcessStartInfo(Environment.ProcessPath!, "--menu-fixture") { UseShellExecute = false })!;
        try
        {
            void Wait(Func<bool> condition)
            {
                var timer = Stopwatch.StartNew();
                while (!condition())
                {
                    if (timer.ElapsedMilliseconds > 6000) throw new Exception("Fixture timeout");
                    bar.Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
                    Thread.Sleep(20);
                }
            }
            Wait(() => { process.Refresh(); return process.MainWindowTitle == "Fixture menu"; });
            var target = new LaunchTarget(Environment.ProcessPath!);
            var window = new NativeWindows().Find(target).Single(x => x.Pid == process.Id);
            var root = AppMenus.GetMenu(window.Handle);
            var heading = AppMenus.Read(root).Single();
            var items = AppMenus.Read(heading.SubMenu);
            MenuEntry[] path = [heading, items[0]];
            if (heading.Label != "Sample" || items[0].Label != "Demo\tCtrl+1" || !AppMenus.Current(window.Handle, path) ||
                AppMenus.Current(window.Handle, [heading, items[1]]) || AppMenus.Current(window.Handle, [heading, items[0] with { Id = 41 }]))
                throw new Exception("Native menu validation");
            var owner = new RunningApp(target.FileName, "Sample app", target, [window], null);
            bar.Update(new([owner], window.Handle));
            if (bar.AppHeadings.Children.Count != 1 || bar.Files.IsVisible) throw new Exception("Menu not mirrored");
            ((Button)bar.AppHeadings.Children[0]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Wait(() => bar.OpenMenu?.IsOpen == true);
            var popup = bar.OpenMenu!;
            bar.Dispatcher.Invoke(() => {}, DispatcherPriority.ApplicationIdle);
            popup.UpdateLayout();
            capture(popup, "commands");
            if (((MenuItem)popup.Items[1]).IsEnabled) throw new Exception("Disabled item exposed");
            var action = (MenuItem)popup.Items[0];
            // With automated input the OS may deny foreground to the test
            // process. Request focus only on this fixture's own menu item.
            // On a non-input desktop there is no foreground HWND and
            // UIA SetFocus can wait indefinitely. Still exercise the
            // command and verify the normal denied-dispatch behavior.
            var foreground=GetForegroundWindow();
            if (foreground!=0 && foreground!=new WindowInteropHelper(bar).Handle)
            {
                try { System.Windows.Automation.AutomationElement.FromHandle(new WindowInteropHelper(bar).Handle).SetFocus(); }
                catch (InvalidOperationException) { }
            }
            Console.WriteLine("Fixture before command active=" + bar.IsActive + " valid=" + AppMenus.Current(window.Handle, path));
            action.RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
            Wait(() => bar.LastCommand != null);
            Console.WriteLine("Command route=" + bar.LastCommand);
            GetWindowThreadProcessId(GetForegroundWindow(), out int front);
            Console.WriteLine($"Fixture focus in test={front == Environment.ProcessId}, sample={front == process.Id} open={popup.IsOpen}");
            if (bar.LastCommand == ActionKind.Denied && front != Environment.ProcessId && front != process.Id)
            {
                process.Refresh();
                if (process.MainWindowTitle != "Fixture menu" || !AppMenus.Current(window.Handle, path))
                    throw new Exception("Denied dispatch changed fixture");
                Console.WriteLine("PASS foreground refusal leaves fixture unchanged");
                Console.WriteLine("SKIP live command acknowledgment: foreground unavailable");
                if (Environment.GetEnvironmentVariable("IDOCK_REQUIRE_COMMAND") == "1")
                    throw new Exception("Native foreground required");
                return;
            }
            if (bar.LastCommand != ActionKind.Active) throw new Exception("Fixture command failed " + bar.LastCommand);
            Wait(() => { process.Refresh(); return process.MainWindowTitle == "Fixture invoked"; });
            if (AppMenus.Current(window.Handle, path)) throw new Exception($"Stale menu entry {AppMenus.Read(heading.SubMenu)[0]}");
            bar.Update(DesktopState.Empty);
            if (bar.AppHeadings.Children.Count != 0 || !bar.Files.IsVisible) throw new Exception("Fallback missing");
            Console.WriteLine("PASS classic application menu, guarded invocation, stale/disabled rejection and fallback");
        }
        finally
        {
            if (!process.HasExited && (!process.CloseMainWindow() || !process.WaitForExit(2500))) process.Kill();
            process.WaitForExit();
        }
    }
}
