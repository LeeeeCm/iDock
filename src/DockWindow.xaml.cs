using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Automation;
using System.Windows.Controls.Primitives;

namespace IDock;

public partial class DockWindow : Window
{
    private readonly WindowRouter router = new(new NativeWindows());
    private DockPlacement? placement;
    private ContextMenu? menu;
    private bool busy, closed;
    private readonly DesktopHost? host;
    private readonly bool forceReduced;
    internal event Action? ShowPanelRequested;
    internal event Action? WindowActivatedFromDock;

    public DockWindow(bool probe, bool reduced) : this(probe, reduced,
        probe ? _ => Task.FromResult(new ProgramList([])) : ProgramsCatalog.Load) { }

    internal DockWindow(bool probe, bool reduced, Func<CancellationToken, Task<ProgramList>> load, DesktopHost? desktop = null)
    {
        host = desktop;
        forceReduced = reduced;
        loadPrograms = load;
        InitializeComponent();
        if (host!=null) Display.ExcludeFromSwitcher(this);
        if (host!=null) host.Updates.Changed+=RefreshUpdates;
        RefreshUpdates();
        Surface.SlidingRoot = Dot.SlidingRoot = Picker.SlidingRoot = Settings.SlidingRoot = Body;
        shortcuts = InitializeDock(probe, reduced);
        Loaded+=(_,_)=>ScheduleSections();
        Sections.SizeChanged+=(_,_)=>ScheduleSections();
        Settings.IsVisibleChanged += SettingsVisibilityChanged;
        SizeSlider.GotMouseCapture += (_,_) => PrepareStripEdit();
        GapSlider.GotMouseCapture += (_,_) => PrepareStripEdit();
        Dock.AddHandler(Thumb.DragStartedEvent, new DragStartedEventHandler((_,_) => StabilizeLayout()),true);
        Dock.AddHandler(Thumb.DragCompletedEvent, new DragCompletedEventHandler((_,_) => StabilizeLayout()),true);
        Apply(host?.Preferences ?? new());
        Timing.Mark(reduced ? "static" : "hover");
        if (host == null) SourceInitialized += (_, _) => placement = new DockPlacement(this);
        Deactivated += (_, _) => CheckDeactivation();
        StateChanged += (_, _) => { if (host != null && WindowState == WindowState.Minimized) WindowState = WindowState.Normal; };
        Closed += (_, _) =>
        {
            closed = true;
            hoverDelay?.Stop();
            if (host!=null) host.Updates.Changed-=RefreshUpdates;
            releaseSettings?.Stop();
            EndAdjustment();
            StopLens();
            StopLoading();
            if (menu != null) menu.IsOpen = false;
            placement?.Dispose();
        };
    }

    private void TogglePicker(object sender, RoutedEventArgs e) => SetPicker(!Picker.IsVisible || !Picker.IsHitTestVisible);

    internal void SetPicker(bool show, bool desktop = true)
    {
        if (show && !IsEnabled) return;
        bool switching = show && Picker.IsVisible && Picker.IsHitTestVisible;
        StopLoading();
        desktopTab = desktop;
        Settings.Visibility = Visibility.Collapsed;
        if (show && !switching && Screen!=null) ShowDesktopPanel(Screen);
        if (show) Picker.Visibility = Visibility.Visible;
        SearchBox.Clear();
        if (show)
        {
            ShowPanelRequested?.Invoke();
            if (desktopPanel!=null) desktopPanel.Activate();
            else if (!IsActive) Activate();
            BeginLoad();
            if (switching) AnimatePage(desktop);
            else if (desktopPanel==null) Present(Picker, .5);
        }
        else if (desktopPanel!=null) CloseDesktopPanel();
        else { Dismiss(Picker); Launchpad.Focus(); }
        Timing.Mark(show ? "picker-open" : "picker-close");
    }

    private async void Open(Button button, LaunchTarget target, WindowRef? choice = null,bool followDock=true)
    {
        if (busy || closed || !IsEnabled) return;
        busy = true;
        Timing.Mark("input-click");
        bool restoring=choice!=null && NativeWindows.Minimized(choice);
        Route route;
        try { route = await router.Open(target, choice,followDock ? Screen : null); }
        catch (Win32Exception ex) { route = new(ActionKind.Error, ex.Message); }
        finally { busy = false; }
        if (closed || !IsEnabled) return;
        Timing.Mark(route.Kind.ToString());
        if (route.Kind==ActionKind.Active)
        {
            if (restoring && choice!=null) WindowFlight(choice,true);
            WindowActivatedFromDock?.Invoke();
        }
        if (route.Choices is { } entries)
        {
            Choose(button, target, entries);
            return;
        }
        Light.SetResult(route.Error == null);
        Light.ToolTip = route.Error;
        AutomationProperties.SetHelpText(button, route.Error ?? "");
        if (route.Error != null && (route.Kind!=ActionKind.Denied || IsActive))
        {
            menu = ThemedMenu(button, PopupSide);
            menu.Items.Add(new MenuItem { Header = route.Error, IsEnabled = false });
            if (route.Kind==ActionKind.RestoreDenied && route.Retry is { } denied && host is { Preview:false })
                MenuAction(menu,"以管理员权限恢复此窗口…",async ()=>
                {
                    bool restored=await NativeWindows.RequestRestore(target,denied);
                    if (closed) return;
                    Report(restored);
                    if (restored) WindowActivatedFromDock?.Invoke();
                });
            if (route.Retry is { } retry)
                MenuAction(menu,"重试切换",()=>OpenFromMenu(button,target,retry,followDock));
            menu.IsOpen = true;
        }
    }

    private void OpenFromMenu(Button anchor, LaunchTarget target, WindowRef selected,bool followDock=true)
    {
        // Release the popup's mouse capture and let WPF finish returning
        // focus before asking Windows to activate the chosen window.
        if (menu is { IsOpen:true }) menu.IsOpen=false;
        Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Input,
            () => Open(anchor,target,selected,followDock));
    }

    private void Choose(Button button, LaunchTarget target, WindowRef[] entries)
    {
        // UI Automation can invoke an inactive button. Anchor keyboard focus to this window
        // before opening the popup so activation does not immediately dismiss it.
        if (!IsActive) Activate();
        button.Focus();
        menu = ThemedMenu(button, PopupSide);
        menu.Opened += (_, _) => Timing.Mark("choices-open");
        menu.Closed += (_, _) => Timing.Mark("choices-close");
        var monitors=Display.All();
        foreach (var entry in entries)
        {
            int index=Array.FindIndex(monitors,d=>d.Handle==entry.Monitor);
            string location=monitors.Length<=1 || index<0 ? "" :
                entry.Monitor==Screen?.Handle ? "本屏  ·  " : $"屏幕 {index+1}  ·  ";
            var item = new MenuItem { Header = new TextBlock { Text = $"{location}{entry.Title}  ·  {entry.Pid}",
                MaxWidth = 380, TextTrimming = TextTrimming.CharacterEllipsis } };
            AutomationProperties.SetAutomationId(item, $"Window-{entry.Pid}-{entry.Handle}");
            AutomationProperties.SetName(item, entry.Title);
            item.Click += (_, _) => OpenFromMenu(button,target,entry,Keyboard.Modifiers.HasFlag(ModifierKeys.Shift));
            menu.Items.Add(item);
        }
        menu.IsOpen = true;
    }

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        if (SearchBox.IsKeyboardFocused && SearchBox.Editing(e)) { base.OnPreviewKeyDown(e); return; }
        if (e.Key == Key.Escape)
        {
            e.Handled = true;
            if (grip is { } drag)
            {
                Change(preferences with {IconSize=drag.Initial});
                SizeGrip.ReleaseMouseCapture();
                return;
            }
            if (Dock.CancelInteraction()) return;
            if (Picker.IsVisible) SetPicker(false);
            else if (Settings.IsVisible) HideSettings();
            else if (host == null) Close();
            else Keyboard.ClearFocus();
        }
        else if (Picker.IsVisible && e.Key == Key.Tab && Keyboard.Modifiers.HasFlag(ModifierKeys.Control))
        {
            e.Handled = true;
            SetPicker(true, !desktopTab);
        }
        else if (Picker.IsVisible && (SearchBox.IsKeyboardFocusWithin || Results.IsKeyboardFocusWithin)
                 && e.Key is Key.Up or Key.Down or Key.Enter)
        {
            e.Handled = true;
            Navigate(e.Key);
        }
        else base.OnPreviewKeyDown(e);
    }

    private void ExitDock(object sender, RoutedEventArgs e)
    {
        if (host != null) host.Exit();
        else Close();
    }
}
