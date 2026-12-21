using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Media;

namespace IDock;

internal static class Timing
{
    private static StreamWriter? log;
    public static void Enable()
    {
        try
        {
            log = new StreamWriter(Path.Combine(AppContext.BaseDirectory, $"timing-{Environment.ProcessId}.log"))
                { AutoFlush = true };
            if (Application.Current is { } app) app.Exit += (_, _) => Close();
            Mark("frequency", Stopwatch.Frequency);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { log = null; }
    }

    private static long buffers, pixels;
    internal static void SampleBuffer(int count)
    {
        if (log==null) return;
        Interlocked.Increment(ref buffers);
        Interlocked.Add(ref pixels,count);
    }

    internal static void Close()
    {
        if (log==null) return;
        Mark("sample-buffers",Interlocked.Read(ref buffers));
        Mark("sample-pixels",Interlocked.Read(ref pixels));
        Mark("managed-allocated",GC.GetTotalAllocatedBytes());
        Mark("exit");
        log?.Dispose();
        log=null;
    }

    public static void Mark(string phase, long value = 0)
    {
        if (log == null) return;
        try { log.WriteLine($"{Stopwatch.GetTimestamp()} {phase} {value}"); }
        catch (IOException) { log = null; }
    }
}

public sealed class LaunchLight : FrameworkElement
{
    private bool? success;

    public void SetResult(bool result)
    {
        success = result;
        Timing.Mark("state");
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext context)
    {
        if (success is null) return;
        Timing.Mark("draw-begin");
        context.DrawEllipse(success.Value ? Brushes.Aquamarine : Brushes.Salmon, null, new Point(3, 3), 3, 3);
        Timing.Mark("draw-recorded");
    }
}
