using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace IDock;

internal enum PanelPage { Center, Network, Volume, Power, Calendar, Tray, Desktop, Search, Start, Overflow, Folder }

internal partial class BarPanel : Window
{
    internal Button Anchor { get; private set; }
    private readonly MenuBar? bar;
    private readonly DockWindow dock;
    private readonly DesktopHost host;
    private PanelPage page;
    private readonly Stack<PanelPage> pages = [];
    private CancellationTokenSource lifetime = new();
    private readonly DispatcherTimer timer = new() { Interval = TimeSpan.FromSeconds(1) };
    private Action? pulse;
    private bool closing;
    internal bool ShowingStart => page==PanelPage.Start && !closing && IsVisible;
    internal WindowRef? StartOrigin { get; set; }

    internal void DismissStart()
    {
        if (!ShowingStart) return;
        NativeWindows.ReturnFromStart(StartOrigin,new WindowInteropHelper(this).Handle);
        ExitPanel();
    }
    private bool Motion => !dock.Dock.ReducedMotion;
    internal BarPanel(MenuBar? bar, Button anchor, DockWindow dock, DesktopHost host)
    {
        this.bar = bar;
        this.host = host;
        this.dock = dock;
        Anchor = anchor;
        Owner = (Window?)bar ?? dock;
        InitializeComponent();
        Display.ExcludeFromSwitcher(this);
        SourceInitialized += (_,_) => ((HwndSource)PresentationSource.FromVisual(this)).AddHook(PlacePopup);
        if (Owner.Resources["GlassScene"] is GlassPanel.Scene scene) Resources["GlassScene"] = scene;
        Theme(host.Preferences);
        timer.Tick += (_, _) => pulse?.Invoke();
        SizeChanged += (_, _) => Position();
        DpiChanged += (_, _) => Dispatcher.BeginInvoke(Position);
        PreviewKeyDown += Keys;
        Deactivated += (_, _) => Dispatcher.BeginInvoke(() =>
        {
            if (closing || IsActive || !IsVisible || TrayContextOpen) return;
            if (Owner.IsActive && Anchor.IsMouseOver) return;
            ExitPanel();
        });
        Closed += (_, _) =>
        {
            closing = true;
            DisposePage();
        };
    }

    private void DisposePage()
    {
        ResetPower();
        DetachTray();
        timer.Stop();
        pulse = null;
        ControlMotion.Cancel(Scroll);
        lifetime.Cancel();
        lifetime.Dispose();
        previews.Clear();
        finishMark=null;
        SearchHost.Child=null;
        Rows.Children.Clear();
    }

    internal void Theme(DesktopPreferences prefs)
    {
        bool animate = Motion && IsLoaded && !SystemParameters.HighContrast;
        DockWindow.Palette(this,prefs,animate);
        Sheet.ApplyPanel(prefs,animate);
        foreach (var pair in previews) pair.Value.Configure(pair.Key,prefs.Roundness,prefs.Refraction);
        if (finishMark != null) AppearanceMotion.Select(finishMark,(int)prefs.Finish,animate);
        if (IsVisible) Position();
    }

    internal void Open(PanelPage start)
    {
        var at = Owner.PointToScreen(new Point(0, Owner.ActualHeight));
        var dpi = VisualTreeHelper.GetDpi(Owner);
        Left = at.X / dpi.DpiScaleX;
        Top = at.Y / dpi.DpiScaleY;
        Opacity = 0;
        // Size synchronous pages on the first layout. Showing just the
        // header first would create an extra short-lived render target.
        bool ready=start is PanelPage.Center or PanelPage.Calendar or PanelPage.Power;
        if (ready) Navigate(start,false,initial:true);
        Show();
        Activate();
        if (!ready) Navigate(start,false,initial:true);
        UpdateLayout();
        Position();
        Opacity = 1;
        if (!Motion) return;
        PanelMotion.Play(Sheet,OriginEdge,true,false,170,125,Sheet.QueueLens);
    }

    // When switching menu buttons during a fade, only one translucent
    // HWND and one capture channel are needed. Cancel the old page first.
    internal void Retarget(Button anchor,PanelPage next)
    {
        bool reverse=closing && Anchor==anchor && page==next;
        Anchor=anchor;
        closing=false;
        IsHitTestVisible=true;
        placement=null;
        pages.Clear();
        if (!reverse) Sheet.ResetCapture();
        if (!Motion)
        {
            Sheet.RenderTransform=Transform.Identity;
            Sheet.BeginAnimation(OpacityProperty,null);
            Sheet.Opacity=1;
            Sheet.CacheMode=null;
        }
        Rows.RenderTransform=Transform.Identity;
        Rows.BeginAnimation(OpacityProperty,null);
        Activate();
        Navigate(next,false,initial:true);
        UpdateLayout();
        Position();
        Sheet.Prime();
        if (Motion) PanelMotion.Play(Sheet,OriginEdge,true,reverse,170,125,Sheet.QueueLens);
    }

    private static DoubleAnimation Ease(double start, double end, int duration) => new(start, end, TimeSpan.FromMilliseconds(duration))
    {
        EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut }, FillBehavior = FillBehavior.Stop
    };

    private DockEdge OriginEdge => bar == null ? host.Preferences.Edge : DockEdge.Top;
    internal void ExitPanel()
    {
        if (closing) return;
        if (!Motion) { Close(); return; }
        closing = true;
        if (bar!=null && Anchor==bar.Tray) bar.TrayExpanded(false);
        DetachTray();
        lifetime.Cancel();
        IsHitTestVisible = false;
        timer.Stop();
        PanelMotion.Play(Sheet,OriginEdge,false,true,115,115,() => { if (closing && IsVisible) Close(); });
    }
    private void EndPanel(object sender, RoutedEventArgs e) => ExitPanel();
    private void Reload(object sender, RoutedEventArgs e)
    {
        scan = page == PanelPage.Network;
        Navigate(page, false);
    }
    private void GoBack(object sender, RoutedEventArgs e)
    {
        if (pages.TryPop(out var previous)) Navigate(previous, false, true);
        else ExitPanel();
    }
    private void Keys(object sender, KeyEventArgs e)
    {
        if (Keyboard.FocusedElement is SearchInput input && input.Editing(e)) return;
        if (page==PanelPage.Tray && Keyboard.FocusedElement is Button { Tag:TrayItems.Entry } tile &&
            e.Key is Key.Left or Key.Right or Key.Up or Key.Down)
        {
            var direction=e.Key switch { Key.Left=>FocusNavigationDirection.Left, Key.Right=>FocusNavigationDirection.Right,
                Key.Up=>FocusNavigationDirection.Up, _=>FocusNavigationDirection.Down };
            e.Handled=tile.MoveFocus(new TraversalRequest(direction));
            return;
        }
        if (e.Key == Key.Escape)
        {
            e.Handled=true;
            if (PowerPrompt.IsVisible) CancelPowerPrompt();
            else if (ShowingStart && pages.Count==0) DismissStart();
            else GoBack(sender,e);
        }
        else if (e.Key is Key.Up or Key.Down && Keyboard.FocusedElement is Button button)
        {
            button.MoveFocus(new TraversalRequest(e.Key == Key.Down ? FocusNavigationDirection.Next : FocusNavigationDirection.Previous));
            e.Handled = true;
        }
    }

    private void Navigate(PanelPage next, bool push = true, bool back = false, bool initial = false)
    {
        if (push) pages.Push(page);
        DisposePage();
        lifetime = new();
        page = next;
        PowerStrip.Visibility=next==PanelPage.Start ? Visibility.Visible : Visibility.Collapsed;
        Heading.ToolTip=null;
        Heading.Text = Title = next switch
        {
            PanelPage.Network => "Wi-Fi", PanelPage.Volume => "声音", PanelPage.Power => "电池",
            PanelPage.Calendar => "日历", PanelPage.Tray => "系统托盘", PanelPage.Desktop => "桌面",
            PanelPage.Search => "搜索应用", PanelPage.Start => "开始", PanelPage.Overflow => "更多应用", _ => "控制中心"
        };
        Back.Visibility = pages.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        Refresh.Visibility = next is PanelPage.Network or PanelPage.Search or PanelPage.Tray or PanelPage.Desktop or PanelPage.Folder
            ? Visibility.Visible : Visibility.Collapsed;
        Scroll.ScrollToHome();
        switch (next)
        {
            case PanelPage.Center: CenterPage(); break;
            case PanelPage.Network: NetworkPage(lifetime.Token); break;
            case PanelPage.Volume: AudioPage(); break;
            case PanelPage.Calendar: Month(DateTime.Today); break;
            case PanelPage.Power: PowerPage(); break;
            case PanelPage.Tray: TrayPage(lifetime.Token); break;
            case PanelPage.Folder: FolderPage(lifetime.Token); break;
            case PanelPage.Overflow: OverflowPage(); break;
            case PanelPage.Search: case PanelPage.Desktop: case PanelPage.Start: Catalog(next, lifetime.Token); break;
        }
        if (pulse != null) timer.Start();
        if (Motion && !initial && (push || back || IsLoaded && Opacity>0))
        {
            var shift = new TranslateTransform();
            Rows.RenderTransform = shift;
            shift.BeginAnimation(TranslateTransform.XProperty, Ease(back ? -12 : 12, 0, 165));
            Rows.BeginAnimation(OpacityProperty, Ease(.4, 1, 130));
        }
    }

    private static TextBlock Label(string text, double size = 13, double opacity = 1) => new()
    {
        Text = text, FontSize = size, Opacity = opacity, VerticalAlignment = VerticalAlignment.Center,
        TextTrimming = TextTrimming.CharacterEllipsis
    };
    private static TextBlock Glyph(string value, double size = 16)
    {
        var icon = Label(value, size);
        icon.FontFamily = new FontFamily("Segoe MDL2 Assets");
        icon.TextAlignment = TextAlignment.Center;
        icon.Width = 24;
        return icon;
    }
    private static TextBlock Caption(string text)
    {
        var caption = Label(text, 12, .76);
        caption.TextWrapping = TextWrapping.Wrap;
        caption.Margin = new Thickness(8, 8, 8, 6);
        return caption;
    }
    private static Border Block(UIElement item)
    {
        var border = new Border { CornerRadius = new CornerRadius(13), Child = item, Margin = new Thickness(0, 2, 0, 5), Padding = new Thickness(5) };
        border.SetResourceReference(BackgroundProperty, "Hover");
        return border;
    }
    private static Button ActionButton(string title, UIElement content, Action click)
    {
        var button = new Button { Content = content, Padding = new Thickness(6, 7, 6, 7) };
        AutomationProperties.SetName(button, title);
        button.Click += (_, _) => click();
        return button;
    }
    private static Button Row(string icon, string title, Action click, string detail = "", string end = "\uE76C", string? artwork=null)
    {
        var line = new DockPanel { Width = 278 };
        if (end.Length != 0)
        {
            var tail = Glyph(end, 11);
            tail.Opacity = .7;
            DockPanel.SetDock(tail, Dock.Right);
            line.Children.Add(tail);
        }
        if (artwork!=null) line.Children.Add(new MenuArtwork { Path=artwork,Symbol=icon,Width=24,Height=24 });
        else if (icon == "\uE701" && end == "\uE73E")
        {
            var wifi = Glyph(icon, 15);
            wifi.Foreground = Brushes.White;
            line.Children.Add(new Border { Width = 30, Height = 30, CornerRadius = new CornerRadius(15),
                Background = GlassPanel.Brush("#588AC2"), VerticalAlignment = VerticalAlignment.Center, Child = wifi });
        }
        else line.Children.Add(Glyph(icon));
        var texts = new StackPanel { Margin = new Thickness(9, 0, 0, 0) };
        texts.Children.Add(Label(title, 13.5));
        if (detail.Length != 0) texts.Children.Add(Label(detail, 11.5, .7));
        line.Children.Add(texts);
        return ActionButton(title, line, click);
    }

    private void Run(Action action) { ExitPanel(); action(); }
}
