using IDock;
using System.Diagnostics;
using System.Windows;
using System.Windows.Media;
using System.Windows.Interop;
using System.Windows.Threading;

internal static class TargetChecks
{
    internal static void Run()
    {
        var app = new Application();
        var back = new Window { Background=Brushes.Black,Width=620,Height=1040,Left=570,Top=160,
            WindowStyle=WindowStyle.None,ShowInTaskbar=false,ShowActivated=false,Topmost=true };
        var front = new Window { Background=Brushes.Magenta,Width=400,Height=220,Left=680,Top=530,Topmost=true };
        back.Show();
        front.Show();
        var handle = new WindowInteropHelper(front).Handle;
        using var sample = new DesktopPixels();
        var pixels=new int[900];
        void Pump(int ms)
        {
            var frame=new DispatcherFrame();
            var timer=new DispatcherTimer { Interval=TimeSpan.FromMilliseconds(ms) };
            timer.Tick+=(_,_)=>{timer.Stop();frame.Continue=false;};
            timer.Start();
            Dispatcher.PushFrame(frame);
        }
        Display.Move(back,570,160,620,1040);
        Display.Move(front,680,530,400,220);
        Pump(350);
        if (!sample.Read(new(880,200,881,1100),pixels) || pixels.Count(p=>(p&0xffffff)==0xff00ff)<100)
            throw new Exception("Color marker obscured before motion test");
        int[] Motion(WindowState target)
        {
            var path=new List<int>();
            front.WindowState=target;
            var time=Stopwatch.StartNew();
            while(time.ElapsedMilliseconds<400)
            {
                Pump(4);
                if (!sample.Read(new(880,200,881,1100),pixels)) continue;
                int count=0,sum=0;
                for(int i=0;i<pixels.Length;i++)
                    if ((pixels[i]&255)>60 && (pixels[i]>>16&255)>60 && (pixels[i]>>8&255)<25) {count++;sum+=i;}
                if (count>=8) path.Add(200+sum/count);
            }
            Console.WriteLine($"{target} y={string.Join(',',path.Distinct().Take(24))}");
            return path.ToArray();
        }
        try
        {
            using var hook=new WindowTarget(back,h=>h==handle?new(850,1340,910,1400):null);
            var shrink=Motion(WindowState.Minimized);
            var grow=Motion(WindowState.Normal);
            Console.WriteLine($"shell replies={hook.Replies}");
            if (hook.Replies<2 || shrink.DefaultIfEmpty().Max()<760 || grow.DefaultIfEmpty().Max()<760)
                throw new Exception("Did not observe motion toward bottom");
            Console.WriteLine("PASS native minimize and restore move toward bottom");
        }
        finally {front.Close();back.Close();}
    }
}
