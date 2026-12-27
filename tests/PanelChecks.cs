using IDock;
using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;

internal static class PanelChecks
{
    private static void Check(bool value, string test)
    {
        if (!value) throw new Exception(test);
        Console.WriteLine("PASS panel " + test);
    }
    private static void Render(BarPanel panel)
    {
        panel.Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
        panel.UpdateLayout();
        panel.Position();
    }

    public static void Run(DockWindow dock, MenuBar bar, DesktopHost host, Action<FrameworkElement,string> capture)
    {
        var sample = new WirelessNetwork(Guid.Empty, "53616D706C65","Sample", "", 92,true,true,7,4,true);
        WirelessNetwork[] list =
        [
            sample with { Name = "Studio", Profile = "Studio" },
            sample with { Name = "Living Room", Profile = "Living Room", Signal = 76, Connected = false },
            sample with { Name = "Library", Signal = 63, Connected = false },
            sample with { Name = "Guest", Signal = 42, Connected = false, Secured = false, Auth = 1, Cipher = 0 }
        ];
        Check(NetworkAccess.Temporary(list[2],"a<>&12345").Contains("a&lt;&gt;&amp;12345") &&
            !NetworkAccess.Temporary(list[3],"").Contains("sharedKey"), "temporary WPA2 XML escaping and open network");
        Check(!(list[2] with { Auth = 9 }).Supported, "unconfigured enterprise auth rejected");
        foreach (var tone in new[] {PanelTone.Mist,PanelTone.Graphite})
        {
            host.Change(new() { Finish = Finish.Clear, Tone = tone });
            bar.Apply(Finish.Clear);
            dock.Apply(host.Preferences);
            var panel = new BarPanel(bar, bar.Network, dock, host) { DemoNetworks = list };
            try
            {
                panel.Open(PanelPage.Network);
                Render(panel);
                Check(panel.Sheet.PointToScreen(new()).Y > bar.PointToScreen(new(0,bar.ActualHeight)).Y, "detached Wi-Fi panel " + tone);
                Check(dock.Surface.Effect == null && dock.Dot.Effect == null &&
                    ((SolidColorBrush)dock.Surface.Background).Color.A == 0 &&
                    ((SolidColorBrush)bar.Bar.Background).Color.A == 0 &&
                    ((SolidColorBrush)panel.Sheet.Background).Color.A > 220, "clear shell with readable panel " + tone);
                capture(panel.Scene, "wifi-" + tone);
                var networkRows = (StackPanel)((Border)panel.Rows.Children[2]).Child;
                ((Button)networkRows.Children[1]).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                Render(panel);
                Check(panel.Heading.Text == "Library" && !panel.Refresh.IsVisible && panel.Back.IsVisible, "network detail navigation");
                panel.Back.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                Render(panel);
                Check(panel.Heading.Text == "Wi-Fi", "network back");
            }
            finally { panel.Close(); }
        }
        foreach (var (button, name) in new[] { (bar.Center,"center"),(bar.Clock,"calendar"),(bar.Volume,"sound"),(bar.Desktop,"desktop") })
        {
            button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (button==bar.Desktop)
            {
                dock.UpdateLayout();
                Check(dock.Picker.IsVisible && dock.DesktopTab.IsVisible && bar.Panel==null,"desktop opens shared picker");
                dock.Cancel.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                Check(!dock.Picker.IsVisible,"dismiss desktop picker");
                continue;
            }
            var panel = bar.Panel!;
            Render(panel);
            Check(panel.IsVisible && panel.Rows.Children.Count > 0 && panel.Anchor == button, "anchored " + name);
            capture(panel.Scene, name);
            panel.Dismiss.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Check(bar.Panel == null, "dismiss " + name);
        }
        Console.WriteLine("Read-only default audio endpoint available=" + (SystemSound.Access() != null));
        PanelScenes.Run(dock, bar, host, list);
        host.Change(new());
        bar.Apply(Finish.Liquid);
        dock.Apply(host.Preferences);
    }
}
