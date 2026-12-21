using IDock;
using System.Diagnostics;
using System.Windows;
using System.Windows.Media;
using System.Windows.Threading;
using static SurfaceChecks;

internal static class GlassFlowChecks
{
    // Exercise frame pacing and recovery without desktop screenshots.
    internal static void Run()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        int motion=0,fail=0,reads=0;
        var input=new int[1024*512];
        var counter=Stopwatch.StartNew();
        bool Read(PixelRect rect,DesktopPixels.Consume consume)
        {
            bool left=rect.Left<450;
            if (left && Volatile.Read(ref fail)!=0)
                throw new System.ComponentModel.Win32Exception(6);
            int size=rect.Width*rect.Height;
            var pixels=input.AsSpan(0,size);
            int phase=Volatile.Read(ref motion)==0 ? 0 : (int)(counter.ElapsedMilliseconds/3);
            for(int x=0;x<rect.Width;x++)
                pixels[x]=(x+phase)%130<65 ? 0x172c44 : 0xe5eaf4;
            for(int y=1;y<rect.Height;y++)
                pixels[..rect.Width].CopyTo(pixels[(rect.Width*y)..]);
            consume(pixels);
            Interlocked.Increment(ref reads);
            return true;
        }
        using var glass=new LiveGlass(Read);
        Window Make(int x,Finish finish)
        {
            var panel=new GlassPanel {CornerRadius=new CornerRadius(19)};
            var w=new Window { Left=x,Top=140,Height=75,Width=336,WindowStyle=WindowStyle.None,
                AllowsTransparency=true,ShowInTaskbar=false,ShowActivated=false,Content=panel };
            w.Resources["GlassScene"]=new GlassPanel.Scene(76,true,glass);
            panel.Apply(finish);
            w.Show();
            return w;
        }
        var first=Make(28,Finish.Liquid);
        var other=Make(720,Finish.Frost);
        var a=(GlassPanel)first.Content;
        var b=(GlassPanel)other.Content;
        void Until(Func<bool> ok,string label,int ms=2200)
        {
            var sw=Stopwatch.StartNew();
            while(!ok() && sw.ElapsedMilliseconds<ms) Pump(15);
            if(!ok()) throw new Exception(label);
        }
        try
        {
            Until(()=>a.HasFrame && b.HasFrame,"No initial frame");
            int start=a.FrameCount;
            Volatile.Write(ref motion,1);
            glass.FollowMotion();
            var duration=Stopwatch.StartNew();
            Pump(1400);
            double rate=(a.FrameCount-start)/duration.Elapsed.TotalSeconds;
            Console.WriteLine($"motion frames={a.FrameCount-start} rate={rate:F1}/s tier={RenderCapability.Tier>>16}");
            if (!glass.FollowingMotion || rate<=25) throw new Exception("No dynamic acceleration");
            Volatile.Write(ref fail,1);
            Until(()=>!a.HasFrame,"No fallback after invalid capture");
            int frost=b.FrameCount;
            Until(()=>b.FrameCount>frost+2,"Healthy surface stopped");
            Volatile.Write(ref fail,0);
            Until(()=>a.HasFrame,"No recovery");
            Console.WriteLine("PASS failed capture isolated from frost and recovered");
            Volatile.Write(ref motion,0);
            Until(()=>!glass.FollowingMotion,"Rendering subscription did not stop");
            Pump(200);
            int count=a.FrameCount;
            Pump(390);
            if (count!=a.FrameCount) throw new Exception("Redrew a still frame");
            Console.WriteLine("PASS idle glass sleeps");
            for(int i=0;i<32;i++)
            {
                a.ResetCapture();
                first.Width=305+i%4*10;
                glass.RefreshDisplay();
                glass.RefreshDisplay();
                Pump(13);
            }
            Until(()=>a.HasFrame && b.HasFrame,"Display refresh stalled");
            Console.WriteLine("PASS 32 simulated display resets and resizes");
            for(int i=0;i<75;i++)
            {
                a.Visibility=Visibility.Collapsed;
                Pump(5);
                a.Visibility=Visibility.Visible;
                a.Illuminate(i*4);
                Pump(6);
            }
            Until(()=>a.HasFrame,"Reopen stalled");
            Console.WriteLine("PASS 75 hide/reopen cycles");
            first.Close();other.Close();
            Until(()=>GlassBuffers.BytesInUse==0 && !glass.FollowingMotion,"Orphaned buffer or rendering handler");
            int final=Volatile.Read(ref reads);
            Pump(260);
            if(final!=Volatile.Read(ref reads)) throw new Exception("Sampler still active");
            Console.WriteLine("PASS idle after last close, zero capture buffers");
        }
        finally
        {
            if(first.IsVisible) first.Close();
            if(other.IsVisible) other.Close();
        }
    }
}
