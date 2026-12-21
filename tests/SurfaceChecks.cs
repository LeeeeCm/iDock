using IDock;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;

internal static class SurfaceChecks
{
    private static void CheckStartGesture()
    {
        foreach(int win in new[]{0x5b,0x5c})
        {
            var gesture=new StartGesture();
            if (gesture.Step(win,true) || gesture.Step(win,false) || gesture.Step(win,false) ||
                !gesture.Step(win,true) || gesture.Step(win,true))
                throw new Exception("Repeat or unmatched Win release");
            if (gesture.Step(win,false,true) || gesture.Step(win,true))
                throw new Exception("Modified Win");
            foreach (int key in new[]{0x45,0x44,0x4c,0x09,0x10,0x53,0x11,0x12,0x5b+0x5c-win})
            {
                if (gesture.Step(win,false) || gesture.Step(key,false) || gesture.Step(key,true) ||
                    gesture.Step(win,false) || gesture.Step(win,true))
                    throw new Exception($"Win chord {key}");
                if (gesture.Step(win,false) || gesture.Step(key,false) || gesture.Step(win,true) || gesture.Step(key,true))
                    throw new Exception($"Reverse release {key}");
            }
            if (gesture.Step(win,false) || !gesture.Step(win,true)) throw new Exception("Tap after chord");
        }
        Console.WriteLine("PASS both Win keys, repeat, overlapping modifiers, shortcuts and release order");
    }

    internal static void StartArt()
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(true,true,sessionCommand:_=>throw new Exception("Unexpected dispatch"));
        var dock=new DockWindow(false,true,_=>Task.FromResult(new ProgramList([])),host);
        dock.Show();
        Pump(140);
        var screen=Display.All().First(m=>m.Primary);
        Display.Move(dock,screen.Work.Left+screen.Px(60),screen.Work.Bottom-screen.Px(140));
        Pump(100);
        try
        {
            var panel=new BarPanel(null,dock.Start,dock,host);
            panel.Theme(host.Preferences with {Finish=Finish.Frost});
            panel.Open(PanelPage.Start);
            Pump(460);
            var view=panel.Scene;
            int w=(int)Math.Ceiling(view.ActualWidth),h=(int)Math.Ceiling(view.ActualHeight);
            var result=new System.Windows.Media.Imaging.RenderTargetBitmap(w*2,h,96,96,PixelFormats.Pbgra32);
            for(int i=0;i<2;i++)
            {
                if (i==1)
                {
                    panel.ShutDownSession.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    if(!panel.PowerPrompt.IsVisible) throw new Exception("Missing confirmation");
                    Pump(160);
                }
                var visual=new DrawingVisual();
                using(var dc=visual.RenderOpen())
                {
                    var box=new Rect(w*i,0,w,h);
                    dc.DrawRectangle(new SolidColorBrush(Color.FromRgb(171,193,221)),null,box);
                    dc.DrawRectangle(new VisualBrush(view) { ViewboxUnits=BrushMappingMode.Absolute,Viewbox=new Rect(0,0,w,h),Stretch=Stretch.Fill },null,box);
                }
                result.Render(visual);
            }
            var png=new System.Windows.Media.Imaging.PngBitmapEncoder();
            png.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(result));
            System.IO.Directory.CreateDirectory("docs/evidence/desktop");
            using var file=System.IO.File.Create("docs/evidence/desktop/start-power.png");
            png.Save(file);
            Console.WriteLine("PASS sample Start menu and power confirmation");
            panel.Close();
        }
        finally { dock.Close(); }
    }

    private static IEnumerable<MenuArtwork> Images(DependencyObject parent)
    {
        if (parent is MenuArtwork image) yield return image;
        for(int i=0;i<VisualTreeHelper.GetChildrenCount(parent);i++)
            foreach(var child in Images(VisualTreeHelper.GetChild(parent,i))) yield return child;
    }
    internal static void Pump(int milliseconds)
    {
        var frame=new DispatcherFrame();
        var timer=new DispatcherTimer { Interval=TimeSpan.FromMilliseconds(milliseconds) };
        timer.Tick+=(_,_)=>{timer.Stop();frame.Continue=false;};
        timer.Start();
        Dispatcher.PushFrame(frame);
    }

    private static PixelRect Bounds(Window window)
    {
        if (!Display.GetWindowRect(new WindowInteropHelper(window).Handle,out var area)) throw new Exception("No panel bounds");
        return area;
    }

    internal static void Run()
    {
        CheckStartGesture();
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        var sent=new List<SessionAction>();
        var pending=new TaskCompletionSource<bool>();
        Task<bool> Simulate(SessionAction action)
        {
            sent.Add(action);
            return action==SessionAction.Restart ? pending.Task : Task.FromResult(false);
        }
        using var host=new DesktopHost(false,true,sessionCommand:Simulate);
        static void Click(Button b)=>b.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        foreach(var action in new[]{SessionAction.Restart,SessionAction.ShutDown})
        {
            var info=SessionCommands.ShutdownRequest(action);
            if(info.FileName!=System.IO.Path.Combine(Environment.SystemDirectory,"shutdown.exe") ||
                info.UseShellExecute || !info.CreateNoWindow ||
                !info.ArgumentList.SequenceEqual(new[]{action==SessionAction.Restart?"/r":"/s","/t","0"}))
                throw new Exception("Unexpected power command");
        }
        host.Start(false);
        Pump(850);
        var dock=(DockWindow)app.MainWindow;
        var bar=app.Windows.OfType<MenuBar>().Single();
        var monitor=Display.All().First().Bounds;
        foreach(var edge in Enum.GetValues<DockEdge>())
        {
            host.Change(host.Preferences with { Edge=edge });
            Pump(230);
            dock.Start.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Pump(650);
            var panel=app.Windows.OfType<BarPanel>().Single(p=>p.Title=="开始");
            if(!panel.LockSession.IsVisible || !panel.SleepSession.IsVisible || !panel.RestartSession.IsVisible || !panel.ShutDownSession.IsVisible)
                throw new Exception("No power controls");
            var footer=panel.PowerStrip.PointToScreen(new());
            int before=sent.Count;
            Click(panel.ShutDownSession);
            if (!panel.PowerPrompt.IsVisible || sent.Count!=before || !panel.CancelPower.IsKeyboardFocusWithin)
                throw new Exception("Unsafe confirmation");
            Click(panel.CancelPower);
            Click(panel.ConfirmPower);
            if (sent.Count!=before || !panel.PowerChoices.IsVisible) throw new Exception("Stale confirmation");
            Click(panel.ShutDownSession);
            Click(panel.ConfirmPower);
            if (sent.Count!=before+1 || sent.Last()!=SessionAction.ShutDown || panel.ConfirmPower.IsVisible ||
                !panel.PowerPrompt.IsVisible) throw new Exception("Missing failure state");
            Click(panel.CancelPower);
            Click(panel.LockSession);
            if(sent.Count!=before+2 || sent.Last()!=SessionAction.Lock) throw new Exception("Lock action");
            Click(panel.CancelPower);
            Click(panel.SleepSession);
            if(sent.Count!=before+3 || sent.Last()!=SessionAction.Sleep || !panel.PowerPrompt.IsVisible ||
                panel.ConfirmPower.IsVisible || !panel.PowerMessage.Text.Contains("睡眠"))
                throw new Exception("Sleep did not report failure safely");
            Click(panel.CancelPower);
            if(!panel.SleepSession.IsKeyboardFocusWithin) throw new Exception("Sleep retry focus");
            Console.WriteLine($"PASS {edge} simulated lock, sleep, shutdown confirmation, cancel and error recovery");
            for(int i=0;i<30 && !Images(panel).Any(icon=>icon.Source!=null);i++) Pump(50);
            if (!Images(panel).Any(icon=>icon.Source is { IsFrozen:true })) throw new Exception("No Windows app icon");
            Console.WriteLine($"PASS Windows menu artwork count={Images(panel).Count(x=>x.Source!=null)}");
            var a=dock.Strip.PointToScreen(new());
            var b=dock.Strip.PointToScreen(new(dock.Strip.ActualWidth,dock.Strip.ActualHeight));
            void CheckPosition()
            {
                var r=Bounds(panel);
                if (!monitor.Covers(r) || edge switch {
                    DockEdge.Top=>r.Top<Math.Max(a.Y,b.Y)-1,
                    DockEdge.Left=>r.Left<Math.Max(a.X,b.X)-1,
                    DockEdge.Right=>r.Right>Math.Min(a.X,b.X)+1,
                    _=>r.Bottom>Math.Min(a.Y,b.Y)+1
                }) throw new Exception($"Bad {edge} placement {r} vs strip {a} {b}");
            }
            CheckPosition();
            panel.Rows.Children.Add(new Border { Height=800 });
            Pump(150);
            CheckPosition();
            var scroll=panel.Scroll;
            var scrollbar=(ScrollBar)scroll.Template.FindName("PART_VerticalScrollBar",scroll);
            var thumb=(Thumb)scrollbar.Template.FindName("ScrollThumb",scrollbar);
            var pill=(Border)thumb.Template.FindName("Pill",thumb);
            scroll.ScrollToVerticalOffset(180);
            Pump(90);
            if (!panel.PowerStrip.IsVisible || Math.Abs(panel.PowerStrip.PointToScreen(new()).Y-footer.Y)>2)
                throw new Exception($"Power controls moved with long list {footer.Y} -> {panel.PowerStrip.PointToScreen(new()).Y} rows={panel.Rows.Children.Count}");
            if (!scrollbar.IsVisible || Math.Abs(scroll.VerticalOffset-180)>1 || thumb.Width<16 || pill.Width is <4 or >6)
                throw new Exception("Custom scroll thumb or scroll offset missing");
            panel.Rows.Children.Clear();
            panel.Rows.Children.Add(new Border { Height=60 });
            Pump(120);
            CheckPosition();
            panel.Close();
            Pump(140);
            Console.WriteLine($"PASS Start {edge} growth, scrolling, shrink and monitor bounds");
        }
        host.Change(host.Preferences with { AutoHideDock=true });
        Pump(300);
        host.ToggleStart();
        Pump(280);
        var first=app.Windows.OfType<BarPanel>().Single(p=>p.ShowingStart);
        if (!dock.IsHitTestVisible || !first.IsKeyboardFocusWithin || !monitor.Covers(Bounds(first)))
            throw new Exception("Keyboard Start on hidden Dock");
        host.ToggleStart();
        Pump(30);
        host.ToggleStart();
        Pump(250);
        if(app.Windows.OfType<BarPanel>().Single(p=>p.ShowingStart)!=first) throw new Exception("Start reversal");
        host.ToggleStart();
        Pump(220);
        if(first.IsVisible) throw new Exception("Keyboard Start still open");
        Console.WriteLine("PASS keyboard Start reveals hidden Dock, reverses, closes");
        bar.Reveal(true,false);
        bar.Home.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Pump(160);
        var menu=bar.OpenMenu!;
        var start=(MenuItem)menu.Items[0];
        start.RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
        menu.IsOpen=false;
        Pump(540);
        if (bar.Panel is not { Title:"开始" } flyout || Bounds(flyout).Top<Bounds(bar).Bottom)
            throw new Exception($"Start title={bar.Panel?.Title} panel={(bar.Panel==null?null:Bounds(bar.Panel))} bar={Bounds(bar)}");
        if (!flyout.RestartSession.IsVisible || !flyout.SleepSession.IsVisible) throw new Exception("Missing top menu power controls");
        int prior=sent.Count;
        Click(flyout.RestartSession);
        if (sent.Count!=prior) throw new Exception("Restart without confirmation");
        Click(flyout.ConfirmPower);
        Click(flyout.ConfirmPower);
        if (sent.Count!=prior+1 || sent.Last()!=SessionAction.Restart) throw new Exception("Duplicate restart");
        pending.SetResult(true);
        Pump(300);
        if (flyout.IsVisible) throw new Exception("Power action did not close");
        Console.WriteLine("PASS simulated restart, no duplicate dispatch");
        Console.WriteLine("PASS top bar opens same themed Start below menu");
        bar.Volume.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Pump(340);
        var mute=bar.Panel!.Rows.Children.OfType<CheckBox>().Single();
        if (bar.Panel.PowerStrip.IsVisible) throw new Exception("Power controls outside Start");
        var knob=(FrameworkElement)mute.Template.FindName("Knob",mute);
        double X()=>knob.RenderTransform.Value.OffsetX;
        var initial=mute.IsChecked;
        var from=X();
        // A local state change only. Do not raise Click or write the audio device.
        mute.IsChecked=initial!=true;
        Pump(75);
        if (!dock.Dock.ReducedMotion && X() is not (>0 and <16)) throw new Exception("No switch motion "+X());
        mute.IsChecked=initial;
        Pump(255);
        if (X()!=from) throw new Exception("Mute switch did not return");
        Console.WriteLine("PASS mute switch moved and reversed without changing audio");
        bar.Panel.Close();
    }
}
