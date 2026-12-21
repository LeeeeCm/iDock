using IDock;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;

internal sealed class CatalogChecks
{
    private readonly string root = Directory.CreateDirectory(Path.Combine(AppContext.BaseDirectory, "fixtures",
        Guid.NewGuid().ToString("N"))).FullName;
    private readonly string exe = Path.Combine(AppContext.BaseDirectory, "iDock.exe");
    private readonly TaskCompletionSource<ProgramList> slow = new();
    private int loads;
    private CancellationToken firstToken;

    private string Link(string folder, string name, string suffix = "")
    {
        string path = Path.Combine(Directory.CreateDirectory(Path.Combine(root, folder)).FullName, name + ".lnk");
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
        dynamic shortcut = shell.CreateShortcut(path);
        shortcut.TargetPath = exe;
        shortcut.Arguments = $"--sample={Environment.ProcessId}{suffix}";
        shortcut.Save();
        Marshal.FinalReleaseComObject(shortcut);
        Marshal.FinalReleaseComObject(shell);
        return path;
    }

    internal CatalogChecks()
    {
        Link("User", "Fixture Alpha");
        Link("Common", "Fixture Alpha");
        Link("User/Variant", "Fixture Alpha", "-second");
        Link("User", "Fixture Beta");
        Link("User", "Fixture Stale");
        File.WriteAllText(Path.Combine(root, "Common", "Broken.lnk"), "broken");
        File.WriteAllText(Path.Combine(root, "Common", "Ignored.url"), "ignored");
        Link("Outside", "Fixture Outside");
        var setup = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe"))
        {
            WorkingDirectory = root, UseShellExecute = false, CreateNoWindow = true,
            ArgumentList = { "-NoProfile", "-NonInteractive", "-Command",
                "New-Item -ItemType Junction -Path User/Redirect -Target (Resolve-Path Outside).Path -ErrorAction Stop | Out-Null" }
        };
        using var junction = Process.Start(setup)!;
        if (!junction.WaitForExit(10000) || junction.ExitCode != 0 ||
            !File.GetAttributes(Path.Combine(root, "User", "Redirect")).HasFlag(FileAttributes.ReparsePoint))
            throw new Exception("fixture junction not created");
        Console.WriteLine("Fixture directory junction created");
    }

    internal Task<ProgramList> Load(CancellationToken token)
    {
        if (++loads == 1) { firstToken = token; return slow.Task; }
        if (loads == 3) return Task.FromException<ProgramList>(new UnauthorizedAccessException());
        return Task.Run(() => ProgramsCatalog.Scan([Path.Combine(root, "User"), Path.Combine(root, "Common"),
            Path.Combine(root, "Missing")], token), token);
    }

    internal void Exercise(DockWindow d)
    {
        Timing.Enable();
        string log = Path.Combine(AppContext.BaseDirectory, $"timing-{Environment.ProcessId}.log");
        string Trace()
        {
            using var reader = new StreamReader(File.Open(log, FileMode.Open, FileAccess.Read, FileShare.ReadWrite));
            return reader.ReadToEnd();
        }
        void Wait(Func<bool> condition, string name)
        {
            var start = Stopwatch.StartNew();
            do
            {
                d.Dispatcher.Invoke(() => {}, DispatcherPriority.ApplicationIdle);
                if (condition()) { Console.WriteLine("PASS " + name); return; }
                Thread.Sleep(15);
            } while (start.ElapsedMilliseconds < 10000);
            throw new Exception(name);
        }
        void KeyPress(Key key) => d.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice,
            PresentationSource.FromVisual(d), Environment.TickCount, key) { RoutedEvent = Keyboard.PreviewKeyDownEvent });
        void Click(Button b) => b.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        void OpenApps() { Click(d.Launchpad); Click(d.AppsTab); }

        Wait(() => d.SearchBox.IsKeyboardFocused && d.Results.Items.Count == 3, "focus and responsive while loading");
        KeyPress(Key.Escape);
        Wait(() => firstToken.IsCancellationRequested && d.Launchpad.IsKeyboardFocused, "cancel pending load, return focus");
        OpenApps();
        d.SearchBox.Text = "fixture";
        Wait(() => d.Results.Items.Count == 4 && d.Notice.Text.Contains("部分"), "background scan, malformed and missing paths");
        Wait(() => d.Results.Items.Cast<DockWindow.Row>().All(row => !row.Label.Contains("Outside")), "junction excluded");
        slow.SetResult(new ProgramList([]));
        Wait(() => d.Results.Items.Count == 4, "late completion ignored");
        d.SearchBox.Text = "alpha";
        Wait(() => d.Results.Items.Count == 2 && d.Results.Items.Cast<DockWindow.Row>().Select(x => x.Label).Distinct().Count() == 2,
            "duplicate removed and same-name variants retained");
        KeyPress(Key.Down);
        Wait(() => d.Results.SelectedIndex == 1, "down");
        KeyPress(Key.Up);
        Wait(() => d.Results.SelectedIndex == 0, "up");
        d.SearchBox.Text = "absent";
        KeyPress(Key.Enter);
        Wait(() => d.Picker.IsVisible && d.Notice.Text.Contains("没有匹配"), "empty result inert");
        Click(d.Refresh);
        Wait(() => d.Notice.Text.Contains("无法读取"), "unauthorized load recoverable");
        Click(d.Refresh);
        d.SearchBox.Text = "stale";
        Wait(() => d.Results.Items.Count == 1, "reload");
        Link("User", "Fixture Stale", "-changed");
        KeyPress(Key.Enter);
        Wait(() => d.Notice.Text.Contains("失效") && d.Picker.IsVisible, "changed shortcut rejected");

        d.SearchBox.Text = "beta";
        Wait(() => d.Results.Items.Count == 1 && !Trace().Contains(" started "), "filter does not execute");
        KeyPress(Key.Enter);
        Wait(() => !d.Picker.IsVisible && Trace().Contains(" started "), "explicit confirm launches fixture");
        var id = int.Parse(Trace().Split('\n').Single(line => line.Contains(" started ")).Split(' ')[2]);
        using var child = Process.GetProcessById(id);
        // Process.Start can return before the loader has populated the
        // module list. Still require the exact path before any cleanup.
        if (!child.WaitForInputIdle(10000)) throw new Exception("fixture not ready");
        child.Refresh();
        if (!string.Equals(child.MainModule?.FileName, exe, StringComparison.OrdinalIgnoreCase))
            throw new Exception("Unexpected executable");
        try
        {
            Console.WriteLine($"PASS isolated sample PID={id}");
        }
        finally
        {
            if (!child.HasExited) child.Kill();
            child.WaitForExit();
        }
        OpenApps();
        d.SearchBox.Text = "Fixture";
        Wait(() => d.Results.Items.Count == 4, "open again");
    }
}
