using IDock;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Runtime.InteropServices;
using System.Windows.Threading;
using static SurfaceChecks;

internal static class SwitchChecks
{
    [DllImport("user32")] private static extern int GetWindowLongW(nint hwnd,int index);
    private static void CheckToolWindow(Window window)
    {
        var hwnd=new WindowInteropHelper(window).Handle;
        int style=GetWindowLongW(hwnd,-20);
        if (hwnd==0 || window.ShowInTaskbar || (style&0x8040080)!=0x80)
            throw new Exception($"Unexpected switcher style {window.Title} {style:X}");
        Console.WriteLine($"PASS {window.Title} tool window without APPWINDOW or NOACTIVATE");
    }

    private static double Value(CheckBox box)
    {
        var knob=(FrameworkElement)box.Template.FindName("Knob",box);
        var track=(Border)box.Template.FindName("OnTrack",box);
        double x=knob.RenderTransform.Value.OffsetX;
        if (Math.Abs(track.Opacity*16-x)>.1) throw new Exception("Track desynchronised "+box.Name);
        return x;
    }

    private static void Verify(CheckBox box,bool expected)
    {
        var x=Value(box);
        Console.WriteLine($"{box.Name} checked={box.IsChecked} x={x}");
        if (box.IsChecked!=expected || x!=(expected?16:0))
            throw new Exception($"Wrong initial state {box.Name}, expected={expected}");
    }

    private static IEnumerable<Button> FindButtons(DependencyObject root)
    {
        foreach (var child in LogicalTreeHelper.GetChildren(root).OfType<DependencyObject>())
        {
            if (child is Button button) yield return button;
            else foreach (var item in FindButtons(child)) yield return item;
        }
    }

    internal static void Run(bool replace)
    {
        var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        using var host=new DesktopHost(false,!replace,new PreferencesStore(System.IO.Path.GetFullPath($".artifacts/switch-{Guid.NewGuid():N}.json")));
        host.Start(replace);
        Pump(500);
        if (host.Replacing!=replace) throw new Exception("Incorrect test mode");
        var dock=(DockWindow)app.MainWindow;
        CheckToolWindow(dock);
        foreach (var bar in app.Windows.OfType<MenuBar>()) CheckToolWindow(bar);
        void Open()
        {
            if (!dock.IsActive)
                System.Windows.Automation.AutomationElement.FromHandle(new WindowInteropHelper(dock).Handle).SetFocus();
            dock.OpenSettings();
            dock.UpdateLayout();
            Verify(dock.Magnify,SystemParameters.ClientAreaAnimation && host.Preferences.Magnify);
            Verify(dock.MenuSwitch,host.Preferences.TopBar);
            if(!replace && (dock.StartAtLogin.IsEnabled || dock.StartAtLogin.IsChecked!=false))
                throw new Exception("Preview must not enable or edit startup");
            Verify(dock.ReplaceSwitch,replace);
            Pump(240);
            Verify(dock.ReplaceSwitch,replace);
        }
        void Click(Button button)
        {
            button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            dock.UpdateLayout();
        }
        if (!replace)
        {
            host.Change(host.Preferences with { TopBar=false });
            Pump(350);
            Click(dock.ControlCenter);
            Pump(280);
            var center=app.Windows.OfType<BarPanel>().Single(p=>p.Anchor==dock.ControlCenter);
            if (dock.Settings.IsVisible || !center.IsVisible || !center.IsHitTestVisible)
                throw new Exception("Dock must open system controls first");
            var buttons=FindButtons(center.Rows).ToDictionary(System.Windows.Automation.AutomationProperties.GetName);
            foreach (var name in new[]{"日期和时间","Wi-Fi","系统托盘","iDock 设置"})
                if (!buttons.ContainsKey(name)) throw new Exception("Missing "+name);
            Click(buttons["iDock 设置"]);
            Pump(320);
            if (!dock.Settings.IsVisible || center.IsVisible) throw new Exception("Settings handoff failed");
            Click(dock.Behavior);
            Pump(100);
            if (dock.SettingsScroll.VerticalOffset<=0 || !dock.WindowPage.IsVisible || !dock.BasicSettings.IsVisible)
                throw new Exception("Settings section navigation failed");
            dock.CollapsePanels();
            Pump(300);
            Console.WriteLine("PASS system center without menu bar, settings handoff and section jump");
        }
        Open();
        foreach (var slider in new[]{dock.SizeSlider,dock.RoundSlider,dock.LensSlider,dock.GapSlider,dock.ZoomSlider,dock.SpeedSlider})
        {
            double range=slider.Maximum-slider.Minimum;
            slider.BeginGesture(-600,400,-390,true);
            if (slider.GestureValue(-390)!=slider.Value ||
                Math.Abs(slider.GestureValue(-370)-Math.Min(slider.Maximum,slider.Value+.05*range))>1e-6)
                throw new Exception("Thumb jumped on drag "+slider.Name);
            slider.BeginGesture(-600,400,-300,false);
            if (Math.Abs(slider.GestureValue(-300)-(slider.Minimum+.75*range))>1e-6)
                throw new Exception("Incorrect track click "+slider.Name);
        }
        Console.WriteLine("PASS six slider grab offsets and track clicks");
        Console.WriteLine("PASS first template matches settings and replacement");
        Click(dock.Behavior);
        Verify(dock.RunningDots,true);
        Verify(dock.Recents,true);
        Verify(dock.AutoDock,false);
        Verify(dock.WindowsMode,false);
        Verify(dock.MaximizeHide,false);
        Verify(dock.AllowFullscreen,false);
        dock.AllowFullscreen.IsChecked=true;
        dock.AllowFullscreen.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (!host.Preferences.AllowInFullscreen || host.Preferences.HideMenuOnMaximize)
            throw new Exception("Fullscreen preference must be independent of maximize");
        Pump(270);
        Console.WriteLine($"before reverse active={dock.IsActive} visible={dock.Recents.IsVisible} loaded={dock.Recents.IsLoaded} reduced={dock.Dock.ReducedMotion}");
        dock.Recents.IsChecked=false;
        // Sample the first intermediate frame rather than a wall-clock delay.
        for(int i=0;i<24 && Value(dock.Recents)==16;i++) Pump(8);
        var mid=Value(dock.Recents);
        dock.Recents.IsChecked=true;
        if (SystemParameters.ClientAreaAnimation && !SystemParameters.HighContrast &&
            (mid<=0 || mid>=16 || Math.Abs(mid-Value(dock.Recents))>1))
            throw new Exception($"Jump during reverse {mid} -> {Value(dock.Recents)}");
        Pump(240);
        Verify(dock.Recents,true);
        Console.WriteLine("PASS interaction page and glide reversal");
        Click(dock.Behavior);
        host.Change(host.Preferences with { Search=true, TaskView=true,RecycleBin=false,RecentApps=false,WindowsClick=true });
        // The single scrolling page keeps switches loaded during preference changes.
        Pump(240);
        Click(dock.Customize);
        Verify(dock.SearchSwitch,true);
        Verify(dock.ViewSwitch,true);
        Verify(dock.BinSwitch,false);
        Verify(dock.MemorySwitch,false);
        if (replace)
        {
            dock.MemorySwitch.IsChecked=true;
            dock.MemorySwitch.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Pump(250);
            Verify(dock.MemorySwitch,true);
            if (!host.Preferences.LowMemory || System.Windows.Media.RenderOptions.ProcessRenderMode!=RenderMode.Default)
                throw new Exception("Unexpected live renderer change");
            Console.WriteLine("PASS low-memory choice leaves active renderer unchanged");
        }
        Click(dock.Behavior);
        Verify(dock.Recents,false);
        Verify(dock.AllowFullscreen,true);
        Verify(dock.WindowsMode,true);
        dock.CollapsePanels();
        Pump(310);
        Open();
        Console.WriteLine("PASS hidden preference changes and reopen");
        if (!replace)
        {
            dock.CollapsePanels();
            Pump(300);
            for (int n=0;n<3;n++)
            {
                // Exercise the separate settings HWND without taking over Explorer.
                dock.PrepareSettings();
                dock.OpenSettings();
                Pump(n==1 ? 45 : 260);
                if (Window.GetWindow(dock.Settings)==dock) throw new Exception("Expected independent settings window");
                CheckToolWindow(Window.GetWindow(dock.Settings));
                Click(dock.ShowTray);
                Pump(180);
                var tray=app.Windows.OfType<BarPanel>().SingleOrDefault(p=>p.Anchor==dock.ControlCenter);
                if(tray==null || !tray.IsHitTestVisible) throw new Exception($"Tray closed during settings handoff {n}");
                CheckToolWindow(tray);
                Pump(n==2 ? 1050 : 290);
                if(!tray.IsVisible || !tray.IsHitTestVisible || dock.Settings.IsVisible)
                    throw new Exception($"Tray dismissed after settings fade {n}");
                tray.ExitPanel();
                Pump(180);
                Console.WriteLine($"PASS separate settings to persistent tray {n}");
            }
        }
    }
}
