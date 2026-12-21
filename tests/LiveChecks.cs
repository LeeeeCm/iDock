using IDock;
using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

internal static class LiveChecks
{
    internal static void Buffers()
    {
        // Liquid reference after introducing background-dependent edge rays.
        (long,double)[] reference=[
            (5241152031973247972L,129.39280043191056),
            (-4157307090189021199L,128.7590282382847),
            (-7447373298648974153L,126.81883828624734),
            (-3115912739425170431L,42.046875),
            (5062266504563096932L,129.72915078760164),
            (934796181250476189L,127.8100616158267),
            (5357344999812826095L,126.35351978944563),
            (1886582281619366977L,156.16796875)
        ];
        int shape=0;
        foreach(bool rotated in new[]{false,true})
        foreach(var (w,h) in new[]{(173,91),(96,377),(357,42),(5,5)})
        {
            var test=new LiveLens(new(new(0,0,w,h),rotated,64,9,100,Finish.Liquid));
            var source=Enumerable.Range(0,w*h).Select(i=>unchecked(i*0x13537)&0xffffff).ToArray();
            test.Render(source);
            using (var native=new GlassBuffers(source.Length,source.Length))
            {
                using var block=native.Borrow();
                var live=new LiveLens(new(new(0,0,w,h),rotated,64,9,100,Finish.Liquid),externalOutput:true);
                live.Render(source,block.Previous,block.Pixels);
                if (live.Luminance!=test.Luminance || !block.Pixels.SequenceEqual(test.Pixels))
                    throw new Exception("Released buffers changed output");
            }
            if (GlassBuffers.BytesInUse!=0) throw new Exception("Retained sample memory");
            long hash=17;
            foreach(var p in test.Pixels) hash=unchecked(hash*31+p);
            if ((hash,test.Luminance)!=reference[shape++]) throw new Exception("Mirrored pixels or luminance changed");
            Console.WriteLine($"shape={w}x{h} rotated={rotated} hash={hash} luminance={test.Luminance:R}");
        }
        int[] input=Enumerable.Range(0,2560*96).Select(i=>unchecked(i*0x13537)&0xffffff).ToArray();
        var old=new int[input.Length];
        foreach(var material in new[]{Finish.Liquid,Finish.Frost})
        foreach(bool side in new[]{false,true})
        {
            var region=new GlassRegion(new(0,0,2560,96),side,28,9,60,material);
            long before=GC.GetAllocatedBytesForCurrentThread();
            var lens=new LiveLens(region);
            var made=GC.GetAllocatedBytesForCurrentThread()-before;
            long checksum=17;
            var time=Stopwatch.StartNew();
            for(int i=0;i<8;i++)
            {
                lens.Render(input,old);
                foreach(var value in lens.Pixels) checksum=unchecked(checksum*31+value);
                input[257+i]^=0xffffff;
            }
            Console.WriteLine($"{material} side={side} bytes={made} checksum={checksum} 8frames={time.ElapsedMilliseconds}ms");
            long expected=material==Finish.Liquid
                ? (side ? -3161643852683071829L : 3423433617388369275L)
                : (side ? 2366702808735224526L : 3457728766467951808L);
            if (checksum!=expected || made>input.Length*4+(material==Finish.Liquid ? input.Length/2 : 0)+1024)
                throw new Exception("Changed optical output or excessive buffers");
            Console.WriteLine("PASS pixel parity and allocation bound");
        }
    }

    private static void CheckShadow()
    {
        if (SystemParameters.HighContrast) return;
        var panel=new GlassPanel { Margin=new Thickness(20), CornerRadius=new CornerRadius(16),ShadowRadius=12 };
        var root=new Grid { Children={panel} };
        root.Measure(new Size(140,96));
        root.Arrange(new Rect(0,0,140,96));
        int[] Capture(Finish style)
        {
            panel.Apply(style);
            root.UpdateLayout();
            var bitmap=new RenderTargetBitmap(140,96,96,96,PixelFormats.Pbgra32);
            bitmap.Render(root);
            var data=new int[140*96];
            bitmap.CopyPixels(data,140*4,0);
            return data;
        }
        var liquid=Capture(Finish.Liquid);
        if (liquid[48*140+70]!=0 || liquid[78*140+70]==0 || liquid[94*140+70]!=0 ||
            VisualTreeHelper.HitTest(root,new Point(70,78))?.VisualHit==panel ||
            Capture(Finish.Clear).Any(p=>p!=0))
            throw new Exception("Shadow changed the glass centre, hit area or clear mode");
        Console.WriteLine("PASS exterior shadow only, transparent centre and no input outside panel");
    }

    internal static void Run()
    {
        var app = new Application();
        CheckShadow();
        var back = new Window { Title = "iDock test pattern", WindowStyle = WindowStyle.None,
             Width = 320, Height = 210, Left = 220, Top = 210, Background = Brushes.Red, Topmost = true, ShowActivated = false };
        using var live = new LiveGlass();
        var sheet = new GlassPanel { CornerRadius = new CornerRadius(30) };
        var front = new Window { Title = "iDock test overlay", WindowStyle = WindowStyle.None, AllowsTransparency = true,
             Width = 200, Height = 120, Left = 250, Top = 245, Background = Brushes.Transparent, Content = sheet, Topmost = true, ShowActivated = false };
        try
        {
            back.Show();
            front.Resources["GlassScene"] = new GlassPanel.Scene(78,false,live);
            sheet.Apply(Finish.Liquid);
            front.Show();
            Display.SetWindowPos(new WindowInteropHelper(front).Handle,-1,250,245,200,120,0x10);
            void Pump(int ms)
            {
                var frame = new DispatcherFrame();
                var timeout = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(ms) };
                timeout.Tick += (_,_) => { timeout.Stop(); frame.Continue = false; };
                timeout.Start();
                Dispatcher.PushFrame(frame);
            }
            int[] Frame()
            {
                var result = new RenderTargetBitmap(200,120,96,96,PixelFormats.Pbgra32);
                result.Render(sheet);
                int[] data = new int[24000];
                result.CopyPixels(data,800,0);
                return data;
            }
            foreach (var brush in new[] { Brushes.Red, Brushes.Lime, Brushes.Blue, Brushes.White })
            {
                int before = sheet.FrameCount;
                back.Background = brush;
                var watch = Stopwatch.StartNew();
                var c = brush.Color;
                var expected = (c.R << 16) | (c.G << 8) | c.B;
                bool ready;
                do
                {
                    Pump(40);
                    ready = sheet.FrameCount > before && (Frame()[12100] & 0xffffff) == expected;
                } while (!ready && watch.ElapsedMilliseconds < 2400);
                if (!ready) throw new Exception($"Backdrop mismatch after {sheet.FrameCount} frames");
                Console.WriteLine($"PASS live behind overlay {brush} time={watch.ElapsedMilliseconds}ms");
            }
            Pump(350);
            int settled = sheet.FrameCount;
            Pump(450);
            if (settled != sheet.FrameCount) throw new Exception("Self-feedback while idle");
            Console.WriteLine("PASS unchanged surface has no feedback");
            // Animate our own background, count presented lens updates,
            // and check that the temporary fast path retires afterwards.
            var dynamicBrush=new SolidColorBrush(Colors.SteelBlue);
            var sweep=new System.Windows.Media.Animation.ColorAnimation(Colors.SteelBlue,Colors.Bisque,
                TimeSpan.FromMilliseconds(530)) { AutoReverse=true, RepeatBehavior=System.Windows.Media.Animation.RepeatBehavior.Forever };
            back.Background=dynamicBrush;
            dynamicBrush.BeginAnimation(SolidColorBrush.ColorProperty,sweep);
            Pump(310);
            int dynamicStart=sheet.FrameCount;
            var elapsed=Stopwatch.StartNew();
            Pump(1600);
            int updates=sheet.FrameCount-dynamicStart;
            Console.WriteLine($"real backdrop frames={updates} rate={updates/elapsed.Elapsed.TotalSeconds:F1}/s following={live.FollowingMotion}");
            if (updates<2) throw new Exception("Moving backdrop stalled");
            dynamicBrush.BeginAnimation(SolidColorBrush.ColorProperty,null);
            back.Background=Brushes.White;
            Pump(600);
            if (live.FollowingMotion) throw new Exception("Fast path still active over stationary background");
            Console.WriteLine("PASS live motion returned to idle");
            var originalSheet=sheet;
            sheet=new GlassPanel();
            front.Content=sheet;
            sheet.ApplyPanel(new DesktopPreferences { Finish=Finish.Liquid });
            sheet.RenderTransformOrigin=new(.82,.15);
            Pump(270);
            var resting=sheet.Region() ?? throw new Exception("Missing panel region");
            int initial=sheet.FrameCount, moving=0;
            foreach (var edge in Enum.GetValues<DockEdge>())
            {
                PanelMotion.Play(sheet,edge,false,true,180,180);
                Pump(70);
                if (sheet.RenderTransform.Value.M11 is >.95 and <1) moving++;
                if (sheet.Region()!=resting) throw new Exception("Capture resized during retreat "+edge);
                PanelMotion.Play(sheet,edge,true,true,190,145);
                Pump(55);
                if (sheet.Region()!=resting) throw new Exception("Capture resized during reversal "+edge);
                Pump(220);
            }
            if (moving==0 || sheet.FrameCount!=initial || !sheet.HasFrame || sheet.CacheMode!=null)
                throw new Exception($"Static background resampled during panel motion {initial}->{sheet.FrameCount}");
            Console.WriteLine($"PASS four panel reversals, stable full-resolution region, extra frames={sheet.FrameCount-initial}");
            int beforeLight=sheet.FrameCount;
            PanelMotion.Play(sheet,DockEdge.Top,true,false,500,120);
            back.Background=Brushes.Lime;
            Pump(240);
            if (sheet.FrameCount==beforeLight || sheet.Region()!=resting || (Frame()[12100]&0xffffff)!=0xff00)
                throw new Exception("Moving panel lost live backdrop");
            Console.WriteLine("PASS background changed during panel animation");
            Pump(320);
            sheet=originalSheet;
            front.Content=sheet;
            Pump(220);
            // Only a narrow light source outside the lower edge moves.
            // The actual window under the centre stays completely black.
            back.Background=Brushes.Black;
            var stripe=new Border { Width=42,Height=15,HorizontalAlignment=HorizontalAlignment.Left,
                VerticalAlignment=VerticalAlignment.Top,Margin=new Thickness(140,156,0,0),Background=Brushes.White };
            back.Content=stripe;
            back.UpdateLayout();
            var location=stripe.PointToScreen(new());
            var box=sheet.Region()!.Value.Box;
            if (!Display.GetWindowRect(new WindowInteropHelper(back).Handle,out var hostBounds))
                throw new Exception("Missing pattern window");
            int left=hostBounds.Left+box.Left+110-(int)location.X;
            int top=hostBounds.Top+box.Bottom+1-(int)location.Y;
            Display.Move(back,left,top);
            Pump(320);
            if (stripe.PointToScreen(new()).Y<=box.Bottom) throw new Exception("Stripe entered the pane");
            Console.WriteLine($"moving band at {stripe.PointToScreen(new())}, glass={sheet.Region()}");
            var a=Frame();
            Display.Move(back,left-50,top);
            Pump(320);
            var b=Frame();
            Console.WriteLine($"moved to {stripe.PointToScreen(new())}, frames={sheet.FrameCount}");
            int Glow(int[] data,int x) => data[118*200+x]&255;
            Console.WriteLine($"edge lights {Glow(a,80)}/{Glow(a,130)} to {Glow(b,80)}/{Glow(b,130)}");
            if (Glow(a,130)<=Glow(b,130)+5 || Glow(b,80)<=Glow(a,80)+5 || a[12100]!=b[12100])
                throw new Exception("Moving outside light did not travel along the edge");
            Console.WriteLine("PASS real background window moved, reflection shifted, centre unchanged");
            back.Content=null;
            Display.Move(back,220,210);
            back.Background=Brushes.Black;
            Pump(280);
            int Reflection() => Frame()[12*200+100]&255;
            int baseLight=Reflection();
            sheet.Illuminate(100);
            Pump(45);
            int midLight=Reflection();
            Pump(155);
            int fullLight=Reflection();
            sheet.Illuminate(null);
            Pump(70);
            int fading=Reflection();
            Pump(175);
            if (midLight<=baseLight || midLight>=fullLight || fading>=fullLight || fading<=baseLight ||
                Reflection()!=baseLight) throw new Exception($"Glint did not ease {baseLight}/{midLight}/{fullLight}/{fading}");
            Console.WriteLine($"PASS glint in and out {baseLight}/{midLight}/{fullLight}/{fading}/{Reflection()}");
            back.Background=Brushes.White;
            Pump(240);
            var text = new TextBlock { Text="iDock",FontSize=12,HorizontalAlignment=HorizontalAlignment.Left,
                VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(12,0,12,0) };
            text.SetResourceReference(TextBlock.ForegroundProperty,"Ink");
            GlassPanel.SetLocalContrast(text,true);
            sheet.Child=text;
            bool Dark() => text.Foreground is SolidColorBrush ink && ink.Color.R<80;
            foreach (var color in new[]{ Brushes.Black,Brushes.White,Brushes.Black,Brushes.White })
            {
                back.Background=color;
                Pump(300);
                if (Dark()!=(color==Brushes.White)) throw new Exception("No live contrast without clicks");
            }
            back.Background=new LinearGradientBrush
            {
                StartPoint=new(0,.5),EndPoint=new(1,.5),
                GradientStops={new(Colors.White,.5),new(Colors.Black,.5)}
            };
            Pump(430);
            if (!Dark()) throw new Exception("Light region should have dark text");
            int rendered=sheet.FrameCount;
            text.HorizontalAlignment=HorizontalAlignment.Right;
            Pump(390);
            if (Dark() || sheet.FrameCount!=rendered) throw new Exception("Moving text over static glass stayed stale or redrew background");
            Console.WriteLine("PASS no-click contrast follows background and relocated text without repaint");
            sheet.Child=null;
            back.Background=Brushes.White;
            Pump(300);
            settled=sheet.FrameCount;
            var rest = sheet.Region();
            sheet.SlidingRoot = sheet;
            foreach (var shift in new[] { new Vector(0,-400),new Vector(-500,0),new Vector(0,1800),new Vector(3000,0) })
            {
                sheet.RenderTransform = new TranslateTransform(shift.X,shift.Y);
                Pump(70);
                if (sheet.Region()!=rest || sheet.FrameCount!=settled)
                    throw new Exception($"Slide {shift} rest={rest} observed={sheet.Region()} frames={settled}->{sheet.FrameCount}");
            }
            sheet.RenderTransform=Transform.Identity;
            Console.WriteLine("PASS all four reveal directions retain in-screen sample bounds");
            sheet.Apply(Finish.Clear);
            sheet.Apply(Finish.Liquid);
            Pump(250);
            if (!sheet.HasFrame || settled == sheet.FrameCount) throw new Exception("Lost glass on quick theme switch");
            settled = sheet.FrameCount;
            Console.WriteLine("PASS quick theme switch restores static frame");
            sheet.Apply(Finish.Frost);
            Pump(550);
            var pixels = Frame();
            if (pixels[0] != 0 || pixels[199] != 0 || pixels[^1] != 0 || pixels[^200] != 0 || sheet.FrameCount == settled)
                throw new Exception("Frost clipping or capture failure");
            Console.WriteLine("PASS frosted corners transparent with active source");
            for (int i=0;i<35;i++)
            {
                front.Width = 115 + (i*17 % 108);
                front.Height = 70 + (i*31 % 72);
                Pump(55);
            }
            front.Width = 200;
            front.Height = 120;
            int changed = sheet.FrameCount;
            Pump(530);
            if (sheet.FrameCount <= changed || Frame()[12100] == 0) throw new Exception("No frame after resize");
            Console.WriteLine("PASS 35 consecutive size changes, final frame rendered");
            sheet.Apply(Finish.Liquid);
            back.Background = new LinearGradientBrush
            {
                StartPoint = new(0,.5), EndPoint = new(1,.5),
                GradientStops = { new(Colors.Red,.5), new(Colors.Blue,.5) }
            };
            foreach (var display in Display.All())
            {
                int x = display.Work.Left + 100, y = display.Work.Top + 130;
                int w = display.Px(200), h = display.Px(120);
                for (int i=0;i<2;i++)
                {
                    Display.Move(back,x-40,y-40,w+80,h+80);
                    Display.Move(front,x,y,w,h);
                    Pump(250);
                }
                var region = sheet.Region();
                if (region?.Box != new PixelRect(x,y,x+w,y+h) ||
                    Math.Abs(VisualTreeHelper.GetDpi(sheet).DpiScaleX-display.Scale) > .01)
                    throw new Exception($"Unexpected screen sample {region} at {display.Scale}");
                int[] split = Frame();
                int edge = split[12100];
                if ((split[12050] & 0xffffff) != 0xff0000 || (split[12150] & 0xffffff) != 0xff ||
                    (edge & 255) < 25 || (edge >> 16 & 255) < 25)
                    throw new Exception($"Split or blurred boundary mismatch on {display.Scale}");
                Console.WriteLine($"PASS physical sample x={x} y={y} {w}x{h} scale={display.Scale} red, blurred boundary, blue");
            }
            sheet.Apply(Finish.Clear);
            Pump(120);
            if (Frame().Any(p=>p!=0)) throw new Exception("Clear left a residual frame");
            if (!DesktopPixels.GetWindowDisplayAffinity(new WindowInteropHelper(front).Handle, out var flag) || flag != 0)
                throw new Exception("Capture exclusion was not cleared");
            Console.WriteLine("PASS clear no tint or old frame");
        }
        finally { front.Close(); back.Close(); }
    }
}
