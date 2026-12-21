using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;

namespace IDock;

internal partial class BarPanel
{
    internal WirelessNetwork[]? DemoNetworks { get; set; }
    private bool scan;
    private async void NetworkPage(CancellationToken token)
    {
        bool rescan = scan;
        scan = false;
        var message = Caption(rescan ? "正在扫描附近的网络…" : "正在读取 Wi-Fi 网络…");
        Rows.Children.Add(message);
        try
        {
            var list = DemoNetworks ?? await Task.Run(() =>
            {
                using var wifi = new NetworkAccess();
                return wifi.List(rescan);
            }, token);
            if (token.IsCancellationRequested) return;
            Rows.Children.Clear();
            foreach (var n in list.Where(n => n.Connected)) NetworkRow(n);
            if (list.Any(n => !n.Connected))
            {
                Rows.Children.Add(Caption("可用网络"));
                var section = new StackPanel();
                Rows.Children.Add(Block(section));
                foreach (var n in list.Where(n => !n.Connected))
                    section.Children.Add(Row("\uE701", n.Name, () => NetworkDetail(n), $"{n.Detail}  ·  {n.Signal}%",
                        n.Secured ? "\uE72E" : "\uE76C"));
            }
            if (list.Length == 0) Rows.Children.Add(Caption("没有发现网络。请检查 Wi-Fi 是否开启，然后刷新。"));
        }
        catch (OperationCanceledException) { return; }
        catch (Exception ex) when (ex is Win32Exception or DllNotFoundException or EntryPointNotFoundException)
        {
            if (token.IsCancellationRequested) return;
            message.Text = WirelessError(ex);
            if (ex is Win32Exception { NativeErrorCode: 5 })
                Rows.Children.Add(Row("\uE81D", "位置权限设置", () => Run(() => dock.Report(ShellCommands.Open("ms-settings:privacy-location")))));
        }
    }

    private static string WirelessError(Exception ex) => ex switch
    {
        Win32Exception { NativeErrorCode: 5 } => "Windows 未允许读取附近网络。请在位置设置中检查桌面应用权限。",
        Win32Exception { NativeErrorCode: 1168 } => "未找到无线网卡。",
        Win32Exception { NativeErrorCode: 1062 } => "Windows 无线网络服务未启动。",
        ArgumentException => "请输入 8–63 位可打印英文字符、符号或数字。",
        _ => "无线网络暂不可用，请稍后刷新。"
    };

    private void NetworkRow(WirelessNetwork n)
    {
        var row = Row("\uE701", n.Name, () => NetworkDetail(n), $"已连接  ·  信号 {n.Signal}%", "\uE73E");
        Rows.Children.Add(Block(row));
    }

    private void NetworkDetail(WirelessNetwork n)
    {
        NavigateDetail(n.Name);
        var box = new StackPanel { Margin = new Thickness(9,5,9,7) };
        Rows.Children.Add(Block(box));
        box.Children.Add(Label($"{n.Detail}  ·  信号 {n.Signal}%", 13, .85));
        var password = new PasswordBox { Margin = new Thickness(0,10,0,0), Padding = new Thickness(7),
            MaxLength = 63, BorderThickness = new Thickness(0) };
        password.SetResourceReference(BackgroundProperty,"Hover");
        password.SetResourceReference(ForegroundProperty,"Ink");
        AutomationProperties.SetName(password, "Wi-Fi 密码");
        bool ask = n.NeedsPassword && n.Supported && !n.Connected;
        if (ask)
        {
            box.Children.Add(Caption("Wi-Fi 密码"));
            box.Children.Add(password);
        }
        var status = Caption(n.Connected ? "断开后此设备将离开该网络。" : !n.Supported
            ? "此网络需要企业认证、特殊加密或额外配置。可先在系统中配置，再从此处连接。"
            : n.Profile.Length > 0 ? "使用 Windows 保存的配置连接。" :
                n.Secured ? "仅本次连接使用，iDock 不保存密码。" : "开放网络没有加密，仅在信任时连接。");
        Rows.Children.Add(status);
        if (!n.Supported && !n.Connected)
        {
            Rows.Children.Add(Row("\uE713","打开网络配置", () => Run(() => dock.Report(ShellCommands.Open("ms-settings:network-wifi")))));
            return;
        }
        string title = n.Connected ? "断开连接" : "连接";
        var submit = ActionButton(title, Label(title), () => {});
        submit.SetResourceReference(BackgroundProperty, "Selection");
        submit.IsEnabled = DemoNetworks == null;
        Rows.Children.Add(submit);
        var token = lifetime.Token;
        submit.Click += async (_, _) =>
        {
            if (!submit.IsEnabled || token.IsCancellationRequested) return;
            submit.IsEnabled = false;
            password.IsEnabled = false;
            status.Text = n.Connected ? "正在断开…" : "正在连接…";
            string secret = password.Password;
            password.Clear();
            try
            {
                bool success = await Task.Run(async () =>
                {
                    using var wifi = new NetworkAccess();
                    return await wifi.Change(n, secret, token);
                }, token);
                if (token.IsCancellationRequested) return;
                if (success) { GoBack(this, new()); return; }
                status.Text = "网络状态未确认，请返回刷新，或检查密码后重试。";
            }
            catch (OperationCanceledException) { }
            catch (Exception ex) when (ex is Win32Exception or ArgumentException or DllNotFoundException)
            { if (!token.IsCancellationRequested) status.Text = WirelessError(ex); }
            finally
            {
                secret = "";
                if (!token.IsCancellationRequested) submit.IsEnabled = password.IsEnabled = true;
            }
        };
        if (ask) password.Focus();
        password.KeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter && submit.IsEnabled) submit.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        };
    }

    private void NavigateDetail(string title)
    {
        pages.Push(page);
        DisposePage();
        lifetime = new();
        Back.Visibility = Visibility.Visible;
        Refresh.Visibility = Visibility.Collapsed;
        Heading.Text = title;
        Scroll.ScrollToHome();
        if (Motion) Rows.BeginAnimation(OpacityProperty, Ease(.15, 1, 145));
    }

    private void AudioPage()
    {
        var data = SystemSound.Access();
        if (data == null) { Rows.Children.Add(Caption("未检测到可用的音频输出设备。")); return; }
        var box = new StackPanel { Margin = new Thickness(7) };
        Rows.Children.Add(Block(box));
        var line = new DockPanel();
        var value = Label("", 13, .8);
        DockPanel.SetDock(value, Dock.Right);
        line.Children.Add(value);
        line.Children.Add(Label("默认输出音量"));
        box.Children.Add(line);
        var slider = new DockSlider { Minimum = 0, Maximum = 100, Value = data.Value.Level, Margin = new Thickness(0,10,0,4) };
        AutomationProperties.SetName(slider, "系统音量");
        box.Children.Add(slider);
        var mute = new CheckBox { Content = "静音", IsChecked = data.Value.Muted };
        Rows.Children.Add(mute);
        bool updating = false;
        void Update((int Level, bool Muted)? state)
        {
            if (state == null) { value.Text = "不可用"; return; }
            updating = true;
            value.Text = state.Value.Level + "%";
            if (!slider.IsMouseCaptureWithin) slider.Value = state.Value.Level;
            mute.IsChecked = state.Value.Muted;
            if (bar != null) bar.Volume.Content = state.Value.Muted ? "\uE74F" : "\uE767";
            updating = false;
        }
        Update(data);
        // Move the thumb on each input event, coalesce expensive endpoint
        // calls and always apply the user's final position on release.
        var writes = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(28) };
        int? pending = null;
        void Flush()
        {
            writes.Stop();
            if (pending is not int level) return;
            pending = null;
            Update(SystemSound.Access(level));
        }
        writes.Tick += (_,_) => Flush();
        slider.ValueChanged += (_, e) =>
        {
            if (updating) return;
            pending = (int)Math.Round(e.NewValue);
            value.Text = pending + "%";
            if (!slider.IsMouseCaptureWithin) Flush();
            else if (!writes.IsEnabled) writes.Start();
        };
        slider.IsMouseCaptureWithinChanged += (_,_) => { if (!slider.IsMouseCaptureWithin) Flush(); };
        slider.Unloaded += (_,_) => Flush();
        mute.Click += (_, _) => { Flush(); Update(SystemSound.Access(mute: mute.IsChecked == true)); };
        pulse = () => { if (!slider.IsMouseCaptureWithin) Update(SystemSound.Access()); };
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BatteryData
    {
        public byte AC, Flags, Charge, EnergySaver;
        public uint Remaining, Capacity;
    }
    [DllImport("kernel32")] private static extern bool GetSystemPowerStatus(out BatteryData data);

    private void PowerPage()
    {
        var charge = Label("", 29);
        var description = Caption("");
        var meter = new Border { Height = 4, CornerRadius = new CornerRadius(2), HorizontalAlignment = HorizontalAlignment.Left };
        meter.SetResourceReference(BackgroundProperty, "Accent");
        var rail = new Border { Height = 4, Width = 266, CornerRadius = new CornerRadius(2), Child = meter, Margin = new Thickness(0,8,0,4) };
        rail.SetResourceReference(BackgroundProperty,"Hover");
        var group = new StackPanel { Margin = new Thickness(12,6,12,6) };
        group.Children.Add(charge);
        group.Children.Add(rail);
        Rows.Children.Add(Block(group));
        Rows.Children.Add(description);
        pulse = () =>
        {
            if (!GetSystemPowerStatus(out var p) || p.Flags >= 128 || p.Charge > 100)
            { description.Text = "当前设备没有可读取的电池。"; charge.Text = "—"; meter.Width = 0; return; }
            charge.Text = p.Charge + "%";
            double level = rail.Width * p.Charge / 100;
            if (meter.Width != level)
            {
                double old = double.IsNaN(meter.Width) ? 0 : meter.Width;
                meter.Width = level;
                if (Motion) meter.BeginAnimation(WidthProperty,Ease(old,level,220));
            }
            description.Text = (p.AC == 1 ? "已接通电源" : "正在使用电池") +
                ((p.Flags & 8) != 0 ? "  ·  充电中" : "") + (p.EnergySaver == 1 ? "  ·  节能模式" : "");
        };
        pulse();
    }
}
