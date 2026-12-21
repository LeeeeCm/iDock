using IDock;
using System.Diagnostics;

internal static class RayChecks
{
    internal static void Run()
    {
        foreach(var (name,w,h,r,blur) in new[]{("Dock",800,70,17,4),("Menu",2560,31,0,6),("Panel",338,420,20,10)})
        {
            var region=new GlassRegion(new(0,0,w,h),false,r,blur,0,Finish.Liquid);
            var levels=new[]{0,25,50,75,100};
            var lens=levels.Select(k=>new LiveLens(region with {Strength=k})).ToArray();
            var frame=new int[w*h];
            var scratch=new int[w*h];
            var delta=new double[levels.Length];
            var steps=new double[levels.Length];
            const int count=8;
            for(int step=0;step<count;step++)
            {
                for(int y=0;y<h;y++)
                for(int x=0;x<w;x++)
                    frame[y*w+x]=((x+2*y+step*9)/52)%2==0 ? 0x113054 : 0xeac77b;
                foreach(var pane in lens) pane.Render(frame,scratch);
                for(int i=1;i<lens.Length;i++)
                for(int p=0;p<frame.Length;p++)
                {
                    int red=(lens[i].Pixels[p]>>16)&255;
                    delta[i]+=Math.Abs(red-(lens[0].Pixels[p]>>16&255));
                    steps[i]+=Math.Abs(red-(lens[i-1].Pixels[p]>>16&255));
                }
            }
            string Values(double[] v)=>string.Join("/",v.Select(d=>(d/(count*w*h)).ToString("F2")));
            var timer=Stopwatch.StartNew();
            long before=GC.GetAllocatedBytesForCurrentThread();
            for(int i=0;i<24;i++) lens[2].Render(frame,scratch);
            long bytes=GC.GetAllocatedBytesForCurrentThread()-before;
            Console.WriteLine($"{name} red MAE vs 0 {Values(delta)}, adjacent {Values(steps)}, mean={timer.Elapsed.TotalMilliseconds/24:F2}ms steadyBytes={bytes}");
            if (bytes!=0 || delta[^1]/(count*w*h)<15) throw new Exception("Weak effect or frame allocation");
            for(int i=1;i<levels.Length;i++)
                if (steps[i]/(count*w*h)<2 || delta[i]<=delta[i-1]) throw new Exception("Indistinct slider steps");
            var sweep=new LiveLens(region);
            foreach(int level in new[]{4,3,1,0,2,4})
            {
                long start=GC.GetAllocatedBytesForCurrentThread();
                sweep.SetStrength(levels[level]);
                sweep.Render(frame,scratch);
                if (GC.GetAllocatedBytesForCurrentThread()!=start || !sweep.Pixels.AsSpan().SequenceEqual(lens[level].Pixels))
                    throw new Exception("Stale profile or allocation on slider reversal");
            }
            var zeroBlur=new LiveLens(region with {Material=Finish.Frost});
            zeroBlur.Render(frame,scratch);
            if (!zeroBlur.Pixels.AsSpan().SequenceEqual(lens[0].Pixels)) throw new Exception("Nonzero displacement at zero");
            Console.WriteLine($"PASS {name} no displacement at zero, distinct levels, no allocations during sweep");
            foreach(int corner in new[]{0,25,16,4,23,0})
            {
                var reference=new LiveLens(region with {Radius=corner,Strength=72});
                reference.Render(frame,scratch);
                long first=GC.GetAllocatedBytesForCurrentThread();
                sweep.SetOptics(corner,72);
                sweep.Render(frame,scratch);
                if (GC.GetAllocatedBytesForCurrentThread()!=first || !sweep.Pixels.AsSpan().SequenceEqual(reference.Pixels))
                    throw new Exception("Corner edit allocated or changed output");
            }
            Console.WriteLine($"PASS {name} radius drag reused output and matched fresh lenses");
        }
    }
}
