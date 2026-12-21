using System.Diagnostics;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;

namespace IDock;

internal sealed class LiveGlass : IDisposable
{
    // A supplied pixel source is only used by rendering tests. It does
    // not acquire a screen DC or set window capture attributes.
    internal delegate bool PixelSource(PixelRect region,DesktopPixels.Consume consume);
    private readonly PixelSource? fixture;
    private sealed class Channel : IDisposable
    {
        private readonly DesktopPixels? sampler;
        private readonly PixelSource read;
        private GlassRegion? region;
        private LiveLens? lens;
        private readonly DesktopPixels.Consume consume;
        internal GlassBuffers? Buffers { get; private set; }
        private bool valid, rendered;
        private int failures;
        internal bool Changed { get; private set; }

        internal Channel(PixelSource? source)
        {
            consume=Render;
            if (source==null)
            {
                sampler=new DesktopPixels();
                read=sampler.Read;
            }
            else read=source;
        }
        private void Render(ReadOnlySpan<int> current)
        {
            using var block=Buffers!.Borrow();
            var previous=block.Previous;
            rendered = !valid || !current.SequenceEqual(previous);
            Changed = valid && rendered;
            if (!rendered) return;
            valid=false;
            lens!.Render(current,previous,block.Pixels);
            current.CopyTo(previous);
            valid=true;
        }

        internal bool Update(GlassRegion bounds, bool needsFrame, out LiveLens? frame)
        {
            frame = null;
            Changed=false;
            var capture=bounds.Capture;
            int size=capture.Width*capture.Height;
            // Moving to a new origin changes the source, not the optics.
            var geometry = bounds with { Box = new(0,0,bounds.Box.Width,bounds.Box.Height) };
            if (region != geometry)
            {
                int output=geometry.Box.Width*geometry.Box.Height;
                if (Buffers?.CaptureCount!=size || Buffers.OutputCount!=output)
                {
                    Buffers?.Dispose();
                    Buffers=new GlassBuffers(size,output);
                    Timing.SampleBuffer(size);
                }
                if (lens!=null && region is { } prior &&
                    prior with { Strength=geometry.Strength, Radius=geometry.Radius }==geometry)
                    lens.SetOptics(geometry.Radius,geometry.Strength);
                else lens = new LiveLens(geometry,externalOutput:true);
                region = geometry;
                valid = false;
            }
            try
            {
                if (read(capture,consume))
                {
                    failures=0;
                    frame=lens;
                    return rendered || needsFrame;
                }
            }
            catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or
                System.Runtime.InteropServices.COMException or InvalidOperationException)
            {
                // A display reset can interrupt a single DC. Let the other
                // monitors complete and reopen this DC on the next sample.
            }
            sampler?.Dispose();
            valid=false;
            Changed=false;
            if (failures>=3) return false;
            return ++failures==3;
        }
        public void Dispose()
        {
            sampler?.Dispose();
            Buffers?.Dispose();
            Buffers=null;
        }
    }

    private readonly record struct Job(GlassPanel Panel, GlassRegion Bounds, bool NeedsFrame, bool CheckPosition,long Generation);
    // One in-flight sample at a time. These collections can be recycled once
    // the UI has consumed the prior result, including during reverse motions.
    private readonly List<Job> jobs=[];
    private readonly HashSet<HwndSource> active=[];
    private readonly List<(Job Job,LiveLens? Frame,GlassBuffers? Buffers,bool Repaint)> changed=[];
    private readonly List<GlassPanel> expired=[];
    private readonly HashSet<HwndSource> excluded = [];
    private readonly HashSet<GlassPanel> panels = [];
    private readonly Dictionary<GlassPanel,Channel> channels = [];
    private readonly DispatcherTimer timer = new(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(40) };
    private readonly Dispatcher ui = Dispatcher.CurrentDispatcher;
    private Dispatcher? worker;
    private bool busy, stopped, started, haveChannels;
    private int still;
    private bool requested;
    private bool pending;
    private long lastMotion,lastSample;
    private int generation;
    private bool resetChannels;
    internal bool FollowingMotion { get; private set; }

    // Rendering only drives capture while real pixels change or a window
    // is being moved. A single outstanding job provides back pressure.
    internal void FollowMotion()
    {
        if (stopped || panels.Count==0 || !SystemParameters.ClientAreaAnimation ||
            RenderOptions.ProcessRenderMode==RenderMode.SoftwareOnly) return;
        lastMotion=Stopwatch.GetTimestamp();
        if (FollowingMotion) return;
        FollowingMotion=true;
        CompositionTarget.Rendering+=OnRendering;
    }

    private void EndMotion()
    {
        if (!FollowingMotion) return;
        FollowingMotion=false;
        CompositionTarget.Rendering-=OnRendering;
    }

    private void OnRendering(object? sender,EventArgs args)
    {
        if (stopped || panels.Count==0 || Stopwatch.GetElapsedTime(lastMotion).TotalMilliseconds>180)
        {
            EndMotion();
            return;
        }
        if (!busy && Stopwatch.GetElapsedTime(lastSample).TotalMilliseconds>=8) Tick();
    }

    // A sleep/resume or composition reset can invalidate a DC even when
    // monitor coordinates and DPI are unchanged. Reject the old in-flight
    // result and let the worker release its own GDI objects.
    internal void RefreshDisplay()
    {
        if (stopped || resetChannels) return;
        generation++;
        resetChannels=true;
        foreach (var src in excluded.ToArray())
            if (src.IsDisposed || src.Handle==0 ||
                !DesktopPixels.GetWindowDisplayAffinity(src.Handle,out uint flags) ||
                flags!=DesktopPixels.ExcludeFromCapture)
                excluded.Remove(src);
        RequestFrame();
    }

    internal void RequestFrame()
    {
        if (stopped) return;
        if (busy) { pending=true; return; }
        if (requested) return;
        requested = true;
        ui.BeginInvoke(DispatcherPriority.Loaded, () =>
        {
            requested = false;
            still = 0;
            timer.Interval = TimeSpan.FromMilliseconds(40);
            if (busy) pending=true;
            else Tick();
        });
    }

    public LiveGlass() : this(null) { }
    internal LiveGlass(PixelSource? source)
    {
        fixture=source;
        timer.Tick += (_,_) => Tick();
    }

    private void StartWorker()
    {
        started = true;
        var thread = new Thread(() =>
        {
            var dispatcher = Dispatcher.CurrentDispatcher;
            ui.BeginInvoke(() =>
            {
                if (stopped) dispatcher.BeginInvokeShutdown(DispatcherPriority.Normal);
                else { worker = dispatcher; Tick(); }
            });
            Dispatcher.Run();
        }) { IsBackground = true, Name = "iDock local glass" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }

    public void Watch(GlassPanel panel, bool on)
    {
        if (stopped) return;
        if (on) panels.Add(panel);
        else if (panels.Remove(panel))
        {
            // Retire a closing panel as soon as the last sample has been
            // consumed, even if all remaining surfaces have gone idle.
            if (panels.Count==0) EndMotion();
            RequestFrame();
        }
        if (on && !started) StartWorker();
        still = 0;
        timer.Interval = TimeSpan.FromMilliseconds(40);
        timer.Start();
    }

    // Only our own live glass windows may be excluded. Never sample our
    // last frame or show a black rectangle on pre-2004 Windows.
    private bool Exclude(HwndSource src)
    {
        if (excluded.Contains(src)) return true;
        if (!OperatingSystem.IsWindowsVersionAtLeast(10,0,19041) ||
            !DesktopPixels.GetWindowDisplayAffinity(src.Handle, out uint affinity) || affinity != 0 ||
            !DesktopPixels.SetWindowDisplayAffinity(src.Handle, DesktopPixels.ExcludeFromCapture)) return false;
        excluded.Add(src);
        return true;
    }

    private void Restore(HwndSource src)
    {
        if (!src.IsDisposed && src.Handle != 0)
            DesktopPixels.SetWindowDisplayAffinity(src.Handle,0);
        excluded.Remove(src);
    }

    private void Tick()
    {
        if (FollowingMotion && Stopwatch.GetElapsedTime(lastMotion).TotalMilliseconds>180) EndMotion();
        if (stopped || busy || worker == null) return;
        jobs.Clear();
        active.Clear();
        foreach (var panel in panels)
        {
            if (panel.Region() is { } bounds && PresentationSource.FromVisual(panel) is HwndSource src &&
                !src.IsDisposed && (fixture!=null || Exclude(src)))
            {
                active.Add(src);
                if (bounds.Material==Finish.Liquid)
                    bounds=bounds with { Insets=Display.ReflectionMargin(bounds.Box,(int)Math.Ceiling(5*bounds.Scale)) };
                jobs.Add(new(panel,bounds,panel.NeedsFrame,panel.CheckPosition,panel.CaptureGeneration));
            }
            else panel.DropFrame();
        }
        if (fixture==null && active.Count!=excluded.Count)
            foreach (var src in excluded.Where(s => !active.Contains(s)).ToArray()) Restore(src);
        if (panels.Count == 0) timer.Stop();
        if (jobs.Count==0 && !haveChannels && !resetChannels) return;
        haveChannels=jobs.Count!=0;
        lastSample=Stopwatch.GetTimestamp();
        busy = true;
        int epoch=generation;
        bool reset=resetChannels;
        resetChannels=false;
        worker.BeginInvoke(()=>Sample(epoch,reset));
    }

    private void ReleaseChannels()
    {
        foreach (var channel in channels.Values) channel.Dispose();
        channels.Clear();
    }

    private void Sample(int epoch,bool reset)
    {
        changed.Clear();
        bool rendered = false;
        bool motion=false;
        bool failed = false;
        try
        {
            if (reset) ReleaseChannels();
            expired.Clear();
            foreach (var panel in channels.Keys)
            {
                bool found=false;
                foreach (var job in jobs)
                    if (job.Panel==panel) { found=true; break; }
                if (!found) expired.Add(panel);
            }
            foreach (var removed in expired)
            {
                channels[removed].Dispose();
                channels.Remove(removed);
            }
            expired.Clear();
            foreach (var job in jobs)
            {
                if (!channels.TryGetValue(job.Panel, out var channel)) channels[job.Panel] = channel = new(fixture);
                bool repaint = channel.Update(job.Bounds,job.NeedsFrame,out var frame);
                motion |= channel.Changed;
                if (repaint || job.CheckPosition && frame!=null) changed.Add((job,frame,channel.Buffers,repaint));
                rendered |= repaint;
            }
        }
        catch (Exception e) when (e is InvalidOperationException or DllNotFoundException or EntryPointNotFoundException or System.ComponentModel.Win32Exception)
        { failed = true; }
        ui.BeginInvoke(() =>
        {
            if (stopped) return;
            if (failed) { Dispose(); return; }
            if (generation!=epoch)
            {
                changed.Clear();
                jobs.Clear();
                busy=pending=false;
                RequestFrame();
                return;
            }
            foreach (var (job, frame, buffers, repaint) in changed)
            {
                // Retain a moving preview through slider changes and slide-in.
                // Never reuse a frame across a theme or orientation change.
                if (job.Generation==job.Panel.CaptureGeneration && panels.Contains(job.Panel) &&
                    job.Panel.Region() is { } current &&
                    current.Material == job.Bounds.Material && current.Side == job.Bounds.Side &&
                    (current.Box == job.Bounds.Box || !job.Panel.HasFrame))
                {
                    if (frame==null) { job.Panel.DropFrame(); continue; }
                    using var block=buffers!.Borrow();
                    try
                    {
                        if (repaint) job.Panel.PresentPixels(job.Bounds,frame.Luminance,block.Pixels);
                        else job.Panel.CheckContrast(job.Bounds,block.Pixels);
                    }
                    catch (System.Runtime.InteropServices.COMException)
                    {
                        // WPF may lose a bitmap during a compositor reset.
                        // Keep other displays live and retry on the timer.
                        job.Panel.DropFrame();
                    }
                }
            }
            still = rendered ? 0 : still+1;
            if (motion) FollowMotion();
            var interval = TimeSpan.FromMilliseconds(still >= 18 ? 100 : 40);
            if (timer.Interval != interval) timer.Interval = interval;
            changed.Clear();
            jobs.Clear();
            busy=false;
            if (pending) { pending=false; RequestFrame(); }
        });
    }

    public void Dispose()
    {
        if (stopped) return;
        stopped = true;
        EndMotion();
        timer.Stop();
        foreach (var src in excluded.ToArray()) Restore(src);
        foreach (var panel in panels) panel.DropFrame();
        panels.Clear();
        worker?.BeginInvoke(() =>
        {
            ReleaseChannels();
            Dispatcher.CurrentDispatcher.BeginInvokeShutdown(DispatcherPriority.Background);
        });
    }
}
