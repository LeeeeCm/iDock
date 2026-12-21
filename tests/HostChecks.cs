using System.Reflection;
using System.Windows;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using IDock;
using IDock.Controls;

internal static class HostChecks
{
    public static void Run(DockWindow host, Action<string> capture)
    {
        var dock = host.Dock;
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.NonPublic;
        void Emit(string name, EventArgs e) =>
            ((Delegate)typeof(DockControl).GetField(name, flags)!.GetValue(dock)!).DynamicInvoke(dock, e);
        void Call(string name, object value) =>
            typeof(DockControl).GetMethod(name, flags)!.Invoke(dock, [value]);
        void Assert(bool ok, string name)
        {
            if (!ok) throw new Exception(name);
            Console.WriteLine("PASS host " + name);
        }
        void Escape() => host.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice,
            PresentationSource.FromVisual(host), Environment.TickCount, Key.Escape) { RoutedEvent = Keyboard.PreviewKeyDownEvent });

        Assert(host.Divider is { IsHitTestVisible:false, Focusable:false, ToolTip:null } &&
            dock.FindName("SizeGrip")==null,"passive divider");
        Assert(dock.Items.Count == 1 && dock.Items[0].Id == "Files" && dock.ReducedMotion, "only Files pinned by default");
        host.Apply(new() { Pins = [new("Files"),new("Notes"),new("Calculator")] });
        Assert(dock.Items.Count == 3 && dock.ReducedMotion, "explicit three-item fixture and reduced motion");
        var baseline=host.Divider.Height;
        host.AdjustSliders(new() { IconSize=68 },true);
        Assert(dock.IconSize==68 && host.Divider.Height>baseline, "settings size grows divider");
        host.AdjustSliders(new() { IconSize=48 },true);
        Assert(dock.IconSize==48 && host.Divider.Height==baseline, "settings size restores divider");
        var initial = dock.Items;
        dock.FocusItem("Files");
        Call("HandleKeyAction", DockKeyAction.ReorderForward);
        Assert(dock.Items[1].Id == "Files" && dock.FocusedItemId == "Files", "final reorder index and focus");
        Call("HandleKeyAction", DockKeyAction.ReorderBackward);
        host.UpdateLayout();
        Call("BeginItemDrag", dock.Items[0]);
        Call("RenderDragUpdate", new DockDragUpdate(2,false,false,false));
        host.UpdateLayout();
        capture("host-insert");
        Call("RenderDragUpdate", new DockDragUpdate(2,true,true,false));
        host.UpdateLayout();
        capture("host-unpin");
        Escape();
        Assert(host.IsVisible && !dock.IsDraggingItem && dock.Items.SequenceEqual(initial), "drag Escape cancellation");
        var fixture = AppContext.BaseDirectory;
        var file = System.IO.Path.Combine(fixture, "Fixture.txt");
        Emit("PinIntent", new DockPinIntentEventArgs([file,file],1,DockIntentSource.Drop));
        Emit("StackIntent", new DockStackIntentEventArgs(fixture,2,DockIntentSource.Drop));
        Assert(dock.Items.Count == 5 && dock.Items[1].Kind == DockItemKind.File &&
            dock.Items[2].Kind == DockItemKind.Stack, "file dedup and folder stack");
        dock.UseHighContrast = true;
        host.Frame.MaxWidth = 270;
        host.UpdateLayout();
        capture("host-narrow");
        Assert(host.Frame.ActualWidth <= 270 && dock.FocusItem(dock.Items[2].Id), "narrow layout and focus");
        Call("HandleKeyAction", DockKeyAction.Unpin);
        Emit("UnpinIntent", new DockUnpinIntentEventArgs(dock.Items[1].Id,DockIntentSource.Pointer));
        Assert(dock.Items.SequenceEqual(initial), "keyboard and pointer unpin");
        dock.UseHighContrast = SystemParameters.HighContrast;
        host.Frame.MaxWidth = double.PositiveInfinity;
        host.UpdateLayout();
    }
}
