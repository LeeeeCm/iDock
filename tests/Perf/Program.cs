using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using IDock;

class Perf
{
    static void Report(string label, List<double> ms)
    {
        if (ms.Count == 0) throw new InvalidOperationException("No " + label);
        ms.Sort();
        Console.WriteLine($"{label} n={ms.Count} p50={ms[(int)Math.Ceiling(ms.Count * .5) - 1]:F3} p95={ms[(int)Math.Ceiling(ms.Count * .95) - 1]:F3} max={ms[^1]:F3} ms");
    }

    static void Click(Button b) => b.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));

    [STAThread]
    static int Main()
    {
        var app = new Application();
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var list = new ProgramList(Enumerable.Range(0, 500).Select(i => new ProgramEntry($"Fixture {i:000}", $@"C:\{i}.lnk",
            new LaunchTarget($@"C:\Fixture{i}.exe"))).ToArray());
        var dock = new DockWindow(false, false, _ => Task.FromResult(list));
        dock.Show();
        dock.Activate();
        dock.Dispatcher.Invoke(() => {}, DispatcherPriority.ApplicationIdle);
        var open = new List<double>();
        var filter = new List<double>();
        for (int i = 0; i < 27; i++)
        {
            long begin = Stopwatch.GetTimestamp();
            dock.SetPicker(true, false);
            dock.UpdateLayout();
            if (i >= 3) open.Add(Stopwatch.GetElapsedTime(begin).TotalMilliseconds);
            if (dock.Results.Items.Count != 503) throw new Exception("Incorrect input count");
            begin = Stopwatch.GetTimestamp();
            dock.SearchBox.Text = "Fixture 20";
            dock.UpdateLayout();
            if (i >= 3) filter.Add(Stopwatch.GetElapsedTime(begin).TotalMilliseconds);
            if (dock.Results.Items.Count != 10) throw new Exception("Incorrect filter count");
            Click(dock.Cancel);
            dock.UpdateLayout();
        }
        Report("open apps with 500 inputs (UI through layout)", open);
        Report("filter 500 to 10 (UI through layout)", filter);
        var spring = new DockWindow.Spring();
        int hover = 0;
        do { spring.Step(1, .001, DockWindow.HoverRate); hover++; } while (spring.Position < .9 && hover < 1000);
        static int Cubic90(int total) => Enumerable.Range(1, total)
            .First(i => new CubicEase { EasingMode = EasingMode.EaseOut }.Ease((double)i / total) >= .9);
        Console.WriteLine($"iDock normalized time-to-90% (ms, 1ms simulation) hover={hover} pop={Cubic90(DockWindow.OpenMs)} opacity={Cubic90(DockWindow.FadeMs)}");
        var frames = new List<double>();
        var feedback = new List<double>();
        var gap = Stopwatch.StartNew();
        var sweep = Stopwatch.StartNew();
        var frame = new DispatcherFrame();
        int sequence = -1;
        bool waiting = false;
        long input = 0;
        TimeSpan last = TimeSpan.MinValue;
        void Render(object? sender, EventArgs args)
        {
            var t = ((RenderingEventArgs)args).RenderingTime;
            if (t == last) return;
            last = t;
            double delta = gap.Elapsed.TotalMilliseconds;
            gap.Restart();
            if (waiting)
            {
                if (sequence > 1) feedback.Add(Stopwatch.GetElapsedTime(input).TotalMilliseconds);
                waiting = false;
            }
            int ms = (int)sweep.ElapsedMilliseconds;
            if (ms > 500) frames.Add(delta);
            if (ms > 5300) { frame.Continue = false; return; }
            int phase = ms / 330;
            if (phase == sequence) return;
            sequence = phase;
            if (phase % 4 == 0) dock.Aim(43);
            else if (phase % 4 == 1) dock.Aim(265);
            else
            {
                input = Stopwatch.GetTimestamp();
                Click(dock.ControlCenter);
                waiting = true;
            }
        }
        CompositionTarget.Rendering += Render;
        Dispatcher.PushFrame(frame);
        CompositionTarget.Rendering -= Render;
        Report("control click to next WPF render callback", feedback);
        Report("WPF render interval during hover and transitions", frames);
        Console.WriteLine($"Intervals above 33.3 ms: {frames.Count(x => x > 33.3)} of {frames.Count}");
        dock.Close();
        app.Shutdown();
        return 0;
    }
}
