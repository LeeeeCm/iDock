using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;

namespace IDock;

// Only standard Windows text menus. Never ask another process to initialize
// owner-drawn/dynamic entries. Capture the path for revalidation on invocation.
internal sealed record MenuEntry(nint Parent, uint Position, uint Id, nint SubMenu,
    string Label, bool Enabled, bool Checked, bool Separator);

internal static class AppMenus
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Info
    {
        public uint Size, Mask, Type, State, Id;
        public nint SubMenu, Check, Uncheck, Data, Text;
        public uint Count;
        public nint Bitmap;
    }

    [DllImport("user32")] internal static extern nint GetMenu(nint hwnd);
    [DllImport("user32")] private static extern int GetMenuItemCount(nint menu);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern bool GetMenuItemInfo(nint menu, uint index, bool position, ref Info item);
    [DllImport("user32")] private static extern bool IsWindowEnabled(nint hwnd);

    internal static MenuEntry[] Read(nint menu, int limit = 96)
    {
        if (menu == 0) return [];
        int count = Math.Min(limit, GetMenuItemCount(menu));
        if (count <= 0) return [];
        var result = new List<MenuEntry>();
        var buffer = Marshal.AllocHGlobal(1024);
        try
        {
            for (uint i = 0; i < count; i++)
            {
                var item = new Info { Size = (uint)Marshal.SizeOf<Info>(), Mask = 0xC7, Text = buffer, Count = 512 };
                if (!GetMenuItemInfo(menu, i, true, ref item) || (item.Type & 0x104) != 0 || item.Count >= 511) continue;
                bool separator = (item.Type & 0x800) != 0;
                var name = Marshal.PtrToStringUni(buffer, (int)item.Count).Replace("&&", "\0").Replace("&", "").Replace('\0', '&').Trim();
                if (name.Length == 0 && !separator) continue;
                bool enabled = (item.State & 3) == 0 && (item.SubMenu != 0 || item.Id is > 0 and <= 65535);
                result.Add(new(menu, i, item.Id, item.SubMenu, name, enabled, (item.State & 8) != 0, separator));
            }
        }
        finally { Marshal.FreeHGlobal(buffer); }
        return result.ToArray();
    }

    public static bool Current(nint hwnd, MenuEntry[] path)
    {
        if (path.Length == 0 || !IsWindowEnabled(hwnd)) return false;
        var parent = GetMenu(hwnd);
        foreach (var item in path)
        {
            if (!item.Enabled || item.Separator || item.Parent != parent || !Read(parent).Contains(item)) return false;
            parent = item.SubMenu;
        }
        return parent == 0;
    }
}

internal sealed partial class NativeWindows
{
    public static async Task<ActionKind> InvokeMenu(LaunchTarget target, WindowRef window, MenuEntry[] path)
    {
        if (!AppMenus.Current(window.Handle, path)) return ActionKind.Stale;
        var activation = await new NativeWindows().Activate(target, window);
        if (activation != ActionKind.Active) return activation;
        if (!SameWindow(window, Inspect(target, window.Handle)) || !AppMenus.Current(window.Handle, path))
            return ActionKind.Stale;
        if (GetForegroundWindow() != window.Handle) return ActionKind.Denied;
        return PostMessage(window.Handle, 0x111, (nint)path[^1].Id, 0) ? ActionKind.Active : ActionKind.Error;
    }
}

public partial class MenuBar
{
    private readonly DispatcherTimer menuTracking = new() { Interval = TimeSpan.FromMilliseconds(35) };
    private MenuEntry[] headings = [];
    private WindowRef? headingOwner;
    private int headingLimit;
    internal ActionKind? LastCommand { get; private set; }

    private void RefreshHeadings()
    {
        if (popup?.IsOpen == true || state == null) return;
        var app = state.Active;
        var owner = app?.Windows.FirstOrDefault(w => w.Handle == state.Foreground);
        int limit = Math.Clamp(((int)ActualWidth - 760) / 90, 0, 10);
        var next = owner == null || limit == 0 ? [] : AppMenus.Read(AppMenus.GetMenu(owner.Handle), 24)
            .Where(x => x.SubMenu != 0 && !x.Separator).Take(limit).ToArray();
        if (headingOwner == owner && headingLimit == limit && headings.SequenceEqual(next)) return;
        headingOwner = owner;
        headings = next;
        headingLimit = limit;
        AppHeadings.Children.Clear();
        Files.Visibility = View.Visibility = next.Length > 0 ? Visibility.Collapsed : Visibility.Visible;
        if (owner == null || app == null) return;
        foreach (var entry in next)
        {
            var button = new Button { Content = new TextBlock { Text = entry.Label, MaxWidth = 68, TextTrimming = TextTrimming.CharacterEllipsis },
                ToolTip = entry.Label, IsEnabled = entry.Enabled };
            AutomationProperties.SetName(button, entry.Label);
            button.Click += (_, _) => Menu(button, menu => Fill(menu.Items, app.Target, owner, [entry]));
            AppHeadings.Children.Add(button);
        }
    }

    private void Fill(ItemCollection items, LaunchTarget target, WindowRef owner, MenuEntry[] path)
    {
        foreach (var command in AppMenus.Read(path[^1].SubMenu))
        {
            if (command.Separator) { items.Add(new Separator()); continue; }
            var title = command.Label.Split('\t', 2);
            var entry = new MenuItem { Header = new TextBlock { Text = title[0], MaxWidth = 360, TextTrimming = TextTrimming.CharacterEllipsis },
                InputGestureText = title.Length > 1 ? title[1] : "", IsEnabled = command.Enabled, IsChecked = command.Checked };
            AutomationProperties.SetName(entry, title[0]);
            items.Add(entry);
            MenuEntry[] next = [..path, command];
            if (command.SubMenu == 0)
            {
                entry.Click += async (_, _) =>
                {
                    LastCommand = null;
                    if (popup is { IsOpen: true } active)
                    {
                        var closed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
                        active.Closed += (_, _) => closed.TrySetResult();
                        active.IsOpen = false;
                        await Task.WhenAny(closed.Task, Task.Delay(500));
                    }
                    await Dispatcher.Yield(DispatcherPriority.ApplicationIdle);
                    LastCommand = await NativeWindows.InvokeMenu(target, owner, next);
                    if (dock.IsVisible) dock.Report(LastCommand == ActionKind.Active);
                };
            }
            else if (next.Length < 6)
            {
                entry.Items.Add(new MenuItem { Header = "…", IsEnabled = false });
                entry.SubmenuOpened += (_, e) =>
                {
                    if (e.OriginalSource != entry) return;
                    entry.Items.Clear();
                    Fill(entry.Items, target, owner, next);
                };
            }
            else entry.IsEnabled = false;
        }
        if (items.Count == 0) items.Add(new MenuItem { Header = "请在应用中打开此菜单", IsEnabled = false });
    }

    private IEnumerable<Button> Buttons()
    {
        foreach (var child in Headings.Children)
        {
            if (child == AppHeadings)
            {
                foreach (Button button in AppHeadings.Children) if (button.IsEnabled) yield return button;
            }
            else if (child is Button { IsVisible: true, IsEnabled: true } button && button != Desktop) yield return button;
        }
    }

    // A ContextMenu owns mouse capture. Track the heading under the pointer
    // only for the duration of an open menu, without global input hooks.
    private void TrackMenus(ContextMenu menu, Button anchor)
    {
        var buttons = Buttons().ToArray();
        var previous = Mouse.GetPosition(this);
        anchor.SetResourceReference(BackgroundProperty, "Selection");
        void Switch(Button button)
        {
            if (popup != menu || !menu.IsOpen || !button.IsVisible) return;
            menu.IsOpen = false;
            button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }
        void Follow(object? sender, EventArgs e)
        {
            var point = Mouse.GetPosition(this);
            if (point == previous) return;
            previous = point;
            if (point.Y < 0 || point.Y >= ActualHeight) return;
            foreach (var button in buttons)
            {
                var x = button.TranslatePoint(new(), this).X;
                if (point.X >= x && point.X < x + button.ActualWidth && button != anchor)
                { Switch(button); break; }
            }
        }
        menu.PreviewKeyDown += (_, e) =>
        {
            if (e.Key is not (Key.Left or Key.Right) || buttons.Length == 0) return;
            if (Keyboard.FocusedElement is MenuItem item &&
                (ItemsControl.ItemsControlFromItemContainer(item) != menu || (item.HasItems && e.Key == Key.Right))) return;
            int index = Array.IndexOf(buttons, anchor);
            e.Handled = true;
            Switch(buttons[(index + buttons.Length + (e.Key == Key.Left ? -1 : 1)) % buttons.Length]);
        };
        menuTracking.Tick += Follow;
        menuTracking.Start();
        menu.Closed += (_, _) =>
        {
            menuTracking.Tick -= Follow;
            anchor.ClearValue(BackgroundProperty);
            if (popup == menu) menuTracking.Stop();
        };
    }
}
