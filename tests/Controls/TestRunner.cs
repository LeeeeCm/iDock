using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Automation;
using System.Windows.Input;
using IDock.Controls;

namespace IDock.Controls.Tests;

internal static class TestRunner
{
    private static int passed;
    private static int failed;

    [STAThread]
    private static int Main()
    {
        Run("icon sizing stays under host control", Host_controls_size);
        Run("keyboard map exposes direct manipulation equivalents", Keyboard_map_exposes_equivalents);
        Run("drop classifier separates folder stack intent from file pin intent", Drop_classifier_separates_folder_stack);
        Run("unpin arms only after 48 DIP and more than 200 ms outside", Unpin_requires_distance_and_dwell);
        Run("dragging back inside cancels armed unpin", Drag_back_cancels_armed_unpin);
        Run("re-entering outside restarts dwell", Reentering_outside_restarts_dwell);
        Run("reorder target excludes dragged item center", Reorder_target_excludes_dragged_item);
        Run("cancel suppresses drag completion", Cancel_suppresses_completion);
        Run("UIA exposes items and no obsolete resize target", Control_exposes_uia_focus_and_readonly_state);
        Run("keyboard delete raises unpin intent and arrows move focus", Keyboard_delete_raises_unpin_and_arrows_move_focus);
        Run("high contrast mode thickens visible chrome without mutating state", High_contrast_thickens_visible_chrome);

        Console.WriteLine($"RESULT passed={passed} failed={failed}");
        return failed == 0 ? 0 : 1;
    }

    private static void Host_controls_size()
    {
        var dock=new DockControl();
        AssertTrue(dock.FindName("SizeGrip")==null);
        foreach (var size in new[]{24d,48d,96d})
        {
            dock.IconSize=size;
            AssertNear(size,dock.IconSize);
        }
    }

    private static void Keyboard_map_exposes_equivalents()
    {
        AssertTrue(DockKeyboardMap.TryMap(Key.Left, ModifierKeys.None, out var previous));
        AssertEqual(DockKeyAction.FocusPrevious, previous);
        AssertTrue(DockKeyboardMap.TryMap(Key.Right, ModifierKeys.None, out var next));
        AssertEqual(DockKeyAction.FocusNext, next);
        AssertTrue(DockKeyboardMap.TryMap(Key.Left, ModifierKeys.Control, out var backward));
        AssertEqual(DockKeyAction.ReorderBackward, backward);
        AssertTrue(DockKeyboardMap.TryMap(Key.Right, ModifierKeys.Control, out var forward));
        AssertEqual(DockKeyAction.ReorderForward, forward);
        AssertTrue(DockKeyboardMap.TryMap(Key.Delete, ModifierKeys.None, out var unpin));
        AssertEqual(DockKeyAction.Unpin, unpin);
        foreach (var key in new[]{Key.OemPlus,Key.OemMinus,Key.Add,Key.Subtract})
            AssertTrue(!DockKeyboardMap.TryMap(key,ModifierKeys.Control,out _));
        AssertTrue(DockKeyboardMap.TryMap(Key.Escape, ModifierKeys.None, out var cancel));
        AssertEqual(DockKeyAction.Cancel, cancel);
    }

    private static void Drop_classifier_separates_folder_stack()
    {
        var root = Path.Combine(Path.GetTempPath(), "idock-drop-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            var file = Path.Combine(root, "tool.exe");
            var folder = Path.Combine(root, "folder");
            File.WriteAllText(file, "test");
            Directory.CreateDirectory(folder);
            var result = DockDropClassifier.Classify(new[] { file, folder }, 2);
            AssertEqual(2, result.InsertionIndex);
            AssertSequence(new[] { file }, result.PinPaths);
            AssertSequence(new[] { folder }, result.StackFolderPaths);
        }
        finally
        {
            Directory.Delete(root, true);
        }
    }

    private static void Unpin_requires_distance_and_dwell()
    {
        var tracker = NewTracker();
        var close = tracker.Update(30, DockDragTracker.UnpinDistanceDips, TimeSpan.Zero);
        AssertFalse(close.IsOutside);
        AssertFalse(close.UnpinArmed);

        var outside = tracker.Update(30, 49, TimeSpan.FromMilliseconds(10));
        AssertTrue(outside.IsOutside);
        AssertFalse(outside.UnpinArmed);
        outside = tracker.Update(30, 49, TimeSpan.FromMilliseconds(210));
        AssertFalse(outside.UnpinArmed, "exactly 200 ms must not arm because the contract says more than 200 ms");
        outside = tracker.Update(30, 49, TimeSpan.FromMilliseconds(211));
        AssertTrue(outside.UnpinArmed);
        var completion = tracker.Complete();
        AssertTrue(completion.RequestsUnpin);
        AssertFalse(completion.RequestsReorder);
    }

    private static void Drag_back_cancels_armed_unpin()
    {
        var tracker = NewTracker();
        tracker.Update(30, 60, TimeSpan.Zero);
        var armed = tracker.Update(30, 60, TimeSpan.FromMilliseconds(250));
        AssertTrue(armed.UnpinArmed);
        var inside = tracker.Update(30, 20, TimeSpan.FromMilliseconds(260));
        AssertFalse(inside.UnpinArmed);
        AssertTrue(inside.UnpinCancelled);
        var completion = tracker.Complete();
        AssertFalse(completion.RequestsUnpin);
    }

    private static void Reentering_outside_restarts_dwell()
    {
        var tracker = NewTracker();
        tracker.Update(30, 60, TimeSpan.Zero);
        tracker.Update(30, 60, TimeSpan.FromMilliseconds(150));
        tracker.Update(30, 10, TimeSpan.FromMilliseconds(160));
        tracker.Update(30, 60, TimeSpan.FromMilliseconds(170));
        var before = tracker.Update(30, 60, TimeSpan.FromMilliseconds(370));
        AssertFalse(before.UnpinArmed, "the first outside dwell was interrupted at 150 ms");
        var after = tracker.Update(30, 60, TimeSpan.FromMilliseconds(371));
        AssertTrue(after.UnpinArmed);
    }

    private static void Reorder_target_excludes_dragged_item()
    {
        var tracker = new DockDragTracker();
        tracker.BeginItemDrag("b", 1, new[] { 10.0, 30.0, 50.0 });
        var left = tracker.Update(5, 0, TimeSpan.Zero);
        AssertEqual(0, left.TargetIndex);
        var middle = tracker.Update(29, 0, TimeSpan.Zero);
        AssertEqual(1, middle.TargetIndex);
        var right = tracker.Update(80, 0, TimeSpan.Zero);
        AssertEqual(2, right.TargetIndex);
        var completion = tracker.Complete();
        AssertTrue(completion.RequestsReorder);
        AssertEqual("b", completion.ItemId);
        AssertEqual(1, completion.StartIndex);
        AssertEqual(2, completion.TargetIndex);
    }

    private static void Cancel_suppresses_completion()
    {
        var tracker = NewTracker();
        tracker.Update(80, 60, TimeSpan.Zero);
        tracker.Update(80, 60, TimeSpan.FromMilliseconds(300));
        tracker.Cancel();
        AssertFalse(tracker.IsActive);
    }

    private static void Control_exposes_uia_focus_and_readonly_state()
    {
        var items = new[]
        {
            new DockItemState("alpha", "Alpha", DockItemKind.Application, true),
            new DockItemState("beta", "Beta", DockItemKind.Application, true)
        };
        var dock = new DockControl { Items = items, IconSize = 48, ReducedMotion = true };
        var window = new Window
        {
            Title = "dock control test",
            Width = 420,
            Height = 120,
            ShowInTaskbar = false,
            ShowActivated = false,
            WindowStyle = WindowStyle.None,
            Content = dock
        };
        try
        {
            window.Show();
            dock.UpdateLayout();
            var handle = new System.Windows.Interop.WindowInteropHelper(window).Handle;
            var root = AutomationElement.FromHandle(handle);
            var item = FindByAutomationId(root, "DockItem_alpha");
            var separator = root.FindFirst(TreeScope.Descendants,
                new PropertyCondition(AutomationElement.AutomationIdProperty,"DockSizeGrip"));
            AssertTrue(item.Current.IsKeyboardFocusable, "dock item must be keyboard focusable through UIA");
            AssertTrue(separator==null, "obsolete size grip is still reachable through UIA");
            item.SetFocus();
            Pump();
            AssertEqual("alpha", dock.FocusedItemId);
            AssertSame(items, dock.Items);
            AssertSequence(new[] { "alpha", "beta" }, dock.Items.Select(x => x.Id).ToArray());
        }
        finally
        {
            window.Close();
        }
    }

    private static void Keyboard_delete_raises_unpin_and_arrows_move_focus()
    {
        var dock = new DockControl
        {
            Items = new[]
            {
                new DockItemState("alpha", "Alpha", DockItemKind.Application, true),
                new DockItemState("beta", "Beta", DockItemKind.Application, true)
            },
            IconSize = 48
        };
        var window = TestWindow(dock);
        try
        {
            window.Show();
            dock.UpdateLayout();
            AssertTrue(dock.FocusItem("alpha"));
            Pump();
            AssertEqual("alpha", dock.FocusedItemId);

            DockUnpinIntentEventArgs? unpin = null;
            dock.UnpinIntent += (_, e) => unpin = e;
            if (dock.FindName("ItemsView") is not FrameworkElement itemsView) throw new InvalidOperationException("missing items view");
            RaisePreviewKey(itemsView, Key.Delete);
            Pump();
            if (unpin == null) throw new InvalidOperationException("Delete did not raise unpin intent");
            AssertEqual("alpha", unpin.ItemId);
            AssertEqual(DockIntentSource.Keyboard, unpin.Source);

            RaisePreviewKey(itemsView, Key.Right);
            Pump();
            AssertEqual("beta", dock.FocusedItemId);
            AssertSequence(new[] { "alpha", "beta" }, dock.Items.Select(x => x.Id).ToArray());
        }
        finally
        {
            window.Close();
        }
    }

    private static void High_contrast_thickens_visible_chrome()
    {
        var dock = new DockControl
        {
            Items = new[] { new DockItemState("alpha", "Alpha", DockItemKind.Application, true) },
            UseHighContrast = true,
            ReducedMotion = true
        };
        var window = TestWindow(dock);
        try
        {
            window.Show();
            dock.UpdateLayout();
            if (dock.FindName("Chrome") is not Border chrome) throw new InvalidOperationException("missing chrome");
            AssertNear(2, chrome.BorderThickness.Left);
        }
        finally
        {
            window.Close();
        }
    }

    private static Window TestWindow(DockControl dock) => new()
    {
        Title = "dock control test",
        Width = 420,
        Height = 120,
        ShowInTaskbar = false,
        ShowActivated = false,
        WindowStyle = WindowStyle.None,
        Content = dock
    };

    private static void RaisePreviewKey(FrameworkElement element, Key key)
    {
        var source = PresentationSource.FromVisual(element);
        if (source == null) throw new InvalidOperationException("missing presentation source");
        var args = new KeyEventArgs(Keyboard.PrimaryDevice, source, 0, key)
        {
            RoutedEvent = Keyboard.PreviewKeyDownEvent
        };
        element.RaiseEvent(args);
    }

    private static DockDragTracker NewTracker()
    {
        var tracker = new DockDragTracker();
        tracker.BeginItemDrag("a", 0, new[] { 10.0, 30.0, 50.0 });
        return tracker;
    }

    private static AutomationElement FindByAutomationId(AutomationElement root, string id)
    {
        var element = root.FindFirst(TreeScope.Descendants,
            new PropertyCondition(AutomationElement.AutomationIdProperty, id));
        if (element == null) throw new InvalidOperationException("missing automation element " + id);
        return element;
    }

    private static void Pump()
    {
        System.Windows.Threading.Dispatcher.CurrentDispatcher.Invoke(
            () => { }, System.Windows.Threading.DispatcherPriority.Background);
    }

    private static void Run(string name, Action test)
    {
        try
        {
            test();
            passed++;
            Console.WriteLine("PASS " + name);
        }
        catch (Exception ex)
        {
            failed++;
            Console.WriteLine("FAIL " + name + " :: " + ex.Message);
        }
    }

    private static void AssertTrue(bool value, string? message = null)
    {
        if (!value) throw new InvalidOperationException(message ?? "expected true");
    }

    private static void AssertFalse(bool value, string? message = null)
    {
        if (value) throw new InvalidOperationException(message ?? "expected false");
    }

    private static void AssertEqual<T>(T expected, T actual)
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
            throw new InvalidOperationException($"expected {expected}, got {actual}");
    }

    private static void AssertNear(double expected, double actual)
    {
        if (Math.Abs(expected - actual) > 0.001)
            throw new InvalidOperationException($"expected {expected}, got {actual}");
    }

    private static void AssertSame(object expected, object actual)
    {
        if (!ReferenceEquals(expected, actual)) throw new InvalidOperationException("expected same instance");
    }

    private static void AssertSequence<T>(IReadOnlyList<T> expected, IReadOnlyList<T> actual)
    {
        if (!expected.SequenceEqual(actual))
            throw new InvalidOperationException("expected [" + string.Join(",", expected) + "], got [" + string.Join(",", actual) + "]");
    }
}
